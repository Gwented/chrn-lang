//TODO:
// - Evidence info is very unfinished
// - Collapse past over-fit fns
//
// What if there was a queue per stage, where here for example, `chrn` would be made, and chrn would
// require that the parsing stage is done for it to be processed. it of course is processed in the
// parsing stage itself, so it immediately applies itself where possible.
pub mod ast;
mod branch;
mod context;
mod evidence;
mod parse_fmt;
mod parser_budget;
pub mod parser_helpers;
mod parser_state;

use crate::chrn_config::ChrnConfig;
use crate::chrn_config::chrn_perf::ChrnPerfStage;
use crate::lexer::token::{
    StringForm, Token, TokenIdent, TokenInfo, TokenInt, TokenKind, TokenString,
};
use crate::lookup::scopes::scopes_concepts::ScopeLookupPattern;
use crate::parser::ast::ast_concepts::{
    AbstractAlias, AbstractConfig, AbstractConfigKind, AbstractDecl,
    AbstractDirectiveParameterized, AbstractDirectiveUnparameterized, AbstractEnum, AbstractImpl,
    AbstractMemberAccess, AbstractParam, AbstractStruct, AbstractTypeDef, AbstractVar,
    AbstractVariant, AstConfigComplexMetadata, AstConfigMemberMetadataKind,
    AstConfigOverrideMetadata, AstInfo, BinaryOp, Item, SectionKind, Unary, UnaryOp,
};

use crate::parser::ast::ast_exprs::{AbstractGeneric, ArrayExpr, AstExpr, PathSegment, TypeExpr};
use crate::parser::ast::ast_stmts::{AbstractOptionAssignment, AbstractTypeMultiAssign, AstStmt};
use crate::parser::branch::{Branch, NestBranch, NeutralBranch, SectionBranch};
use crate::parser::context::ParserContext;
use crate::parser::evidence::{Evidence, InitialEvidence, SemanticEnv, SemanticSituation};
use crate::parser::parser_budget::ParserBudget;
use crate::parser::parser_helpers::DelimiterContext;
use crate::parser::parser_state::ParserState;
use crate::semantic::hir::hir_impls::ConfigRootMetadataKind;
use chrn_utils::id_types::InternedIdUTF8;
use chrn_utils::intern::Intern;
use chrn_utils::source_utils::source_diagnostic::{SourceDiagnosticSink, SourceDiagnosticSummary};
use chrn_utils::source_utils::source_region::SourceRegion;
use chrn_utils::source_utils::source_span::SourceSpan;
use chrn_utils::utils::containers::SpannedContainer;
use lang::chrn_classified::{ChrnClassifiable, ChrnClassified};
use lang::keywords::Keyword;

// The CST.
/// Returns a tuple of `AstInfo` and `SourceDiagnosticSummary`, where `AstInfo` may or may not
/// be unfinished depending on if the summary's error count > 0
pub fn parse(
    cfg: &mut ChrnConfig,
    region: &SourceRegion,
    toks: &[TokenInfo],
    interner: &Intern,
) -> (AstInfo, SourceDiagnosticSummary) {
    cfg.perf_tracker_mut().start(region.src_id);

    // Not sure about this metric because 12 tokens, in relation to a complex section especially, is
    // possibly not even covering a config member. But to get more details, we'd need to carry known
    // sections crossed, which would probably not be worth over-complicating the API for.
    //
    // Assumes 12 toks : 1 item
    let speculated_items = toks.len() / 12;

    // Output it's own summary? Does AstInfo hold a summary?
    let mut ast_info = AstInfo::with_capacities(speculated_items, 0);

    let mut state = ParserState::FLAG_DEFAULT;
    let budget = ParserBudget::new(
        chrn_utils::MAX_RECURSIVE_DEPTH,
        //WARN: UNUSED
        chrn_utils::MAX_EXPR_NODES as usize,
    );
    let mut ctx = ParserContext::new(cfg, region, toks);

    // Skipping possible @def first since it is recognized as it's own token
    if ctx.peek_tok() == Token::Def {
        ctx.advance_tok();
    }

    while !ctx.peek_kind().is_terminator() {
        // Checks if there is an export which is only a boolean due to there only being private and
        // public
        let is_priv = match parse_export(&mut ctx, interner) {
            Ok(b) => b,
            Err(_) => continue,
        };

        match ctx.peek_ahead(1).tok {
            Token::ColonEq => {
                //WARN: Will remove let or := eventually
                if let Ok(abs_var) = parse_var(&mut ctx, is_priv, &budget, interner) {
                    let item = Item::Decl(AbstractDecl::Var(abs_var));
                    ast_info.push_item(SectionKind::Neutral, item);
                }
                // consume_trailing_semicolon(&mut ctx);
                continue;
            }
            _ => (),
        };

        let tok = ctx.peek_tok();
        match tok {
            Token::Keyword(kw) => match kw {
                Keyword::Bind => {
                    if !is_priv {
                        report_export(
                            &mut ctx,
                            ChrnClassified::Bind,
                            Branch::Neutral(NeutralBranch::Searching),
                            interner,
                        );
                    }

                    ctx.advance_tok();

                    // Report duplicate for if let some bind span
                    if state.has_bind() {
                        ctx.report_verbose(
                            "duplicate bind statement",
                            InitialEvidence::new(
                                SemanticEnv::SearchingNeutral,
                                SemanticSituation::UnexpectedToken,
                                Branch::Neutral(NeutralBranch::Searching),
                            ),
                            interner,
                        );

                        continue;
                    } else {
                        state.flip_bind();
                    }

                    _ = check_bind(&mut ctx, &interner);
                }
                Keyword::Alias => {
                    ctx.advance_tok();

                    // Maybe remove
                    if !state.has_alias() {
                        state.flip_alias();
                    }

                    if let Ok(abs_alias) = parse_alias_stmt(&mut ctx, is_priv, &budget, interner) {
                        let item = Item::Decl(AbstractDecl::Alias(abs_alias));
                        ast_info.push_item(SectionKind::Neutral, item);
                    };
                }
                Keyword::Let => {
                    ctx.advance_tok();

                    if let Ok(abs_var) = parse_let(&mut ctx, is_priv, &budget, interner) {
                        let item = Item::Decl(AbstractDecl::Var(abs_var));
                        ast_info.push_item(SectionKind::Neutral, item);
                    }
                    // consume_trailing_semicolon(&mut ctx);
                }
                Keyword::Import => {
                    if !is_priv {
                        report_export(
                            &mut ctx,
                            ChrnClassified::Import,
                            Branch::Neutral(NeutralBranch::Searching),
                            interner,
                        );
                    }

                    ctx.advance_tok();

                    _ = check_import(&mut ctx, interner);
                }
                Keyword::Front => {
                    if !is_priv {
                        report_export(
                            &mut ctx,
                            ChrnClassified::SectFront,
                            Branch::Section(SectionBranch::Searching),
                            interner,
                        );
                    }

                    ctx.advance_tok();

                    //WARN: This was moved which is FINE but A_BASE_EXIT_SET must NOT change or this breaks
                    //Could lead to less detailed error messages so may put back in its place.
                    if state.has_front() {
                        ctx.report_verbose(
                            "duplicate `front` section",
                            InitialEvidence::new(
                                SemanticEnv::SearchingSection,
                                SemanticSituation::UnexpectedToken,
                                Branch::Section(SectionBranch::Searching),
                            ),
                            interner,
                        );

                        continue;
                    } else {
                        // For metadata purposes in case it's empty and we still need to know if it was
                        // used or not
                        state.flip_front();
                        ast_info.push_sect(SectionKind::Front);
                    }

                    _ = ctx.expect_verbose(
                        TokenKind::SlimArrow,
                        "expected '->' after section `front`, found ",
                        "",
                        InitialEvidence::new(
                            SemanticEnv::SearchingSection,
                            SemanticSituation::UnexpectedToken,
                            Branch::Section(SectionBranch::Searching),
                        ),
                        interner,
                    );

                    let env = SemanticEnv::SectFront;
                    let branch = SectionBranch::Front;
                    while !ctx.peek_kind().is_terminator() {
                        if let Token::Keyword(kw) = ctx.peek_tok()
                            && kw.is_sect()
                        {
                            break;
                        }

                        let is_priv = match parse_export(&mut ctx, interner) {
                            Ok(p) => p,
                            Err(_) => continue,
                        };

                        if let Ok(type_def) =
                            parse_typedef(&mut ctx, &budget, env, branch.into(), is_priv, interner)
                        {
                            let item = Item::Decl(AbstractDecl::TypeDef(type_def));
                            ast_info.push_item(SectionKind::Front, item);
                        }
                    }
                }
                Keyword::Nest => {
                    if !is_priv {
                        report_export(
                            &mut ctx,
                            ChrnClassified::SectNest,
                            Branch::Section(SectionBranch::Searching),
                            interner,
                        );
                    }

                    ctx.advance_tok();

                    if state.has_nest() {
                        ctx.report_verbose(
                            "duplicate `nest` section",
                            InitialEvidence::new(
                                SemanticEnv::SearchingSection,
                                SemanticSituation::UnexpectedToken,
                                Branch::Section(SectionBranch::Searching),
                            ),
                            interner,
                        );
                        continue;
                    } else {
                        state.flip_nest();
                        ast_info.push_sect(SectionKind::Nest);
                    }

                    _ = ctx.expect_verbose(
                        TokenKind::SlimArrow,
                        "expected '->' after section `nest`, found ",
                        "",
                        InitialEvidence::new(
                            SemanticEnv::SearchingSection,
                            SemanticSituation::UnexpectedToken,
                            Branch::Section(SectionBranch::Searching),
                        ),
                        interner,
                    );

                    while !ctx.peek_kind().is_terminator() {
                        if let Token::Keyword(kw) = ctx.peek_tok()
                            && kw.is_sect()
                        {
                            break;
                        }

                        let is_priv = match parse_export(&mut ctx, interner) {
                            Ok(p) => p,
                            Err(_) => continue,
                        };

                        if let Ok(item) = parse_nest_sect(&mut ctx, is_priv, &budget, interner) {
                            ast_info.push_item(SectionKind::Nest, item);
                        }
                    }
                }
                Keyword::Complex => {
                    if !is_priv {
                        report_export(
                            &mut ctx,
                            ChrnClassified::SectNest,
                            Branch::Searching,
                            interner,
                        );
                    }

                    ctx.advance_tok();

                    //TODO: Maybe this shouldn't continue since if complex was used twice that
                    //probably means syntax should at least still be shown
                    if state.has_complex() {
                        ctx.report_verbose(
                            "duplicate `complex` section",
                            InitialEvidence::new(
                                SemanticEnv::SearchingSection,
                                SemanticSituation::UnexpectedToken,
                                Branch::Section(SectionBranch::Searching),
                            ),
                            interner,
                        );
                        continue;
                    } else {
                        state.flip_complex();
                        ast_info.push_sect(SectionKind::Complex);
                    }

                    _ = ctx.expect_verbose(
                        TokenKind::SlimArrow,
                        "expected '->' after section `complex`, found ",
                        "",
                        InitialEvidence::new(
                            SemanticEnv::SearchingSection,
                            SemanticSituation::UnexpectedToken,
                            Branch::Section(SectionBranch::Searching),
                        ),
                        interner,
                    );

                    while !ctx.peek_kind().is_terminator() {
                        if let Token::Keyword(kw) = ctx.peek_tok()
                            && kw.is_sect()
                                // Deciding to use `in` just because it conflicts with breaks seems
                                // like a flaw internally where front SHOULD be able to be used
                                // outside of sections, even if it is integral...or at least
                                // probably should be able to
                            && ctx.peek_ahead(1).tok == Token::SlimArrow
                        {
                            break;
                        }

                        // One-time override of what metadata should be assigned to the root
                        // config expr. This exists to avoid making an entirely different entry
                        // point function, with the same logic as the config members just because
                        // the pattern may be overidden once.
                        let root_meta_opt = match ctx.peek_tok() {
                            // For type impl
                            Token::Keyword(Keyword::For) => {
                                ctx.advance_tok();
                                None
                                // handle it here?
                            }
                            // I forgot why this was here but I believe it's related to the parsing
                            // control flow
                            //
                            // Not entirely sure about this abstraction because if we are in
                            // override, then we don't use the lookup pattern, otherwise we just use
                            // the lookup pattern. That means the pattern field itself is mutually
                            // exclusive, but at the same time encoding that would make future
                            // changes a bit more painful for no real gain other than correctness
                            Token::Keyword(Keyword::Override) => {
                                ctx.advance_tok();
                                Some(ConfigRootMetadataKind::Override)
                            }
                            //FIXME: Maybe, maybe not. Probably shouldn't allow for this.
                            _ => None,
                        };

                        if let Ok(abs_cfg) =
                            parse_cfg_expr(&mut ctx, &budget, root_meta_opt, true, interner)
                        {
                            let item = Item::Impl(AbstractImpl::Config(abs_cfg));
                            ast_info.push_item(SectionKind::Complex, item);
                        }
                    }
                }
                _ => {
                    // kw
                    ctx.advance_tok();

                    if state.is_neutral() {
                        ctx.report_template(
                            "a statement or section",
                            &parse_fmt::fmt_tok(tok, interner),
                            InitialEvidence::new(
                                SemanticEnv::SearchingNeutral,
                                SemanticSituation::KeywordBinding,
                                NeutralBranch::Searching.into(),
                            ),
                            interner,
                        );
                    } else {
                        ctx.report_template(
                            "a section with '->' after",
                            &parse_fmt::fmt_tok(tok, interner),
                            InitialEvidence::new(
                                SemanticEnv::SearchingSection,
                                SemanticSituation::KeywordBinding,
                                SectionBranch::Searching.into(),
                            ),
                            interner,
                        );
                    }
                }
            },
            // Only allowing calls and random identifiers like this since nothing meaningful can
            // come from something random like `2 * 2`
            Token::Id(_) => {
                if !is_priv {
                    let export_tok = ctx.peek_behind(1);
                    let (diag, _) = ctx.create_diag_builder(
                        &export_tok,
                        "cannot use `export` on a free expression".into(),
                    );
                    ctx.summary.push_diag(diag.build());
                }
                let Ok(expr) = parse_expr(&mut ctx, 0, &budget, interner) else {
                    continue;
                };

                ast_info.push_item(SectionKind::Neutral, Item::FreeExpr(expr));
            }
            Token::HashSymbol => {
                ctx.advance_tok();

                let sect_kind = SectionKind::Neutral;

                if let Ok(direct) = parse_directive_parameterized(&mut ctx, &budget, interner) {
                    let item = Item::Impl(AbstractImpl::Directive(direct));
                    ast_info.push_item(sect_kind, item);
                }
            }
            Token::Invalid(id) => {
                ctx.advance_tok();
                let err_str = interner.extract_utf8_str(id);
                let msg = format!("invalid token {err_str}");
                let env = if state.is_neutral() {
                    SemanticEnv::SearchingNeutral
                } else {
                    SemanticEnv::SearchingSection
                };

                ctx.report_verbose(
                    &msg,
                    InitialEvidence::new(env, SemanticSituation::UnexpectedToken, Branch::Broken),
                    interner,
                );
            }
            Token::EOF | Token::End => break,
            t => {
                // Interesting name..
                let (branch, allowed_msg) = if state.is_neutral() {
                    (NeutralBranch::Searching.into(), "a statement or section")
                } else {
                    (SectionBranch::Searching.into(), "a section")
                };

                let fmsg = parse_fmt::fmt_tok(t, interner);
                ctx.advance_tok();
                ctx.report_template(
                    allowed_msg,
                    &fmsg,
                    InitialEvidence::new(
                        //TODO:
                        SemanticEnv::SearchingSection,
                        SemanticSituation::KeywordBinding,
                        branch,
                    ),
                    interner,
                );
            }
        }
    }

    // Moving first so borrowing issues don't occur because of the tracker
    let summary = ctx.summary;
    cfg.perf_tracker_mut().stop(ChrnPerfStage::Parser);

    (ast_info, summary)
}

//FIXME: These sets are misaligned
fn parse_alias_stmt(
    ctx: &mut ParserContext,
    is_priv: bool,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractAlias, Token> {
    let sp_name_id = parse_id(
        ctx,
        TokenKind::Id,
        None,
        // Maybe just ask for basic high level information
        InitialEvidence::new(
            SemanticEnv::Alias,
            SemanticSituation::IdentBinding,
            Branch::Neutral(NeutralBranch::Alias),
        ),
        interner,
    )?;

    ctx.expect_verbose(
        TokenKind::OParen,
        "expected parameters to define alias, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::SectNeutral,
            SemanticSituation::MissingStartDelimiter,
            Branch::Neutral(NeutralBranch::Alias),
        ),
        interner,
    )?;

    let params = parse_alias_decl(ctx, budget, interner)?;

    ctx.expect_verbose(
        TokenKind::Assign,
        "expected '=' to define alias, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::SectNeutral,
            SemanticSituation::UnexpectedToken,
            Branch::Neutral(NeutralBranch::Alias),
        ),
        interner,
    )?;

    let conds = if ctx.peek_kind() == TokenKind::OBracket {
        //TODO: Fix envs
        handle_conds(
            ctx,
            budget,
            SemanticEnv::Alias,
            NeutralBranch::Alias.into(),
            interner,
        )
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let directives = if ctx.peek_kind() == TokenKind::HashSymbol {
        handle_unparameterized_directives(ctx, interner).unwrap_or_default()
    } else {
        Vec::new()
    };

    // if conds.is_empty() && args.is_empty() {
    //     ctx.report_verbose("", Branch::Neutral(NeutralBranch::Alias), interner);
    // }

    let alias = AbstractAlias::new(
        sp_name_id.inner,
        sp_name_id.span,
        params,
        conds,
        directives,
        is_priv,
    );

    Ok(alias)
}

/// Since `module.rs` handles modules with it's own mini-parser, this is just a parser check.
fn check_bind(ctx: &mut ParserContext, interner: &Intern) -> Result<(), Token> {
    if ctx.peek_tok() == Token::Keyword(Keyword::Virtual) {
        ctx.advance_tok();
    }

    ctx.expect_id_verbose(
        TokenKind::Str,
        "expected string literal path after `bind`, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Bind,
            SemanticSituation::ValueBinding,
            Branch::Neutral(NeutralBranch::Bind),
        ),
        interner,
    )?;

    Ok(())
}

/// Since `module.rs` handles modules with it's own mini-parser, this is just a parser check.
fn check_import(ctx: &mut ParserContext, interner: &Intern) -> Result<(), Token> {
    if ctx.peek_tok() == Token::Keyword(Keyword::Virtual) {
        ctx.advance_tok();
    }

    ctx.expect_id_verbose(
        TokenKind::Str,
        "expected string literal path, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Import,
            SemanticSituation::ValueBinding,
            Branch::Neutral(NeutralBranch::Import),
        ),
        interner,
    )?;

    if let Token::Keyword(kw) = ctx.peek_tok()
        && kw == Keyword::As
    {
        ctx.advance_tok();
        ctx.expect_id_verbose(
            TokenKind::Id,
            "expected import alias after `as`, found ",
            "",
            InitialEvidence::new(
                SemanticEnv::Import,
                SemanticSituation::IdentBinding,
                Branch::Neutral(NeutralBranch::Import),
            ),
            interner,
        )?;
    }

    Ok(())
}

// Field.
fn parse_typedef(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    env: SemanticEnv,
    branch: Branch,
    is_priv: bool,
    interner: &Intern,
) -> Result<AbstractTypeDef, Token> {
    let name_span = ctx.peek_span();

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier to define type, found ",
        "",
        // Not exactly true that front is being used, just that the type definition flow already
        // exists, so...
        InitialEvidence::new(
            SemanticEnv::SectFront,
            SemanticSituation::IdentBinding,
            //TODO: Tag this
            Branch::Section(SectionBranch::Front),
        ),
        interner,
    )?;

    let err_name = interner.extract_utf8_str(name_id);

    ctx.expect_verbose(
        TokenKind::Colon,
        //TODO: Not front specific
        &format!("expected ':' after `{err_name}` to define a type, found "),
        "",
        InitialEvidence::new(
            SemanticEnv::SectNeutral,
            SemanticSituation::UnexpectedToken,
            Branch::Section(SectionBranch::Front),
        ),
        interner,
    )?;

    let ty = parse_type_expr(ctx, budget, interner)?;

    let conds = if ctx.peek_kind() == TokenKind::OBracket {
        //TODO: envs
        handle_conds(ctx, budget, env, branch, interner).unwrap_or_default()
    } else {
        Vec::new()
    };

    let directives = if ctx.peek_kind() == TokenKind::HashSymbol {
        handle_unparameterized_directives(ctx, interner).unwrap_or_default()
    } else {
        Vec::new()
    };

    consume_trailing_comma(ctx);

    let abs_typedef = AbstractTypeDef::new(name_id, name_span, ty, directives, is_priv, conds);

    Ok(abs_typedef)
}

fn parse_nest_sect(
    ctx: &mut ParserContext,
    is_priv: bool,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Item, Token> {
    let kw = ctx.expect_kw_verbose(
        "expected enum or struct declaration, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::SectNest,
            SemanticSituation::KeywordBinding,
            Branch::Section(NestBranch::NestStart.into()),
        ),
        interner,
    )?;

    let env = SemanticEnv::SectNest;
    //TODO: Can likely be done simpler but keep for simplicity
    let item = match kw {
        Keyword::Struct => {
            let sp_name_id = parse_id(
                ctx,
                TokenKind::Id,
                None,
                InitialEvidence::new(
                    SemanticEnv::SectNest,
                    SemanticSituation::IdentBinding,
                    Branch::Section(NestBranch::StructType.into()),
                ),
                interner,
            )?;

            let struct_name = interner.extract_utf8_str(sp_name_id.inner);

            ctx.expect_verbose(
                TokenKind::OCurlyBracket,
                &format!("expected '{{' to define struct, found "),
                "",
                InitialEvidence::new(
                    SemanticEnv::SectNest,
                    SemanticSituation::UnexpectedToken,
                    Branch::Section(NestBranch::StructType.into()),
                ),
                interner,
            )?;

            let fields =
                handle_struct_fields(ctx, struct_name, budget, interner).unwrap_or_default();

            let conds = if ctx.peek_kind() == TokenKind::OBracket {
                // Uses unwrap_or_default() in many places so that the rest can be parsed if present for
                // better errors
                handle_conds(
                    ctx,
                    budget,
                    env,
                    SectionBranch::Nest(NestBranch::StructType).into(),
                    interner,
                )
                .unwrap_or_default()
            } else {
                Vec::new()
            };

            let args = if ctx.peek_kind() == TokenKind::HashSymbol {
                handle_unparameterized_directives(ctx, interner).unwrap_or_default()
            } else {
                Vec::new()
            };

            // Unsure if structures or enums will have fields so just stays for now
            let structure = AbstractStruct::new(
                sp_name_id.inner,
                sp_name_id.span,
                conds,
                args,
                fields,
                is_priv,
            );

            Item::Decl(AbstractDecl::Struct(structure))
        }
        //FIX: Make this normal
        Keyword::Enum => {
            let sp_name_id = parse_id(
                ctx,
                TokenKind::Id,
                None,
                InitialEvidence::new(
                    SemanticEnv::SectNest,
                    SemanticSituation::IdentBinding,
                    Branch::Section(NestBranch::EnumType.into()),
                ),
                interner,
            )?;

            let enum_name = interner.extract_utf8_str(sp_name_id.inner);

            ctx.expect_verbose(
                TokenKind::OCurlyBracket,
                &format!("expected '{{' to define enum, found"),
                "",
                InitialEvidence::new(
                    SemanticEnv::SectNest,
                    SemanticSituation::UnexpectedToken,
                    Branch::Section(NestBranch::EnumType.into()),
                ),
                interner,
            )?;

            let variants = handle_enum_variants(ctx, enum_name, budget, interner)?;

            let glob_conds = if ctx.peek_kind() == TokenKind::OBracket {
                handle_conds(
                    ctx,
                    budget,
                    env,
                    SectionBranch::Nest(NestBranch::EnumType).into(),
                    interner,
                )
                .unwrap_or_default()
            } else {
                Vec::new()
            };

            let glob_directives = if ctx.peek_kind() == TokenKind::HashSymbol {
                handle_unparameterized_directives(ctx, interner).unwrap_or_default()
            } else {
                Vec::new()
            };

            let enumeration = AbstractEnum::new(
                sp_name_id.inner,
                sp_name_id.span,
                variants,
                glob_conds,
                glob_directives,
                is_priv,
            );

            Item::Decl(AbstractDecl::Enum(enumeration))
        }
        _ => {
            ctx.report_verbose(
                &format!(
                    "expected enum or struct declaration, found `{}`",
                    kw.to_classified()
                ),
                InitialEvidence::new(
                    SemanticEnv::SectNest,
                    SemanticSituation::KeywordBinding,
                    Branch::Section(NestBranch::NestStart.into()),
                ),
                interner,
            );

            return Err(Token::Poison);
        }
    };

    Ok(item)
}

//TODO: Better complex branching tracking so that help messages can be made
//
// Maybe, separate config and override structures. Maybe.
// We'll see :(
/// `current_root_meta_opt` is `mut` so that complex and override transitions can be tracked
fn parse_cfg_expr(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    mut current_root_meta_opt: Option<ConfigRootMetadataKind>,
    // It's only one depth so just reflecting it with one T/F state
    is_root: bool,
    interner: &Intern,
) -> Result<AbstractConfig, Token> {
    let _guard = budget.increase_depth().map_err(|_| {
        let msg = format!(
            "reached max recursive depth of {}",
            budget.recursion_tracker.limit()
        );

        ctx.report_verbose(
            &msg,
            InitialEvidence::new(
                SemanticEnv::SectComplex,
                SemanticSituation::UnexpectedToken,
                //TODO:
                SectionBranch::Complex.into(),
            ),
            interner,
        );
        Token::Poison
    })?;

    let (lookup_pat, kind) =
        handle_cfg_metadata(ctx, budget, &mut current_root_meta_opt, is_root, interner)?;

    // Allows for "=>" to notify that
    if ctx.peek_tok() != Token::OCurlyBracket && ctx.peek_tok() != Token::NotSlimArrow {
        let (or_msg, type_msg) = if is_root {
            ("", "root")
        } else {
            (" or '=>'", "member")
        };
        ctx.report_verbose(
            format!("use a '{{' block{or_msg} to define the config {type_msg}"),
            InitialEvidence::new(
                SemanticEnv::SectNest,
                SemanticSituation::UnexpectedToken,
                SectionBranch::Complex.into(),
            ),
            interner,
        );
        return Err(Token::Poison);
    }

    // Catching state1{state2=>state3 {}} syntax SHORTENING
    //
    // Is ok to advance() since last check ensures that it must be either an arrow or CCurly, but we
    // only care about the arrow here
    let used_arrow = ctx.advance_tok() == Token::NotSlimArrow;

    let mut stmts: Vec<AstStmt> = Vec::new();
    let mut cfg_members: Vec<AbstractConfig> = Vec::new();

    //WARN: This is getting suspicious..
    // Looking really bad..
    loop {
        // !used_arrow is here to disallow:
        // for Thing=>change x = y=>change y = x=>member {}
        if ctx.peek_tok() == Token::Keyword(Keyword::Change) && !used_arrow {
            ctx.advance_tok();
            let multi_assign = parse_change(ctx, budget, interner)?;
            stmts.push(AstStmt::MultiAssignType(multi_assign));
            continue;
        }

        if ctx.peek_ahead(1).tok == Token::Assign {
            // Option parsing.
            // for "cases = expr/[exprs]"
            let opt = parse_option_assignment(ctx, budget, interner)?;
            stmts.push(AstStmt::OptAssignment(opt));
        } else if matches!(
            // "front/nest/override {ident} {}" can be used so we need to catch those semantic identifiers
            ctx.peek_tok(),
            Token::Id(_)
                | Token::Keyword(Keyword::Front)
                | Token::Keyword(Keyword::Nest)
                | Token::Keyword(Keyword::Override)
        ) {
            // for "inner {/*assignments*/}"
            match parse_cfg_expr(ctx, budget, current_root_meta_opt, false, interner) {
                Ok(abs_cfg) => cfg_members.push(abs_cfg),
                Err(_) => break,
            };

            // If an arrow was used, we have to terminate upon the first config member.
            // In "Thing=>member{}" if we expect > 1 cfg member, it'll leak `Thing`'s propagation to
            // later config roots and members, which leads to unstable behavior.
            if used_arrow {
                break;
            }
        } else {
            // If no consumable token for this branch is seen
            //
            // To prevent looking for matching "}" when "=>" syntax was used
            if !used_arrow {
                ctx.expect_verbose(
                    // Didn't really make a way to skip and that's OK!
                    TokenKind::CCurlyBracket,
                    "unclosed delimiter '}', found ",
                    "",
                    InitialEvidence::new(
                        SemanticEnv::Config,
                        SemanticSituation::UnclosedDelimiter,
                        SectionBranch::Complex.into(),
                    ),
                    interner,
                )?;
            }

            break;
        }
    }

    Ok(AbstractConfig::new(kind, lookup_pat, stmts, cfg_members))
}

// I believe ambig expr didn't cover exprs before as to lower complexity at the time since
// identifier Expr was never required. Now that it is we need it here for lone statements, calls,
// etc.
/// Handles a scenario where what is about to be parsed could be an expr or type expr later in
/// resolution, so it's kept in it's current form.
fn parse_ambiguous_expr(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<SpannedContainer<PathSegment>>, Token> {
    let has_static_access = ctx.peek_ahead(1).tok == Token::StaticAccess;
    let is_generic = ctx.peek_ahead(1).tok == Token::OAngleBracket;
    // If has OAngle with no static then assumed generic

    // Band-aid?
    if !has_static_access && is_generic {
        let start = ctx.peek_span().start;
        let name_id = ctx.expect_id_verbose(
            TokenKind::Id,
            "expected identifier for generic, found ",
            "",
            InitialEvidence::new(
                SemanticEnv::Expr,
                SemanticSituation::IdentBinding,
                Branch::Expr,
                //TODO: Ok.
            ),
            interner,
        )?;

        let inputs = parse_generic_inputs(ctx, budget, interner)?;
        let end = ctx.peek_behind(1).span.end;

        let span = SourceSpan::new(ctx.region.self_id, start, end);
        let generic = AbstractGeneric::new(name_id, inputs);

        let sp_path_seg = vec![SpannedContainer::new(PathSegment::Generic(generic), span)];
        return Ok(sp_path_seg);
    } else if !has_static_access {
        let name_span = ctx.peek_span();
        //TODO: MAKE THIS MSG CLEARER?
        let name_id = ctx.expect_id_verbose(
            TokenKind::Id,
            // type expr or namespace?
            "expected identifier, found ",
            "",
            InitialEvidence::new(
                SemanticEnv::Expr,
                SemanticSituation::IdentBinding,
                Branch::Expr,
                //TODO: Ok.
            ),
            interner,
        )?;

        let sp_path_seg = vec![SpannedContainer::new(
            PathSegment::Ident(name_id),
            name_span,
        )];
        return Ok(sp_path_seg);
    }

    parse_static_path(ctx, budget, interner, false)
}

/// Helper for handling metadata for the different semantic versions of a config.
/// The config can be, a root, complex( with name or with semantic override meaning ),
/// override (Not done yet)
///
/// On `Ok`: Returns (ADDRESS ME)
fn handle_cfg_metadata(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    current_root_meta_opt: &mut Option<ConfigRootMetadataKind>,
    is_root: bool,
    interner: &Intern,
) -> Result<(ScopeLookupPattern, AbstractConfigKind), Token> {
    let new_meta = if is_root {
        //TODO: Suspicious
        // It can only be complex otherwise semantically so this default to complex.
        let meta = if let Some(m) = *current_root_meta_opt {
            m
        } else {
            ConfigRootMetadataKind::Complex
        };

        // If we were explicitly given an override then @*)*$)%)#(0000) it takes priority.
        // Override is taken care of at the call-site
        let pat = if ctx.peek_tok() == Token::Keyword(Keyword::Front) {
            ctx.advance_tok();
            ScopeLookupPattern::OnlyFront
        } else if ctx.peek_tok() == Token::Keyword(Keyword::Nest) {
            ctx.advance_tok();
            ScopeLookupPattern::OnlyNest
        } else {
            ScopeLookupPattern::NamespaceOnly
        };

        // Generically parsing as a segment so that semantically the resolver can
        // decide to resolve as ty or expr
        let ambig_expr = parse_ambiguous_expr(ctx, budget, interner)?;

        (pat, AbstractConfigKind::Root(ambig_expr, meta))
    } else {
        // Only members look for override because the root uses a special case check for if it's an
        // override cfg or not. This way was chosen so that the code could stay minimal. May change
        // since this is not the cleanest greenest all passing code to land.
        let (pat, meta_kind) = if ctx.peek_tok() == Token::Keyword(Keyword::Override) {
            ctx.advance_tok();

            // Override needs to make all future cfg members override. Complex cannot do this.
            *current_root_meta_opt = Some(ConfigRootMetadataKind::Override);
            let meta = AstConfigOverrideMetadata::new();
            (
                ScopeLookupPattern::NamespaceOnly,
                AstConfigMemberMetadataKind::Override(meta),
            )
        } else {
            // If !root
            let meta_kind = if let Some(ConfigRootMetadataKind::Override) = current_root_meta_opt {
                AstConfigMemberMetadataKind::Override(AstConfigOverrideMetadata::new())
            } else {
                AstConfigMemberMetadataKind::Complex(AstConfigComplexMetadata::new())
            };

            (ScopeLookupPattern::NoRestrictions, meta_kind)
        };

        let name_span = ctx.peek_span();
        let name_id = ctx.expect_id_verbose(
            TokenKind::Id,
            "expected identifier to define config, found ",
            "",
            InitialEvidence::new(
                SemanticEnv::Config,
                SemanticSituation::IdentBinding,
                //TODO: Tag
                SectionBranch::Complex.into(),
            ),
            interner,
        )?;

        let sp_name_id = SpannedContainer::new(name_id, name_span);
        let kind = AbstractConfigKind::Member(sp_name_id, meta_kind);

        (pat, kind)
    };

    Ok(new_meta)
}

// The field assignments could be ANYWHERE as long as it's in a valid scope with the parent it's
// defining, so it's probably best to just keep this one by one in control flow to avoid allocating
// and appending vecs just because a field assignment was after a nested config.
fn parse_option_assignment(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractOptionAssignment, Token> {
    let name_span = ctx.peek_span();

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier for config option, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Config,
            SemanticSituation::IdentBinding,
            //TODO: Tag
            SectionBranch::Complex.into(),
        ),
        interner,
    )?;

    ctx.expect_verbose(
        TokenKind::Assign,
        "expected '=' to assign value to option, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Config,
            SemanticSituation::UnexpectedToken,
            SectionBranch::Complex.into(),
        ),
        interner,
    )?;

    //WARN: No longer always an array.
    let sp_expr = parse_expr(ctx, 0, budget, interner)?;
    // let sp_array_expr = if ctx.peek_tok() == Token::OBracket {
    //     parse_array(
    //         ctx,
    //         budget,
    //         SemanticEnv::SectComplex,
    //         SectionBranch::Complex.into(),
    //         interner,
    //     )?
    // } else {
    //     // Assumes it's a single value assignment if no OBracket is present
    //     let only_element = parse_expr(ctx, 0, budget, interner)?;
    //     let span = only_element.span;
    //     let array_expr = AstExpr::Array(ArrayExpr::new(vec![only_element]));
    //
    //     SpannedContainer::new(array_expr, span)
    // };

    consume_trailing_comma(ctx);

    Ok(AbstractOptionAssignment::new(name_id, name_span, sp_expr))
}

// Should this just return elements similar to how call_args does?
/// Wrapper over `parse_enclosing` for `[1,2,3,]` parsing
fn parse_array(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    env: SemanticEnv,
    branch: Branch,
    interner: &Intern,
) -> Result<SpannedContainer<AstExpr>, Token> {
    let getter = |ctx: &mut ParserContext<'_>,
                  interner: &Intern|
     -> Result<SpannedContainer<AstExpr>, Token> {
        parse_expr(ctx, 0, budget, interner)
    };

    let start = ctx.peek_span().start;

    let elems = parse_enclosing(
        ctx,
        &getter,
        DelimiterContext::with_comma(TokenKind::OBracket, TokenKind::CBracket),
        //TODO: Pass in
        env,
        branch,
        interner,
    )?;

    // LBracket is used not the last element
    let end = ctx.peek_behind(1).span.end;
    let span = SourceSpan::new(ctx.region.self_id, start, end);

    let array_expr = ArrayExpr::new(elems);

    Ok(SpannedContainer::new(AstExpr::Array(array_expr), span))
}

//TODO:
fn parse_override_sect(ctx: &mut ParserContext, interner: &Intern) -> Result<(), Token> {
    todo!()
}

/// Parses: ident := Expr
fn parse_var(
    ctx: &mut ParserContext,
    is_priv: bool,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractVar, Token> {
    let name_span = ctx.peek_span();

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier for variable, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Let,
            SemanticSituation::IdentBinding,
            //TODO: Tag
            Branch::Neutral(NeutralBranch::Let),
        ),
        interner,
    )?;

    ctx.expect_verbose(
        TokenKind::ColonEq,
        "expected ':=' to declare value, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Let,
            SemanticSituation::ValueBinding,
            //TODO: PASS IN
            Branch::Neutral(NeutralBranch::Let),
        ),
        interner,
    )?;

    let sp_expr = parse_expr(ctx, 0, budget, interner)?;
    let abs_var = AbstractVar::new(name_id, name_span, sp_expr, is_priv);

    Ok(abs_var)
}

/// Parses: ident = Expr
fn parse_let(
    ctx: &mut ParserContext,
    is_priv: bool,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractVar, Token> {
    let name_span = ctx.peek_span();

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier after `let`, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Let,
            SemanticSituation::IdentBinding,
            //TODO: Tag
            Branch::Neutral(NeutralBranch::Let),
        ),
        interner,
    )?;

    // let ty_ann = if ctx.peek_tok() == Token::Colon {
    //     ctx.advance_tok();
    //     Some(parse_type_expr(ctx, budget, interner)?)
    // } else {
    //     None
    // };

    ctx.expect_verbose(
        TokenKind::Assign,
        "expected '=' to declare value, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Let,
            SemanticSituation::ValueBinding,
            //TODO: PASS IN
            Branch::Neutral(NeutralBranch::Let),
        ),
        interner,
    )?;

    let sp_expr = parse_expr(ctx, 0, budget, interner)?;
    let abs_var = AbstractVar::new(name_id, name_span, sp_expr, is_priv);

    Ok(abs_var)
}

/// Pratt Parser for all expr kinds except type expressions
fn parse_expr(
    ctx: &mut ParserContext,
    min_bp: u8,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<SpannedContainer<AstExpr>, Token> {
    let _guard = budget.increase_depth().map_err(|_| {
        let msg = format!(
            "reached max recursive depth of {}",
            budget.recursion_tracker.limit()
        );

        ctx.report_verbose(
            &msg,
            InitialEvidence::new(
                SemanticEnv::Expr,
                SemanticSituation::UnexpectedToken,
                //TODO:
                SectionBranch::Complex.into(),
            ),
            interner,
        );
        Token::Poison
    })?;

    let mut lhs = parse_unary(ctx, budget, interner)?;

    loop {
        // Use lookahead to detect << and >> as shift operators, avoiding conflict
        // with generic angle brackets in type contexts.
        let is_lshift =
            ctx.peek_tok() == Token::OAngleBracket && ctx.peek_ahead(1).tok == Token::OAngleBracket;
        let is_rshift =
            ctx.peek_tok() == Token::CAngleBracket && ctx.peek_ahead(1).tok == Token::CAngleBracket;

        if is_lshift || is_rshift {
            let bp = 1;
            if bp < min_bp {
                break;
            }

            let start = ctx.peek_span().start;
            ctx.advance_tok();
            ctx.advance_tok();
            let op = if is_lshift {
                BinaryOp::BitLeftShift
            } else {
                BinaryOp::BitRightShift
            };

            let rhs = parse_expr(ctx, bp + 1, budget, interner)?;

            let end = rhs.span.end;
            let span = SourceSpan::new(ctx.region.self_id, start, end);

            lhs = SpannedContainer::new(
                AstExpr::BinaryExpr {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
        } else if let Some((op, bp)) = ctx.peek_tok().precedence() {
            if bp < min_bp {
                break;
            }

            ctx.advance_tok();

            let rhs = parse_expr(ctx, bp + 1, budget, interner)?;

            let span = SourceSpan::new(ctx.region.self_id, lhs.span.start, rhs.span.end);
            lhs = SpannedContainer::new(
                AstExpr::BinaryExpr {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
        } else {
            break;
        }
    }

    Ok(lhs)
}

fn parse_call_args(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<SpannedContainer<AstExpr>>, Token> {
    let getter = |ctx: &mut ParserContext<'_>,
                  interner: &Intern|
     -> Result<SpannedContainer<AstExpr>, Token> {
        parse_expr(ctx, 0, budget, interner)
    };

    parse_enclosing(
        ctx,
        &getter,
        DelimiterContext::new(TokenKind::OParen, TokenKind::Comma, TokenKind::CParen),
        SemanticEnv::Expr,
        Branch::Expr,
        interner,
    )
}

fn parse_postfix(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<SpannedContainer<AstExpr>, Token> {
    let start = ctx.peek_span().start;
    let mut lhs = parse_primary(ctx, budget, interner)?;

    loop {
        if ctx.peek_tok() == Token::OParen {
            let args = parse_call_args(ctx, budget, interner)?;

            let span = SourceSpan::new(
                ctx.region.self_id,
                lhs.span.start,
                ctx.peek_behind(1).span.end,
            );

            lhs = SpannedContainer::new(
                AstExpr::Call {
                    caller: Box::new(lhs),
                    args,
                },
                span,
            );
        } else if ctx.peek_tok() == Token::OBracket {
            let bracket_start_span = ctx.advance_span();
            let idx = parse_expr(ctx, 0, budget, interner)?;

            ctx.expect_verbose(
                TokenKind::CBracket,
                "expected ']' to close index expression, found ",
                "",
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::UnclosedDelimiter,
                    Branch::Expr,
                ),
                interner,
            )?;

            let end = ctx.peek_behind(1).span.end;
            let span = SourceSpan::new(ctx.region.self_id, start, end);
            // Span of the actual indexing. For example in `array[2]` the base span would point to
            // everything but bracket span points to only `[2]` for error msg clarity.
            let bracket_span = SourceSpan::new(ctx.region.self_id, bracket_start_span.start, end);
            lhs = SpannedContainer::new(
                AstExpr::Index {
                    base: Box::new(lhs),
                    idx_expr: Box::new(idx),
                    bracket_span,
                },
                span,
            );
        } else if ctx.peek_tok() == Token::Dot && ctx.peek_ahead(1).tok.kind() == TokenKind::Id {
            ctx.advance_tok();

            let field_span = ctx.peek_span();
            // Redundant
            let field_id = ctx.expect_id_verbose(
                TokenKind::Id,
                "expected a field identifier after '.', found ",
                "",
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::IdentBinding,
                    //TODO: Tag
                    Branch::Expr,
                ),
                interner,
            )?;

            if ctx.peek_tok() == Token::OParen {
                let args = parse_call_args(ctx, budget, interner)?;

                let span = SourceSpan::new(
                    ctx.region.self_id,
                    lhs.span.start,
                    ctx.peek_behind(1).span.end,
                );

                lhs = SpannedContainer::new(
                    AstExpr::MethodCall {
                        receiver: Box::new(lhs),
                        method: field_id,
                        method_span: field_span,
                        args,
                    },
                    span,
                );
            } else {
                let span = SourceSpan::new(
                    ctx.region.self_id,
                    lhs.span.start,
                    ctx.peek_behind(1).span.end,
                );

                lhs = SpannedContainer::new(
                    AstExpr::MemberAccess(AbstractMemberAccess::new(Box::new(lhs), field_id)),
                    span,
                );
            }
        } else {
            break;
        }
    }

    Ok(lhs)
}

// For single values, likley lhs
fn parse_primary(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<SpannedContainer<AstExpr>, Token> {
    //TEST:
    let _guard = budget.increase_depth().map_err(|_| {
        let msg = format!(
            "reached max recursive depth of {}",
            budget.recursion_tracker.limit()
        );

        ctx.report_verbose(
            &msg,
            InitialEvidence::new(
                SemanticEnv::Expr,
                SemanticSituation::UnexpectedToken,
                //TODO:
                Branch::Expr,
            ),
            interner,
        );
        Token::Poison
    })?;
    match ctx.peek_tok() {
        Token::OBracket => parse_array(
            ctx,
            budget,
            SemanticEnv::SectComplex,
            SectionBranch::Complex.into(),
            interner,
        ),
        Token::OParen => {
            let start = ctx.advance_span().start;
            let expr = parse_expr(ctx, 0, budget, interner)?;

            // Is `mut` due to minor spanning err being present otherwise such as missing the
            // closing paren
            let (mut expr, tuple_or_group_str) = if ctx.peek_tok() == Token::Comma {
                let mut elems = vec![expr];
                while ctx.peek_tok() == Token::Comma {
                    ctx.advance_tok();
                    if ctx.peek_tok() == Token::CParen {
                        break;
                    }
                    elems.push(parse_expr(ctx, 0, budget, interner)?);
                }

                let end = ctx.peek_span().end;
                let span = SourceSpan::new(ctx.region.self_id, start, end);
                (SpannedContainer::new(AstExpr::Tuple(elems), span), "tuple")
            } else {
                (expr, "expression group")
            };

            ctx.expect_verbose(
                TokenKind::CParen,
                &format!("unclosed ')' for {tuple_or_group_str}, found "),
                "",
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::UnclosedDelimiter,
                    //TODO: PASS IN
                    Branch::Expr,
                ),
                interner,
            )?;

            let end = ctx.peek_behind(1).span.end;
            expr.span = SourceSpan::new(ctx.region.self_id, start, end);

            Ok(expr)
        }
        Token::Id(_) if ctx.peek_ahead(1).tok == Token::StaticAccess => {
            let start = ctx.peek_span().start;
            let access_path = parse_static_path(ctx, budget, interner, true)?;
            let end = ctx.peek_behind(1).span.end;

            let static_span = SourceSpan::new(ctx.region.self_id, start, end);
            let sp_expr = SpannedContainer::new(AstExpr::StaticAccess(access_path), static_span);

            Ok(sp_expr)
        }
        Token::BoolLiteral(boolean) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(AstExpr::Bool(boolean), span))
        }
        Token::Id(TokenIdent { name_id, .. }) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(AstExpr::Var(name_id), span))
        }
        Token::Integer(tok_int) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(
                AstExpr::Integer(tok_int.interned_id, tok_int.notation),
                span,
            ))
        }
        Token::Float(tok_float) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(
                AstExpr::Float(tok_float.interned_id, tok_float.notation),
                span,
            ))
        }
        Token::Str(name_id) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(
                AstExpr::Str(name_id.interned_id),
                span,
            ))
        }
        Token::Keyword(Keyword::Self_) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(AstExpr::Self_, span))
        }
        Token::Char(ch) => {
            let span = ctx.advance_span();
            Ok(SpannedContainer::new(AstExpr::Char(ch), span))
        }
        t if t.kind().is_terminator() => {
            ctx.advance_tok();

            let terminator = if t == Token::EOF { "<eof>" } else { "`@end`" };

            ctx.report_verbose(
                &format!("expected expression, found {terminator}"),
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::ReachedEOF,
                    //TODO:
                    Branch::Expr,
                ),
                interner,
            );

            Err(t)
        }
        t => {
            ctx.advance_tok();

            let fmtted_tok = parse_fmt::fmt_tok(t, interner);

            let msg = format!("expected a valid expression, found {fmtted_tok}");

            ctx.report_verbose(
                &msg,
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::UnexpectedToken,
                    //TODO:
                    Branch::Expr,
                ),
                interner,
            );
            return Err(Token::Poison);
        }
    }
}

fn parse_unary(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<SpannedContainer<AstExpr>, Token> {
    let _guard = budget.increase_depth().map_err(|_| {
        let msg = format!(
            "reached max recursive depth of {}",
            budget.recursion_tracker.limit()
        );

        ctx.report_verbose(
            &msg,
            InitialEvidence::new(
                SemanticEnv::Expr,
                SemanticSituation::UnexpectedToken,
                //TODO:
                Branch::Expr,
            ),
            interner,
        );
        Token::Poison
    })?;
    match ctx.peek_tok() {
        Token::Hyphen => {
            let start = ctx.advance_span().start;
            let expr = parse_unary(ctx, budget, interner)?;

            let span = SourceSpan::new(ctx.region.self_id, start, expr.span.end);
            let unary = Unary::new(UnaryOp::Negate, Box::new(expr));

            Ok(SpannedContainer::new(AstExpr::Unary(unary), span))
        }
        Token::ExclamationPoint => {
            let start = ctx.advance_span().start;

            let expr = parse_unary(ctx, budget, interner)?;
            let span = SourceSpan::new(ctx.region.self_id, start, expr.span.end);

            let unary = Unary::new(UnaryOp::Not, Box::new(expr));

            Ok(SpannedContainer::new(AstExpr::Unary(unary), span))
        }
        Token::Tilde => {
            let start = ctx.advance_span().start;

            let expr = parse_unary(ctx, budget, interner)?;
            let span = SourceSpan::new(ctx.region.self_id, start, expr.span.end);

            let unary = Unary::new(UnaryOp::BitNot, Box::new(expr));

            Ok(SpannedContainer::new(AstExpr::Unary(unary), span))
        }
        _ => parse_postfix(ctx, budget, interner),
    }
}

/// Recursive function for parsing all type expressions
fn parse_type_expr(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<SpannedContainer<TypeExpr>, Token> {
    // SAFETY:
    //TODO: Foot
    let _guard = budget.increase_depth().map_err(|_| {
        let msg = format!(
            "reached max recursive depth of {}",
            budget.recursion_tracker.limit()
        );

        ctx.report_verbose(
            &msg,
            InitialEvidence::new(
                SemanticEnv::Type,
                SemanticSituation::TypeBinding,
                //TODO:
                Branch::Type,
            ),
            interner,
        );
        Token::Poison
    })?;

    match ctx.peek_tok() {
        Token::Id(TokenIdent { name_id, .. })
            if ctx.peek_ahead(1).tok.kind() == TokenKind::OAngleBracket =>
        {
            let start = ctx.advance_span().start;

            let args = parse_generic_inputs(ctx, budget, interner)?;
            let generic = AbstractGeneric::new(name_id, args);

            let end = ctx.peek_behind(1).span.end;
            let span = SourceSpan::new(ctx.region.self_id, start, end);

            if ctx.peek_tok() == Token::StaticAccess {
                ctx.advance_tok();

                let mut ty_path = vec![SpannedContainer::new(PathSegment::Generic(generic), span)];
                let mut rest = parse_static_path(ctx, budget, interner, false)?;

                ty_path.append(&mut rest);

                let path_end = ctx.peek_behind(1).span.end;
                let path_span = SourceSpan::new(ctx.region.self_id, start, path_end);

                Ok(SpannedContainer::new(TypeExpr::Path(ty_path), path_span))
            } else {
                let ty_expr = TypeExpr::Generic(generic);
                let spanned_ty_expr = SpannedContainer::new(ty_expr, span);

                Ok(spanned_ty_expr)
            }
        }
        Token::Id(_) if ctx.peek_ahead(1).tok == Token::StaticAccess => {
            let start = ctx.peek_span().start;
            let ty_path = parse_static_path(ctx, budget, interner, false)?;
            let end = ctx.peek_behind(1).span.end;

            let span = SourceSpan::new(ctx.region.self_id, start, end);

            Ok(SpannedContainer::new(TypeExpr::Path(ty_path), span))
        }
        Token::Id(TokenIdent { name_id, .. }) => {
            let span = ctx.advance_span();
            let ty_expr = TypeExpr::Var(name_id);

            Ok(SpannedContainer::new(ty_expr, span))
        }
        Token::Str(TokenString {
            interned_id: id, ..
        })
        | Token::Integer(TokenInt {
            interned_id: id, ..
        }) => {
            let tok = ctx.advance_tok();

            let fmt_tok = parse_fmt::fmt_tok(tok, interner);

            ctx.report_template(
                "a type",
                &fmt_tok,
                InitialEvidence::new(
                    //TODO:
                    SemanticEnv::Type,
                    SemanticSituation::TypeBinding,
                    Branch::Type,
                ),
                interner,
            );

            Err(Token::Str(TokenString::new(id, StringForm::Default)))
        }
        Token::EOF => {
            ctx.advance_tok();

            ctx.report_verbose(
                "expected a type, found <eof>",
                InitialEvidence::new(
                    SemanticEnv::Type,
                    SemanticSituation::ReachedEOF,
                    //TODO:
                    Branch::Type,
                ),
                interner,
            );
            Err(Token::EOF)
        }
        t => {
            ctx.advance_tok();

            let fmt_tok = parse_fmt::fmt_tok(t, interner);

            ctx.report_template(
                "a type",
                &fmt_tok,
                InitialEvidence::new(
                    SemanticEnv::Type,
                    SemanticSituation::TypeBinding,
                    //TODO:
                    Branch::Type,
                ),
                interner,
            );
            //WARN:
            Err(Token::Poison)
        }
    }
}

// Might make this a general expression consumer rather than only type expr
/// Expects to be placed one after the `change` keyword.
fn parse_change(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractTypeMultiAssign, Token> {
    parse_multi_assign_type(ctx, budget, interner)
}

/// For parsing multi-assign which looks like "TypeExpr, TypeExpr, ... = TypeExpr"
/// Only currently used for `override`.
///
/// Given: "i32, u32 = python::str" this starts at "i32".
fn parse_multi_assign_type(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractTypeMultiAssign, Token> {
    let mut to_assign = Vec::with_capacity(1);

    //WARN: The parser allows "change = Type" as valid syntax so semantic info can still be given.
    while ctx.peek_tok() != Token::Assign {
        if ctx.peek_tok() == Token::Comma {
            break;
        }

        let ty_expr = parse_type_expr(ctx, budget, interner)?;
        to_assign.push(ty_expr);

        if ctx.peek_tok() == Token::Comma {
            ctx.advance_tok();
        }
    }

    ctx.expect_verbose(
        TokenKind::Assign,
        "expected '=' to assign, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Type,
            SemanticSituation::ValueBinding,
            Branch::Type,
        ),
        interner,
    )?;

    let assign_to = parse_ambiguous_expr(ctx, budget, interner)?;
    consume_trailing_comma(ctx);

    Ok(AbstractTypeMultiAssign::new(to_assign, assign_to))
}

/// Parses a `::` separated static access path into a list of `SpannedPathSegment`s.
/// Handles both plain identifiers and generic segments, and is shared between expression
/// and type-expression contexts.
fn parse_static_path(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
    // Prevents cases like `u64::MAX << 2` from causing an error without `(u64::MAX) << 2`
    // by not parsing with types in mind.
    using_expr_rules: bool,
) -> Result<Vec<SpannedContainer<PathSegment>>, Token> {
    // let speculated = ctx
    //     .toks
    //     .iter()
    //     .skip(1)
    //     .take(5)
    //     .filter(|t| t.tok == Token::StaticAccess)
    //     .count();
    // + 1 for guaranteed first tok
    let mut static_path: Vec<SpannedContainer<PathSegment>> = Vec::with_capacity(1);

    loop {
        let is_generic = ctx.peek_ahead(1).tok == Token::OAngleBracket;
        let is_static_access = ctx.peek_ahead(1).tok == Token::StaticAccess;

        if !using_expr_rules && is_generic {
            let start = ctx.peek_span().start;
            let base_id = ctx.expect_id_verbose(
                TokenKind::Id,
                "expected identifier after '::', found ",
                "",
                InitialEvidence::new(
                    SemanticEnv::Expr,
                    SemanticSituation::TypeBinding,
                    //TODO: Tag
                    Branch::Type,
                ),
                interner,
            )?;

            let args = parse_generic_inputs(ctx, budget, interner)?;
            let end = ctx.peek_behind(1).span.end;

            let generic = AbstractGeneric::new(base_id, args);

            let span = SourceSpan::new(ctx.region.self_id, start, end);
            let segment = SpannedContainer::new(PathSegment::Generic(generic), span);

            static_path.push(segment);

            if ctx.peek_tok() == Token::StaticAccess {
                ctx.advance_tok();
            } else {
                break;
            }
        // This is just the normal case of an identifier after static access
        } else if is_static_access {
            let span = ctx.peek_span();
            let name_id = ctx.expect_id_verbose(
                TokenKind::Id,
                "expected identifier after '::', found ",
                "",
                InitialEvidence::new(
                    SemanticEnv::Type,
                    SemanticSituation::TypeBinding,
                    //TODO: Tag
                    Branch::Type,
                ),
                interner,
            )?;

            ctx.advance_tok();

            let segment = SpannedContainer::new(PathSegment::Ident(name_id), span);
            static_path.push(segment);
        }

        // If there's no `::` then that means that the current token must be an identifier that is
        // the field to access
        if !is_static_access {
            let span = ctx.peek_span();
            let final_ident = ctx.expect_id_verbose(
                TokenKind::Id,
                "expected complete static access, found ",
                "",
                InitialEvidence::new(
                    SemanticEnv::Type,
                    SemanticSituation::TypeBinding,
                    //TODO: Tag
                    Branch::Type,
                ),
                interner,
            )?;

            let segment = SpannedContainer::new(PathSegment::Ident(final_ident), span);
            static_path.push(segment);
            break;
        }
    }

    Ok(static_path)
}

/// Parses assuming that within "List<i32>" the "List" part was skipped, which would leave <i32>
/// to be handled.
///
/// Returns the generics inputs.
fn parse_generic_inputs(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<SpannedContainer<TypeExpr>>, Token> {
    let _guard = budget.increase_depth();
    ctx.expect_verbose(
        TokenKind::OAngleBracket,
        "expected '<' to declare generic, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Expr,
            SemanticSituation::MissingStartDelimiter,
            //TODO: PASS IN
            Branch::Type,
        ),
        interner,
    )?;

    let mut inputs: Vec<SpannedContainer<TypeExpr>> = Vec::with_capacity(1);

    let input = parse_type_expr(ctx, budget, interner)?;
    inputs.push(input);

    if ctx.peek_tok() == Token::Comma {
        ctx.advance_tok();
        while ctx.peek_tok() != Token::CAngleBracket {
            let other_input = parse_type_expr(ctx, budget, interner)?;
            inputs.push(other_input);

            if ctx.peek_tok() == Token::Comma {
                ctx.advance_tok();
            }
        }
    }

    ctx.expect_verbose(
        TokenKind::CAngleBracket,
        "expected '>' to close generic parameters, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::Expr,
            SemanticSituation::UnclosedDelimiter,
            //TODO: PASS IN
            Branch::Type,
        ),
        interner,
    )?;

    Ok(inputs)
}

fn handle_struct_fields(
    ctx: &mut ParserContext,
    struct_name: &str,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<AbstractTypeDef>, Token> {
    let mut fields: Vec<AbstractTypeDef> = Vec::new();
    // Skips since if it failed that probably means it's not a CCurly after
    //
    // Example: "struct Point { x: i32, y: i32, z: }"
    // It failed at z, but a colon is after z. This could also be accounted for by the "recovery"
    // internally but it doesn't really make a difference here being safer.
    let mut check_end = true;

    while !ctx.peek_tok().kind().is_terminator() && ctx.peek_tok() != Token::CCurlyBracket {
        let ty = match parse_typedef(
            ctx,
            budget,
            SemanticEnv::SectNest,
            SectionBranch::Nest(NestBranch::StructType).into(),
            true,
            interner,
        ) {
            Ok(t) => t,
            Err(_) => {
                check_end = false;
                break;
            }
        };

        fields.push(ty);

        if ctx.peek_tok() == Token::CCurlyBracket {
            break;
        }
    }

    if check_end {
        ctx.expect_verbose(
            TokenKind::CCurlyBracket,
            &format!("expected field or '}}' to close struct `{struct_name}`, found "),
            "",
            InitialEvidence::new(
                SemanticEnv::SectNest,
                SemanticSituation::UnclosedDelimiter,
                //TODO: PASS IN
                Branch::Section(NestBranch::StructType.into()),
            ),
            interner,
        )?;
    }

    Ok(fields)
}

/// Assumes the '{' was advanced
fn handle_enum_variants(
    ctx: &mut ParserContext,
    enum_name: &str,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<AbstractVariant>, Token> {
    let mut variants: Vec<AbstractVariant> = Vec::new();
    let mut check_end = true;

    //NOTE: ALSO SUSPICIOUS
    while !ctx.peek_tok().kind().is_terminator() && ctx.peek_tok() != Token::CCurlyBracket {
        let variant = match parse_variant(ctx, budget, interner) {
            Ok(v) => v,
            Err(_) => {
                check_end = true;
                break;
            }
        };
        variants.push(variant);

        if ctx.peek_tok() == Token::CCurlyBracket {
            break;
        }

        consume_trailing_comma(ctx);
    }

    if check_end {
        ctx.expect_verbose(
            TokenKind::CCurlyBracket,
            &format!("expected variant or '}}' to close enum `{enum_name}`, found "),
            "",
            InitialEvidence::new(
                SemanticEnv::SectNest,
                SemanticSituation::UnclosedDelimiter,
                //TODO: PASS IN
                Branch::Section(NestBranch::EnumType.into()),
            ),
            interner,
        )?;
    }

    Ok(variants)
}

/// Variant-specific parser that account for if there is a type declared with the variant or not
/// Parses: ident OR ident: Type Conds Directives
fn parse_variant(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractVariant, Token> {
    let name_span = ctx.peek_span();

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier for variant, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::SectNest,
            SemanticSituation::IdentBinding,
            //TODO: Tag
            Branch::Section(NestBranch::EnumType.into()),
        ),
        interner,
    )?;

    let ty_opt: Option<SpannedContainer<TypeExpr>> = if ctx.peek_kind() == TokenKind::Colon {
        ctx.advance_tok();
        let ty = parse_type_expr(ctx, budget, interner)?;
        Some(ty)
    } else {
        None
    };

    let conds = if ctx.peek_kind() == TokenKind::OBracket {
        handle_conds(
            ctx,
            budget,
            SemanticEnv::SectNest,
            SectionBranch::Nest(NestBranch::EnumType).into(),
            interner,
        )
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let args = if ctx.peek_kind() == TokenKind::HashSymbol {
        handle_unparameterized_directives(ctx, interner).unwrap_or_default()
    } else {
        Vec::new()
    };

    let variant = AbstractVariant::new(name_id, name_span, ty_opt, conds, args);

    Ok(variant)
}

fn handle_unparameterized_directives(
    ctx: &mut ParserContext,
    interner: &Intern,
) -> Result<Vec<AbstractDirectiveUnparameterized>, Token> {
    let mut args: Vec<AbstractDirectiveUnparameterized> = Vec::new();

    // Doesn't need terminator check since the loop would need to be continued on purpose through
    // user-intent for this to not just error
    while ctx.peek_kind() == TokenKind::HashSymbol {
        ctx.advance_tok();
        args.push(parse_unparameterized_directive(ctx, interner)?);
    }

    Ok(args)
}

fn parse_unparameterized_directive(
    ctx: &mut ParserContext,
    interner: &Intern,
) -> Result<AbstractDirectiveUnparameterized, Token> {
    let name_span = ctx.peek_span();
    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier for directive, found ",
        "",
        //TODO: Need overall env passing in
        InitialEvidence::new(
            SemanticEnv::SectNest,
            SemanticSituation::DirectiveParsing,
            //TODO: Tag
            Branch::Directive,
        ),
        interner,
    )?;

    let sp_name_id = SpannedContainer::new(name_id, name_span);
    let abs_directive = AbstractDirectiveUnparameterized::new(sp_name_id);
    Ok(abs_directive)
}

//TODO: Parsing "#{ident}({arg1}, ..)"
fn parse_directive_parameterized(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<AbstractDirectiveParameterized, Token> {
    //TODO: change naming of opt for abs
    let env = SemanticEnv::SectNeutral;
    let branch = Branch::Directive;

    let name_span = ctx.peek_span();
    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        "expected identifier for directive, found ",
        "",
        //TODO: Need overall env passing in
        InitialEvidence::new(
            env,
            SemanticSituation::DirectiveParsing,
            //TODO: Tag
            branch,
        ),
        interner,
    )?;

    let sp_direct_name_id = SpannedContainer::new(name_id, name_span);

    //NOTE: Maybe allow budget since supposed to be general
    let getter = |ctx: &mut ParserContext<'_>,
                  interner: &Intern|
     -> Result<SpannedContainer<AstExpr>, Token> {
        parse_expr(ctx, 0, budget, interner)
    };

    let start = ctx.cursor.peek_ref().span.start;
    let delim_ctx = DelimiterContext::new(TokenKind::OParen, TokenKind::Comma, TokenKind::CParen);
    let exprs = parse_enclosing(ctx, &getter, delim_ctx, env, branch, interner)?;
    let end = ctx.cursor.peek_behind_ref(1).span.end;
    let span = SourceSpan::new(ctx.region.self_id, start, end);
    let sp_exprs = SpannedContainer::new(exprs, span);

    Ok(AbstractDirectiveParameterized::new(
        sp_direct_name_id,
        sp_exprs,
    ))
}

/// General parsing of an open and closing delimiter context, with arg separators.
/// Expects to start at the starting delimiter.
///
/// `getter` allows for the caller to decide what `T` should be returned.
///
/// Behavior:
/// - Returns empty `Vec` if `closing` is seen directly `opening` like "[] <-"
/// - Allows for trailing comma
fn parse_enclosing<T, F>(
    ctx: &mut ParserContext,
    getter: &F,
    delim_ctx: DelimiterContext,
    env: SemanticEnv,
    branch: Branch,
    interner: &Intern,
    // Maybe this can just take in a function, and type T returned from function.
) -> Result<Vec<T>, Token>
where
    F: Fn(&mut ParserContext, &Intern) -> Result<T, Token>,
{
    ctx.expect_verbose(
        delim_ctx.opening(),
        //WARN: Single quotes
        &format!("expected opening '{}', found ", delim_ctx.opening()),
        "",
        InitialEvidence::new(
            //TODO: Should pass ctx
            env,
            SemanticSituation::MissingStartDelimiter,
            branch,
        ),
        interner,
    )?;

    let mut items = Vec::new();

    if ctx.peek_tok().kind() == delim_ctx.closing() {
        ctx.advance_tok();
        return Ok(items);
    }

    while !ctx.peek_kind().is_terminator() && ctx.peek_kind() != delim_ctx.closing() {
        items.push(getter(ctx, interner)?);

        if ctx.peek_kind() == delim_ctx.arg_sep()
            && ctx.peek_ahead(1).tok.kind() == delim_ctx.closing()
        {
            ctx.advance_tok();
            break;
        } else if ctx.peek_kind() == delim_ctx.closing() {
            break;
        }

        ctx.expect_verbose(
            delim_ctx.arg_sep(),
            &format!(
                "expected `{}` to separate elements, found ",
                delim_ctx.arg_sep()
            ),
            "",
            InitialEvidence::new(env, SemanticSituation::ArgList, branch),
            interner,
        )?;
    }

    ctx.expect_verbose(
        delim_ctx.closing(),
        &format!("expected closing '{}', found ", delim_ctx.closing()),
        "",
        InitialEvidence::new(env, SemanticSituation::UnclosedDelimiter, branch),
        interner,
    )?;
    Ok(items)
}

// Alias is this only one that uses this so_+@$_$@
// ({ident}, {ident}, ..)
fn parse_alias_decl(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    interner: &Intern,
) -> Result<Vec<AbstractParam>, Token> {
    let delim_ctx = DelimiterContext::with_comma(TokenKind::OParen, TokenKind::CParen);

    let mut params: Vec<AbstractParam> = Vec::new();

    // I guess this could get a loop count at least?
    //
    // Doesn't need terminator check since the loop would need to be continued on purpose through
    // user-intent for this to not just error
    while ctx.peek_kind() != delim_ctx.closing() {
        let param = match ctx.peek_tok() {
            Token::Id(TokenIdent { name_id, .. }) => {
                let span = ctx.advance_span();

                ctx.expect_verbose(
                    TokenKind::Colon,
                    "expected ':' to define a type or boundary, found ",
                    "",
                    InitialEvidence::new(
                        SemanticEnv::SectNeutral,
                        SemanticSituation::UnexpectedToken,
                        //TODO: PASS IN
                        NeutralBranch::Alias.into(),
                    ),
                    interner,
                )?;

                let ty_expr = parse_type_expr(ctx, budget, interner)?;
                AbstractParam::new(name_id, span, ty_expr)
            }
            Token::EOF => return Err(Token::Poison),
            _ => {
                ctx.advance_tok();

                let msg = "only identifiers can be in alias parameters";
                ctx.report_verbose(
                    msg,
                    InitialEvidence::new(
                        SemanticEnv::Alias,
                        SemanticSituation::IdentBinding,
                        //TODO:
                        NeutralBranch::Alias.into(),
                    ),
                    interner,
                );
                return Err(Token::Poison);
            }
        };

        params.push(param);

        if ctx.peek_kind() == delim_ctx.closing() {
            break;
        }

        _ = ctx.expect_verbose(
            delim_ctx.arg_sep(),
            "expected ',' to separate arguments, found ",
            "",
            InitialEvidence::new(
                SemanticEnv::SectNeutral,
                SemanticSituation::ArgList,
                //TODO: PASS IN
                Branch::ArgList,
            ),
            interner,
        )?;
    }

    ctx.expect_verbose(
        delim_ctx.closing(),
        "expected ')' to close declaration, found ",
        "",
        InitialEvidence::new(
            SemanticEnv::SectNeutral,
            SemanticSituation::UnclosedDelimiter,
            //TODO: PASS IN
            Branch::ArgList,
        ),
        interner,
    )?;

    Ok(params)
}

/// Expects to be at opening '['
fn handle_conds(
    ctx: &mut ParserContext,
    budget: &ParserBudget,
    env: SemanticEnv,
    branch: Branch,
    interner: &Intern,
) -> Result<Vec<SpannedContainer<AstExpr>>, Token> {
    let delim_ctx = DelimiterContext::with_comma(TokenKind::OBracket, TokenKind::CBracket);
    let getter = |ctx: &mut ParserContext<'_>,
                  interner: &Intern|
     -> Result<SpannedContainer<AstExpr>, Token> {
        parse_expr(ctx, 0, budget, interner)
    };
    parse_enclosing(ctx, &getter, delim_ctx, env, branch, interner)
}

//TEST:
/// Identifier parsing helper
///
/// Forms an "expected {expected_name}, found " msg
/// If no `expected_name` is given the `TokenKind`'s default naming is used.
fn parse_id(
    ctx: &mut ParserContext,
    expected: TokenKind,
    expected_name: Option<&str>,
    evidence: InitialEvidence,
    interner: &Intern,
) -> Result<SpannedContainer<InternedIdUTF8>, Token> {
    debug_assert!(
        matches!(
            expected,
            TokenKind::Id | TokenKind::Str | TokenKind::Integer | TokenKind::Float
        ),
        "`parse_id` misuage"
    );
    let name_span = ctx.peek_span();

    let expected_name = if let Some(s) = expected_name {
        s
    } else {
        match expected {
            TokenKind::Id => "identifier",
            TokenKind::Str => "string literal",
            TokenKind::Integer | TokenKind::Float => "number",
            _ => panic!("`parse_id` misusage"),
        }
    };

    let name_id = ctx.expect_id_verbose(
        TokenKind::Id,
        &format!("expected {expected_name}, found "),
        "",
        evidence,
        interner,
    )?;
    Ok(SpannedContainer::new(name_id, name_span))
}

//NOTE: Could make the first pass only resolve the basics so that module resolution for local
//imports are handled without giving the module passer too much syntax knowledge, but fine for now.
/// Parses the only language-known prefix `export` and returns an error in the case of an issue like
/// duplicate exports, otherwise will return `is_priv` on `Ok`
fn parse_export(ctx: &mut ParserContext, interner: &Intern) -> Result<bool, ()> {
    let mut is_priv = true;

    while let Token::Keyword(kw) = ctx.peek_tok()
        && kw == Keyword::Export
    {
        if !is_priv {
            ctx.advance_tok();

            ctx.report_verbose(
                "cannot apply `export` more than once",
                InitialEvidence::new(
                    SemanticEnv::SearchingSection,
                    SemanticSituation::UnexpectedToken,
                    //TODO:
                    Branch::Searching,
                ),
                interner,
            );

            return Err(());
        } else {
            ctx.advance_tok();
            is_priv = false;
        }
    }

    Ok(is_priv)
}

/// Consumes trailing comma if present
fn consume_trailing_comma(ctx: &mut ParserContext) {
    if ctx.peek_tok() == Token::Comma {
        ctx.advance_tok();
    }
}

/// Consumes trailing semicolon if present
/// NOTE: UNUSED
fn consume_trailing_semicolon(ctx: &mut ParserContext) {
    if ctx.peek_tok() == Token::Semicolon {
        ctx.advance_tok();
    }
}

/// Helper for solely reporting export errors
fn report_export(
    ctx: &mut ParserContext,
    fmtted: ChrnClassified,
    branch: Branch,
    interner: &Intern,
) {
    ctx.report_verbose(
        &format!("cannot use `export` on `{}`", fmtted),
        InitialEvidence::new(
            SemanticEnv::SearchingSection,
            SemanticSituation::UnexpectedToken,
            //TODO:
            branch,
        ),
        interner,
    );
}
