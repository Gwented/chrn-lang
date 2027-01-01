use super::helpers::*;
use crate::lexer::notations::{FloatNotation, IntegerNotation};
use crate::lookup::scopes::scopes_concepts::ScopeLookupPattern;
use crate::parser::ast::ast_concepts::{
    AbstractConfig, AbstractConfigKind, AbstractImpl, BinaryOp, Item, SectionKind, UnaryOp,
};
use crate::parser::ast::ast_exprs::{AstExpr, PathSegment, TypeExpr};
use crate::parser::ast::ast_stmts::AstStmt;
use chrn_utils::id_types::AstId;
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use lang::chrn_classified::ChrnClassifiable;

const FRONT_SECTION_EXPECTED: &str = "expected a front section";
const NEST_SECTION_EXPECTED: &str = "expected a nest section";
const COMPLEX_SECTION_EXPECTED: &str = "expected a complex section";

// =============================================================================
// Helpers
// =============================================================================

/// Lex and parse `text` in a single-module context, returning the `AstInfo`
/// together with the interner (so assertions can look up interned strings).
fn parse_text(text: &str) -> (AstInfo, Intern) {
    let (arena, mut interner, mut settings, _compiler) = mock_single_module_compiler(text);
    let region = {
        let module = &_compiler.mods[ModuleId::new(0)];
        get_module_region(&arena, module)
    };
    let toks = Lexer::new(
        region.self_id,
        region.src_id,
        &region.src_bytes,
        region.script_start,
        &mut settings,
    )
    .tokenize(&mut interner)
    .toks;
    let (ast, _diags) = parser::parse(&mut settings, region, &toks, &interner);
    (ast, interner)
}

/// Like `parse_text` but returns diagnostics as well.
fn parse_text_with_diags(text: &str) -> (AstInfo, Vec<SourceDiagnostic>, Intern) {
    let (arena, mut interner, mut settings, _compiler) = mock_single_module_compiler(text);
    let region = {
        let module = &_compiler.mods[ModuleId::new(0)];
        get_module_region(&arena, module)
    };
    let toks = Lexer::new(
        region.self_id,
        region.src_id,
        &region.src_bytes,
        region.script_start,
        &mut settings,
    )
    .tokenize(&mut interner)
    .toks;
    let (ast, summary) = parser::parse(&mut settings, region, &toks, &interner);
    (ast, summary.diags, interner)
}

fn cfg_name_id(cfg: &AbstractConfig) -> InternedIdUTF8 {
    match &cfg.kind {
        AbstractConfigKind::Root(path, _) => match &path[0].inner {
            PathSegment::Ident(id) => *id,
            _ => panic!("expected Var type expr in Root config"),
        },
        AbstractConfigKind::Member(sp, _) => sp.inner,
    }
}

fn cfg_name_span(cfg: &AbstractConfig) -> SourceSpan {
    match &cfg.kind {
        AbstractConfigKind::Root(path, _) => path[0].span,
        AbstractConfigKind::Member(name, _) => name.span,
    }
}

fn section_items(ast: &AstInfo, kind: SectionKind) -> Vec<AstId> {
    ast.sections[kind as usize]
        .as_ref()
        .map(|s| s.nodes.clone())
        .unwrap_or_default()
}

#[test]
fn parse_param_directive_argument_delimiters() {
    for (arguments, expected) in [
        ("()", vec![]),
        ("(2)", vec!["2"]),
        ("(2,)", vec!["2"]),
        ("(2,3)", vec!["2", "3"]),
        ("(2,3,)", vec!["2", "3"]),
    ] {
        let text = format!("#chrn{arguments}\nlet after = 7");
        let (ast, diags, interner) = parse_text_with_diags(&text);
        assert!(
            diags.is_empty(),
            "{arguments}: unexpected diagnostics: {diags:?}"
        );
        let directives: Vec<_> = ast
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Impl(AbstractImpl::Directive(directive)) => Some(directive),
                _ => None,
            })
            .collect();
        assert_eq!(directives.len(), 1, "{arguments}");
        let directive = directives[0];
        assert_eq!(
            interner.extract_utf8_str(directive.sp_name_id.inner),
            "chrn"
        );
        let args = &directive.sp_args.inner;
        assert_eq!(args.len(), expected.len(), "{arguments}");
        for (element, expected) in args.iter().zip(expected) {
            match &element.inner {
                AstExpr::Integer(id, IntegerNotation::Decimal) => {
                    assert_eq!(interner.extract_utf8_str(*id), expected, "{arguments}");
                }
                other => panic!("{arguments}: expected decimal Integer({expected}), got {other:?}"),
            }
        }
        let items = section_items(&ast, SectionKind::Neutral);
        assert_eq!(items.len(), 2, "{arguments}");
        let after = ast.get_var(items[1]);
        assert_eq!(interner.extract_utf8_str(after.name_id), "after");
        match &after.spanned_expr.inner {
            AstExpr::Integer(id, IntegerNotation::Decimal) => {
                assert_eq!(interner.extract_utf8_str(*id), "7")
            }
            other => panic!("{arguments}: expected preserved Integer(7), got {other:?}"),
        }
    }
}

// =============================================================================
// Neutral-section tests
// =============================================================================

#[test]
fn parse_free_expr_rejects_export_and_recovers() {
    let text = "export static_assert(true)\nstatic_assert(false)\nlet unrelated = 1";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert_eq!(diags.len(), 1, "{diags:?}");
    let diag = &diags[0];
    assert_eq!(diag.level, DiagnosticLevel::Error);
    assert_eq!(diag.core_msg, "cannot use `export` on a free expression");
    assert_eq!(diag.annotations.len(), 1);
    let annotation = &diag.annotations[0];
    assert_eq!(annotation.kind, AnnotationKind::Primary);
    assert_eq!(&text[annotation.span.range_exclusive_usize()], "export");

    let items = section_items(&ast, SectionKind::Neutral);
    assert_eq!(items.len(), 3);
    let next_expr = ast.get_free_expr(items[0]);
    assert_eq!(
        &text[next_expr.span.range_exclusive_usize()],
        "static_assert(true)"
    );
    let var = ast.get_var(items[2]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "unrelated");
    assert!(var.is_priv);
}

#[test]
fn parse_bind() {
    let text = r#"bind "./some/path""#;
    // bind is a parser check only — no AST item is produced
    // No section is created since no items are pushed
    let (ast, _interner) = parse_text(text);

    assert!(ast.items().is_empty(), "bind should not produce AST items");
    // All sections remain None
    for sect in ast.sections() {
        assert!(sect.is_none());
    }
}

#[test]
fn parse_import() {
    let text = r#"import "./some/path" as foo"#;
    let (ast, _interner) = parse_text(text);

    assert!(
        ast.items().is_empty(),
        "import should not produce AST items"
    );
    for sect in ast.sections() {
        assert!(sect.is_none());
    }
}

#[test]
fn parse_import_no_as() {
    let text = r#"import "./some/path""#;
    let (ast, _interner) = parse_text(text);

    assert!(
        ast.items().is_empty(),
        "import should not produce AST items"
    );
    for sect in ast.sections() {
        assert!(sect.is_none());
    }
}

#[test]
fn parse_let_integer() {
    let text = "let x = 42";
    // let = 0..3, space = 3, x = 4, space = 5, = = 6, space = 7, 42 = 8..10
    let (ast, interner) = parse_text(text);

    let sect = section_items(&ast, SectionKind::Neutral);
    assert_eq!(sect.len(), 1, "expected one item in neutral section");

    // AstId 0 -> first item pushed
    let var = ast.get_var(sect[0]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "x");
    // name_span should cover "x" bytes 4..5
    assert_eq!(var.name_span.start, 4);
    assert_eq!(var.name_span.end, 5);
    assert!(var.is_priv, "let without export should be private");

    // Check the expression: Integer(42)
    match &var.spanned_expr.inner {
        AstExpr::Integer(id, IntegerNotation::Decimal) => {
            assert_eq!(interner.extract_utf8_str(*id), "42");
        }
        other => panic!("expected AstExprInteger, got {other:?}"),
    }
    // Span of the expression should cover "42" (bytes 8..10)
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 10);
}

#[test]
fn parse_let_string() {
    let text = r#"let msg = "hello""#;
    // let = 0..3, space = 3, msg = 4..7, space = 7, = = 8, space = 9, "hello" = 10..17
    let (ast, interner) = parse_text(text);

    let sect = section_items(&ast, SectionKind::Neutral);
    assert_eq!(sect.len(), 1);

    let var = ast.get_var(sect[0]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "msg");
    assert_eq!(var.name_span.start, 4);
    assert_eq!(var.name_span.end, 7);

    match &var.spanned_expr.inner {
        AstExpr::Str(id) => {
            assert_eq!(interner.extract_utf8_str(*id), "hello");
        }
        other => panic!("expected AstExprStr, got {other:?}"),
    }
    // expression span should cover the whole string including quotes: 10..17
    assert_eq!(var.spanned_expr.span.start, 10);
    assert_eq!(var.spanned_expr.span.end, 17);
}

#[test]
fn parse_let_float() {
    let text = "let pi = 3.14";
    // let = 0..3, space = 3, pi = 4..6, space = 6, = = 7, space = 8, 3.14 = 9..13
    let (ast, interner) = parse_text(text);

    let sect = section_items(&ast, SectionKind::Neutral);
    assert_eq!(sect.len(), 1);

    let var = ast.get_var(sect[0]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "pi");
    assert_eq!(var.name_span.start, 4);
    assert_eq!(var.name_span.end, 6);

    match &var.spanned_expr.inner {
        AstExpr::Float(id, FloatNotation::Decimal) => {
            assert_eq!(interner.extract_utf8_str(*id), "3.14");
        }
        other => panic!("expected AstExprFloat, got {other:?}"),
    }
    assert_eq!(var.spanned_expr.span.start, 9);
    assert_eq!(var.spanned_expr.span.end, 13);
}

#[test]
fn parse_let_bool() {
    let text = "let flag = true";
    let (ast, _) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Bool(true) => {}
        other => panic!("expected AstExprBool(true), got {other:?}"),
    }
}

#[test]
fn parse_let_char() {
    let text = "let c = 'a'";
    // 'a' = bytes 8..11
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Char('a') => {}
        other => panic!("expected AstExprChar('a'), got {other:?}"),
    }
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 11);
}

#[test]
fn parse_export_let() {
    let text = "export let x = 1";
    // export = 0..6, space = 6, let = 7..10, space = 10, x = 11, space = 12, = = 13, space = 14, 1 = 15
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "x");
    assert!(!var.is_priv, "export let should be public");
    assert_eq!(var.name_span.start, 11);
    assert_eq!(var.name_span.end, 12);
}

#[test]
fn parse_alias_no_params() {
    let text = "alias x() = [true]";
    // alias = 0..5, space = 5, x = 6, () = 7..9, space = 9, = = 10, space = 11, [true] = 12..18
    let (ast, interner) = parse_text(text);

    let sect = section_items(&ast, SectionKind::Neutral);
    assert_eq!(sect.len(), 1);

    let alias = ast.get_alias(sect[0]);
    assert_eq!(interner.extract_utf8_str(alias.name_id), "x");
    assert_eq!(alias.name_span.start, 6);
    assert_eq!(alias.name_span.end, 7);
    assert!(alias.is_priv);
    assert!(alias.params.is_empty(), "no params expected");

    // Should have one condition: [true]
    assert_eq!(alias.conds.len(), 1, "expected one condition");
    match &alias.conds[0].inner {
        AstExpr::Bool(true) => {}
        other => panic!("expected Bool(true) condition, got {other:?}"),
    }
}

#[test]
fn parse_alias_with_params() {
    let text = "alias max(a: i32, b: string) = [a > b]";
    // alias = 0..5, space = 5, max = 6..9, ( = 9, a = 10, : = 11, space = 12, i32 = 13..16,
    // , = 16, space = 17, b = 18, : = 19, space = 20, string = 21..27, ) = 27,
    // space = 28, = = 29, space = 30, [ = 31, a > b = 32..36, ] = 37
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(interner.extract_utf8_str(alias.name_id), "max");
    assert_eq!(alias.params.len(), 2);

    // First param: a: i32
    let p0 = &alias.params[0];
    assert_eq!(interner.extract_utf8_str(p0.name_id), "a");
    match &p0.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected TypeExpr::Var, got {other:?}"),
    }

    // Second param: b: string
    let p1 = &alias.params[1];
    assert_eq!(interner.extract_utf8_str(p1.name_id), "b");
    match &p1.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "string"),
        other => panic!("expected TypeExpr::Var, got {other:?}"),
    }

    // One condition: a > b
    assert_eq!(alias.conds.len(), 1);
    match &alias.conds[0].inner {
        AstExpr::BinaryExpr {
            op: BinaryOp::Greater,
            ..
        } => {}
        other => panic!("expected Greater binary expr, got {other:?}"),
    }
}

#[test]
fn parse_alias_with_directives() {
    let text = "alias foo() = #warn_on_err";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(alias.directives.len(), 1);
    assert_eq!(
        interner.extract_utf8_str(alias.directives[0].sp_name_id.inner),
        "warn_on_err"
    );
}

// =============================================================================
// Front section tests
// =============================================================================

#[test]
fn parse_front_section_single_typedef() {
    let text = "front->\n    x: i32";
    // front = 0..5, -> = 5..7, \n = 7, spaces = 8..12, x = 12, : = 13, space = 14, i32 = 15..18
    let (ast, interner) = parse_text(text);

    let sect = ast.sections[SectionKind::Front as usize]
        .as_ref()
        .expect(FRONT_SECTION_EXPECTED);
    assert_eq!(sect.nodes.len(), 1);

    let typedef = ast.get_typedef(sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(typedef.name_id), "x");
    // name_span: "x" at byte 12..13
    assert_eq!(typedef.name_span.start, 12);
    assert_eq!(typedef.name_span.end, 13);

    match &typedef.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected TypeExpr::Var, got {other:?}"),
    }
    // Type span: "i32" at bytes 15..18
    assert_eq!(typedef.sp_ty_expr.span.start, 15);
    assert_eq!(typedef.sp_ty_expr.span.end, 18);
}

#[test]
fn parse_front_section_multiple_typedefs() {
    let text = "front->\n    x: i32\n    y: string";
    let (ast, interner) = parse_text(text);

    let sect = ast.sections[SectionKind::Front as usize]
        .as_ref()
        .expect(FRONT_SECTION_EXPECTED);
    assert_eq!(sect.nodes.len(), 2);

    let td0 = ast.get_typedef(sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(td0.name_id), "x");
    match &td0.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected i32 type, got {other:?}"),
    }

    let td1 = ast.get_typedef(sect.nodes[1]);
    assert_eq!(interner.extract_utf8_str(td1.name_id), "y");
    match &td1.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "string"),
        other => panic!("expected string type, got {other:?}"),
    }
}

#[test]
fn parse_front_typedef_with_conditions() {
    let text = "front->\n    x: i32 [x > 0]";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    assert_eq!(td.conds.len(), 1, "expected one condition");
    match &td.conds[0].inner {
        AstExpr::BinaryExpr {
            op: BinaryOp::Greater,
            ..
        } => {}
        other => panic!("expected Greater binary expr, got {other:?}"),
    }
}

#[test]
fn parse_front_typedef_with_directives() {
    let text = "front->\n    x: i32 #warn_on_err";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    assert_eq!(td.directives.len(), 1);
    assert_eq!(
        interner.extract_utf8_str(td.directives[0].sp_name_id.inner),
        "warn_on_err"
    );
}

#[test]
fn parse_front_typedef_with_trailing_comma() {
    let text = "front->\n    x: i32,";
    let (ast, interner) = parse_text(text);

    let sect = ast.sections[SectionKind::Front as usize]
        .as_ref()
        .expect(FRONT_SECTION_EXPECTED);
    assert_eq!(sect.nodes.len(), 1);
    let td = ast.get_typedef(sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(td.name_id), "x");
}

#[test]
fn parse_front_export_typedef() {
    let text = "front->\n    export x: i32";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    assert_eq!(interner.extract_utf8_str(td.name_id), "x");
    assert!(!td.is_priv, "export typedef should be public");
    match &td.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected TypeExpr::Var, got {other:?}"),
    }
}

// =============================================================================
// Nest section tests
// =============================================================================

#[test]
fn parse_nest_struct_empty() {
    let text = "nest->\n    struct Foo {}";
    // nest = 0..4, -> = 4..6, \n = 6, spaces = 7..10, struct = 11..17, space = 17,
    // Foo = 18..21, space = 21, {} = 22..24
    let (ast, interner) = parse_text(text);

    let sect = ast.sections[SectionKind::Nest as usize]
        .as_ref()
        .expect(NEST_SECTION_EXPECTED);
    assert_eq!(sect.nodes.len(), 1);

    let st = ast.get_struct(sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(st.name_id), "Foo");
    // name_span should cover "Foo" (bytes 18..21)
    assert_eq!(st.name_span.start, 18);
    assert_eq!(st.name_span.end, 21);
    assert!(st.fields.is_empty(), "empty struct should have no fields");
    assert!(st.is_priv, "struct without export should be private");
}

#[test]
fn parse_nest_struct_with_fields() {
    let text = "nest->\n    struct Point { x: f64, y: f64 }";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(interner.extract_utf8_str(st.name_id), "Point");
    assert_eq!(st.fields.len(), 2);

    // Field x: f64
    let f0 = &st.fields[0];
    assert_eq!(interner.extract_utf8_str(f0.name_id), "x");
    match &f0.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "f64"),
        other => panic!("expected f64 type, got {other:?}"),
    }

    // Field y: f64
    let f1 = &st.fields[1];
    assert_eq!(interner.extract_utf8_str(f1.name_id), "y");
    match &f1.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "f64"),
        other => panic!("expected f64 type, got {other:?}"),
    }
}

#[test]
fn parse_nest_export_struct() {
    let text = "nest->\n    export struct Public {}";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(interner.extract_utf8_str(st.name_id), "Public");
    assert!(!st.is_priv, "export struct should be public");
}

#[test]
fn parse_nest_enum_empty() {
    let text = "nest->\n    enum Color {}";
    let (ast, interner) = parse_text(text);

    let en = ast.get_enum(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(interner.extract_utf8_str(en.name_id), "Color");
    assert!(en.variants.is_empty(), "empty enum should have no variants");
}

#[test]
fn parse_nest_enum_with_variants() {
    let text = "nest->\n    enum Color { Red, Green: i32, Blue }";
    let (ast, interner) = parse_text(text);

    let en = ast.get_enum(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(interner.extract_utf8_str(en.name_id), "Color");
    assert_eq!(en.variants.len(), 3);

    // Red: no type
    assert_eq!(interner.extract_utf8_str(en.variants[0].name_id), "Red");
    assert!(en.variants[0].sp_ty_expr.is_none());

    // Green: i32
    assert_eq!(interner.extract_utf8_str(en.variants[1].name_id), "Green");
    let green_ty = en.variants[1]
        .sp_ty_expr
        .as_ref()
        .expect("Green variant should have a type");
    match &green_ty.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected i32 type, got {other:?}"),
    }

    // Blue: no type
    assert_eq!(interner.extract_utf8_str(en.variants[2].name_id), "Blue");
    assert!(en.variants[2].sp_ty_expr.is_none());
}

#[test]
fn parse_nest_struct_with_glob_conditions() {
    let text = "nest->\n    struct Foo {} [cond]";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(st.glob_conds.len(), 1);
    match &st.glob_conds[0].inner {
        AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "cond"),
        other => panic!("expected Var(cond), got {other:?}"),
    }
}

#[test]
fn parse_nest_struct_with_glob_directives() {
    let text = "nest->\n    struct Foo {} #deprecated";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(st.glob_directives.len(), 1);
    assert_eq!(
        interner.extract_utf8_str(st.glob_directives[0].sp_name_id.inner),
        "deprecated"
    );
}

// =============================================================================
// Complex section tests
// =============================================================================

#[test]
fn parse_complex_config_root() {
    let text = "complex->\n    MyConfig { option = [42] }";
    // complex = 0..7, -> = 7..9, \n = 9, spaces = 10..13, MyConfig = 14..22,
    // space = 22, { = 23, space = 24, option = 25..31, space = 31, = = 32, space = 33,
    // [ = 34, 42 = 35..37, ] = 37, space = 38, } = 39
    let (ast, interner) = parse_text(text);

    let sect = ast.sections[SectionKind::Complex as usize]
        .as_ref()
        .expect(COMPLEX_SECTION_EXPECTED);
    assert_eq!(sect.nodes.len(), 1);

    let cfg = ast.get_cfg_root(sect.nodes[0]);
    // name_span should cover "MyConfig" (bytes 14..22)
    assert_eq!(cfg_name_span(cfg).start, 14);
    assert_eq!(cfg_name_span(cfg).end, 22);

    assert_eq!(interner.extract_utf8_str(cfg_name_id(cfg)), "MyConfig");
    assert!(matches!(cfg.kind, AbstractConfigKind::Root(_, _)));
    assert_eq!(cfg.ast_stmts.len(), 1);
    assert!(cfg.cfg_members.is_empty());

    // Option assignment: option = [42]
    let AstStmt::OptAssignment(opt) = &cfg.ast_stmts[0] else {
        panic!("expected option assignment");
    };
    assert_eq!(interner.extract_utf8_str(opt.name_id), "option");
    match &opt.expr.inner {
        AstExpr::Array(arr) => {
            assert_eq!(arr.elements.len(), 1);
            match &arr.elements[0].inner {
                AstExpr::Integer(id, IntegerNotation::Decimal) => {
                    assert_eq!(interner.extract_utf8_str(*id), "42");
                }
                other => panic!("expected Integer, got {other:?}"),
            }
        }
        other => panic!("expected Array, got {other:?}"),
    }
}

#[test]
fn parse_complex_config_front_prefix() {
    let text = "complex->\n    front MyConfig { opt = [1] }";
    let (ast, interner) = parse_text(text);

    let cfg = ast.get_cfg_root(section_items(&ast, SectionKind::Complex)[0]);
    assert_eq!(interner.extract_utf8_str(cfg_name_id(cfg)), "MyConfig");
    assert!(matches!(cfg.kind, AbstractConfigKind::Root(_, _)));
    assert_eq!(cfg.lookup_pat, ScopeLookupPattern::OnlyFront);
    // `front` is at bytes 14..19, then space, then "MyConfig" spans 20..28
    assert_eq!(cfg_name_span(cfg).start, 20);
    assert_eq!(cfg_name_span(cfg).end, 28);
}

#[test]
fn parse_complex_config_nested() {
    let text = "complex->\n    Outer { inner { opt = [1] } }";
    let (ast, interner) = parse_text(text);

    let cfg = ast.get_cfg_root(section_items(&ast, SectionKind::Complex)[0]);
    assert_eq!(interner.extract_utf8_str(cfg_name_id(cfg)), "Outer");
    assert_eq!(cfg.cfg_members.len(), 1, "expected one inner config");

    let inner = &cfg.cfg_members[0];
    assert_eq!(interner.extract_utf8_str(cfg_name_id(inner)), "inner");
    assert_eq!(inner.ast_stmts.len(), 1);
    let AstStmt::OptAssignment(opt) = &inner.ast_stmts[0] else {
        panic!("expected option assignment");
    };
    assert_eq!(interner.extract_utf8_str(opt.name_id), "opt");
}

// =============================================================================
// Expression parsing tests (pratt parser)
// =============================================================================

#[test]
fn binary_operator_classification_matches_source_spelling() {
    let cases = [
        ("+", BinaryOp::Add),
        ("-", BinaryOp::Sub),
        ("*", BinaryOp::Mult),
        ("/", BinaryOp::Div),
        ("%", BinaryOp::Mod),
        (">", BinaryOp::Greater),
        ("<", BinaryOp::Less),
        (">=", BinaryOp::GreaterOrEq),
        ("<=", BinaryOp::LessOrEq),
        ("==", BinaryOp::EqTo),
        ("!=", BinaryOp::NotEq),
        ("&&", BinaryOp::And),
        ("||", BinaryOp::Or),
        ("&", BinaryOp::BitAnd),
        ("|", BinaryOp::BitOr),
        ("^", BinaryOp::BitXor),
        (">>", BinaryOp::BitRightShift),
        ("<<", BinaryOp::BitLeftShift),
    ];
    let mut src = String::new();
    for (idx, (operator, _)) in cases.iter().enumerate() {
        src.push_str(&format!("let x{idx} = a {operator} b\n"));
    }

    let (ast, diags, _) = parse_text_with_diags(&src);
    assert!(diags.is_empty(), "{diags:?}");
    let items = section_items(&ast, SectionKind::Neutral);
    assert_eq!(items.len(), cases.len());
    for (&item, (operator, expected_op)) in items.iter().zip(cases) {
        let var = ast.get_var(item);
        let AstExpr::BinaryExpr { op, .. } = &var.spanned_expr.inner else {
            panic!("expected a binary expression for {operator}");
        };
        assert_eq!(*op, expected_op, "{operator}");
        assert_eq!(op.to_classified().to_string(), operator, "{op:?}");
    }
}

#[test]
fn parse_expr_binary_precedence() {
    let text = "let x = 1 + 2 * 3";
    // 1 + 2 * 3 => parsed as 1 + (2 * 3) due to precedence
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    let expr = &var.spanned_expr.inner;

    // Top-level: Add(1, Mult(2, 3))
    match expr {
        AstExpr::BinaryExpr {
            op: BinaryOp::Add,
            lhs,
            rhs,
        } => {
            // lhs = 1
            match &lhs.inner {
                AstExpr::Integer(id, IntegerNotation::Decimal) => {
                    assert_eq!(interner.extract_utf8_str(*id), "1");
                }
                other => panic!("expected Integer(1), got {other:?}"),
            }
            // rhs = Mult(2, 3)
            match &rhs.inner {
                AstExpr::BinaryExpr {
                    op: BinaryOp::Mult,
                    lhs: inner_lhs,
                    rhs: inner_rhs,
                } => {
                    match &inner_lhs.inner {
                        AstExpr::Integer(id, IntegerNotation::Decimal) => {
                            assert_eq!(interner.extract_utf8_str(*id), "2");
                        }
                        other => panic!("expected Integer(2), got {other:?}"),
                    }
                    match &inner_rhs.inner {
                        AstExpr::Integer(id, IntegerNotation::Decimal) => {
                            assert_eq!(interner.extract_utf8_str(*id), "3");
                        }
                        other => panic!("expected Integer(3), got {other:?}"),
                    }
                }
                other => panic!("expected Mult, got {other:?}"),
            }
        }
        other => panic!("expected Add, got {other:?}"),
    }

    // Span of the whole expression should cover "1 + 2 * 3" (bytes 8..17)
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 17);
}

#[test]
fn parse_expr_comparison() {
    let text = "let x = a == b && c > d";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    let expr = &var.spanned_expr.inner;

    // Precedence: > has bp 3, == has bp 4, && has bp 5 (higher = tighter).
    // So the parse is:  a == (b && c)  then outer > d
    // = "Greater(EqTo(a, And(b, c)), d)"
    match expr {
        AstExpr::BinaryExpr {
            op: BinaryOp::Greater,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::BinaryExpr {
                    op: BinaryOp::EqTo,
                    lhs: ll,
                    rhs: lr,
                } => {
                    match &ll.inner {
                        AstExpr::Var(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "a")
                        }
                        other => panic!("expected Var(a), got {other:?}"),
                    }
                    match &lr.inner {
                        AstExpr::BinaryExpr {
                            op: BinaryOp::And,
                            lhs: rl,
                            rhs: rr,
                        } => {
                            match &rl.inner {
                                AstExpr::Var(id) => {
                                    assert_eq!(interner.extract_utf8_str(*id), "b")
                                }
                                other => panic!("expected Var(b), got {other:?}"),
                            }
                            match &rr.inner {
                                AstExpr::Var(id) => {
                                    assert_eq!(interner.extract_utf8_str(*id), "c")
                                }
                                other => panic!("expected Var(c), got {other:?}"),
                            }
                        }
                        other => panic!("expected And, got {other:?}"),
                    }
                }
                other => panic!("expected EqTo, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "d"),
                other => panic!("expected Var(d), got {other:?}"),
            }
        }
        other => panic!("expected Greater at top level, got {other:?}"),
    }
}

#[test]
fn parse_expr_unary_negate() {
    let text = "let x = -42";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Unary(unary) => {
            assert_eq!(unary.op, UnaryOp::Negate);
            match &unary.sp_expr.inner {
                AstExpr::Integer(id, IntegerNotation::Decimal) => {
                    assert_eq!(interner.extract_utf8_str(*id), "42");
                }
                other => panic!("expected Integer, got {other:?}"),
            }
        }
        other => panic!("expected Unary(Negate), got {other:?}"),
    }
    // Span of "-42" = bytes 8..11
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 11);
}

#[test]
fn parse_expr_unary_not() {
    let text = "let x = !flag";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Unary(unary) => {
            assert_eq!(unary.op, UnaryOp::Not);
            match &unary.sp_expr.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "flag"),
                other => panic!("expected Var, got {other:?}"),
            }
        }
        other => panic!("expected Unary(Not), got {other:?}"),
    }
}

#[test]
fn parse_expr_unary_bitnot() {
    let text = "let x = ~bits";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Unary(unary) => {
            assert_eq!(unary.op, UnaryOp::BitNot);
            match &unary.sp_expr.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "bits"),
                other => panic!("expected Var, got {other:?}"),
            }
        }
        other => panic!("expected Unary(BitNot), got {other:?}"),
    }
}

#[test]
fn postfix_expressions_bind_inside_unary_operators() {
    for (operator, expected_op) in [
        ('-', UnaryOp::Negate),
        ('!', UnaryOp::Not),
        ('~', UnaryOp::BitNot),
    ] {
        let text = format!("let x = {operator}value.field()");
        let (ast, interner) = parse_text(&text);
        let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);

        let unary = match &var.spanned_expr.inner {
            AstExpr::Unary(unary) => unary,
            other => panic!("expected Unary({expected_op:?}), got {other:?}"),
        };
        assert_eq!(unary.op, expected_op);
        assert_eq!(unary.op.to_classified().to_string(), operator.to_string());
        assert_eq!(var.spanned_expr.span.start, 8);
        assert_eq!(var.spanned_expr.span.end, 22);

        let (receiver, method, method_span, args) = match &unary.sp_expr.inner {
            AstExpr::MethodCall {
                receiver,
                method,
                method_span,
                args,
            } => (receiver, *method, *method_span, args),
            other => panic!("expected MethodCall inside Unary({expected_op:?}), got {other:?}"),
        };
        assert!(args.is_empty(), "expected no method call arguments");
        assert_eq!(interner.extract_utf8_str(method), "field");
        assert_eq!(method_span.start, 15);
        assert_eq!(method_span.end, 20);
        match &receiver.inner {
            AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "value"),
            other => panic!("expected Var(value), got {other:?}"),
        }
    }
}

#[test]
fn parse_expr_shift_operators() {
    let text = "let x = 1 << 2 >> 1";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // << and >> both have bp 1, left-assoc, so: (1 << 2) >> 1
    let expr = &var.spanned_expr.inner;
    match expr {
        AstExpr::BinaryExpr {
            op: BinaryOp::BitRightShift,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::BinaryExpr {
                    op: BinaryOp::BitLeftShift,
                    lhs: ll,
                    rhs: lr,
                } => {
                    match &ll.inner {
                        AstExpr::Integer(id, _) => {
                            assert_eq!(interner.extract_utf8_str(*id), "1")
                        }
                        other => panic!("expected Integer(1), got {other:?}"),
                    }
                    match &lr.inner {
                        AstExpr::Integer(id, _) => {
                            assert_eq!(interner.extract_utf8_str(*id), "2")
                        }
                        other => panic!("expected Integer(2), got {other:?}"),
                    }
                }
                other => panic!("expected BitLeftShift, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Integer(id, _) => {
                    assert_eq!(interner.extract_utf8_str(*id), "1")
                }
                other => panic!("expected Integer(1), got {other:?}"),
            }
        }
        other => panic!("expected BitRightShift, got {other:?}"),
    }
}

#[test]
fn parse_expr_call_no_args() {
    let text = "let x = f()";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Call { caller: func, args } => {
            match &func.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "f"),
                other => panic!("expected Var(f), got {other:?}"),
            }
            assert!(args.is_empty(), "expected no arguments");
        }
        other => panic!("expected Call, got {other:?}"),
    }
}

#[test]
fn parse_expr_call_with_args() {
    for (arguments, expected) in [
        ("()", vec![]),
        ("(1)", vec!["1"]),
        ("(1,)", vec!["1"]),
        ("(1, 2)", vec!["1", "2"]),
        ("(1, 2,)", vec!["1", "2"]),
    ] {
        let text = format!("let x = add{arguments}\nlet after = 7");
        let (ast, diags, interner) = parse_text_with_diags(&text);
        assert!(diags.is_empty(), "{arguments}: {diags:?}");
        let items = section_items(&ast, SectionKind::Neutral);
        assert_eq!(items.len(), 2, "{arguments}");
        let var = ast.get_var(items[0]);
        assert_eq!(interner.extract_utf8_str(var.name_id), "x");
        assert_eq!(
            &text[var.spanned_expr.span.range_exclusive_usize()],
            format!("add{arguments}")
        );
        match &var.spanned_expr.inner {
            AstExpr::Call { caller: func, args } => {
                match &func.inner {
                    AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "add"),
                    other => panic!("expected Var(add), got {other:?}"),
                }
                assert_eq!(args.len(), expected.len(), "{arguments}");
                for (arg, expected) in args.iter().zip(expected) {
                    match &arg.inner {
                        AstExpr::Integer(id, IntegerNotation::Decimal) => {
                            assert_eq!(interner.extract_utf8_str(*id), expected);
                            assert_eq!(&text[arg.span.range_exclusive_usize()], expected);
                        }
                        other => panic!("expected Integer({expected}), got {other:?}"),
                    }
                }
            }
            other => panic!("expected Call, got {other:?}"),
        }
        let after = ast.get_var(items[1]);
        assert_eq!(interner.extract_utf8_str(after.name_id), "after");
        match &after.spanned_expr.inner {
            AstExpr::Integer(id, IntegerNotation::Decimal) => {
                assert_eq!(interner.extract_utf8_str(*id), "7");
            }
            other => panic!("expected Integer(7), got {other:?}"),
        }
    }
}

#[test]
fn parse_function_calls_in_conditions_preserves_following_declarations() {
    let text = "front->\nfield: i8 [range(i8::MIN, i8::MAX), !check()]\nafter: bool";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "{diags:?}");
    let items = section_items(&ast, SectionKind::Front);
    assert_eq!(items.len(), 2);
    let field = ast.get_typedef(items[0]);
    assert_eq!(interner.extract_utf8_str(field.name_id), "field");
    assert_eq!(field.conds.len(), 2);
    let range = &field.conds[0];
    assert_eq!(
        &text[range.span.range_exclusive_usize()],
        "range(i8::MIN, i8::MAX)"
    );
    let AstExpr::Call { caller: func, args } = &range.inner else {
        panic!("expected range call, got {:?}", range.inner);
    };
    let AstExpr::Var(id) = func.inner else {
        panic!("expected range callee, got {:?}", func.inner);
    };
    assert_eq!(interner.extract_utf8_str(id), "range");
    assert_eq!(args.len(), 2);
    for (arg, expected) in args.iter().zip(["MIN", "MAX"]) {
        let AstExpr::StaticAccess(path) = &arg.inner else {
            panic!("expected i8::{expected}, got {:?}", arg.inner);
        };
        assert_eq!(path.len(), 2);
        for (segment, expected) in path.iter().zip(["i8", expected]) {
            let PathSegment::Ident(id) = segment.inner else {
                panic!("expected Ident({expected}), got {:?}", segment.inner);
            };
            assert_eq!(interner.extract_utf8_str(id), expected);
            assert_eq!(&text[segment.span.range_exclusive_usize()], expected);
        }
        assert_eq!(
            &text[arg.span.range_exclusive_usize()],
            format!("i8::{expected}")
        );
    }
    let AstExpr::Unary(unary) = &field.conds[1].inner else {
        panic!("expected negated call, got {:?}", field.conds[1].inner);
    };
    assert_eq!(unary.op, UnaryOp::Not);
    let AstExpr::Call { caller: func, args } = &unary.sp_expr.inner else {
        panic!("expected check call, got {:?}", unary.sp_expr.inner);
    };
    assert!(args.is_empty());
    let AstExpr::Var(id) = func.inner else {
        panic!("expected check callee, got {:?}", func.inner);
    };
    assert_eq!(interner.extract_utf8_str(id), "check");
    assert_eq!(
        &text[field.conds[1].span.range_exclusive_usize()],
        "!check()"
    );
    let after = ast.get_typedef(items[1]);
    assert_eq!(interner.extract_utf8_str(after.name_id), "after");
    assert!(after.conds.is_empty());
    let TypeExpr::Var(id) = after.sp_ty_expr.inner else {
        panic!("expected bool type, got {:?}", after.sp_ty_expr.inner);
    };
    assert_eq!(interner.extract_utf8_str(id), "bool");
}

#[test]
fn parse_expr_member_access() {
    let text = "let x = obj.field";
    // obj.field => bytes 8..17
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::MemberAccess(ma) => {
            match &ma.base.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "obj"),
                other => panic!("expected Var(obj), got {other:?}"),
            }
            assert_eq!(interner.extract_utf8_str(ma.field), "field");
        }
        other => panic!("expected MemberAccess, got {other:?}"),
    }
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 17);
}

#[test]
fn parse_expr_static_access() {
    let text = "let x = module::Type";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::StaticAccess(path) => {
            assert_eq!(path.len(), 2);
            match &path[0].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "module")
                }
                other => panic!("expected Ident(module), got {other:?}"),
            }
            match &path[1].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "Type")
                }
                other => panic!("expected Ident(Type), got {other:?}"),
            }
        }
        other => panic!("expected StaticAccess, got {other:?}"),
    }
}

#[test]
fn parse_expr_static_access_before_shift() {
    let text = "x := u64::MAX << -1";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::BinaryExpr {
            op: BinaryOp::BitLeftShift,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::StaticAccess(path) => {
                    assert_eq!(path.len(), 2);
                    match &path[0].inner {
                        PathSegment::Ident(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "u64")
                        }
                        other => panic!("expected Ident(u64), got {other:?}"),
                    }
                    match &path[1].inner {
                        PathSegment::Ident(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "MAX")
                        }
                        other => panic!("expected Ident(MAX), got {other:?}"),
                    }
                }
                other => panic!("expected StaticAccess, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Unary(unary) => {
                    assert_eq!(unary.op, UnaryOp::Negate);
                    match &unary.sp_expr.inner {
                        AstExpr::Integer(id, IntegerNotation::Decimal) => {
                            assert_eq!(interner.extract_utf8_str(*id), "1")
                        }
                        other => panic!("expected Integer(1), got {other:?}"),
                    }
                }
                other => panic!("expected Unary(Negate), got {other:?}"),
            }
        }
        other => panic!("expected BinaryExpr(BitLeftShift), got {other:?}"),
    }
}

#[test]
fn parse_expr_static_access_with_generics() {
    let text = "let x = ns::List<i32>";
    let (ast, diags, _interner) = parse_text_with_diags(text);

    assert!(
        !diags.is_empty(),
        "expected parse error for generic static access in expression position"
    );
    assert!(
        section_items(&ast, SectionKind::Neutral).is_empty(),
        "expected no variable item to be produced"
    );
}

#[test]
fn parse_expr_array() {
    let text = "let x = [2,3,4,7,]";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, text.len() as u32);
    match &var.spanned_expr.inner {
        AstExpr::Array(arr) => {
            assert_eq!(arr.elements.len(), 4);
            for (element, expected) in arr.elements.iter().zip(["2", "3", "4", "7"]) {
                match &element.inner {
                    AstExpr::Integer(id, IntegerNotation::Decimal) => {
                        assert_eq!(interner.extract_utf8_str(*id), expected);
                    }
                    other => panic!("expected decimal Integer({expected}), got {other:?}"),
                }
            }
        }
        other => panic!("expected Array, got {other:?}"),
    }
}

#[test]
fn parse_expr_nested_array() {
    let text = "let x = [[2,3,],4]";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    let AstExpr::Array(outer) = &var.spanned_expr.inner else {
        panic!("expected outer Array, got {:?}", var.spanned_expr.inner);
    };
    assert_eq!(outer.elements.len(), 2);
    let AstExpr::Array(inner) = &outer.elements[0].inner else {
        panic!("expected inner Array, got {:?}", outer.elements[0].inner);
    };
    assert_eq!(inner.elements.len(), 2);
    for (element, expected) in inner.elements.iter().zip(["2", "3"]) {
        match &element.inner {
            AstExpr::Integer(id, IntegerNotation::Decimal) => {
                assert_eq!(interner.extract_utf8_str(*id), expected);
            }
            other => panic!("expected decimal Integer({expected}), got {other:?}"),
        }
    }
    match &outer.elements[1].inner {
        AstExpr::Integer(id, IntegerNotation::Decimal) => {
            assert_eq!(interner.extract_utf8_str(*id), "4")
        }
        other => panic!("expected decimal Integer(4), got {other:?}"),
    }
}

#[test]
fn parse_expr_tuple_in_call() {
    let text = "let x = f((1 + 2, (false,), 'z',), 'a')";
    let (ast, diags, _) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    let AstExpr::Call { args, .. } = &var.spanned_expr.inner else {
        panic!("expected call, got {:?}", var.spanned_expr.inner);
    };
    let [tuple, second_arg] = args.as_slice() else {
        panic!("expected two call arguments, got {args:?}");
    };
    assert!(matches!(second_arg.inner, AstExpr::Char('a')));
    assert_eq!(
        &text[tuple.span.start as usize..tuple.span.end as usize],
        "(1 + 2, (false,), 'z',)",
    );

    let AstExpr::Tuple(elems) = &tuple.inner else {
        panic!("expected tuple, got {:?}", tuple.inner);
    };
    let [first, second, third] = elems.as_slice() else {
        panic!("expected three tuple elements, got {elems:?}");
    };
    assert!(matches!(
        first.inner,
        AstExpr::BinaryExpr {
            op: BinaryOp::Add,
            ..
        }
    ));
    let AstExpr::Tuple(elems) = &second.inner else {
        panic!("expected singleton tuple, got {:?}", second.inner);
    };
    let [elem] = elems.as_slice() else {
        panic!("expected one tuple element, got {elems:?}");
    };
    assert!(matches!(elem.inner, AstExpr::Bool(false)));
    assert_eq!(
        &text[second.span.start as usize..second.span.end as usize],
        "(false,)",
    );
    assert!(matches!(third.inner, AstExpr::Char('z')));
}

#[test]
fn reject_tuple_with_missing_element() {
    let text = "let x = (1,,2)";
    let (ast, diags, _) = parse_text_with_diags(text);
    assert!(section_items(&ast, SectionKind::Neutral).is_empty());
    assert!(
        diags.iter().any(|diag| {
            diag.level == DiagnosticLevel::Error
                && diag
                    .core_msg
                    .starts_with("expected a valid expression, found ")
                && diag
                    .annotations
                    .iter()
                    .any(|annotation| annotation.span.start == 11 && annotation.span.end == 12)
        }),
        "expected an expression error on the second comma, got {diags:?}",
    );
}

#[test]
fn parse_expr_grouped() {
    let text = "let x = (1 + 2) * 3";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // Top level should be Mult((1+2), 3)
    let expr = &var.spanned_expr.inner;
    match expr {
        AstExpr::BinaryExpr {
            op: BinaryOp::Mult,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::BinaryExpr {
                    op: BinaryOp::Add, ..
                } => {}
                other => panic!("expected Add inside parens, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Integer(id, _) => {
                    assert_eq!(interner.extract_utf8_str(*id), "3")
                }
                other => panic!("expected Integer(3), got {other:?}"),
            }
        }
        other => panic!("expected Mult at top, got {other:?}"),
    }
}

// =============================================================================
// Type expression tests
// =============================================================================

#[test]
fn parse_type_expr_simple() {
    let text = "front->\n    t: i32";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    match &td.sp_ty_expr.inner {
        TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
        other => panic!("expected TypeExpr::Var, got {other:?}"),
    }
}

#[test]
fn parse_type_expr_generic() {
    let text = "front->\n    t: List<i32>";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    match &td.sp_ty_expr.inner {
        TypeExpr::Generic(g) => {
            assert_eq!(interner.extract_utf8_str(g.base), "List");
            assert_eq!(g.inputs.len(), 1);
            match &g.inputs[0].inner {
                TypeExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "i32"),
                other => panic!("expected Var(i32), got {other:?}"),
            }
        }
        other => panic!("expected TypeExpr::Generic, got {other:?}"),
    }
}

#[test]
fn parse_type_expr_path() {
    let text = "front->\n    t: module::Type";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    match &td.sp_ty_expr.inner {
        TypeExpr::Path(path) => {
            assert_eq!(path.len(), 2);
            match &path[0].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "module")
                }
                other => panic!("expected Ident(module), got {other:?}"),
            }
            match &path[1].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "Type")
                }
                other => panic!("expected Ident(Type), got {other:?}"),
            }
        }
        other => panic!("expected TypeExpr::Path, got {other:?}"),
    }
}

#[test]
fn parse_type_expr_generic_path() {
    let text = "front->\n    t: module::List<i32>";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    match &td.sp_ty_expr.inner {
        TypeExpr::Path(path) => {
            assert_eq!(path.len(), 2);
            // First: Ident(module)
            match &path[0].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "module")
                }
                other => panic!("expected Ident(module), got {other:?}"),
            }
            // Second: Generic(List, [i32])
            match &path[1].inner {
                PathSegment::Generic(g) => {
                    assert_eq!(interner.extract_utf8_str(g.base), "List");
                    assert_eq!(g.inputs.len(), 1);
                    match &g.inputs[0].inner {
                        TypeExpr::Var(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "i32")
                        }
                        other => panic!("expected Var(i32), got {other:?}"),
                    }
                }
                other => panic!("expected Generic, got {other:?}"),
            }
        }
        other => panic!("expected TypeExpr::Path, got {other:?}"),
    }
}

#[test]
fn parse_type_expr_path_in_struct_field() {
    let text = "nest->\n    struct Wrapper { inner: module::Type }";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(st.fields.len(), 1);
    let field = &st.fields[0];
    assert_eq!(interner.extract_utf8_str(field.name_id), "inner");
    match &field.sp_ty_expr.inner {
        TypeExpr::Path(path) => {
            assert_eq!(path.len(), 2);
            match &path[0].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "module")
                }
                other => panic!("expected Ident(module), got {other:?}"),
            }
            match &path[1].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "Type")
                }
                other => panic!("expected Ident(Type), got {other:?}"),
            }
        }
        other => panic!("expected TypeExpr::Path, got {other:?}"),
    }
}

#[test]
fn parse_type_expr_path_in_alias_param() {
    let text = "alias foo(x: module::Type) = [true]";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(alias.params.len(), 1);
    match &alias.params[0].sp_ty_expr.inner {
        TypeExpr::Path(path) => {
            assert_eq!(path.len(), 2);
            match &path[0].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "module")
                }
                other => panic!("expected Ident(module), got {other:?}"),
            }
            match &path[1].inner {
                PathSegment::Ident(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "Type")
                }
                other => panic!("expected Ident(Type), got {other:?}"),
            }
        }
        other => panic!("expected TypeExpr::Path, got {other:?}"),
    }
}

// =============================================================================
// Error / diagnostic tests
// =============================================================================

#[test]
fn parse_invalid_token_yields_diagnostics() {
    let text = "let x = @invalid";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(!diags.is_empty(), "expected diagnostics for invalid token");
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "invalid-token diagnostic should be an error"
    );
}

#[test]
fn parse_missing_expr_yields_diagnostics() {
    let text = "let x = ";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(
        !diags.is_empty(),
        "expected diagnostics for missing expression"
    );
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "missing-expr diagnostic should be an error"
    );
}

#[test]
fn parse_front_section_missing_arrow_yields_diagnostics() {
    let text = "front\n    x: i32";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(!diags.is_empty(), "expected diagnostics for missing '->'");
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "missing-arrow diagnostic should be an error"
    );
    assert!(
        diags[0]
            .core_msg
            .starts_with("expected '->' after section `front`, found "),
        "expected the front section's missing-arrow diagnostic, got {diags:?}"
    );
}

#[test]
fn parse_nest_missing_struct_enum_yields_diagnostics() {
    let text = "nest->\n    42";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(
        !diags.is_empty(),
        "expected diagnostics for missing struct/enum"
    );
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "missing-struct/enum diagnostic should be an error"
    );
}

#[test]
fn parse_duplicate_section_yields_diagnostics() {
    let text = "front->\n    x: i32\nfront->\n    y: string";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(
        !diags.is_empty(),
        "expected diagnostics for duplicate front section"
    );
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "duplicate-section diagnostic should be an error"
    );
    assert_eq!(diags[0].core_msg, "duplicate `front` section");
}

#[test]
fn parse_alias_missing_params_yields_diagnostics() {
    let text = "alias x = [1]";
    let (_, diags, _interner) = parse_text_with_diags(text);
    assert!(
        !diags.is_empty(),
        "expected diagnostics for missing alias params"
    );
    assert_eq!(
        diags[0].level,
        DiagnosticLevel::Error,
        "missing-params diagnostic should be an error"
    );
}

// =============================================================================
// Multiple-section composition tests
// =============================================================================

#[test]
fn parse_full_script_with_all_sections() {
    let text = r#"
        bind "./script.chrn"
        let x = 42
        alias twice(a: i32) = [a * 2]

        front->
            name: string
            age: i32

        nest->
            struct Person { name: string, age: i32 }
            enum Role { Admin, User }

        complex->
            App { title = ["Hello"] }
    "#;

    let (ast, interner) = parse_text(text);

    // Neutral section items: alias (bind and import don't produce items)
    let neutral = ast.sections[SectionKind::Neutral as usize]
        .as_ref()
        .expect("expected neutral section");
    assert_eq!(neutral.nodes.len(), 2); // let x, alias twice

    // Front section
    let front_sect = ast.sections[SectionKind::Front as usize]
        .as_ref()
        .expect(FRONT_SECTION_EXPECTED);
    assert_eq!(front_sect.nodes.len(), 2); // name, age

    // Nest section
    let nest_sect = ast.sections[SectionKind::Nest as usize]
        .as_ref()
        .expect(NEST_SECTION_EXPECTED);
    assert_eq!(nest_sect.nodes.len(), 2); // Person, Role

    // Complex section
    let complex_sect = ast.sections[SectionKind::Complex as usize]
        .as_ref()
        .expect(COMPLEX_SECTION_EXPECTED);
    assert_eq!(complex_sect.nodes.len(), 1); // App

    // Verify the let variable
    let var_item = ast.get_var(neutral.nodes[0]);
    assert_eq!(interner.extract_utf8_str(var_item.name_id), "x");

    // Verify alias
    let alias_item = ast.get_alias(neutral.nodes[1]);
    assert_eq!(interner.extract_utf8_str(alias_item.name_id), "twice");
    assert_eq!(alias_item.params.len(), 1);

    // Verify typedefs
    let name_td = ast.get_typedef(front_sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(name_td.name_id), "name");
    let age_td = ast.get_typedef(front_sect.nodes[1]);
    assert_eq!(interner.extract_utf8_str(age_td.name_id), "age");

    // Verify struct
    let person = ast.get_struct(nest_sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(person.name_id), "Person");
    assert_eq!(person.fields.len(), 2);

    // Verify enum
    let role = ast.get_enum(nest_sect.nodes[1]);
    assert_eq!(interner.extract_utf8_str(role.name_id), "Role");
    assert_eq!(role.variants.len(), 2);

    // Verify configs
    let app_cfg = ast.get_cfg_root(complex_sect.nodes[0]);
    assert_eq!(interner.extract_utf8_str(cfg_name_id(app_cfg)), "App");
}

// =============================================================================
// Edge cases and hardening
// =============================================================================

#[test]
fn parse_empty_or_trivia_only_input() {
    for text in ["", "// just a comment\n", "   \n  \t  \n  "] {
        let (ast, diags, _interner) = parse_text_with_diags(text);
        assert!(diags.is_empty(), "{text:?} should produce no diagnostics");
        assert!(ast.sections().iter().all(Option::is_none));
        assert!(ast.items().is_empty());
    }
}

#[test]
fn parse_let_hex_integer() {
    let text = "let x = 0xff";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Integer(id, IntegerNotation::Hex) => {
            // The lexer keeps the raw digits and the notation; parsing the
            // digits into a value happens later in the type resolver.
            assert_eq!(interner.extract_utf8_str(*id), "ff");
        }
        other => panic!("expected Integer(Hex), got {other:?}"),
    }
}

#[test]
fn parse_let_underscored_number() {
    let text = "let x = 1_000_000";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Integer(id, IntegerNotation::Decimal) => {
            assert_eq!(interner.extract_utf8_str(*id), "1000000");
        }
        other => panic!("expected Integer(Decimal), got {other:?}"),
    }
}

#[test]
fn parse_chained_member_access() {
    let text = "let x = a.b.c";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // a.b.c => MemberAccess(MemberAccess(a, b), c)
    match &var.spanned_expr.inner {
        AstExpr::MemberAccess(outer) => {
            assert_eq!(interner.extract_utf8_str(outer.field), "c");
            match &outer.base.inner {
                AstExpr::MemberAccess(inner) => {
                    assert_eq!(interner.extract_utf8_str(inner.field), "b");
                    match &inner.base.inner {
                        AstExpr::Var(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "a")
                        }
                        other => panic!("expected Var(a), got {other:?}"),
                    }
                }
                other => panic!("expected inner MemberAccess, got {other:?}"),
            }
        }
        other => panic!("expected MemberAccess, got {other:?}"),
    }
}

#[test]
fn parse_chained_index_expressions() {
    let text = "let x = thing()[i + 1][j].field + k";
    let (ast, diags, interner) = parse_text_with_diags(text);
    assert!(diags.is_empty(), "{diags:?}");

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    let AstExpr::BinaryExpr {
        lhs,
        op: BinaryOp::Add,
        ..
    } = &var.spanned_expr.inner
    else {
        panic!("expected addition outside the postfix chain");
    };
    let AstExpr::MemberAccess(member) = &lhs.inner else {
        panic!("expected member access on the outer index");
    };
    assert_eq!(interner.extract_utf8_str(member.field), "field");

    let outer = &member.base;
    let AstExpr::Index {
        base: inner,
        idx_expr: index,
        bracket_span,
    } = &outer.inner
    else {
        panic!("expected outer index");
    };
    let AstExpr::Var(index_id) = index.inner else {
        panic!("expected variable as outer index");
    };
    assert_eq!(interner.extract_utf8_str(index_id), "j");
    assert_eq!(&text[bracket_span.range_exclusive_usize()], "[j]");
    assert_eq!(
        &text[outer.span.start as usize..outer.span.end as usize],
        "thing()[i + 1][j]",
    );

    let AstExpr::Index {
        base,
        idx_expr: index,
        bracket_span,
    } = &inner.inner
    else {
        panic!("expected inner index");
    };
    assert!(matches!(base.inner, AstExpr::Call { .. }));
    assert_eq!(&text[bracket_span.range_exclusive_usize()], "[i + 1]");
    assert!(matches!(
        index.inner,
        AstExpr::BinaryExpr {
            op: BinaryOp::Add,
            ..
        }
    ));
    assert_eq!(
        &text[inner.span.start as usize..inner.span.end as usize],
        "thing()[i + 1]",
    );
}

#[test]
fn reject_invalid_index_expressions() {
    for text in ["let x = thing[]", "let x = thing[i", "let x = thing[i, j]"] {
        let (ast, diags, _) = parse_text_with_diags(text);
        assert!(!diags.is_empty(), "expected a diagnostic for {text}");
        assert!(
            section_items(&ast, SectionKind::Neutral).is_empty(),
            "accepted an invalid index in {text}",
        );
    }
}

#[test]
fn parse_export_alias() {
    let text = "export alias foo() = [true]";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(interner.extract_utf8_str(alias.name_id), "foo");
    assert!(!alias.is_priv, "export alias should be public");
}

#[test]
fn parse_export_enum() {
    let text = "nest->\n    export enum Col {}";
    let (ast, interner) = parse_text(text);

    let en = ast.get_enum(section_items(&ast, SectionKind::Nest)[0]);
    assert!(!en.is_priv, "export enum should be public");
}

#[test]
fn parse_complex_member_override_config() {
    let text = "complex->\n    Outer { inner { opt = [42] } }";
    let (ast, interner) = parse_text(text);

    let cfg = ast.get_cfg_root(section_items(&ast, SectionKind::Complex)[0]);
    assert_eq!(interner.extract_utf8_str(cfg_name_id(cfg)), "Outer");
    assert_eq!(cfg.cfg_members.len(), 1);

    let inner = &cfg.cfg_members[0];
    assert_eq!(interner.extract_utf8_str(cfg_name_id(inner)), "inner");
    // member inner should have Member kind
    assert!(
        matches!(inner.kind, AbstractConfigKind::Member(..)),
        "inner config should be a Member, got {:?}",
        inner.kind
    );
    assert_eq!(inner.ast_stmts.len(), 1);
    let AstStmt::OptAssignment(opt) = &inner.ast_stmts[0] else {
        panic!("expected option assignment");
    };
    assert_eq!(interner.extract_utf8_str(opt.name_id), "opt");
}

#[test]
fn parse_multiple_option_assignments() {
    let text = "complex->\n    Cfg { opt1 = [1], opt2 = [2] }";
    let (ast, interner) = parse_text(text);

    let cfg = ast.get_cfg_root(section_items(&ast, SectionKind::Complex)[0]);
    assert_eq!(cfg.ast_stmts.len(), 2);
    let AstStmt::OptAssignment(opt1) = &cfg.ast_stmts[0] else {
        panic!("expected option assignment");
    };
    let AstStmt::OptAssignment(opt2) = &cfg.ast_stmts[1] else {
        panic!("expected option assignment");
    };
    assert_eq!(interner.extract_utf8_str(opt1.name_id), "opt1");
    assert_eq!(interner.extract_utf8_str(opt2.name_id), "opt2");
}

#[test]
fn parse_complex_config_with_trailing_comma() {
    let text = "complex->\n    Cfg { opt = [1], }";
    let (ast, interner) = parse_text(text);

    let cfg = ast.get_cfg_root(section_items(&ast, SectionKind::Complex)[0]);
    assert_eq!(cfg.ast_stmts.len(), 1);
}

#[test]
fn parse_let_with_bitwise_ops() {
    let text = "let x = a & b | c ^ d";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // & | ^ all have bp 0, left-assoc => ((a & b) | c) ^ d
    let expr = &var.spanned_expr.inner;
    match expr {
        AstExpr::BinaryExpr {
            op: BinaryOp::BitXor,
            lhs,
            rhs,
        } => {
            // lhs = (a & b) | c
            match &lhs.inner {
                AstExpr::BinaryExpr {
                    op: BinaryOp::BitOr,
                    lhs: ll,
                    rhs: lr,
                } => {
                    // ll = a & b
                    match &ll.inner {
                        AstExpr::BinaryExpr {
                            op: BinaryOp::BitAnd,
                            lhs: lll,
                            rhs: llr,
                        } => {
                            match &lll.inner {
                                AstExpr::Var(id) => {
                                    assert_eq!(interner.extract_utf8_str(*id), "a")
                                }
                                other => panic!("expected Var(a), got {other:?}"),
                            }
                            match &llr.inner {
                                AstExpr::Var(id) => {
                                    assert_eq!(interner.extract_utf8_str(*id), "b")
                                }
                                other => panic!("expected Var(b), got {other:?}"),
                            }
                        }
                        other => panic!("expected BitAnd, got {other:?}"),
                    }
                    // lr = c
                    match &lr.inner {
                        AstExpr::Var(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "c")
                        }
                        other => panic!("expected Var(c), got {other:?}"),
                    }
                }
                other => panic!("expected BitOr, got {other:?}"),
            }
            // rhs = d
            match &rhs.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "d"),
                other => panic!("expected Var(d), got {other:?}"),
            }
        }
        other => panic!("expected BitXor at top, got {other:?}"),
    }
}

#[test]
fn parse_let_with_nested_calls() {
    let text = "let x = f(g(h()))";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Call {
            caller: outer_func,
            args: outer_args,
        } => {
            match &outer_func.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "f"),
                other => panic!("expected Var(f), got {other:?}"),
            }
            assert_eq!(outer_args.len(), 1);
            match &outer_args[0].inner {
                AstExpr::Call {
                    caller: inner_func,
                    args: inner_args,
                } => {
                    match &inner_func.inner {
                        AstExpr::Var(id) => {
                            assert_eq!(interner.extract_utf8_str(*id), "g")
                        }
                        other => panic!("expected Var(g), got {other:?}"),
                    }
                    assert_eq!(inner_args.len(), 1);
                    match &inner_args[0].inner {
                        AstExpr::Call {
                            caller: deep_func,
                            args: deep_args,
                        } => {
                            match &deep_func.inner {
                                AstExpr::Var(id) => {
                                    assert_eq!(interner.extract_utf8_str(*id), "h")
                                }
                                other => panic!("expected Var(h), got {other:?}"),
                            }
                            assert!(deep_args.is_empty());
                        }
                        other => panic!("expected Call(h), got {other:?}"),
                    }
                }
                other => panic!("expected Call(g), got {other:?}"),
            }
        }
        other => panic!("expected Call(f), got {other:?}"),
    }
}

#[test]
fn parse_let_scientific_notation() {
    let text = "let x = 1e10";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    match &var.spanned_expr.inner {
        AstExpr::Float(id, FloatNotation::Scientific) => {
            assert_eq!(interner.extract_utf8_str(*id), "1e10");
        }
        other => panic!("expected Float, got {other:?}"),
    }
}

#[test]
fn parse_front_section_generic_typedef() {
    let text = "front->\n    list: List<string>";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    match &td.sp_ty_expr.inner {
        TypeExpr::Generic(g) => {
            assert_eq!(interner.extract_utf8_str(g.base), "List");
            assert_eq!(g.inputs.len(), 1);
            match &g.inputs[0].inner {
                TypeExpr::Var(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "string")
                }
                other => panic!("expected Var(string), got {other:?}"),
            }
        }
        other => panic!("expected Generic, got {other:?}"),
    }
}

#[test]
fn parse_alias_with_empty_conds() {
    let text = "alias foo() = []";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert!(
        alias.conds.is_empty(),
        "empty brackets should parse as empty conds list"
    );
}

#[test]
fn parse_alias_with_multiple_conds() {
    let text = "alias foo() = [a > 0, b < 10]";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(alias.conds.len(), 2);

    // First condition: a > 0
    match &alias.conds[0].inner {
        AstExpr::BinaryExpr {
            op: BinaryOp::Greater,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "a"),
                other => panic!("expected Var(a) in first cond, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Integer(id, _) => {
                    assert_eq!(interner.extract_utf8_str(*id), "0")
                }
                other => panic!("expected Integer(0) in first cond, got {other:?}"),
            }
        }
        other => panic!("expected Greater in first cond, got {other:?}"),
    }

    // Second condition: b < 10
    match &alias.conds[1].inner {
        AstExpr::BinaryExpr {
            op: BinaryOp::Less,
            lhs,
            rhs,
        } => {
            match &lhs.inner {
                AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "b"),
                other => panic!("expected Var(b) in second cond, got {other:?}"),
            }
            match &rhs.inner {
                AstExpr::Integer(id, _) => {
                    assert_eq!(interner.extract_utf8_str(*id), "10")
                }
                other => panic!("expected Integer(10) in second cond, got {other:?}"),
            }
        }
        other => panic!("expected Less in second cond, got {other:?}"),
    }
}

#[test]
fn parse_alias_with_both_conds_and_directives() {
    let text = "alias foo() = [a > 0] #warn_on_err";
    let (ast, interner) = parse_text(text);

    let alias = ast.get_alias(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(alias.conds.len(), 1);
    assert_eq!(alias.directives.len(), 1);
    assert_eq!(
        interner.extract_utf8_str(alias.directives[0].sp_name_id.inner),
        "warn_on_err"
    );
}

#[test]
fn parse_nest_struct_with_typed_variant_conditions() {
    let text = "nest->\n    struct Node { val: i32 [val > 0] }";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(st.fields.len(), 1);
    let field = &st.fields[0];
    assert_eq!(interner.extract_utf8_str(field.name_id), "val");
    assert_eq!(field.conds.len(), 1);
}

#[test]
fn parse_nest_enum_with_variant_conditions() {
    let text = "nest->\n    enum E { V: i32 [cond] }";
    let (ast, interner) = parse_text(text);

    let en = ast.get_enum(section_items(&ast, SectionKind::Nest)[0]);
    assert_eq!(en.variants.len(), 1);
    let var = &en.variants[0];
    assert_eq!(interner.extract_utf8_str(var.name_id), "V");
    assert_eq!(var.conds.len(), 1, "variant should have one condition");
    match &var.conds[0].inner {
        AstExpr::Var(id) => assert_eq!(interner.extract_utf8_str(*id), "cond"),
        other => panic!("expected Var(cond), got {other:?}"),
    }
}

// =============================================================================
// Span hardening tests
// =============================================================================

/// Verify that every item's name or expression span is non-empty (start < end).
#[test]
fn all_spans_are_non_empty() {
    let text = r#"
        let x = 42
        static_assert(x == 42)
        alias f() = [true]
        front->
            a: i32
            b: string
        nest->
            struct S { f: i32 }
            enum E { A, B }
        complex->
            C { opt = [1] }
    "#;

    let (ast, _interner) = parse_text(text);

    let items: &[_] = ast.items();
    for item in items {
        let span = match item {
            Item::FreeExpr(expr) => expr.span,
            Item::Decl(decl) => decl.span(),
            Item::Impl(AbstractImpl::Config(cfg)) => cfg_name_span(cfg),
            Item::Impl(AbstractImpl::Directive(directive)) => directive.sp_name_id.span,
        };
        assert!(
            span.start < span.end,
            "item span should be non-empty: start={}, end={}, item={:?}",
            span.start,
            span.end,
            item
        );
    }
}

/// Verify that when we have an export, it changes is_priv but the span
/// covers the name, not the `export` keyword.
#[test]
fn export_let_span_is_name_only() {
    let text = "export let x = 1";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // "x" is at byte 11
    assert_eq!(var.name_span.start, 11);
    assert_eq!(var.name_span.end, 12);
    assert!(!var.is_priv);
}

#[test]
fn export_struct_span_is_name_only() {
    let text = "nest->\n    export struct Foo {}";
    let (ast, interner) = parse_text(text);

    let st = ast.get_struct(section_items(&ast, SectionKind::Nest)[0]);
    // "Foo" starts after "export struct " — let's find the exact position
    // "nest->\n    export struct Foo {}"
    // nest-> = 0..6, \n = 6, spaces = 7..10, export = 11..16, space = 17, struct = 18..23,
    // space = 24, Foo = 25..28, space = 28, {} = 29..31
    assert_eq!(st.name_span.start, 25);
    assert_eq!(st.name_span.end, 28);
}

#[test]
fn span_of_binary_expression_covers_entire_expr() {
    let text = "let x = 1 + 2 + 3";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    // "let x = " = 8 bytes, "1 + 2 + 3" = 9 bytes, so span = 8..17
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 17);
}

#[test]
fn span_of_chained_calls() {
    let text = "let x = a.b()";
    // a.b() starts at byte 8 and ends at byte 13
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 13);

    // Verify it's a MethodCall(a, b, [])
    match &var.spanned_expr.inner {
        AstExpr::MethodCall {
            receiver,
            method,
            method_span,
            args,
        } => {
            assert!(args.is_empty());
            assert_eq!(interner.extract_utf8_str(*method), "b");
            assert_eq!(method_span.start, 10);
            assert_eq!(method_span.end, 11);
            match &receiver.inner {
                AstExpr::Var(id) => {
                    assert_eq!(interner.extract_utf8_str(*id), "a")
                }
                other => panic!("expected Var(a), got {other:?}"),
            }
        }
        other => panic!("expected MethodCall, got {other:?}"),
    }
}

#[test]
fn parse_method_call_on_integer_literal() {
    let text = "let x = 3.thing()";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 17);

    let AstExpr::MethodCall {
        receiver,
        method,
        method_span,
        args,
    } = &var.spanned_expr.inner
    else {
        panic!("expected MethodCall, got {:?}", var.spanned_expr.inner);
    };
    assert!(args.is_empty());
    assert_eq!(interner.extract_utf8_str(*method), "thing");
    assert_eq!(method_span.start, 10);
    assert_eq!(method_span.end, 15);
    assert_eq!(receiver.span.start, 8);
    assert_eq!(receiver.span.end, 9);
    match receiver.inner {
        AstExpr::Integer(id, IntegerNotation::Decimal) => {
            assert_eq!(interner.extract_utf8_str(id), "3");
        }
        ref other => panic!("expected Integer(3), got {other:?}"),
    }
}

#[test]
fn parse_method_call_with_args_and_chaining() {
    let text = "let x = (1 + 2).a(3, 4).b[0].c().d";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(var.spanned_expr.span.start, 8);
    assert_eq!(var.spanned_expr.span.end, 34);

    // Outer: .d
    let AstExpr::MemberAccess(outer_member) = &var.spanned_expr.inner else {
        panic!("expected MemberAccess(d), got {:?}", var.spanned_expr.inner);
    };
    assert_eq!(interner.extract_utf8_str(outer_member.field), "d");

    // .c()
    let AstExpr::MethodCall {
        receiver: c_recv,
        method: c_method,
        method_span: c_span,
        args: c_args,
    } = &outer_member.base.inner
    else {
        panic!("expected MethodCall(c), got {:?}", outer_member.base.inner);
    };
    assert_eq!(interner.extract_utf8_str(*c_method), "c");
    assert_eq!((c_span.start, c_span.end), (29, 30));
    assert!(c_args.is_empty());

    // [0]
    let AstExpr::Index {
        base: idx_base,
        idx_expr,
        ..
    } = &c_recv.inner
    else {
        panic!("expected Index, got {:?}", c_recv.inner);
    };
    assert!(matches!(
        idx_expr.inner,
        AstExpr::Integer(_, IntegerNotation::Decimal)
    ));

    // .b
    let AstExpr::MemberAccess(b_member) = &idx_base.inner else {
        panic!("expected MemberAccess(b), got {:?}", idx_base.inner);
    };
    assert_eq!(interner.extract_utf8_str(b_member.field), "b");

    // .a(3, 4)
    let AstExpr::MethodCall {
        receiver: a_recv,
        method: a_method,
        method_span: a_span,
        args: a_args,
    } = &b_member.base.inner
    else {
        panic!("expected MethodCall(a), got {:?}", b_member.base.inner);
    };
    assert_eq!(interner.extract_utf8_str(*a_method), "a");
    assert_eq!((a_span.start, a_span.end), (16, 17));
    assert_eq!(a_args.len(), 2);

    // (1 + 2)
    assert!(matches!(a_recv.inner, AstExpr::BinaryExpr { .. }));
}

#[test]
fn parse_let_var_escaped_keyword() {
    // Using e# prefix to use a keyword as an identifier
    let text = "let e#let = 42";
    let (ast, interner) = parse_text(text);

    let var = ast.get_var(section_items(&ast, SectionKind::Neutral)[0]);
    assert_eq!(interner.extract_utf8_str(var.name_id), "let");
}

#[test]
fn parse_front_type_escaped_keyword() {
    let text = "front->\n    e#let: i32";
    let (ast, interner) = parse_text(text);

    let td = ast.get_typedef(section_items(&ast, SectionKind::Front)[0]);
    assert_eq!(interner.extract_utf8_str(td.name_id), "let");
}
