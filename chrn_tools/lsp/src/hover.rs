//! # hover
//!
//! Computes rich Markdown hover content for tokens and semantic entities.
//!
//! The single public entry point is [`compute_hover`], which is called from
//! [`crate::backend::Backend::hover`] after the document state has been analysed.
//!
//! ## Hover dispatch
//!
//! 1. The cursor byte offset is computed from the LSP `Position`.
//! 2. If the offset is inside a comment, `None` is returned immediately.
//! 3. [`DocumentState::get_symbol_at_offset`](crate::state::DocumentState::get_symbol_at_offset)
//!    attempts to find an identifier token.  If that fails, a linear scan over all
//!    tokens finds the closest non-identifier token.
//! 4. The resulting [`ScriptToken`](compilation::token::Token) variant determines
//!    which documentation branch runs:
//!
//!    | Token kind           | Hover content |
//!    |----------------------|---------------|
//!    | `@def` / `@end`      | Block-delimiter docs |
//!    | `Keyword`            | [`Document::keyword_docs`](crate::document::Document::keyword_docs) |
//!    | `Id`                 | Semantic-entity dispatch (see below) |
//!    | Literals             | Type + literal value string |
//!    | Punctuation / ops    | Brief description |
//!
//! ### Identifier hover (semantic dispatch)
//!
//! When the token is an identifier the [`SemanticEntity`](crate::state::SemanticEntity)
//! at that offset is retrieved from `symbol_map` and dispatched:
//!
//! * **Symbol** — type, variable, or module hover with full type signature.
//! * **Field** / **Variant** — `name: Type` from the resolved struct/enum HIR.
//! * **Module** — module name, alias prefix, and file path.
//! * **Local** — name with `(param)` tag.
//!
//! A name-based fallback for modules and a builtin-type fallback are applied when
//! the semantic entity lookup yields no result.

use chrn_utils::id_types::ModuleId;
use chrn_utils::intern::Intern;
use compilation::id_tag_decls::{ConfigMemberTag, EnumTag, StructTag};
use compilation::lexer::token::Token as ScriptToken;
use compilation::lookup::scopes::scopes_concepts::AssociatedScopeKind;
use compilation::module::module_concepts::ModuleKind;
use compilation::script_compiler::ScriptCompiler;
use compilation::semantic::arbitraries::{ArbitraryFloatKind, ArbitraryIntKind};
use compilation::semantic::hir::hir_concepts::Type;
use compilation::semantic::hir::hir_directives::DirectivePreprocessSchema;
use compilation::semantic::hir::hir_impls::{ConfigMemberMetadataKind, ImplMemberKind};
use compilation::semantic::hir::hir_symbols::{
    FuncForm, MemberSymbolKind, SymbolKind, SymbolOrigin, VariableState,
};
use compilation::semantic::values::Value;
use lang::types::builtins::{BuiltinType, BuiltinTypeKind};
use lang::types::externs::{
    CharacterEncoding, ExternPlatformType, ExternTypeRepresentation, Signedness, TypeWidth,
};
use tower_lsp::lsp_types;

use crate::document::{self, Document};
use crate::state::SemanticEntity;
use crate::text::position_to_offset;

/// Computes the hover response for a cursor position within a Chern document.
///
/// # Parameters
/// * `_uri`  — The document URI (currently unused but kept for future use).
/// * `pos`   — The cursor position in LSP UTF-16 coordinates.
/// * `state` — The fully-analysed document state.
///
/// # Returns
/// * `Some(Hover)` with Markdown-formatted text and the token range when
///   meaningful documentation can be produced.
/// * `None` when the cursor is in a comment, on whitespace, or on a token with
///   no associated documentation.
pub fn compute_hover(
    _uri: &tower_lsp::lsp_types::Url,
    pos: lsp_types::Position,
    state: &crate::state::DocumentState,
) -> Option<lsp_types::Hover> {
    let text = &state.text;
    let offset = position_to_offset(text, pos);

    if state.offset_in_comment(offset) {
        return None;
    }

    let (tok, span_start, span_end) = match state.get_symbol_at_offset(offset) {
        Some(res) => (ScriptToken::Id(res.0), res.1, res.2),
        None => {
            // Check for non-identifier tokens
            match state.get_token_at_offset(offset) {
                // The token's span is relative to the region's `src_bytes`; shift
                // it to absolute file coordinates so the returned hover range
                // is usable as an LSP `Range` directly.
                Some(st) => (
                    st.tok,
                    crate::text::rel_to_abs_offset(st.span.start, state.script_start) as usize,
                    crate::text::rel_to_abs_offset(st.span.end, state.script_start) as usize,
                ),
                None => return None,
            }
        }
    };
    let (hover_text, hover_range): (String, Option<(usize, usize)>) = match tok {
        ScriptToken::Def => {
            let msg = format!(
                "**@def** — Starts a chrn config inside a data file\n\n{}\n\nThe config ends at `@end`. Everything after it is data. Use only comments above `@def`; other text can confuse the scan that finds the config block.\n\n**Example:**\n```chrn\n@def\nfront->\n    value: str [!IsEmpty]\n@end\n{{ \"value\": \"configured\" }}\n```",
                document::HOVER_DASHES
            );

            (msg, Some((span_start, span_end)))
        }
        ScriptToken::End => {
            let msg = format!(
                "**@end** — Ends a chrn config inside a data file\n\n{}\n\nEverything after `@end` is data. You may leave out `@def` when the config starts at the beginning of the file.\n\n**With `@def`:**\n```chrn\n@def\nfront->\n    value: i32\n@end\n{{ \"value\": 1 }}\n```\n\n**Config at the start of the file:**\n```chrn\nfront->\n    value: i32\n@end\n{{ \"value\": 1 }}\n```",
                document::HOVER_DASHES
            );

            (msg, Some((span_start, span_end)))
        }
        ScriptToken::Keyword(kw) => {
            let doc = Document::keyword_docs(kw);
            (doc.compose(), Some((span_start, span_end)))
        }
        ScriptToken::Id(id) => {
            // Recognize the directive by its schema and token context, without
            // treating an ordinary identifier of the same spelling as a directive.
            let relative_start =
                crate::text::abs_to_rel_offset(span_start as u32, state.script_start);
            let previous = state
                .tokens
                .iter()
                .take_while(|token| token.span.start < relative_start)
                .last();
            let hover_text = if previous.is_some_and(|token| token.tok == ScriptToken::HashSymbol)
                && DirectivePreprocessSchema::try_from_interned_id(id).is_some()
                && let Some(doc) = Document::directive_docs(id)
            {
                doc.compose()
            } else {
                let compiler = state.compiler.as_ref()?;
                identifier_hover(state, compiler, id, offset)
            };
            (hover_text, Some((span_start, span_end)))
        }
        ScriptToken::Str(token_string) => {
            let s = state.interner.extract_utf8_str(token_string.interned_id);
            (
                format!("string literal: \"{}\"", s),
                Some((span_start, span_end)),
            )
        }
        ScriptToken::Integer(value) => {
            let s = state.interner.extract_utf8_str(value.interned_id);
            (
                format!("Integer literal: {}", s),
                Some((span_start, span_end)),
            )
        }
        ScriptToken::Float(value) => {
            let s = state.interner.extract_utf8_str(value.interned_id);
            (
                format!("Float literal: {}", s),
                Some((span_start, span_end)),
            )
        }
        ScriptToken::BoolLiteral(b) => {
            (format!("bool literal: {}", b), Some((span_start, span_end)))
        }
        ScriptToken::Char(c) => (
            format!("char literal: '{}'", c),
            Some((span_start, span_end)),
        ),
        ScriptToken::At => (
            "**@** — Directive marker (e.g. @def/@end)".into(),
            Some((span_start, span_end)),
        ),
        ScriptToken::HashSymbol => (
            "**#** — Directive prefix".into(),
            Some((span_start, span_end)),
        ),
        ScriptToken::SlimArrow => (
            "**->** — Starts a `front`, `nest`, or `complex` section (for example, `nest->`)"
                .into(),
            Some((span_start, span_end)),
        ),
        _ => (String::new(), Some((span_start, span_end))),
    };

    if hover_text.is_empty() {
        return None;
    }

    let contents = lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
        value: hover_text,
        kind: lsp_types::MarkupKind::Markdown,
    });
    let hover = lsp_types::Hover {
        contents,
        range: hover_range.map(|(s, e)| {
            let start_pos = crate::text::offset_to_position(text, s);
            let end_pos = crate::text::offset_to_position(text, e);
            lsp_types::Range {
                start: start_pos,
                end: end_pos,
            }
        }),
    };
    Some(hover)
}

/// Hover text for an identifier token.
///
/// The semantic entity at the cursor answers first; when it produces nothing, the
/// name itself is matched against the module list and then the builtin types.
fn identifier_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    id: chrn_utils::id_types::InternedIdUTF8,
    offset: usize,
) -> String {
    let mut hover_text = state
        .get_entity_at_offset(offset)
        .map(|entity| entity_hover(state, compiler, entity, id))
        .unwrap_or_default();

    if hover_text.is_empty()
        && let Some(mod_id) = crate::state::visible_module(compiler, id)
    {
        hover_text = module_hover(state, compiler, &compiler.mods[mod_id], id);
    }

    if hover_text.is_empty()
        && let Some(kind) = BuiltinTypeKind::try_from_interned_id(id.inner().id)
    {
        hover_text = Document::builtin_type_docs(kind).compose();
    }

    hover_text
}

/// Dispatches on what the cursor is sitting on.  An empty string means "nothing to
/// say", which lets the caller fall through to its name-based fallbacks.
fn entity_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    entity: &SemanticEntity,
    id: chrn_utils::id_types::InternedIdUTF8,
) -> String {
    match entity {
        SemanticEntity::Symbol(sym_id) => symbol_hover(state, compiler, *sym_id),
        SemanticEntity::Field {
            owner_sym_id,
            field_idx,
        } => field_hover(state, compiler, *owner_sym_id, *field_idx),
        SemanticEntity::Variant {
            owner_sym_id,
            variant_idx,
        } => variant_hover(state, compiler, *owner_sym_id, *variant_idx),
        SemanticEntity::Module(mod_id) => {
            module_hover(state, compiler, &compiler.mods[*mod_id], id)
        }
        SemanticEntity::Local { name_id, .. } => {
            format!("{}: (param)", state.interner.extract_utf8_str(*name_id))
        }
        SemanticEntity::ConfigMember { memb_id, .. } => {
            config_member_hover(state, compiler, *memb_id)
        }
        SemanticEntity::ConfigOption { memb_id, .. } => {
            config_option_hover(state, compiler, *memb_id)
        }
    }
}

/// Hover for a named symbol, with the shared privacy/scope footer appended.
fn symbol_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    sym_id: chrn_utils::id_types::SymbolId,
) -> String {
    let sym = &compiler.syms[sym_id];
    let interner = &state.interner;

    let mut hover_text = match sym.kind {
        SymbolKind::Type(type_id) => type_symbol_hover(compiler, interner, sym, type_id),
        SymbolKind::Variable(var_id) => match compiler.vars[var_id].state {
            VariableState::Known(val_info_id) => {
                let val_info = &compiler.val_infos[val_info_id];
                let type_str = variable_type_label(compiler, val_info, interner);
                let val_str = match val_info.const_val_id {
                    Some(id) => format_value(&compiler.vals[id], compiler, interner),
                    None => "unknown".to_string(),
                };
                format!(
                    "{}: {} = {}",
                    interner.extract_utf8_str(sym.name_id),
                    type_str,
                    val_str
                )
            }
            VariableState::ReservedTypeSlot(_) => "Unknown".to_string(),
        },
        SymbolKind::Namespace => match sym
            .associated_scope
            .expect("Namespace should have associated scope")
        {
            AssociatedScopeKind::Module(mod_id) => {
                format!(
                    "module **{}**",
                    interner.extract_utf8_str(compiler.mods[mod_id].name_id)
                )
            }
            AssociatedScopeKind::Scope(scope_id) => {
                let namespace_kind = if compiler.scopes[scope_id].scope.is_intrinsic {
                    "Namespace (Intrinsic)"
                } else {
                    "Namespace"
                };
                format!(
                    "{} **{}**",
                    namespace_kind,
                    interner.extract_utf8_str(sym.name_id)
                )
            }
        },
        SymbolKind::ExternType(extern_ty) => extern_type_hover(interner, extern_ty),
    };

    if !hover_text.is_empty() {
        let privacy = if sym.is_priv { "private" } else { "public" };
        hover_text.push_str(&format!(
            "\n\n{}\n\n{} | **Scope:** {}",
            document::HOVER_DASHES,
            privacy,
            sym.scope_origin
        ));
    }
    hover_text
}

fn extern_type_hover(interner: &Intern, extern_ty: ExternPlatformType) -> String {
    let metadata = extern_ty.metadata();
    let representation = match metadata.representation {
        ExternTypeRepresentation::Integer { signedness, width } => format!(
            "{} {} integer",
            format_width(width),
            format_signedness(signedness)
        ),
        ExternTypeRepresentation::Float { width } => {
            format!("{} floating-point number", format_width(width))
        }
        ExternTypeRepresentation::Bool => "boolean".to_string(),
        ExternTypeRepresentation::Character { encoding, width } => format!(
            "{} character ({})",
            format_width(width),
            format_encoding(encoding)
        ),
        ExternTypeRepresentation::String { encoding } => {
            format!("string ({})", format_encoding(encoding))
        }
        ExternTypeRepresentation::ArbitraryInt { signedness } => {
            format!(
                "arbitrary-precision {} integer",
                format_signedness(signedness)
            )
        }
        ExternTypeRepresentation::ArbitraryFloat => {
            "arbitrary-precision floating-point number".to_string()
        }
    };

    format!(
        "extern type **{}**\n\n**Platform:** {}\n\n**Representation:** {}",
        interner.extract_utf8_str(metadata.name_id),
        interner.extract_utf8_str(extern_ty.platform_name()),
        representation
    )
}

fn format_signedness(signedness: Signedness) -> &'static str {
    match signedness {
        Signedness::Signed => "signed",
        Signedness::Unsigned => "unsigned",
    }
}

fn format_width(width: TypeWidth) -> String {
    match width {
        TypeWidth::Fixed(bits) => format!("{bits}-bit"),
        TypeWidth::Pointer => "pointer-width".to_string(),
        TypeWidth::Runtime => "runtime-width".to_string(),
    }
}

fn format_encoding(encoding: CharacterEncoding) -> &'static str {
    match encoding {
        CharacterEncoding::Ascii => "ASCII",
        CharacterEncoding::Utf8 => "UTF-8",
        CharacterEncoding::Utf16 => "UTF-16",
        CharacterEncoding::Utf32 => "UTF-32",
        CharacterEncoding::UnicodeScalar => "Unicode scalar value",
        CharacterEncoding::Platform => "platform encoding",
    }
}

/// Hover body for a symbol that names a type.
fn type_symbol_hover(
    compiler: &ScriptCompiler,
    interner: &Intern,
    sym: &compilation::semantic::hir::hir_symbols::Symbol,
    type_id: chrn_utils::id_types::TypeId,
) -> String {
    let ty_info = &compiler.types[type_id];
    match &ty_info.ty {
        Type::TypeDef(type_def) => {
            let inner = &compiler.types[type_def.type_id].ty;
            let shallow = format_type(inner, compiler, interner, TypeDisplay::Reference);
            format!("**typedef**: {}", shallow)
        }
        Type::BuiltinTypeInfo(builtin_info) => {
            Document::builtin_type_docs(builtin_info.ty.kind()).compose()
        }
        Type::Func(func_def) => Document::func_docs(func_def.kind).compose(),
        _ => {
            let t = format_type(&ty_info.ty, compiler, interner, TypeDisplay::Declaration);
            let is_named_decl =
                matches!(ty_info.ty, Type::Struct(_) | Type::Enum(_) | Type::Alias(_));
            if !is_named_decl {
                return format!("type: {}", t);
            }

            let owner_id = match sym.sym_origin {
                SymbolOrigin::Module(mid) => mid.id,
                SymbolOrigin::Compiler => 0,
            };
            let export_prefix = if sym.is_priv { "" } else { "export " };
            format!(
                "module **{}**\n\n{}{}",
                interner.extract_utf8_str(compiler.mods[ModuleId::new(owner_id)].name_id),
                export_prefix,
                t
            )
        }
    }
}

/// Hover for a struct field: `name: Type`, from the resolved HIR when available.
fn field_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    owner_sym_id: chrn_utils::id_types::SymbolId,
    field_idx: usize,
) -> String {
    let Some((sym, ast)) = owner_decl(state, compiler, owner_sym_id) else {
        return String::new();
    };
    let ast_id = sym.ast_id.expect("owner_decl checked the ast id");
    let field = &ast.get_struct(ast_id).fields[field_idx];
    let field_name = state.interner.extract_utf8_str(field.name_id);

    let struct_def = compiler.get_struct(owner_sym_id.into_tagged::<StructTag>());
    let field_repre = compiler.get_field(struct_def.fields[field_idx]);
    let type_str = format_type(
        &compiler.types[field_repre.type_id].ty,
        compiler,
        &state.interner,
        TypeDisplay::Reference,
    );
    format!("{}: {}", field_name, type_str)
}

/// Hover for an enum variant: `name: Type`, or just the name when it carries no type.
fn variant_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    owner_sym_id: chrn_utils::id_types::SymbolId,
    variant_idx: usize,
) -> String {
    let Some((sym, ast)) = owner_decl(state, compiler, owner_sym_id) else {
        return String::new();
    };
    let ast_id = sym.ast_id.expect("owner_decl checked the ast id");
    let variant = &ast.get_enum(ast_id).variants[variant_idx];
    let variant_name = state.interner.extract_utf8_str(variant.name_id);

    let enum_def = compiler.get_enum(owner_sym_id.into_tagged::<EnumTag>());
    let variant_repre = compiler.get_variant(enum_def.variants[variant_idx]);
    if let Some(vty_id) = variant_repre.type_id {
        let type_str = format_type(
            &compiler.types[vty_id].ty,
            compiler,
            &state.interner,
            TypeDisplay::Reference,
        );
        format!("{}: {}", variant_name, type_str)
    } else {
        variant_name.to_string()
    }
}

/// The symbol owning a member plus the AST of the module that declared it.
fn owner_decl<'a>(
    state: &'a crate::state::DocumentState,
    compiler: &'a ScriptCompiler,
    owner_sym_id: chrn_utils::id_types::SymbolId,
) -> Option<(
    &'a compilation::semantic::hir::hir_symbols::Symbol,
    &'a compilation::parser::ast::ast_concepts::AstInfo,
)> {
    let sym = &compiler.syms[owner_sym_id];
    sym.ast_id?;
    let owner_id = match sym.sym_origin {
        SymbolOrigin::Module(mid) => mid.id as usize,
        SymbolOrigin::Compiler => 0,
    };
    let ast = state.asts[owner_id].as_ref()?;
    Some((sym, ast))
}

/// Hover for a module reference: its name, the alias it was imported under, and the
/// file it came from.
fn module_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    module: &compilation::module::module_concepts::Module,
    referenced_as: chrn_utils::id_types::InternedIdUTF8,
) -> String {
    let interner = &state.interner;
    let mod_path = match &module.kind {
        ModuleKind::User(meta) => {
            let region = &state.region_arena[meta.region_id];
            state
                .src_manager
                .display_source(region.src_id, interner)
                .to_string()
        }
        ModuleKind::Core => "<builtin>".to_string(),
    };

    let alias_prefix = compiler.mods[ModuleId::new(0)]
        .imports
        .iter()
        .find_map(|i| {
            i.sp_alias_id
                .as_ref()
                .map(|sp_alias| sp_alias.inner)
                .filter(|a| *a == referenced_as)
                .map(|a| format!("alias **{}** | ", interner.extract_utf8_str(a)))
        })
        .unwrap_or_default();

    format!(
        "{}module **{}**\n{}\npath: `{}`",
        alias_prefix,
        interner.extract_utf8_str(module.name_id),
        document::HOVER_DASHES,
        mod_path
    )
}

/// Hover for a `complex->` member block, naming the field or variant it configures.
fn config_member_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    memb_id: chrn_utils::id_types::ImplMemberId,
) -> String {
    let cfg_member = compiler.get_cfg_member(memb_id.into_tagged::<ConfigMemberTag>());
    let name = state.interner.extract_utf8_str(cfg_member.common.name_id);
    let type_of = |type_id| {
        format_type(
            &compiler.types[type_id].ty,
            compiler,
            &state.interner,
            TypeDisplay::Reference,
        )
    };

    // Only `complex` members link to a struct/enum field or variant. `override`
    // members link to an intrinsic symbol, which carries no member to describe.
    let linked_memb_id = match &cfg_member.meta {
        ConfigMemberMetadataKind::Complex(meta) => Some(meta.linked_memb_id),
        ConfigMemberMetadataKind::Override(_) => None,
    };
    let Some(linked_memb_id) = linked_memb_id else {
        return format!("Configures **{}**: Unknown", name);
    };

    match &compiler.sym_membs[linked_memb_id] {
        MemberSymbolKind::Field(field_repre) => format!(
            "Configures field **{}**: `{}`",
            name,
            type_of(field_repre.type_id)
        ),
        MemberSymbolKind::Variant(variant_repre) => match variant_repre.type_id {
            Some(vty_id) => format!("Configures variant **{}**: `{}`", name, type_of(vty_id)),
            None => format!("Configures variant **{}**", name),
        },
    }
}

/// Hover for an option assignment key inside a config block.
fn config_option_hover(
    state: &crate::state::DocumentState,
    compiler: &ScriptCompiler,
    memb_id: chrn_utils::id_types::ImplMemberId,
) -> String {
    let name_id = match &compiler.impl_membs[memb_id] {
        ImplMemberKind::OptAssignmentRoot(opt) => opt.name_id,
        ImplMemberKind::OptAssignmentMember(opt) => opt.name_id,
        _ => return String::new(),
    };
    let name = state.interner.extract_utf8_str(name_id);
    document::Document::config_option_docs(name_id)
        .map(|doc| doc.compose())
        .unwrap_or_else(|| format!("**{}**\n\nUnknown option", name))
}

#[derive(Clone, Copy)]
enum TypeDisplay {
    Declaration,
    Reference,
}

/// Render a declaration at the top level and names in nested type positions.
/// Nested structs, enums and aliases stay compact and do not expand recursively.
/// Variable type label for hover.
///
/// Variables holding numeric literals are arbitrary internally (`i64`/`u64`/`bigint`
/// and `f64`/`bigfloat` are implementation details of the literal). Hover shows only
/// the generic `Arbitrary Integer` or `Arbitrary Float` labels, never the concrete
/// arbitrary kind.
fn variable_type_label(
    compiler: &ScriptCompiler,
    val_info: &compilation::semantic::values::ValueInfo,
    interner: &Intern,
) -> String {
    if let Some(label) =
        arbitrary_label_for_value(val_info.const_val_id.map(|id| &compiler.vals[id]))
    {
        return label.to_string();
    }
    if let Some(label) = arbitrary_label_for_type(compiler, val_info.type_id) {
        return label.to_string();
    }
    format_type(
        &compiler.types[val_info.type_id].ty,
        compiler,
        interner,
        TypeDisplay::Reference,
    )
}

/// Generic label from a known constant value, if it is an arbitrary numeric.
fn arbitrary_label_for_value(val: Option<&Value>) -> Option<&'static str> {
    match val {
        Some(Value::ArbitraryInt(_)) => Some("Arbitrary Integer"),
        Some(Value::ArbitraryFloat(_)) => Some("Arbitrary Float"),
        _ => None,
    }
}

/// Generic label from a type id that resolves to an arbitrary builtin,
/// following `Deferred`/`TypeDef` chains. Returns `None` for concrete types.
fn arbitrary_label_for_type(
    compiler: &ScriptCompiler,
    mut type_id: chrn_utils::id_types::TypeId,
) -> Option<&'static str> {
    for _ in 0..chrn_utils::MAX_LOOPS {
        match &compiler.types[type_id].ty {
            Type::BuiltinTypeInfo(builtin_info) => {
                return match builtin_info.ty.kind() {
                    BuiltinTypeKind::I64 | BuiltinTypeKind::U64 | BuiltinTypeKind::BigInt => {
                        Some("Arbitrary Integer")
                    }
                    BuiltinTypeKind::F64 | BuiltinTypeKind::BigFloat => Some("Arbitrary Float"),
                    _ => None,
                };
            }
            Type::TypeDef(type_def) => type_id = type_def.type_id,
            Type::Deferred(inner) => type_id = *inner,
            _ => return None,
        }
    }
    None
}

fn format_type(
    ty: &Type,
    compiler: &ScriptCompiler,
    interner: &Intern,
    style: TypeDisplay,
) -> String {
    match ty {
        Type::BuiltinTypeInfo(builtin_info) => match &builtin_info.ty {
            BuiltinType::List(type_id) => {
                let inner = &compiler.types[*type_id].ty;
                format!(
                    "List<{}>",
                    format_type(inner, compiler, interner, TypeDisplay::Reference)
                )
            }
            BuiltinType::Set(type_id) => {
                let inner = &compiler.types[*type_id].ty;
                format!(
                    "Set<{}>",
                    format_type(inner, compiler, interner, TypeDisplay::Reference)
                )
            }
            BuiltinType::Map(kid, vid) => {
                let k = &compiler.types[*kid].ty;
                let v = &compiler.types[*vid].ty;
                format!(
                    "Map<{}, {}>",
                    format_type(k, compiler, interner, TypeDisplay::Reference),
                    format_type(v, compiler, interner, TypeDisplay::Reference)
                )
            }
            BuiltinType::Tuple(type_ids) => {
                let elems: Vec<String> = type_ids
                    .iter()
                    .map(|type_id| {
                        let ty = &compiler.types[*type_id].ty;
                        format_type(ty, compiler, interner, TypeDisplay::Reference)
                    })
                    .collect();
                format!("Tuple<{}>", elems.join(", "))
            }
            BuiltinType::Runtime => "Runtime".into(),
            b => interner.extract_utf8_str(b.kind().name_id()).to_string(),
        },
        Type::Struct(struct_def) => {
            let name = interner.extract_utf8_str(compiler.syms[struct_def.self_id.inner()].name_id);

            if matches!(style, TypeDisplay::Reference) {
                return name.to_string();
            }

            if struct_def.fields.is_empty() {
                format!("struct {} {{}}", name)
            } else {
                let fields: Vec<String> = struct_def
                    .fields
                    .iter()
                    .map(|memb_id| {
                        let field = compiler.get_field(*memb_id);
                        let field_name = interner.extract_utf8_str(field.name_id);
                        let field_ty = &compiler.types[field.type_id].ty;
                        let field_ty_str =
                            format_type(field_ty, compiler, interner, TypeDisplay::Reference);
                        format!("\t{}: {}", field_name, field_ty_str)
                    })
                    .collect();
                format!("struct {} {{\n{}\n}}", name, fields.join("\n"))
            }
        }
        Type::Enum(enum_def) => {
            let name = interner.extract_utf8_str(compiler.syms[enum_def.self_id.inner()].name_id);

            if matches!(style, TypeDisplay::Reference) {
                return name.to_string();
            }

            if enum_def.variants.is_empty() {
                format!("enum {} {{}}", name)
            } else {
                let variants: Vec<String> = enum_def
                    .variants
                    .iter()
                    .map(|memb_id| {
                        let variant = compiler.get_variant(*memb_id);
                        let variant_name = interner.extract_utf8_str(variant.name_id);

                        if let Some(type_id) = variant.type_id {
                            let variant_ty = &compiler.types[type_id].ty;
                            let variant_ty_str =
                                format_type(variant_ty, compiler, interner, TypeDisplay::Reference);
                            format!("\t{}: {}", variant_name, variant_ty_str)
                        } else {
                            format!("\t{}", variant_name)
                        }
                    })
                    .collect();
                format!("enum {} {{\n{}\n}}", name, variants.join("\n"))
            }
        }
        Type::Func(func) => {
            let name = interner.extract_utf8_str(func.name_id);
            let prefix = match func.kind.form() {
                FuncForm::Call => "function",
                FuncForm::Predicate => "predicate",
            };

            format!("{prefix} {name}")
        }
        Type::Alias(alias_def) => {
            let name = interner.extract_utf8_str(compiler.syms[alias_def.self_id.inner()].name_id);

            if matches!(style, TypeDisplay::Reference) {
                return name.to_string();
            }

            let params: Vec<String> = alias_def
                .params
                .iter()
                .map(|p| {
                    let p_name = interner.extract_utf8_str(compiler.syms[p.sym_id].name_id);
                    let p_constraint = format_type(
                        &compiler.types[p.type_id].ty,
                        compiler,
                        interner,
                        TypeDisplay::Reference,
                    );
                    format!("{}: {}", p_name, p_constraint)
                })
                .collect();

            format!("alias {}({})", name, params.join(", "))
        }
        Type::TypeDef(type_def) => {
            let inner = &compiler.types[type_def.type_id].ty;
            format_type(inner, compiler, interner, style)
        }
        Type::Boundaries(flags) => flags
            .to_fmt_vec()
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join(" + "),
        Type::Deferred(type_id) => {
            let inner = &compiler.types[*type_id].ty;
            format_type(inner, compiler, interner, style)
        }
        Type::Unknown => "Unknown".into(),
    }
}

/// Formats a compile-time constant [`Value`] as a display string.
///
/// Used in variable hover to show `name: Type = <value>` when the value is
/// statically known.  Returns `"Unknown"` for runtime / unresolved values.
fn format_value(v: &Value, compiler: &ScriptCompiler, interner: &Intern) -> String {
    // Shared collections can represent exponentially many displayed elements.
    let mut remaining = 64;
    format_value_inner(v, compiler, interner, &mut remaining)
}

fn format_value_inner(
    v: &Value,
    compiler: &ScriptCompiler,
    interner: &Intern,
    remaining: &mut usize,
) -> String {
    if *remaining == 0 {
        return "..".to_string();
    }
    *remaining -= 1;

    match v {
        Value::ArbitraryInt(num) => num.to_string(),
        Value::ArbitraryFloat(num) => num.to_string(),
        Value::Bool(boolean) => format!("{}", boolean),
        Value::Char(c) => format!("'{}'", c),
        Value::Tuple(elems) => {
            let mut parts = Vec::new();
            for val_info_id in elems {
                if *remaining == 0 {
                    parts.push("..".to_string());
                    break;
                }
                let val = compiler.val_infos[*val_info_id]
                    .const_val_id
                    .map(|id| &compiler.vals[id])
                    .unwrap_or(&Value::Unknown);
                parts.push(format_value_inner(val, compiler, interner, remaining));
            }
            format!("({})", parts.join(", "))
        }
        Value::InternedStr(id) => {
            format!("\"{}\"", interner.extract_utf8_str(*id))
        }
        Value::RuntimeStr(s) => format!("\"{s}\""),
        Value::Func(_) => "Function".to_string(),
        Value::List(elems) => {
            let mut parts = Vec::new();
            for (i, val_info_id) in elems.iter().enumerate() {
                if i == 5 || *remaining == 0 {
                    parts.push("..".to_string());
                    break;
                }
                let val = compiler.val_infos[*val_info_id]
                    .const_val_id
                    .map(|id| &compiler.vals[id])
                    .unwrap_or(&Value::Unknown);
                parts.push(format_value_inner(val, compiler, interner, remaining));
            }
            format!("\\[{}\\]", parts.join(", "))
        }
        Value::Unknown => "Unknown".into(),
    }
}
