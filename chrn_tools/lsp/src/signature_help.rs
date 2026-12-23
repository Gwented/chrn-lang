use compilation::lexer::token::Token;
use compilation::chrn_compiler::ChrnCompiler;
use compilation::semantic::hir::hir_concepts::Type;
use compilation::semantic::hir::hir_directives::{
    DirectivePreprocessSchema, DirectivePreprocessSchemaKind,
    directive_preprocess_args::DirectivePreprocessArgConstraint,
};
use compilation::semantic::hir::hir_symbols::{
    BuiltinFuncKind, FuncDef, Symbol, SymbolKind, VariableState, hir_funcs::FuncArgTypeConstraint,
};
use tower_lsp::lsp_types::{
    Documentation, MarkupContent, MarkupKind, ParameterInformation, ParameterLabel, Position,
    SignatureHelp, SignatureInformation,
};

use crate::document::Document;
use crate::state::{DocumentState, SemanticEntity};
use crate::text::position_to_offset;

pub(crate) fn callable_func<'a>(compiler: &'a ChrnCompiler, sym: &Symbol) -> Option<&'a FuncDef> {
    let mut type_id = match sym.kind {
        SymbolKind::Type(type_id) => type_id,
        SymbolKind::Variable(var_id) => {
            let VariableState::ValueInfo(val_info_id) = compiler.vars[var_id].state else {
                return None;
            };
            compiler.val_infos[val_info_id].type_id
        }
        _ => return None,
    };
    let checked = compilation::walk_type_id_deferred!(&compiler.types, type_id);
    match &compiler.types[checked.inner].ty {
        Type::Func(func) if func.builtin_kind.form().is_callable() => Some(func),
        _ => None,
    }
}

pub(crate) fn builtin_params(func: &FuncDef) -> Vec<String> {
    // Built-in layouts carry the constraints and position, but no parameter identifiers.
    let names: &[&str] = match func.builtin_kind {
        BuiltinFuncKind::Abs => &["x"],
        BuiltinFuncKind::Log | BuiltinFuncKind::ILog => &["base", "x"],
        BuiltinFuncKind::StaticAssert | BuiltinFuncKind::Assert => &["cond"],
        BuiltinFuncKind::Range => &["start", "end"],
        BuiltinFuncKind::Add
        | BuiltinFuncKind::Sub
        | BuiltinFuncKind::Mult
        | BuiltinFuncKind::Div => &["lhs", "rhs"],
        BuiltinFuncKind::Contains
        | BuiltinFuncKind::StartsW
        | BuiltinFuncKind::EndsW
        | BuiltinFuncKind::Equals => &["x"],
        BuiltinFuncKind::IsEmpty | BuiltinFuncKind::IsWhitespace => &[],
    };
    func.arg_layout
        .args
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            let name = names
                .get(index)
                .map_or_else(|| format!("arg{}", index + 1), |name| (*name).to_string());
            let constraints: Vec<_> = arg
                .ty_constraints
                .iter()
                .map(|constraint| match constraint {
                    FuncArgTypeConstraint::ExpectedType(expected) => expected.to_string(),
                    FuncArgTypeConstraint::SameTypeAsSelf => "type of self".to_string(),
                })
                .collect();
            if constraints.is_empty() {
                name
            } else {
                format!("{name}: {}", constraints.join(" + "))
            }
        })
        .collect()
}

pub(crate) fn directive_params(schema: &DirectivePreprocessSchema) -> Vec<String> {
    schema
        .arg_layout
        .args()
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            let name = match (schema.kind, index) {
                (DirectivePreprocessSchemaKind::MaxNumericBits, 0) => "bits".to_string(),
                _ => format!("arg{}", index + 1),
            };
            let types: Vec<_> = arg
                .constraints
                .iter()
                .map(|constraint| match constraint {
                    DirectivePreprocessArgConstraint::Integer(constraint) => constraint
                        .range
                        .as_ref()
                        .map_or_else(|| "Integer".to_string(), ToString::to_string),
                })
                .collect();
            if types.is_empty() {
                name
            } else {
                format!("{name}: {}", types.join(" + "))
            }
        })
        .collect()
}

pub(crate) fn signature_label(name: &str, params: &[String]) -> String {
    format!("{name}({})", params.join(", "))
}

pub(crate) fn compute_signature_help(
    state: &DocumentState,
    pos: Position,
) -> Option<SignatureHelp> {
    let offset = position_to_offset(&state.text, pos);
    let rel_offset = offset.checked_sub(state.script_start)?;
    if state.serial_start.is_some_and(|start| offset >= start) || state.offset_in_comment(offset) {
        return None;
    }

    let end = state
        .tokens
        .partition_point(|token| token.span.end as usize <= rel_offset);
    let mut closed_groups = Vec::new();
    let mut active_parameter = 0;
    for (index, token) in state.tokens[..end].iter().enumerate().rev() {
        match token.tok {
            Token::CParen => closed_groups.push(Token::OParen),
            Token::CBracket => closed_groups.push(Token::OBracket),
            Token::CCurlyBracket => closed_groups.push(Token::OCurlyBracket),
            Token::OParen | Token::OBracket | Token::OCurlyBracket => {
                if let Some(open) = closed_groups.last() {
                    if *open == token.tok {
                        closed_groups.pop();
                    }
                    continue;
                }

                if token.tok == Token::OParen
                    && let Some((name, params, doc)) = call_at(state, index)
                {
                    let label = signature_label(&name, &params);
                    let active_parameter =
                        (active_parameter < params.len()).then_some(active_parameter as u32);
                    let parameters = params
                        .into_iter()
                        .map(|param| ParameterInformation {
                            label: ParameterLabel::Simple(param),
                            documentation: None,
                        })
                        .collect();
                    return Some(SignatureHelp {
                        signatures: vec![SignatureInformation {
                            label,
                            documentation: Some(Documentation::MarkupContent(MarkupContent {
                                kind: MarkupKind::Markdown,
                                value: doc.compose_description(),
                            })),
                            parameters: Some(parameters),
                            active_parameter,
                        }],
                        active_signature: Some(0),
                        active_parameter,
                    });
                }

                // Commas inside a nested argument or grouping do not belong to its caller.
                active_parameter = 0;
            }
            Token::Comma if closed_groups.is_empty() => active_parameter += 1,
            _ => {}
        }
    }
    None
}

fn call_at(
    state: &DocumentState,
    open_index: usize,
) -> Option<(String, Vec<String>, &'static Document)> {
    let callee_index = open_index.checked_sub(1)?;
    let token = &state.tokens[callee_index];
    let Token::Id(ident) = token.tok else {
        return None;
    };
    let name = state.interner.extract_utf8_str(ident.name_id);
    let preceding_token = callee_index
        .checked_sub(1)
        .map(|index| state.tokens[index].tok);
    if preceding_token == Some(Token::HashSymbol) {
        let schema = DirectivePreprocessSchema::try_from_interned_id(ident.name_id)?;
        let doc = Document::directive_docs(ident.name_id)?;
        return Some((format!("#{name}"), directive_params(schema), doc));
    }
    let compiler = state.compiler.as_ref()?;
    let offset = state.script_start + token.span.start as usize;
    let sym_id = match state.get_entity_at_offset(offset) {
        Some(SemanticEntity::Symbol(sym_id)) => *sym_id,
        Some(_) => return None,
        None => crate::backend::lookup_unfinished_callee(
            state,
            compiler,
            ident.name_id,
            offset,
            preceding_token,
        )?,
    };
    let func = callable_func(compiler, &compiler.syms[sym_id])?;
    Some((
        name.to_string(),
        builtin_params(func),
        Document::func_docs(func.builtin_kind),
    ))
}
