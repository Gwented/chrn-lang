//TODO: Maybe consider packaging (ErrorCode, PresetErr) as a struct as to not lose codes
mod engine;
mod engine_concepts;
pub mod preset_err;
mod static_enricher;

use crate::chrn_compiler::ChrnCompiler;
use crate::chrn_config::ChrnConfig;
use crate::lookup::member_lookup::MemberLookupResult;
use crate::lookup::scopes::scopes_concepts::AssociatedScopeKind;
use crate::resolvers::resolver_env::ResolverEnv;
use crate::resolvers::typechecker::typechecker_concepts::ExpectedKindType;
use crate::semantic::algo;
use crate::semantic::hir::hir_concepts::{Type, TypeKind};
use crate::semantic::hir::hir_directives::DirectivePreprocessSchemaKind;
use crate::semantic::hir::hir_directives::directive_preprocess_args::DirectivePreprocessConstraintErrorKind;
use crate::semantic::hir::hir_symbols::hir_funcs::HigherFuncArgConstraint;
use crate::semantic::hir::hir_symbols::{SymbolKind, SymbolOrigin};
use crate::semantic::preset_reporter::engine_concepts::{
    AvailableKind, EngineOption, EngineOptionBase, ListAvailable,
};
use crate::semantic::preset_reporter::preset_err::{
    DirectiveError, FuncError, IndexError, LookupError, MathError, NumericLimitSpans, PresetErr,
    PresetErrReturn,
};
use crate::semantic::resolution::resolution_concepts::{StaticAccessResult, TypeExprResult};
use crate::semantic::values::ValueKind;
use chrn_utils::err_codes::ErrorCode;
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_diagnostic::{
    DiagnosticLevel, SourceDiagnosticBuilder, SourceDiagnosticSink,
};
use chrn_utils::{
    intern::Intern,
    source_utils::{source_diagnostic::SourceDiagnostic, source_region::SourceRegion},
};
use lang::chrn_classified::ChrnClassifiable;
use macrosc::s_suffix;

use super::hir::hir_directives::directive_preprocess_args::DirectiveIntegerArgConstraintErrorKind;

pub(crate) const RESOLUTION_ERROR_EXPECTED: &str = "Failed resolution should yield a preset error";

// These take ownership because `PresetErr::General` will clone otherwise, which isn't expensive.
// Ok maybe this should just be a reference.

/// Convenience function that creates a `SourceDiagnostic` from the given `preset_err` and pushes
/// into `diags`
pub(crate) fn report_preset<S: SourceDiagnosticSink>(
    // If we want a scenario where it doesn't require diagnostics, then we should make a trait where
    // the summary can choose to abide by summary rules.
    compiler: &ChrnCompiler,
    sink: &mut S,
    preset_err: PresetErr,
    region: &SourceRegion,
    cfg: &ChrnConfig,
    interner: &Intern,
) {
    let diag_builder = create_diag_builder_preset(compiler, preset_err, region, cfg, interner);
    sink.push_diag(diag_builder.build());
}

/// Reports every preset diagnostic in the returned order.
pub(crate) fn report_preset_return<S: SourceDiagnosticSink>(
    compiler: &ChrnCompiler,
    sink: &mut S,
    preset_err_return: PresetErrReturn,
    region: &SourceRegion,
    cfg: &ChrnConfig,
    interner: &Intern,
) {
    match preset_err_return {
        PresetErrReturn::None => {}
        PresetErrReturn::One(preset_err) => {
            report_preset(compiler, sink, preset_err, region, cfg, interner);
        }
        PresetErrReturn::Many(preset_errs) => {
            for preset_err in preset_errs {
                report_preset(compiler, sink, preset_err, region, cfg, interner);
            }
        }
    }
}

/// Runs all checks associated with the given `PresetErr`, then returns its `SourceDiagnosticBuilder`
pub(crate) fn create_diag_builder_preset(
    compiler: &ChrnCompiler,
    preset_err: PresetErr,
    region: &SourceRegion,
    cfg: &ChrnConfig,
    interner: &Intern,
) -> SourceDiagnosticBuilder {
    match preset_err {
        // Need to know which spans exactly now
        PresetErr::UnsupportedDirective {
            sp_directive,
            classified_direct,
            sym_span,
        } => {
            let directive_boundaries = sp_directive.inner.boundaries().to_fmt_vec();
            let mut boundaries_str = String::with_capacity(directive_boundaries.len());

            for (i, constraint) in directive_boundaries.iter().enumerate() {
                boundaries_str.push_str(&format!("`{}`", constraint));

                if i + 1 < directive_boundaries.len() {
                    boundaries_str.push_str(", ");
                }
            }

            let core_msg = format!(
                "type must satisfy {} to use `#{}`",
                boundaries_str, classified_direct,
            );

            SourceDiagnostic::builder(
                ErrorCode::DirectiveErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                region.src_id,
            )
            .add_annotation(
                sp_directive.span,
                AnnotationKind::Secondary,
                "required by this directive".to_string().into(),
            )
            .add_annotation(sym_span, AnnotationKind::Primary, None)
        }
        PresetErr::UnknownDirective(sp_interned_id) => {
            let err_name = interner.extract_utf8_str(sp_interned_id.inner);
            let core_msg = format!("unknown directive `#{err_name}`");

            let mut builder = SourceDiagnostic::builder(
                ErrorCode::DirectiveErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                region.src_id,
            )
            .add_annotation(sp_interned_id.span, AnnotationKind::Primary, None);

            let similar_vec = algo::fuzzy_match(err_name, algo::FuzzyMatch::Directive);

            //FIX: Every usage of this is very dis-organized
            if !similar_vec.is_empty() {
                let s_suffix = s_suffix!(similar_vec.len());
                let mut help = format!("Similar directive{s_suffix}: ");
                for (i, similar) in similar_vec.iter().enumerate() {
                    help.push_str(&format!("`{similar}`"));
                    if i + 1 != similar_vec.len() {
                        help.push_str(&format!(", "));
                    }
                }

                builder = builder.add_help(help);
            }

            builder
        }
        PresetErr::VagueDirective(sp_directive) => {
            let core_msg = format!(
                //FIXME: Still vague
                "\"#{}\" cannot be used for a `front->` defined variable that holds a `struct` or `enum`",
                sp_directive.inner.to_classified()
            );

            SourceDiagnostic::builder(ErrorCode::DirectiveErr.into(), DiagnosticLevel::Error, core_msg,  region.src_id)
                    .add_annotation(sp_directive.span, AnnotationKind::Primary, None)
                    .add_note("this is not allowed since it would overlap with any specifics directives given to a defined type from `nest->`")
        }
        PresetErr::FuncConstraintMismatch {
            constraint,
            classified_ty,
            spans,
        } => {
            todo!();
            // let msg =
            //     format!("The type `{type_kind}` does not satisfy constraint `{constraint}`",);
            //
            // SourceDiagnostic::builder(DiagnosticLevel::Error, core_msg)
            //     .add_annotation(sp_directive.span, AnnotationKind::Primary, None)
            //     .build()
        }
        PresetErr::DirectiveCountMismatch {
            constraint: _,
            count: _,
            spans: _,
        } => {
            todo!();
            // let msg = format!("Expected {constraint}, found {count}");
            //
            // (msg, spans)
        }
        PresetErr::CircularDirective {
            sp_classified_parent,
            sp_directive,
            err_ty_span,
        } => {
            let core_msg = format!(
                // Suspicious error message
                "`#{}` cannot be applied to recursive types",
                sp_directive.inner.to_classified()
            );

            SourceDiagnostic::builder(
                ErrorCode::DirectiveErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                region.src_id,
            )
            .add_annotation(
                sp_classified_parent.span,
                AnnotationKind::Secondary,
                format!("{} defined here", sp_classified_parent.inner).into(),
            )
            .add_annotation(
                err_ty_span,
                AnnotationKind::Secondary,
                "recursive".to_string().into(),
            )
            .add_annotation(
                sp_directive.span,
                AnnotationKind::Primary,
                "conflicting directive here".to_string().into(),
            )
            // I feel like a note should be here though
            //
            // This is a little hard to do since now all circulars. maybe this should be inline then
            // .add_help(format!("Either `#{}` needs to be removed or `{}` needs to get rid of it's recursive field"))
        }
        // Should have the data type's cap shown as well
        //TODO: May be set for removal.
        PresetErr::NumericParseError {
            sp_num,
            classified_ty,
        } => {
            let invalid = interner.extract_utf8_str(sp_num.inner);
            let core_msg = format!("failed to parse {classified_ty} \"{}\"", invalid);

            SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                .add_annotation(sp_num.span, AnnotationKind::Primary, None)
        }
        PresetErr::NumericLimitExceeded { spans, max_bits } => {
            let core_msg = format!("numeric value exceeds the configured {max_bits}-bit limit");
            let builder =
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id);
            match spans {
                NumericLimitSpans::Unary(span) => {
                    builder.add_annotation(span, AnnotationKind::Primary, None)
                }
                NumericLimitSpans::Binary { lhs_span, rhs_span } => builder
                    .add_annotation(lhs_span, AnnotationKind::Primary, None)
                    .add_annotation(rhs_span, AnnotationKind::Primary, None),
            }
        }
        PresetErr::Index(index_err) => match index_err {
            IndexError::InvalidBase(found) => {
                let ty_repre = Type::canonical_repre(compiler, interner, found.inner);
                let core_msg = format!("type `{ty_repre}` cannot be indexed");
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(
                        found.span,
                        AnnotationKind::Primary,
                        format!("is type `{ty_repre}`").into(),
                    )
                    .add_help("only types `List` and `str` can be indexed")
            }
            IndexError::NonInteger(found) => {
                let ty = Type::canonical_repre(compiler, interner, found.inner);
                let core_msg = format!("index must be an integer, found `{ty}`");
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(found.span, AnnotationKind::Primary, None)
            }
            IndexError::InvalidIndex(sp_idx) => {
                //TODO: Maybe a note like if it's a negative one
                let val = compiler.vals[sp_idx.inner].to_string(compiler, interner);
                let core_msg = format!(
                    "index `{val}` is not in supported index range of 0 to {}",
                    usize::MAX
                );
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(sp_idx.span, AnnotationKind::Primary, None)
            }
            IndexError::OutOfBounds {
                sp_idx_val_id: sp_idx,
                base_span,
                len,
            } => {
                let val = compiler.vals[sp_idx.inner].to_string(compiler, interner);
                let core_msg = format!("index `{val}` is out of bounds for length `{len}`");
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(sp_idx.span, AnnotationKind::Primary, None)
                    .add_annotation(
                        base_span,
                        AnnotationKind::Secondary,
                        format!("has length `{len}`").into(),
                    )
            }
        },
        PresetErr::General(src_diag) => src_diag,
        PresetErr::Lookup(lookup_err) => match lookup_err {
            LookupError::ImpossibleTypeMemberAccess(sp_classified_ty) => {
                let core_msg = format!(
                    "type `{}` does not have the ability to hold members",
                    sp_classified_ty.inner,
                );

                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(sp_classified_ty.span, AnnotationKind::Primary, None)
            }
            LookupError::MemberNotFound {
                searched_ty_id,
                sp_searched_type_name_id,
                not_found_name_id,
            } => {
                let ty_name = interner.extract_utf8_str(sp_searched_type_name_id.inner);
                let member_name = interner.extract_utf8_str(not_found_name_id);
                let core_msg = format!("no member `{member_name}` in type `{ty_name}`");

                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(
                    sp_searched_type_name_id.span,
                    AnnotationKind::Primary,
                    format!("is type `{ty_name}`").into(),
                );

                let list_opt = EngineOptionBase::builder(EngineOption::ListAvailable(
                    ListAvailable::new(searched_ty_id, AvailableKind::Member),
                ))
                .build();

                let opts = &[list_opt];

                engine::enrich(compiler, interner, builder, opts)
            }
            LookupError::InvalidSymbolMemberAccess(sp_sym) => {
                let core_msg = format!("`{}` cannot use member access", sp_sym.inner);
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(sp_sym.span, AnnotationKind::Primary, None)
            }
            //TODO: Scope type passed in
            LookupError::SymbolNotFound {
                sp_invalid_name_id,
                scope_searched,
            } => {
                let err_name = interner.extract_utf8_str(sp_invalid_name_id.inner);
                let core_msg = match scope_searched {
                    AssociatedScopeKind::Module(mod_id) => {
                        let err_mod = &compiler.mods[mod_id];
                        let err_mod_name = interner.extract_utf8_str(err_mod.name_id);

                        //WARN: If we have "front State {}" in complex or override, and it's not in that
                        //scope solely, this will say that the ENTIRE module does not contain the given
                        //type, but that's not true. Maybe we need a little more info given or at least
                        //acknkowledgement of the scope question mark.
                        format!("no symbol `{err_name}` defined in module `{err_mod_name}`")
                    }
                    //NOTE: Not current symbol exists that has it's own scope except modules
                    AssociatedScopeKind::Scope(scope_id) => {
                        let scope_info = &compiler.scopes[scope_id];

                        // Expects since if the current associated scope is from a symbol, that means
                        // the previous stack frame was extracted from a symbol's namespace directly
                        //
                        // WARN: Is this expectable?
                        // I believe so since an associated scope scope means it's a symbol owned scope question mark.
                        let sym_owner = scope_info.sym_owner.expect("!");

                        let sym_name_id = compiler.syms[sym_owner].name_id;
                        let sym_name = interner.extract_utf8_str(sym_name_id);

                        format!("namespace `{sym_name}` does not contain `{err_name}`")
                    }
                };

                let builder = SourceDiagnostic::builder(
                    ErrorCode::ScopeErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(
                    sp_invalid_name_id.span,
                    AnnotationKind::Primary,
                    None,
                );

                // let similar = scopes::find_symbols_named(
                //     compiler,
                //     sp_invalid_name_id.inner,
                //     false,
                //     scope_searched.into(),
                //     interner,
                // );
                // dbg!(interner.extract_utf8_str(sp_invalid_name_id.inner));
                // panic!();

                // if !similar.is_empty() {
                //     dbg!(&similar);
                //     panic!();
                // }
                //
                builder
            }
            LookupError::NotAType {
                invalid_sym_id,
                // Contains spanned name id of the above symbol, but that can be extracted, but it
                // reduces operations from the preset, but !
                sp_invalid_name_id,
                scope_found_in,
            } => {
                let kind = SymbolKind::to_classified(compiler, invalid_sym_id);
                let name = interner.extract_utf8_str(sp_invalid_name_id.inner);

                let core_msg = format!("`{name}` is a {kind} not a type");

                //WARN: Should probably have an error code
                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(
                    sp_invalid_name_id.span,
                    AnnotationKind::Primary,
                    None,
                );
                builder
            }
            LookupError::PrivateSymbolAccess { sp_found_sym_id } => {
                let sym = &compiler.syms[sp_found_sym_id.inner];

                // There are no private symbols like this right now, for the compiler.
                let SymbolOrigin::Module(mod_id) = sym.sym_origin else {
                    unreachable!("Account for me");
                };

                let sym_mod = &compiler.mods[mod_id];
                let sym_mod_name = interner.extract_utf8_str(sym_mod.name_id);
                let sym_name = interner.extract_utf8_str(sym.name_id);

                //TODO: Would be REALLY good to have the span of the declaration site. Please do
                //that whoever is in charge of this. Whoever.
                let core_msg = format!("`{sym_name}` is private in module `{sym_mod_name}`");

                let builder = SourceDiagnostic::builder(
                    ErrorCode::PrivacyErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(sp_found_sym_id.span, AnnotationKind::Primary, None)
                // Redundant?
                // If it can be exported isn't checked because private type access means it's not
                // intrinsic, not intrinsic means it's user, user means it can be exported.
                .add_help(format!("consider using `export` on `{sym_name}`"));

                builder
            }
            //TODO: REMOVE ME MAYBE
            LookupError::PrivateTypeAccess {
                sp_found_ty_id,
                found_sym_id,
                current_mod_id,
            } => {
                //TEST: Leaving it to compiler to consume the information since the presets are now
                //far more semantically inclined.
                let sym = &compiler.syms[found_sym_id];

                // There are no private symbols like this right now, for the compiler
                let SymbolOrigin::Module(mod_id) = sym.sym_origin else {
                    unreachable!("WAIT ");
                };

                let sym_mod = &compiler.mods[mod_id];

                let sym_mod_name = interner.extract_utf8_str(sym_mod.name_id);
                let sym_name = interner.extract_utf8_str(sym.name_id);

                let core_msg = format!("type `{sym_name}` is private in module `{sym_mod_name}`");

                let builder = SourceDiagnostic::builder(
                    ErrorCode::PrivacyErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(sp_found_ty_id.span, AnnotationKind::Primary, None)
                // Redundant?
                // If it can be exported isn't checked because private type access means it's not
                // intrinsic, not intrinsic means it's user, user means it can be exported.
                .add_help(format!("consider using `export` on `{sym_name}`"));

                builder
            }
        },
        PresetErr::Math(math_err) => match math_err {
            MathError::BinaryOpMismatch {
                sp_lhs,
                lhs_ty_id,
                sp_rhs,
                rhs_ty_id,
                op,
            } => {
                let lhs_repre = Type::canonical_repre(compiler, interner, lhs_ty_id);
                let rhs_repre = Type::canonical_repre(compiler, interner, rhs_ty_id);
                let core_msg = format!(
                    "type `{lhs_repre}` cannot apply `{}` to type `{rhs_repre}`",
                    op.to_classified(),
                );

                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(sp_lhs.span, AnnotationKind::Primary, None)
                .add_annotation(sp_rhs.span, AnnotationKind::Primary, None);

                if let (TypeKind::BuiltinType(lhs), TypeKind::BuiltinType(rhs)) =
                    (sp_lhs.inner, sp_rhs.inner)
                {
                    static_enricher::enrich_binary_op(builder, lhs, op, rhs)
                } else {
                    builder
                }
            }
            MathError::UnaryOpMismatch {
                sp_operand,
                operand_ty_id,
                op,
            } => {
                let operand_repre = Type::canonical_repre(compiler, interner, operand_ty_id);
                let core_msg = format!(
                    "cannot apply `{}` to type `{operand_repre}`",
                    op.to_classified()
                );

                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(sp_operand.span, AnnotationKind::Primary, None);
                if let TypeKind::BuiltinType(operand) = sp_operand.inner {
                    static_enricher::enrich_unary_op(builder, op, operand)
                } else {
                    builder
                }
            }
            MathError::DivideByZero { lhs_span, rhs_span } => {
                let core_msg = format!("cannot divide by zero");

                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(lhs_span, AnnotationKind::Primary, None)
                    .add_annotation(rhs_span, AnnotationKind::Primary, None)
            }
            MathError::InvalidShift { lhs_span, rhs_span } => {
                let core_msg = format!("shift amount is out of range");

                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(lhs_span, AnnotationKind::Primary, None)
                    .add_annotation(rhs_span, AnnotationKind::Primary, None)
            }
        },
        PresetErr::Func(func_err) => match func_err {
            FuncError::FailedHigherConstraint {
                failed_constraint,
                func_kind,
                args_span,
            } => {
                let func_name = interner.extract_utf8_str(func_kind.name_id());
                let core_msg = make_higher_func_constraint_err_msg(func_name, failed_constraint);
                SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                    .add_annotation(args_span, AnnotationKind::Primary, None)
            }
        },
        PresetErr::Directive(directive_err) => match directive_err {
            DirectiveError::ParameterMismatch {
                direct_schema_kind,
                arg_idx,
                constraint_err,
                sp_found_val_kind,
            } => {
                //TODO: Blee bloo glorb
                // let expected_constraint = &arg.constraints[expected_constraint_idx];
                //TODO: Help these get more specific. So we get expected in range specifically as
                //our actual input instead of just a string with the specification. So just domain
                //specific enum -> error msg translation
                let core_msg = make_directive_constraint_err_msg(
                    direct_schema_kind,
                    arg_idx,
                    &constraint_err,
                    sp_found_val_kind.inner,
                );
                SourceDiagnostic::builder(
                    ErrorCode::DirectiveErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    region.src_id,
                )
                .add_annotation(
                    sp_found_val_kind.span,
                    AnnotationKind::Primary,
                    None,
                )
            }
        },
        // Maybe a type version too?
        PresetErr::TypeBoundaryMismatch {
            given_constraints,
            found_ty,
            spans: _,
        } => {
            let given_vec = given_constraints.to_fmt_vec();
            let mut given_str = String::new();

            for (i, constraint) in given_vec.iter().enumerate() {
                given_str.push_str(&format!("`{}`", constraint));

                if i + 1 < given_vec.len() {
                    given_str.push_str(", ");
                }
            }

            let msg = format!("`{}` does not satisfy constraint {}", found_ty, given_str);

            todo!();
        }
        //TODO: Not done
        PresetErr::UndefinedMember(span) => {
            let core_msg = format!("cannot infer member access");
            SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                .add_annotation(
                    span,
                    AnnotationKind::Primary,
                    "nothing is inferred to match this member"
                        .to_string()
                        .into(),
                )
        }
        //NOTE: Maybe collapse these 2
        PresetErr::SymbolMismatch {
            expected_kind,
            sp_found_sym_id,
        } => {
            let core_msg = format!(
                "expected `{}`, found `{}`",
                expected_kind.to_classified(),
                SymbolKind::to_classified(compiler, sp_found_sym_id.inner)
            );
            SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                .add_annotation(sp_found_sym_id.span, AnnotationKind::Primary, None)
        }
        //TODO: Should emit a different style message depending on the type given. Boundaries look
        //bad right now, should be more lik`  Expected ...boundaries... to be satisfied, found `
        //rather than just expected and found since it looks weird.
        PresetErr::TypeMismatch {
            expected_kind,
            sp_found_ty_id,
        } => {
            let found_repre = Type::canonical_repre(&compiler, interner, sp_found_ty_id.inner);
            let core_msg = match expected_kind {
                // Special wording since it looks misleading to just expect `Add` which sounds like
                // a concrete type in framing.
                ExpectedKindType::Kind(TypeKind::Boundaries(_)) => {
                    format!(
                        "type `{}` does not satisfy `{}`",
                        found_repre,
                        expected_kind.to_string()
                    )
                }
                _ => format!(
                    "expected `{}`, found `{}`",
                    expected_kind.to_string(),
                    found_repre
                ),
            };
            SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                .add_annotation(sp_found_ty_id.span, AnnotationKind::Primary, None)
        }
        PresetErr::TypeBoundaryBoundConflict {
            inferred: current_inferred,
            conflicting: conflicting_inferred,
            spans: _,
        } => {
            //FIXME: Fear inducing message.
            let current_bounds = current_inferred.to_fmt_vec();
            let conflicting_bounds = conflicting_inferred.to_fmt_vec();

            let mut current_msg = String::new();

            if current_bounds.len() > 1 {
                current_msg.push_str("constraints ");
            } else {
                current_msg.push_str("constraint ");
            }

            for (i, bound) in current_bounds.iter().enumerate() {
                current_msg.push_str(&format!("`{}`", bound));
                if i + 1 < current_bounds.len() {
                    current_msg.push_str(" + ");
                }
            }

            let mut conflicting_msg = String::new();
            for (i, bound) in conflicting_bounds.iter().enumerate() {
                conflicting_msg.push_str(&format!("`{}`", bound));
                if i + 1 < conflicting_bounds.len() {
                    conflicting_msg.push_str(" + ");
                }
            }

            let msg = format!(
                "inferred {current_msg} conflicts with another expression's constraints of {conflicting_msg}"
            );

            todo!()
        }
        PresetErr::DuplicateIdents {
            sp_original,
            sp_dup,
            classification,
        } => {
            let dup_name = interner.extract_utf8_str(sp_original.inner);
            let core_msg = format!("duplicate {classification} identifier `{dup_name}`");

            // Maybe give `None` here..
            SourceDiagnostic::builder(
                // ScopeErr?
                None,
                DiagnosticLevel::Error,
                core_msg,
                region.src_id,
            )
            .add_annotation(
                sp_dup.span,
                AnnotationKind::Primary,
                "duplicate".to_string().into(),
            )
            .add_annotation(
                sp_original.span,
                AnnotationKind::Secondary,
                "original".to_string().into(),
            )
        }
        PresetErr::ArgCountMismatch {
            expected,
            found,
            span,
        } => {
            let s_suffix = s_suffix!(expected);
            let core_msg = format!("expected {expected} argument{s_suffix}, found {found}");
            SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, region.src_id)
                .add_annotation(span, AnnotationKind::Primary, None)
        }
    }
}

fn make_higher_func_constraint_err_msg(
    func_name: &str,
    constraint: HigherFuncArgConstraint,
) -> String {
    match constraint {
        HigherFuncArgConstraint::AllSameFuncType => {
            format!("function `{func_name}` expects all arguments to be the same type")
        }
    }
}

/// Creates err msg given `DirectivePreprocessConstraintErrorKind`
fn make_directive_constraint_err_msg(
    schema_kind: DirectivePreprocessSchemaKind,
    arg_idx: usize,
    constraint_err: &DirectivePreprocessConstraintErrorKind,
    val_kind: ValueKind,
) -> String {
    let schema = schema_kind.schema();
    let header = if schema.arg_layout.arg_len() > 1 {
        format!("argument #{} ", arg_idx + 1)
    } else {
        // Stating the argument number may incorrectly allude to there being more arguments
        "".into()
    };

    match constraint_err {
        DirectivePreprocessConstraintErrorKind::ValueSourceMismatch { expected, found } => {
            // Is this confusing?
            format!(
                "{header}expected value from `{expected}`, found `{}`",
                found,
            )
        }
        DirectivePreprocessConstraintErrorKind::Integer(kind) => match kind {
            DirectiveIntegerArgConstraintErrorKind::RangeMismatch { expected } => {
                format!(
                    "{header}expected value in range `{expected}`, found `{}`",
                    val_kind.to_classified()
                )
            }
        },
    }
}

/// Convenience function to create general errors associated with a `TypeExprResult`
pub fn type_expr_result_to_preset_err(
    compiler: &ChrnCompiler,
    interner: &Intern,
    res: &TypeExprResult,
    env: &ResolverEnv,
) -> Option<PresetErr> {
    match res {
        TypeExprResult::Type(_) => None,
        TypeExprResult::NotAType {
            found_sym_id,
            sp_name_id,
            scope_found_in,
        } => Some(
            LookupError::NotAType {
                invalid_sym_id: *found_sym_id,
                sp_invalid_name_id: sp_name_id.clone(),
                scope_found_in: *scope_found_in,
            }
            .into(),
        ),
        TypeExprResult::SymbolNotFound(sp_name_id, associated) => {
            let lookup_err = LookupError::SymbolNotFound {
                sp_invalid_name_id: sp_name_id.clone(),
                scope_searched: *associated,
            };
            Some(lookup_err.into())
        }
        TypeExprResult::PrivateTypeAccess {
            sp_found_ty_id,
            found_sym_id,
            current_mod_id,
        } => Some(
            LookupError::PrivateTypeAccess {
                sp_found_ty_id: sp_found_ty_id.clone(),
                found_sym_id: *found_sym_id,
                current_mod_id: *current_mod_id,
            }
            .into(),
        ),
        TypeExprResult::InvalidGenericArgCount {
            // Could make this kind specific but $#)%@^*)
            base,
            expected,
            inputs_span,
        } => {
            let name = interner.extract_utf8_str(*base);
            let s_suffix = s_suffix!(*expected);
            let core_msg = format!("`{name}` expects {expected} input{s_suffix}");

            let src_diag = SourceDiagnostic::builder(
                ErrorCode::GenericsErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                env.region.src_id,
            )
            .add_annotation(*inputs_span, AnnotationKind::Primary, None);

            Some(PresetErr::General(src_diag))
        }
        TypeExprResult::UnknownGenericIdent(sp_name_id) => {
            let name = interner.extract_utf8_str(sp_name_id.inner);
            let core_msg = format!("unknown generic identifier `{name}`");

            let src_diag = SourceDiagnostic::builder(
                ErrorCode::GenericsErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                env.region.src_id,
            )
            .add_annotation(sp_name_id.span, AnnotationKind::Primary, None)
            // Redundant?
            .add_help(format!(
                "only the data structures `List`, `Set`, `Map` and `Tuple` exist"
            ));

            Some(PresetErr::General(src_diag))
        }
        TypeExprResult::StaticAccessFailure(static_access_res) => {
            static_access_result_to_preset_err(interner, &static_access_res, env)
        }
    }
}

/// Convenience function to create general errors associated with a `StaticAccessResult`
pub fn static_access_result_to_preset_err(
    interner: &Intern,
    res: &StaticAccessResult,
    env: &ResolverEnv,
) -> Option<PresetErr> {
    match res {
        StaticAccessResult::Found(_) => None,
        //TODO: Preset?
        StaticAccessResult::SymNotFound {
            current_seg,
            prev_seg,
        } => {
            let current_seg_name = interner.extract_utf8_str(current_seg.inner);
            let src_diag = if let Some(prev) = prev_seg {
                let prev_seg_name = interner.extract_utf8_str(prev.inner);
                let core_msg = format!(
                    "could not find `{}` in namespace `{}`",
                    current_seg_name, prev_seg_name
                );

                SourceDiagnostic::builder(
                    ErrorCode::ScopeErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                )
                .add_annotation(current_seg.span, AnnotationKind::Primary, None)
            } else {
                let core_msg = format!("could not find namespace in `{current_seg_name}`");

                SourceDiagnostic::builder(
                    ErrorCode::ScopeErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                )
                .add_annotation(current_seg.span, AnnotationKind::Primary, None)
            };

            Some(PresetErr::General(src_diag))
        }
        StaticAccessResult::NoNamespace(sp_name_id) => {
            let ns_name = interner.extract_utf8_str(sp_name_id.inner);
            // No namespace found in `classified` `name`
            let core_msg = format!("no namespace found in `{ns_name}`");

            let src_diag = SourceDiagnostic::builder(
                ErrorCode::ScopeErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                env.region.src_id,
            )
            .add_annotation(sp_name_id.span, AnnotationKind::Primary, None);

            Some(PresetErr::General(src_diag))
        }
        StaticAccessResult::GenericUsingStaticPath(generic_span) => {
            let core_msg = "generics cannot contain namespaces".to_string();
            let src_diag = SourceDiagnostic::basic_builder(
                ErrorCode::GenericsErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                env.region.src_id,
                *generic_span,
            );

            Some(PresetErr::General(src_diag))
        } // StaticAccessResult::GenericInExpr(generic_span) => {
          //     unreachable!("Isn't this impossible?");
          //     let core_msg = "Generics cannot be used inside of expressions".to_string();
          //     let src_diag = SourceDiagnostic::basic_builder(
          //         DiagnosticLevel::Error,
          //         core_msg,
          //         env.region.path_id,
          //         *generic_span,
          //     );
          //     todo!("TEST THIS");
          //
          //     Some(PresetErr::General(src_diag))
          // }
    }
}

// let memb_id = match member_lookup::lookup_member(
//     self.compiler,
//     found_ty_id,
//     //TODO: CHANGE THIS
//     sp_memb_name_id.inner,
//     MemberLookupPattern::NoRestrictions,
// ) {
//     // These are split so that the theoretical ok and err paths are able to reduce
//     // boilerplate where needed
//     MemberLookupResult::Found(memb_id) => memb_id,
//     lookup_res => {
//         let src_diag = match lookup_res {
//             MemberLookupResult::ImpossibleTypeMemberAccess(ty_id) => {
//                 //FIX: This has odd phrasing and pointers
//                 // If we get a variable, this is matched, but the error is more so, you
//                 // cannot use a variable in config, rather than the member
//                 // access itself
//                 let decl_span = self.compiler.get_span_from_ty_id(todo!()).expect(
//                     "Should have a span since it has members and was searched for",
//                 );
//
//                 //FIX:
//                 let found_type_name_id = self
//                     .compiler
//                     .get_name_id_from_ty_id(ty_id)
//                     .expect("NOT DONE YET");
//                 let found_name = self.interner.extract_utf8_str(found_type_name_id);
//
//                 let preset_err = PresetErr::Lookup(
//                     LookupError::ImpossibleTypeMemberAccess(SpannedContainer::new(
//                         Type::to_fmt(&self.compiler.types, ty_id),
//                         decl_span,
//                     )),
//                 );
//
//                 // 4th paste. 4th paste.
//                 let spans: Vec<SourceSpan> =
//                     sp_path_segs.iter().map(|s| s.span).collect();
//                 let sp_path_span = source_span::merge_spans(&spans)
//                     .expect("Path segments require at least one span");
//
//                 preset_reporter::create_diag_builder_preset(
//                     &self.compiler,
//                     preset_err,
//                     env.region,
//                     self.cfg,
//                     self.interner,
//                 )
//                 .add_annotation(
//                     sp_path_span,
//                     AnnotationKind::Secondary,
//                     format!("`{found_name}` used here").into(),
//                 )
//                 .add_annotation(
//                     sp_memb_name_id.span,
//                     AnnotationKind::Secondary,
//                     "member searched for".to_string().into(),
//                 )
//                 .add_help(format!("If this was meant to reference a `front` defined variable, prefix with \"front {found_name}\""))
//                 .build()
//             }
//             MemberLookupResult::MemberNotFoundInType(ty_id) => {
//                 let decl_span = self
//                     .compiler
//                     .get_span_from_ty_id(todo!())
//                     .expect("Should have a span since it has members and was searched");
//                 let fmtted_ty = Type::to_fmt(&self.compiler.types, ty_id);
//
//                 let found_type = &self.compiler.types[todo!()];
//                 //FIX:
//                 let found_type_name_id = self
//                     .compiler
//                     .get_name_id_from_ty_id(ty_id)
//                     .expect("NOT DONE YET");
//
//                 let spans: Vec<SourceSpan> =
//                     sp_path_segs.iter().map(|s| s.span).collect();
//                 let sp_path_span = source_span::merge_spans(&spans)
//                     .expect("Path segments require at least one span");
//
//                 // Needs to be done otherwise typedefs, given "x: State" will emit the
//                 // type as `x` rather than `State`
//                 // let name_id =
//                 //     if abs_cfg_root.lookup_pat == ScopeLookupPattern::NamespaceOnly {
//                 //         abs_cfg_root.name_id
//                 //     } else {
//                 //         // TODO: Needs change
//                 //         abs_cfg_root.name_id
//                 //     };
//
//                 let preset_err = PresetErr::Lookup(LookupError::MemberNotFound {
//                     parent_ty_id: ty_id,
//                     sp_parent_name_id: SpannedContainer::new(
//                         found_type_name_id,
//                         sp_path_span,
//                     ),
//                     sp_not_found: sp_memb_name_id.inner,
//                 });
//
//                 preset_reporter::create_diag_builder_preset(
//                     &self.compiler,
//                     preset_err,
//                     env.region,
//                     self.cfg,
//                     self.interner,
//                 )
//                 .add_annotation(
//                     decl_span,
//                     AnnotationKind::Secondary,
//                     format!("{} defined here", fmtted_ty).into(),
//                 )
//                 .add_annotation(
//                     sp_memb_name_id.span,
//                     AnnotationKind::Secondary,
//                     "Searched for this member".to_string().into(),
//                 )
//                 .build()
//             }
//             // TODO: This is reached and should probably result in continue since if
//             // it's unknown that means a previous stage reported it more likely than
//             // not. (Its 100%)
//             // Um. When is this case met?
//             MemberLookupResult::Unknown(ty_id) => {
//                 // let var = self.compiler.get_var(found_sym_id);
//                 // let name = self.interner.extract_utf8_str(var.name_id);
//
//                 // dbg!(&self.compiler.types[var.ty_id ]);
//                 todo!("RUST_BACKTRACE=1");
//             }
//             MemberLookupResult::Found(_) => unreachable!(),
//         };
//
//         self.summary.push_diag(src_diag);
//
//         if should_break {
//             break;
//         }
//
//         continue;
//     }
// };
