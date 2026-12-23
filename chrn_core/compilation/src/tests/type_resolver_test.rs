use super::helpers::*;
use crate::parser::ast::ast_concepts::BinaryOp;
use crate::resolvers::typechecker::{check_val_aligns_with_ty, is_same_ty};
use crate::chrn_compiler::compiler_consts::{
    CORE_BIGFLOAT, CORE_BIGINT, CORE_BOOL, CORE_CHAR, CORE_F64, CORE_I64, CORE_STR, CORE_U64,
    CORE_UNKNOWN,
};
use crate::semantic::arbitraries::{ArbitraryIntKind, int_from_i64};
use crate::semantic::hir::hir_concepts::Type;
use crate::semantic::hir::hir_exprs::{ExprHir, ResolvedExpr};
use crate::semantic::hir::hir_impls::ImplMemberKind;
use crate::semantic::hir::hir_symbols::SymbolKind;
use crate::semantic::values::ValueInfo;
use crate::walk_type_id_deferred;
use chrn_utils::id_types::{FreeExprId, TypeId, ValueId};
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_span::SourceSpan;
use lang::types::builtins::BuiltinType;

const PRIMITIVE_SYMBOL_EXPECTED: &str = "primitive symbol should exist";

fn config_with_numeric_limit(max_numeric_bits: u32) -> ChrnConfig {
    ChrnConfig::builder()
        .add_max_numeric_bits(max_numeric_bits)
        .build()
}

fn assert_numeric_limit_error(
    source: &str,
    max_numeric_bits: u32,
    expected_annotations: &[(u32, u32, &str)],
) {
    let resolution = resolve_single_module_with_config(
        source,
        Stage::Type,
        config_with_numeric_limit(max_numeric_bits),
    );

    assert_eq!(
        resolution.err_count(),
        1,
        "unexpected diagnostics: {:?}",
        resolution.ty
    );
    assert_eq!(resolution.ty.err_count(), 1);
    let diagnostic = &resolution.ty.diags[0];
    assert_eq!(diagnostic.level, DiagnosticLevel::Error);
    assert_eq!(
        diagnostic.core_msg,
        format!("numeric value exceeds the configured {max_numeric_bits}-bit limit")
    );
    assert!(
        diagnostic.help.is_empty(),
        "numeric-limit diagnostics must remain interface-neutral: {:?}",
        diagnostic.help
    );
    assert_eq!(diagnostic.annotations.len(), expected_annotations.len());
    for (annotation, &(start, end, expected_text)) in
        diagnostic.annotations.iter().zip(expected_annotations)
    {
        assert_eq!(annotation.kind, AnnotationKind::Primary);
        assert_eq!(
            annotation.span,
            SourceSpan::new(SourceRegionId::new(0), start, end)
        );
        assert_eq!(
            &source[annotation.span.range_exclusive_usize()],
            expected_text
        );
    }
}

#[test]
fn chrn_config_default_uses_max_numeric_bits_constant() {
    assert_eq!(
        ChrnConfig::default().max_numeric_bits(),
        crate::DEFAULT_MAX_NUMERIC_BITS
    );
}

#[test]
fn binary_registration_keeps_its_inferred_type_while_an_operand_is_pending() {
    let src = "
        let LEFT_SUM = PENDING_LEFT + 1
        let PENDING_LEFT = LEFT_SUM
        let RIGHT_SUM = 1 + PENDING_RIGHT
        let PENDING_RIGHT = RIGHT_SUM
    ";
    let resolution = resolve_single_module(src, Stage::Type);
    let compiler = &resolution.compiler;
    for (sum, pending, expr_src, pending_is_lhs) in [
        ("LEFT_SUM", "PENDING_LEFT", "PENDING_LEFT + 1", true),
        ("RIGHT_SUM", "PENDING_RIGHT", "1 + PENDING_RIGHT", false),
    ] {
        let msg = format!("`{pending}` depends on itself through `{sum}`");
        assert!(
            resolution.ty.diags.iter().any(|diag| diag.core_msg == msg),
            "expected {msg:?}: {:?}",
            resolution.ty
        );
        let (expr, lhs, rhs) = compiler
            .exprs
            .iter()
            .find_map(|expr| {
                let ExprHir::BinaryExpr { lhs, rhs, .. } = expr.expr_hir else {
                    return None;
                };
                let span = expr.meta.expect_user().span;
                (&src[span.range_exclusive_usize()] == expr_src).then_some((expr, lhs, rhs))
            })
            .unwrap_or_else(|| panic!("expected the registered sum for {expr_src}"));
        let (pending_id, known_id) = if pending_is_lhs {
            (lhs, rhs)
        } else {
            (rhs, lhs)
        };
        assert!(
            compiler.check_unknown(compiler.exprs[pending_id].type_id),
            "{sum}"
        );
        assert_eq!(compiler.exprs[known_id].type_id, CORE_I64, "{sum}");
        assert_eq!(expr.type_id, CORE_I64, "{sum}");
        let val_info = &compiler.val_infos[expr.val_info_id];
        assert_eq!(val_info.type_id, CORE_I64, "{sum}");
        assert!(val_info.const_val_id.is_none(), "{sum}");
    }
}

/// Protects the magnitude-bit boundary: 255 needs exactly eight bits, while 256 needs nine.
#[test]
fn type_resolver_enforces_configured_integer_literal_limit() {
    let accepted =
        resolve_single_module_with_config("let X = 255", Stage::Type, config_with_numeric_limit(8))
            .expect_ok();
    assert!(matches!(
        accepted.value_of("X"),
        Value::ArbitraryInt(ArbitraryIntKind::I64(255))
    ));

    assert_numeric_limit_error("let X = 256", 8, &[(8, 11, "256")]);
}

#[test]
fn type_resolver_enforces_numeric_limit_for_unary_results() {
    let accepted = resolve_single_module_with_config(
        "let DIRECT = ~254\nlet FORWARD = ~OPERAND\nlet OPERAND = 254",
        Stage::Type,
        config_with_numeric_limit(8),
    )
    .expect_ok();
    for name in ["DIRECT", "FORWARD"] {
        assert!(
            matches!(
                accepted.value_of(name),
                Value::ArbitraryInt(ArbitraryIntKind::I64(-255))
            ),
            "{name}"
        );
    }

    assert_numeric_limit_error("let X = ~255", 8, &[(9, 12, "255")]);
    assert_numeric_limit_error(
        "let X = ~OPERAND\nlet OPERAND = 255",
        8,
        &[(9, 16, "OPERAND")],
    );
}

/// Protects result checking after arithmetic on individually valid operands.
#[test]
fn type_resolver_rejects_multiplication_result_above_numeric_limit() {
    let accepted = resolve_single_module_with_config(
        "let DIRECT = 15 * 17\nlet FORWARD = LEFT * RIGHT\nlet LEFT = 15\nlet RIGHT = 17",
        Stage::Type,
        config_with_numeric_limit(8),
    )
    .expect_ok();
    for name in ["DIRECT", "FORWARD"] {
        assert!(
            matches!(
                accepted.value_of(name),
                Value::ArbitraryInt(ArbitraryIntKind::I64(255))
            ),
            "{name}"
        );
    }

    assert_numeric_limit_error("let X = 16 * 16", 8, &[(8, 10, "16"), (13, 15, "16")]);
    assert_numeric_limit_error(
        "let X = LEFT * RIGHT\nlet LEFT = 16\nlet RIGHT = 16",
        8,
        &[(8, 12, "LEFT"), (15, 20, "RIGHT")],
    );
}

/// Protects the pre-allocation left-shift bound as well as its exact accepted edge.
#[test]
fn type_resolver_rejects_left_shift_result_above_numeric_limit() {
    let accepted = resolve_single_module_with_config(
        "let X = 1 << 7",
        Stage::Type,
        config_with_numeric_limit(8),
    )
    .expect_ok();
    assert!(matches!(
        accepted.value_of("X"),
        Value::ArbitraryInt(ArbitraryIntKind::I64(128))
    ));

    assert_numeric_limit_error("let X = 1 << 8", 8, &[(8, 9, "1"), (13, 14, "8")]);
}

/// Protects the absolute shift ceiling when the configured numeric limit is higher.
#[test]
fn type_resolver_rejects_shifts_above_absolute_limit() {
    let shift = ArbitraryIntKind::MAX_SHIFT_BITS + 1;
    let shift_text = shift.to_string();
    for op in ["<<", ">>"] {
        let source = format!("let X = 1 {op} {shift_text}");
        let resolution = resolve_single_module_with_config(
            &source,
            Stage::Type,
            config_with_numeric_limit(shift + 1),
        );

        assert_eq!(
            resolution.err_count(),
            1,
            "unexpected diagnostics for `{op}`: {:?}",
            resolution.ty
        );
        assert_eq!(resolution.ty.err_count(), 1);
        let diagnostic = &resolution.ty.diags[0];
        assert_eq!(diagnostic.level, DiagnosticLevel::Error);
        assert_eq!(diagnostic.core_msg, "shift amount is out of range");
        assert!(diagnostic.help.is_empty());
        assert_eq!(diagnostic.annotations.len(), 2);
        assert!(
            diagnostic
                .annotations
                .iter()
                .all(|annotation| annotation.kind == AnnotationKind::Primary)
        );
        let annotated_text = diagnostic
            .annotations
            .iter()
            .map(|annotation| &source[annotation.span.range_exclusive_usize()])
            .collect::<Vec<_>>();
        assert_eq!(annotated_text, ["1", shift_text.as_str()]);
    }
}

/// Protects both the fixed `f64` representation boundary and arbitrary exponent accounting.
#[test]
fn type_resolver_enforces_numeric_limit_for_float_literals() {
    let accepted = resolve_single_module_with_config(
        "let X = 1.5",
        Stage::Type,
        config_with_numeric_limit(64),
    )
    .expect_ok();
    assert!(matches!(
        accepted.value_of("X"),
        Value::ArbitraryFloat(ArbitraryFloatKind::F64(value)) if value == 1.5
    ));

    assert_numeric_limit_error("let X = 1.5", 63, &[(8, 11, "1.5")]);
    assert_numeric_limit_error("let X = 1e1000", 64, &[(8, 14, "1e1000")]);
    assert_numeric_limit_error("let X = 1e-1000", 64, &[(8, 15, "1e-1000")]);

    let accepted_zero = resolve_single_module_with_config(
        "let decimal_overflow = 0e-1000000000000000000000",
        Stage::Type,
        config_with_numeric_limit(64),
    )
    .expect_ok();
    assert!(matches!(
        accepted_zero.value_of("decimal_overflow"),
        Value::ArbitraryFloat(ArbitraryFloatKind::F64(value)) if value.to_bits() == 0.0_f64.to_bits()
    ));
    for literal in ["1e1000000000000000000000", "1e-1000000000000000000000"] {
        let source = format!("let X = {literal}");
        assert_numeric_limit_error(&source, 64, &[(8, source.len() as u32, literal)]);
    }
    for literal in [
        format!("1.1e{}", isize::MIN),
        format!("0.1e{}", isize::MIN),
        format!("1.10e{}", isize::MIN + 1),
    ] {
        let source = format!("let X = {literal}");
        assert_numeric_limit_error(&source, 256, &[(8, source.len() as u32, &literal)]);
    }
}

/// Protects float binary operation overflow and subsequent numeric limit enforcement.
#[test]
fn type_resolver_enforces_numeric_limit_for_float_operations() {
    assert_numeric_limit_error(
        "let X = 1e308 * 2.0",
        128,
        &[(8, 13, "1e308"), (16, 19, "2.0")],
    );

    assert_numeric_limit_error(
        "let X = 1e308 * 2.0",
        u32::MAX,
        &[(8, 13, "1e308"), (16, 19, "2.0")],
    );
}

/// Protects numeric-limit validation of the IEEE NaN produced by float remainder by zero.
#[test]
fn type_resolver_enforces_numeric_limit_for_float_remainder_by_zero() {
    assert_numeric_limit_error("let X = 5.5 % 0.0", 64, &[(8, 11, "5.5"), (14, 17, "0.0")]);
}

#[test]
fn type_resolver_simple_test() {
    let wrong = "
            front->
                primitive: i32
                undeclared_type: Thing
            ";

    let resolution = resolve_single_module(wrong, Stage::Type);
    let res = &resolution.ty;
    let compiler = &resolution.compiler;
    let interner = &resolution.interner;

    let err = &res.diags;
    assert_eq!(
        err.len(),
        1,
        "Expected exactly one diagnostic for undeclared type"
    );
    assert_eq!(err[0].level, DiagnosticLevel::Error);
    assert!(
        err[0].core_msg.contains("Thing"),
        "Error should mention 'Thing': {}",
        err[0].core_msg
    );

    // The undeclared type's typedef inner type should remain unknown
    let undeclared_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "undeclared_type")
        .expect("undeclared_type symbol should exist");
    let undeclared_type_id = match &undeclared_sym.kind {
        SymbolKind::Type(type_id) => *type_id,
        other => panic!("undeclared_type symbol should be Type, got {:?}", other),
    };
    let undeclared_ty = &compiler.types[undeclared_type_id].ty;
    match undeclared_ty {
        Type::TypeDef(type_def) => {
            assert_eq!(
                type_def.type_id, CORE_UNKNOWN,
                "undeclared_type should resolve to unknown"
            );
        }
        other => panic!("Expected undeclared_type to be a TypeDef, got {:?}", other),
    }

    // primitive should still resolve correctly despite the error
    let primitive_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "primitive")
        .expect(PRIMITIVE_SYMBOL_EXPECTED);
    let primitive_type_id = match &primitive_sym.kind {
        SymbolKind::Type(type_id) => *type_id,
        other => panic!("primitive symbol should be Type, got {:?}", other),
    };
    let primitive_ty = &compiler.types[primitive_type_id].ty;
    match primitive_ty {
        Type::TypeDef(type_def) => {
            assert!(
                !compiler.check_unknown(type_def.type_id),
                "primitive should resolve to a known type, not unknown"
            );
        }
        other => panic!("Expected primitive to be a TypeDef, got {:?}", other),
    }

    let correct = "
            front->
                primitive: i32
                declared_type: Thing
            nest->
                struct Thing {}
            ";

    let resolution = resolve_single_module(correct, Stage::Type);
    let res = &resolution.ty;
    let compiler = &resolution.compiler;
    let interner = &resolution.interner;
    dbg!(&res);

    assert!(res.err_count() == 0, "Type resolution should succeed");

    // Verify Thing is a struct with no fields
    let thing_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "Thing")
        .expect("Thing symbol should exist");
    let thing_type_id = match &thing_sym.kind {
        SymbolKind::Type(type_id) => *type_id,
        other => panic!("Thing symbol should be Type, got {:?}", other),
    };
    let thing_type = &compiler.types[thing_type_id].ty;
    let thing_fields = match thing_type {
        Type::Struct(struct_def) => &struct_def.fields,
        other => panic!("Expected Thing to be a struct, got {:?}", other),
    };
    assert!(
        thing_fields.is_empty(),
        "Thing struct should have no fields"
    );

    // Verify primitive typedef resolves to a known type (i32)
    let primitive_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "primitive")
        .expect(PRIMITIVE_SYMBOL_EXPECTED);
    let primitive_type_id = match &primitive_sym.kind {
        SymbolKind::Type(type_id) => *type_id,
        other => panic!("primitive symbol should be Type, got {:?}", other),
    };
    let primitive_ty = &compiler.types[primitive_type_id].ty;
    match primitive_ty {
        Type::TypeDef(type_def) => {
            assert!(
                !compiler.check_unknown(type_def.type_id),
                "primitive should resolve to a known type"
            );
        }
        other => panic!("Expected primitive to be a TypeDef, got {:?}", other),
    }

    // Verify declared_type typedef resolves to Thing's struct type
    let declared_type_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "declared_type")
        .expect("declared_type symbol should exist");
    let declared_type_id = match &declared_type_sym.kind {
        SymbolKind::Type(type_id) => *type_id,
        other => panic!("declared_type symbol should be Type, got {:?}", other),
    };
    let declared_ty = &compiler.types[declared_type_id].ty;
    match declared_ty {
        Type::TypeDef(type_def) => {
            assert_eq!(
                type_def.type_id, thing_type_id,
                "declared_type should resolve to Thing struct type"
            );
        }
        other => panic!("Expected declared_type to be a TypeDef, got {:?}", other),
    }
}

#[test]
fn type_resolver_complex_test() {
    let text = "
            let CONSTANT = 4
            ";

    let resolution = resolve_single_module(text, Stage::Type);
    let summary = &resolution.ty;
    let compiler = &resolution.compiler;
    let interner = &resolution.interner;
    assert!(summary.err_count() == 0, "Type resolution failed");

    let constant_sym = compiler
        .syms
        .iter()
        .find(|s| interner.extract_utf8_str(s.name_id) == "CONSTANT")
        .expect("CONSTANT symbol should exist");
    let var_id = match &constant_sym.kind {
        SymbolKind::Variable(var_id) => *var_id,
        other => panic!("CONSTANT symbol should be Variable, got {:?}", other),
    };
    let var_def = &compiler.vars[var_id];
    let val_info_id = match &var_def.state {
        VariableState::ValueInfo(val_info_id) => *val_info_id,
        other => panic!("CONSTANT should be Known, got {:?}", other),
    };
    let val_info = &compiler.val_infos[val_info_id];
    assert_eq!(val_info.type_id, CORE_I64, "CONSTANT should have i64 type");
    assert!(
        matches!(
            val_info.const_val_id.map(|id| &compiler.vals[id]),
            Some(Value::ArbitraryInt(ArbitraryIntKind::I64(4)))
        ),
        "CONSTANT should have const value Some(I64(4)), got {:?}",
        val_info.const_val_id
    );
}

#[test]
fn type_resolver_string_concat_basic_test() {
    let (compiler, interner) = compile_and_resolve_single_module("let X = \"Hello\" + \" World\"");

    let val = value_of(&compiler, &interner, "X");
    match &val {
        Value::InternedStr(id) => {
            assert_eq!(
                interner.extract_utf8_str(*id),
                "Hello World",
                "String concat should produce exact value"
            );
        }
        other => panic!("Expected InternedStr, got {:?}", other),
    }
}

#[test]
fn type_resolver_string_concat_type_test() {
    let (compiler, interner) = compile_and_resolve_single_module("let X = \"Hello\" + \" World\"");

    let name_id = interner
        .get_interned_id_from_str("X")
        .expect("'X' should be interned");
    let var_def = find_user_var(&compiler, name_id);
    let val_info_id = match &var_def.state {
        VariableState::ValueInfo(val_info_id) => *val_info_id,
        other => panic!("'X' should be Known, got {:?}", other),
    };
    let val_info = &compiler.val_infos[val_info_id];

    assert_eq!(
        val_info.type_id, CORE_STR,
        "String concat result should have str type"
    );
}

/// Proves that non-decimal integer literals (hexadecimal, binary, octal) resolve to
/// their corresponding integer values and types.
#[test]
fn type_resolver_non_decimal_integers_parse_to_values() {
    let (compiler, interner) = compile_and_resolve_single_module(
        "
        let HEX = 0xff
        let HEX_UPPER = 0xFF
        let HEX_SEP = 0xff_ff
        let BIN = 0b1010
        let OCT = 0o77
        ",
    );

    let hex = value_of(&compiler, &interner, "HEX");
    assert!(
        matches!(hex, Value::ArbitraryInt(ArbitraryIntKind::I64(255))),
        "HEX should be I64(255), got {hex:?}"
    );

    let hex_upper = value_of(&compiler, &interner, "HEX_UPPER");
    assert!(
        matches!(hex_upper, Value::ArbitraryInt(ArbitraryIntKind::I64(255))),
        "HEX_UPPER should be I64(255), got {hex_upper:?}"
    );

    let hex_sep = value_of(&compiler, &interner, "HEX_SEP");
    assert!(
        matches!(hex_sep, Value::ArbitraryInt(ArbitraryIntKind::I64(65_535))),
        "HEX_SEP should be I64(65535), got {hex_sep:?}"
    );

    let bin = value_of(&compiler, &interner, "BIN");
    assert!(
        matches!(bin, Value::ArbitraryInt(ArbitraryIntKind::I64(10))),
        "BIN should be I64(10), got {bin:?}"
    );

    let oct = value_of(&compiler, &interner, "OCT");
    assert!(
        matches!(oct, Value::ArbitraryInt(ArbitraryIntKind::I64(63))),
        "OCT should be I64(63), got {oct:?}"
    );
}

/// Invalid radix digits must never panic the type resolver.
///
/// Proves that scripts containing radix literals with invalid digits (such as `0b102`,
/// `0b2`, `0o89`, `0o8`) complete through type resolution cleanly without panicking,
/// regardless of diagnostic emission.
#[test]
fn type_resolver_invalid_radix_digits_do_not_panic() {
    for text in [
        "let X = 0b102",
        "let X = 0b2",
        "let X = 0o89",
        "let X = 0o8",
    ] {
        // Completing the pipeline without panicking proves resilience against malformed radix inputs.
        let _ = resolve_single_module(text, Stage::Type);
    }
}

/// Float literals overflowing `f64` keep their magnitude as `BigFloat`
/// instead of collapsing to `inf`.
///
/// Proves that float literals exceeding `f64` representation range (such as `1e1000`)
/// resolve to finite `ArbitraryFloatKind::BigFloat` values preserving their full
/// magnitude and precision.
#[test]
fn type_resolver_overflowing_float_literal_becomes_bigfloat() {
    let res = resolve_single_module_with_config(
        "let X = 1e1000",
        Stage::Type,
        config_with_numeric_limit(4096),
    )
    .expect_ok();
    match res.value_of("X") {
        Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(v)) => {
            assert!(
                !v.repr().is_infinite(),
                "overflowing literal must stay finite, got {v}"
            );
            let rendered = format!("{v}");
            assert_eq!(
                rendered.len(),
                1001,
                "expected `1` followed by 1000 zeros, got {rendered}"
            );
            assert!(
                rendered.starts_with('1'),
                "expected magnitude 1e1000, got {rendered}"
            );
        }
        other => panic!("expected BigFloat for `1e1000`, got {other:?}"),
    }
}

#[test]
fn type_resolver_literal_types_match_arbitrary_type_id() {
    let res = resolve_single_module_with_config(
        "
        let A = 42
        let B = 9223372036854775808
        let C = 18446744073709551616
        let D = 3.14
        let E = 1e1000
        ",
        Stage::Type,
        config_with_numeric_limit(4096),
    )
    .expect_ok();

    let get_type = |name: &str| -> TypeId {
        let name_id = res.interner.get_interned_id_from_str(name).unwrap();
        let var_def = find_user_var(&res.compiler, name_id);
        match &var_def.state {
            VariableState::ValueInfo(val_info_id) => res.compiler.val_infos[*val_info_id].type_id,
            _ => panic!("unexpected var state"),
        }
    };

    assert_eq!(get_type("A"), CORE_I64);
    assert_eq!(get_type("B"), CORE_U64);
    assert_eq!(get_type("C"), CORE_BIGINT);
    assert_eq!(get_type("D"), CORE_F64);
    assert_eq!(get_type("E"), CORE_BIGFLOAT);
}

fn root_option_expr_and_value<'a>(
    resolution: &'a Resolution,
    option_name: &str,
) -> (&'a ResolvedExpr, &'a ValueInfo) {
    let option = resolution
        .compiler
        .impl_membs
        .iter()
        .find_map(|member| match member {
            ImplMemberKind::OptAssignmentRoot(option)
                if resolution.interner.extract_utf8_str(option.name_id) == option_name =>
            {
                Some(option)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("root option `{option_name}` should exist"));
    let array_expr = &resolution.compiler.exprs[option.expr_id];
    (
        array_expr,
        &resolution.compiler.val_infos[array_expr.val_info_id],
    )
}

fn assert_i64_array(
    compiler: &ChrnCompiler,
    option_name: &str,
    value: &ValueInfo,
    expected: &[i64],
) {
    let Some(Value::List(values)) = value.const_val_id.map(|id| &compiler.vals[id]) else {
        panic!(
            "option `{option_name}` should hold a constant array, got {:?}",
            value.const_val_id
        );
    };
    assert_eq!(values.len(), expected.len());
    for (value, expected) in values.iter().zip(expected) {
        let val_id = compiler.val_infos[*value].const_val_id.unwrap();
        let value = &compiler.vals[val_id];
        assert!(
            matches!(value, Value::ArbitraryInt(found) if *found == int_from_i64(*expected)),
            "expected i64 value {expected}, got {value:?}"
        );
    }
}

fn concrete_type(resolution: &Resolution, mut type_id: TypeId) -> TypeId {
    walk_type_id_deferred!(&resolution.compiler.types, type_id).inner
}

#[test]
fn type_resolver_evaluates_call_with_two_forward_arguments() {
    let resolution =
        resolve_single_module("f := add(a, b)\na := 6\nb := 4", Stage::Type).expect_ok();

    let val = resolution.value_of("f");
    assert!(
        matches!(&val, Value::ArbitraryInt(found) if *found == int_from_i64(10)),
        "f should resolve to 10, got {val:?}"
    );
}

#[test]
fn free_exprs_resolve_calls_and_non_call_expressions() {
    let source = "static_assert(offset == 2)\nlet offset = 2\noffset + 1";
    let (compiler, _) = compile_and_resolve_single_module(source);
    assert_eq!(compiler.free_exprs.len(), 2);

    let call = &compiler.free_exprs[FreeExprId::new(0)].sp_expr_id_opt;
    assert_eq!(
        &source[call.span.range_exclusive_usize()],
        "static_assert(offset == 2)"
    );
    let call_expr = &compiler.exprs[call.inner.expect("free call should resolve")];
    assert_eq!(call_expr.meta.expect_user().span, call.span);
    assert!(matches!(call_expr.expr_hir, ExprHir::Call { .. }));
    assert_eq!(call_expr.type_id, CORE_BOOL);
    let call_value = call_expr
        .const_val_id(&compiler)
        .expect("static_assert should evaluate");
    assert!(matches!(compiler.vals[call_value], Value::Bool(true)));

    let sum = &compiler.free_exprs[FreeExprId::new(1)].sp_expr_id_opt;
    assert_eq!(&source[sum.span.range_exclusive_usize()], "offset + 1");
    let sum_expr = &compiler.exprs[sum.inner.expect("free addition should resolve")];
    assert_eq!(sum_expr.meta.expect_user().span, sum.span);
    let sum_value = sum_expr
        .const_val_id(&compiler)
        .expect("addition should evaluate");
    assert!(matches!(
        &compiler.vals[sum_value],
        Value::ArbitraryInt(value) if *value == int_from_i64(3)
    ));
}

#[test]
fn free_expr_reports_failed_static_assert_and_resolves_the_next_expression() {
    let source = "static_assert(2 == 3)\nstatic_assert(true)";
    let resolution = resolve_single_module(source, Stage::Constraint);
    assert_eq!(resolution.err_count(), 1, "{:?}", resolution.ty);
    assert_eq!(resolution.ty.diags.len(), 1);
    let diag = &resolution.ty.diags[0];
    assert_eq!(diag.level, DiagnosticLevel::Error);
    assert_eq!(diag.core_msg, "assertion failed");
    assert_eq!(diag.annotations.len(), 1);
    let annotation = &diag.annotations[0];
    assert_eq!(annotation.kind, AnnotationKind::Primary);
    assert_eq!(&source[annotation.span.range_exclusive_usize()], "2 == 3");

    let compiler = &resolution.compiler;
    assert_eq!(compiler.free_exprs.len(), 2);
    let failed_call = &compiler.free_exprs[FreeExprId::new(0)].sp_expr_id_opt;
    assert!(failed_call.inner.is_none());
    let next_call = &compiler.free_exprs[FreeExprId::new(1)].sp_expr_id_opt;
    assert_eq!(
        &source[next_call.span.range_exclusive_usize()],
        "static_assert(true)"
    );
    let next_expr_id = next_call
        .inner
        .expect("next free expression should resolve");
    let next_expr = &compiler.exprs[next_expr_id];
    let next_value = next_expr
        .const_val_id(compiler)
        .expect("next static_assert should evaluate");
    assert!(matches!(compiler.vals[next_value], Value::Bool(true)));
}

#[test]
fn assert_evaluates_constant_conditions_like_static_assert() {
    let source = "let checked = core::funcs::assert(true)\nassert(2 == 3)";
    let resolution = resolve_single_module(source, Stage::Type);
    assert_eq!(resolution.err_count(), 1, "{:?}", resolution.ty);
    assert!(matches!(resolution.value_of("checked"), Value::Bool(true)));

    assert_eq!(resolution.ty.diags.len(), 1);
    let diag = &resolution.ty.diags[0];
    assert_eq!(diag.level, DiagnosticLevel::Error);
    assert_eq!(diag.core_msg, "assertion failed");
    assert_eq!(diag.annotations.len(), 1);
    let annotation = &diag.annotations[0];
    assert_eq!(annotation.kind, AnnotationKind::Primary);
    assert_eq!(&source[annotation.span.range_exclusive_usize()], "2 == 3");
}

#[test]
fn free_expr_reports_static_assert_failure_after_forward_reference_resolves() {
    let source = "let is_ready = offset == 2\nstatic_assert(is_ready)\nlet offset = 3";
    let resolution = resolve_single_module(source, Stage::Type);
    assert_eq!(resolution.err_count(), 1, "{:?}", resolution.ty);
    let diag = &resolution.ty.diags[0];
    assert_eq!(diag.level, DiagnosticLevel::Error);
    assert_eq!(diag.core_msg, "assertion failed");
    assert_eq!(diag.annotations.len(), 1);
    let annotation = &diag.annotations[0];
    assert_eq!(annotation.kind, AnnotationKind::Primary);
    let arg_start = source.rfind("is_ready").unwrap();
    assert_eq!(
        annotation.span.range_exclusive_usize(),
        arg_start..arg_start + "is_ready".len()
    );
}

#[test]
fn type_resolver_evaluates_abs_and_reuses_unchanged_values() {
    let resolution = resolve_single_module_with_config(
        "POS := 8
         UNSIGNED := 9223372036854775808
         ZERO := 0.0
         POS_ABS := abs(POS)
         UNSIGNED_ABS := abs(UNSIGNED)
         ZERO_ABS := abs(ZERO)
         MIN_ABS := abs(-9223372036854775808)
         BIG_INT_ABS := abs(-18446744073709551616)
         FLOAT_ABS := core::math::abs(-2.5)
         NEG_ZERO_ABS := abs(-0.0)
         BIG_FLOAT_ABS := abs(-1e400)
         BIG_INT := 18446744073709551616
         FLOAT := 2.5
         BIG_FLOAT := 1e400",
        Stage::Type,
        config_with_numeric_limit(2048),
    )
    .expect_ok();

    let value_id = |name: &str| {
        let name_id = resolution.interner.get_interned_id_from_str(name).unwrap();
        let var_def = find_user_var(&resolution.compiler, name_id);
        let VariableState::ValueInfo(val_info_id) = var_def.state else {
            panic!("{name} should resolve to a known value");
        };
        resolution.compiler.val_infos[val_info_id].const_val_id.unwrap()
    };
    for (call, arg) in [
        ("POS_ABS", "POS"),
        ("UNSIGNED_ABS", "UNSIGNED"),
        ("ZERO_ABS", "ZERO"),
    ] {
        assert_eq!(value_id(call), value_id(arg), "{call} should reuse {arg}");
    }
    for (call, expected) in [
        ("MIN_ABS", "UNSIGNED"),
        ("BIG_INT_ABS", "BIG_INT"),
        ("FLOAT_ABS", "FLOAT"),
        ("NEG_ZERO_ABS", "ZERO"),
    ] {
        let val = resolution.value_of(call);
        assert!(
            values_eq(&val, &resolution.value_of(expected)),
            "{call} should equal {expected}, got {val:?}"
        );
    }
    let val = resolution.value_of("BIG_FLOAT_ABS");
    let expected = resolution.value_of("BIG_FLOAT");
    assert!(matches!(
        (&val, &expected),
        (
            Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(val)),
            Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(expected)),
        ) if val == expected
    ), "BIG_FLOAT_ABS should equal BIG_FLOAT, got {val:?}");
}

#[test]
fn type_resolver_rejects_log_arguments_outside_their_bounds() {
    let cases = [
        (
            "BASE := log(1.0, 2.0)\nARG := log(2.0, 0.0)",
            "float",
            ["1.0", "0.0"],
        ),
        (
            "BASE := ilog(1, 1)\nARG := ilog(2, 0)",
            "integer",
            ["1", "0"],
        ),
    ];
    for (src, arg_kind, args) in cases {
        let resolution = resolve_single_module(src, Stage::Type);
        assert_eq!(resolution.ty.err_count(), 2, "{:?}", resolution.ty);

        for (diag, arg) in resolution.ty.diags.iter().zip(args) {
            assert_eq!(
                diag.core_msg,
                format!("{arg_kind} argument is outside the allowed range")
            );
            assert_eq!(diag.annotations.len(), 1);
            let span = diag.annotations[0].span.range_exclusive_usize();
            assert_eq!(&src[span], arg);
        }
    }
}

#[test]
fn type_resolver_evaluates_immediate_and_pending_indexes() {
    let resolution = resolve_single_module(
        "let DIRECT = [[10, 11], [20, 21]][0][1]
         let SCALAR = \"aé𐍈\"[1]
         let CHAINED = MATRIX[ROW][0] + 2
         let DEFERRED_SCALAR = WORD[OFFSET]
         let ROW = 1
         let MATRIX = [[30, 31], [40, 41]]
         let WORD = \"aé𐍈\"
         let OFFSET = 2",
        Stage::Type,
    )
    .expect_ok();

    for (name, expected) in [("DIRECT", 11), ("CHAINED", 42)] {
        let val = resolution.value_of(name);
        assert!(
            matches!(&val, Value::ArbitraryInt(found) if *found == int_from_i64(expected)),
            "{name} should resolve to {expected}, got {val:?}"
        );
    }
    for (name, expected) in [("SCALAR", 'é'), ("DEFERRED_SCALAR", '𐍈')] {
        let val = resolution.value_of(name);
        assert!(
            matches!(val, Value::Char(found) if found == expected),
            "{name} should resolve to {expected:?}, got {val:?}"
        );

        let name_id = resolution.interner.get_interned_id_from_str(name).unwrap();
        let variable = find_user_var(&resolution.compiler, name_id);
        let VariableState::ValueInfo(val_info_id) = variable.state else {
            panic!("{name} should resolve to a known value");
        };
        let val_info = &resolution.compiler.val_infos[val_info_id];
        assert_eq!(
            concrete_type(&resolution, val_info.type_id),
            CORE_CHAR,
            "{name} should have type char"
        );
    }
}

#[test]
fn type_resolver_reports_index_errors_on_the_responsible_operand() {
    let negative_index_msg = format!(
        "index `-1` is not in supported index range of 0 to {}",
        usize::MAX
    );
    let oversized_index_msg = format!(
        "index `18446744073709551616` is not in supported index range of 0 to {}",
        usize::MAX
    );
    for (src, msg, operand, base_opt) in [
        (
            "let BAD = true[0]",
            "type `bool` cannot be indexed",
            "true",
            None,
        ),
        (
            "let BAD = \"chrn\" [ 2 ][0]",
            "type `char` cannot be indexed",
            "[ 2 ]",
            None,
        ),
        (
            "let BAD = WORD[2][0]\nlet WORD = \"chrn\"",
            "type `char` cannot be indexed",
            "[2]",
            None,
        ),
        (
            "let BAD = [1][false]",
            "index must be an integer, found `bool`",
            "false",
            None,
        ),
        ("let BAD = [1][-1]", negative_index_msg.as_str(), "-1", None),
        (
            "let BAD = [1][1]",
            "index `1` is out of bounds for length `1`",
            "1",
            Some("[1]"),
        ),
        (
            "let BAD = [[1]][0][2]",
            "index `2` is out of bounds for length `1`",
            "2",
            Some("[[1]][0]"),
        ),
        (
            "let BAD = [1][18446744073709551616]",
            oversized_index_msg.as_str(),
            "18446744073709551616",
            None,
        ),
        (
            "let BAD = \"é\"[OFFSET]\nlet OFFSET = 1",
            "index `1` is out of bounds for length `1`",
            "OFFSET",
            Some("\"é\""),
        ),
        (
            "let BAD = BASE[OFFSET]\nlet BASE = true\nlet OFFSET = 0",
            "type `bool` cannot be indexed",
            "BASE",
            None,
        ),
        (
            "alias Bad(x: i16) = [[x][1] == 0]",
            "index `1` is out of bounds for length `1`",
            "1",
            Some("[x]"),
        ),
    ] {
        let resolution = resolve_single_module(src, Stage::Type);
        assert_eq!(resolution.err_count(), 1, "{src}\n{:?}", resolution.ty);
        assert_eq!(resolution.ty.err_count(), 1, "{src}");
        let diag = &resolution.ty.diags[0];
        assert_eq!(diag.level, DiagnosticLevel::Error, "{src}");
        assert_eq!(diag.core_msg, msg, "{src}");
        if msg.ends_with("cannot be indexed") {
            assert_eq!(
                diag.help,
                ["only types `List` and `str` can be indexed"],
                "{src}"
            );
        }
        let primary: Vec<_> = diag
            .annotations
            .iter()
            .filter(|annotation| annotation.kind == AnnotationKind::Primary)
            .collect();
        assert_eq!(primary.len(), 1, "{src}");
        let index_line = src.lines().next().unwrap();
        let start = index_line.rfind(operand).unwrap();
        let end = start + operand.len();
        assert_eq!(primary[0].span.range_exclusive_usize(), start..end, "{src}");
        let secondary: Vec<_> = diag
            .annotations
            .iter()
            .filter(|annotation| annotation.kind == AnnotationKind::Secondary)
            .collect();
        assert_eq!(secondary.len(), usize::from(base_opt.is_some()), "{src}");
        if let Some(base) = base_opt {
            let start = index_line.find(base).unwrap();
            let end = start + base.len();
            assert_eq!(
                secondary[0].span.range_exclusive_usize(),
                start..end,
                "{src}"
            );
        }
    }
}

enum ExpectedArrayValue {
    List(Vec<ExpectedArrayValue>),
    Int(i64),
}

fn assert_nested_array_value(
    compiler: &ChrnCompiler,
    found: ValueId,
    expected: &ExpectedArrayValue,
) {
    match (&compiler.vals[found], expected) {
        (Value::List(found), ExpectedArrayValue::List(expected)) => {
            assert_eq!(found.len(), expected.len());
            for (found, expected) in found.iter().zip(expected) {
                let val_id = compiler.val_infos[*found].const_val_id.unwrap();
                assert_nested_array_value(compiler, val_id, expected);
            }
        }
        (Value::ArbitraryInt(found), ExpectedArrayValue::Int(expected)) => {
            assert_eq!(*found, int_from_i64(*expected));
        }
        (found, _) => panic!("unexpected nested array value {found:?}"),
    }
}

fn assert_list_i64_type(resolution: &Resolution, mut type_id: TypeId, depth: usize) {
    for layer in 0..depth {
        type_id = concrete_type(resolution, type_id);
        let Type::BuiltinTypeInfo(info) = &resolution.compiler.types[type_id].ty else {
            panic!(
                "expected List at layer {layer}, got {:?}",
                resolution.compiler.types[type_id].ty
            );
        };
        let BuiltinType::List(inner) = info.ty else {
            panic!("expected List at layer {layer}, got {:?}", info.ty);
        };
        type_id = inner;
    }
    assert_eq!(concrete_type(resolution, type_id), CORE_I64);
}

#[test]
fn standing_expr_resolves_pending_symbol_in_root_option() {
    let resolution = resolve_single_module(
        "
            let PENDING = SOURCE
            let SOURCE = 4
            nest->
                struct Settings {}
            complex->
                Settings { values = [PENDING] }
        ",
        Stage::Type,
    )
    .expect_ok();

    let (expr, value) = root_option_expr_and_value(&resolution, "values");
    assert_list_i64_type(&resolution, expr.type_id, 1);
    assert_list_i64_type(&resolution, value.type_id, 1);
    assert_i64_array(&resolution.compiler, "values", value, &[4]);
}

#[test]
fn standing_expr_repairs_each_dependent_expression_tree() {
    let resolution = resolve_single_module(
        "
            let PENDING = SOURCE
            let SOURCE = 4
            nest->
                struct Settings {}
            complex->
                Settings {
                    direct = [PENDING]
                    computed = [1, PENDING + 2]
                }
        ",
        Stage::Type,
    )
    .expect_ok();

    let (direct_expr, direct_value) = root_option_expr_and_value(&resolution, "direct");
    assert_list_i64_type(&resolution, direct_expr.type_id, 1);
    assert_list_i64_type(&resolution, direct_value.type_id, 1);
    assert_i64_array(&resolution.compiler, "direct", direct_value, &[4]);

    let (computed_expr, computed_value) = root_option_expr_and_value(&resolution, "computed");
    assert_list_i64_type(&resolution, computed_expr.type_id, 1);
    assert_list_i64_type(&resolution, computed_value.type_id, 1);
    assert_i64_array(&resolution.compiler, "computed", computed_value, &[1, 6]);
}

#[test]
fn standing_expr_updates_resolved_value_type() {
    let resolution = resolve_single_module(
        "
            let PENDING = SOURCE
            let SOURCE = 4
            nest->
                struct Settings {}
            complex->
                Settings { values = [PENDING] }
        ",
        Stage::Type,
    )
    .expect_ok();

    let (expr, value) = root_option_expr_and_value(&resolution, "values");
    assert_list_i64_type(&resolution, expr.type_id, 1);
    assert_list_i64_type(&resolution, value.type_id, 1);
}

#[test]
fn standing_expr_preserves_nested_pending_array_layers() {
    let resolution = resolve_single_module(
        "let PENDING = SOURCE
         let SOURCE = 4
         nest-> struct Settings {}
         complex-> Settings { values = [[[PENDING]]] }",
        Stage::Type,
    )
    .expect_ok();

    let (expr, value) = root_option_expr_and_value(&resolution, "values");
    assert_list_i64_type(&resolution, expr.type_id, 3);
    assert_list_i64_type(&resolution, value.type_id, 3);
    let expected = ExpectedArrayValue::List(vec![ExpectedArrayValue::List(vec![
        ExpectedArrayValue::List(vec![ExpectedArrayValue::Int(4)]),
    ])]);
    assert_nested_array_value(&resolution.compiler, value.const_val_id.unwrap(), &expected);
}

#[test]
fn standing_expr_accepts_separately_allocated_matching_nested_lists() {
    let resolution = resolve_single_module(
        "let PENDING = SOURCE
         let SOURCE = 4
         nest-> struct Settings {}
         complex-> Settings { values = [[PENDING], [1]] }",
        Stage::Type,
    )
    .expect_ok();

    let (expr, value) = root_option_expr_and_value(&resolution, "values");
    assert_list_i64_type(&resolution, expr.type_id, 2);
    assert_list_i64_type(&resolution, value.type_id, 2);
    let expected = ExpectedArrayValue::List(vec![
        ExpectedArrayValue::List(vec![ExpectedArrayValue::Int(4)]),
        ExpectedArrayValue::List(vec![ExpectedArrayValue::Int(1)]),
    ]);
    assert_nested_array_value(&resolution.compiler, value.const_val_id.unwrap(), &expected);
}

#[test]
fn nested_array_constants_share_values_through_direct_and_forward_references() {
    let resolution = resolve_single_module(
        "let FORWARD = SOURCE
         let PENDING_ARRAY = [FORWARD, FORWARD]
         let SOURCE = [[4, 7]]
         let DIRECT = SOURCE
         let DIRECT_ARRAY = [DIRECT, SOURCE]",
        Stage::Type,
    )
    .expect_ok();
    let compiler = &resolution.compiler;
    let value_id = |name: &str| {
        let name_id = resolution.interner.get_interned_id_from_str(name).unwrap();
        let variable = find_user_var(compiler, name_id);
        let VariableState::ValueInfo(info_id) = variable.state else {
            panic!("{name} should resolve to a known value");
        };
        compiler.val_infos[info_id].const_val_id.unwrap()
    };

    let source_id = value_id("SOURCE");
    assert_eq!(
        value_id("FORWARD"),
        source_id,
        "forward reference copied the array"
    );
    assert_eq!(
        value_id("DIRECT"),
        source_id,
        "direct reference copied the array"
    );
    for name in ["PENDING_ARRAY", "DIRECT_ARRAY"] {
        let Value::List(elements) = &compiler.vals[value_id(name)] else {
            panic!("{name} should hold a constant array");
        };
        assert_eq!(
            elements
                .iter()
                .map(|id| compiler.val_infos[*id].const_val_id.unwrap())
                .collect::<Vec<_>>(),
            [source_id, source_id],
            "{name} copied nested elements"
        );
    }
    let expected = ExpectedArrayValue::List(vec![ExpectedArrayValue::List(vec![
        ExpectedArrayValue::Int(4),
        ExpectedArrayValue::Int(7),
    ])]);
    assert_nested_array_value(compiler, source_id, &expected);
}

#[test]
fn standing_expr_waits_for_each_pending_array_element() {
    let resolution = resolve_single_module(
        "let FIRST = SOURCE
         let SECOND = LATER
         let SOURCE = 4
         let LATER = 7
         nest-> struct Settings {}
         complex-> Settings { values = [FIRST, SECOND] }",
        Stage::Type,
    )
    .expect_ok();

    let (expr, value) = root_option_expr_and_value(&resolution, "values");
    assert_list_i64_type(&resolution, expr.type_id, 1);
    assert_list_i64_type(&resolution, value.type_id, 1);
    assert_i64_array(&resolution.compiler, "values", value, &[4, 7]);
}

#[test]
fn standing_expr_rejects_nested_list_and_scalar_mismatch() {
    let source = "let PENDING = SOURCE
                  let SOURCE = 4
                  nest-> struct Settings {}
                  complex-> Settings { values = [[PENDING], 1] }";
    let resolution = resolve_single_module(source, Stage::Type);
    assert_eq!(resolution.err_count(), 1, "{:?}", resolution.ty);
    assert_eq!(resolution.ty.err_count(), 1);
    let diagnostic = &resolution.ty.diags[0];
    assert_eq!(diagnostic.level, DiagnosticLevel::Error);
    assert_eq!(
        diagnostic.core_msg,
        "expected `List`, found `ArbitraryInt`"
    );
    assert_eq!(diagnostic.annotations.len(), 1);
    assert_eq!(diagnostic.annotations[0].kind, AnnotationKind::Primary);
    assert_eq!(
        &source[diagnostic.annotations[0].span.range_exclusive_usize()],
        "1"
    );
}

fn named_comparison_type(resolution: &Resolution, name: &str) -> TypeId {
    let symbol = resolution
        .compiler
        .syms
        .iter()
        .find(|symbol| resolution.interner.extract_utf8_str(symbol.name_id) == name)
        .unwrap_or_else(|| panic!("missing type declaration {name}"));
    let SymbolKind::Type(type_id) = symbol.kind else {
        panic!("{name} must be a type declaration");
    };
    match &resolution.compiler.types[type_id].ty {
        Type::TypeDef(definition) => definition.type_id,
        Type::Struct(_) | Type::Enum(_) => type_id,
        other => panic!("unexpected declaration type for {name}: {other:?}"),
    }
}

#[test]
fn is_same_ty_accepts_identical_map_id() {
    let resolution =
        resolve_single_module("front-> mapping: Map<str, i32>", Stage::Type).expect_ok();
    let mapping = named_comparison_type(&resolution, "mapping");

    assert!(
        is_same_ty(&resolution.compiler.types, mapping, mapping),
        "Map<str, i32> must compare equal to itself"
    );
}

#[test]
fn is_same_ty_accepts_separately_resolved_matching_maps() {
    let resolution = resolve_single_module(
        "front-> first: Map<str, i32> second: Map<str, i32>",
        Stage::Type,
    )
    .expect_ok();
    let first = named_comparison_type(&resolution, "first");
    let second = named_comparison_type(&resolution, "second");
    assert_ne!(first, second, "exercise separately allocated map types");

    assert!(
        is_same_ty(&resolution.compiler.types, first, second),
        "equal map keys and values must make the map types equal"
    );
}

#[test]
fn is_same_ty_rejects_maps_with_both_parameters_different() {
    let resolution = resolve_single_module(
        "front->
            first: Map<str, i32>
            second: Map<i32, str>
            different_key: Map<i32, i32>
            different_value: Map<str, str>",
        Stage::Type,
    )
    .expect_ok();
    let first = named_comparison_type(&resolution, "first");
    let second = named_comparison_type(&resolution, "second");
    assert_ne!(first, second, "exercise separately allocated map types");

    assert!(
        !is_same_ty(
            &resolution.compiler.types,
            first,
            named_comparison_type(&resolution, "different_key"),
        ),
        "matching values must not conceal different map keys"
    );
    assert!(
        !is_same_ty(
            &resolution.compiler.types,
            first,
            named_comparison_type(&resolution, "different_value"),
        ),
        "matching keys must not conceal different map values"
    );
    assert!(
        !is_same_ty(&resolution.compiler.types, first, second),
        "Map<str, i32> and Map<i32, str> must differ in both parameters"
    );
}

#[test]
fn tuple_expr_preserves_order_and_resolves_forward_elements() {
    let src = "let PENDING = (NUMBER + 1, (FLAG,), 'x')
         let DIRECT = (42, (true,), 'x')
         let FROM_LIST = [PENDING, DIRECT][0]
         let WIDENED = (LARGE + 1,)
         let NUMBER = 41
         let FLAG = true
         let LARGE = 9223372036854775808
         front->
            widened: Tuple<u64>
            expected: Tuple<i64, Tuple<bool>, char>
            narrower: Tuple<u8, Tuple<bool>, char>
            shorter: Tuple<i64, Tuple<bool>>
            wrong_order: Tuple<char, Tuple<bool>, i64>
            wrong_nested: Tuple<i64, Tuple<char>, char>";
    let resolution = resolve_single_module(src, Stage::Type).expect_ok();
    let compiler = &resolution.compiler;
    let expected_type_id = named_comparison_type(&resolution, "expected");
    let val_info = |name| {
        let name_id = resolution.interner.get_interned_id_from_str(name).unwrap();
        let VariableState::ValueInfo(id) = find_user_var(compiler, name_id).state else {
            panic!("{name} should resolve to a known value");
        };
        &compiler.val_infos[id]
    };
    for name in ["PENDING", "DIRECT"] {
        let info = val_info(name);
        let expr = &compiler.exprs[info.expr_id];
        let ExprHir::Tuple(elems) = &expr.expr_hir else {
            panic!("{name} should retain its tuple expression");
        };
        assert_eq!(*elems, expr.inputs);
        assert_eq!(elems.len(), 3);
        assert!(
            elems
                .iter()
                .all(|id| compiler.exprs[*id].user == Some(info.expr_id))
        );
        for type_id in [info.type_id, expr.type_id] {
            assert!(
                is_same_ty(&compiler.types, type_id, expected_type_id),
                "{name}"
            );
        }

        let val_id = info.const_val_id.unwrap();
        let Value::Tuple(elems) = &compiler.vals[val_id] else {
            panic!("{name} should hold a tuple value");
        };
        let [number, nested, character] = elems.as_slice() else {
            panic!("{name} should hold three elements");
        };
        let elem_val = |id| &compiler.vals[compiler.val_infos[id].const_val_id.unwrap()];
        assert!(matches!(
            elem_val(*number),
            Value::ArbitraryInt(ArbitraryIntKind::I64(42))
        ));
        assert!(matches!(elem_val(*character), Value::Char('x')));
        let Value::Tuple(nested) = elem_val(*nested) else {
            panic!("the second element should be a singleton tuple");
        };
        assert_eq!(nested.len(), 1);
        assert!(matches!(elem_val(nested[0]), Value::Bool(true)));

        let narrower_type_id = named_comparison_type(&resolution, "narrower");
        assert!(check_val_aligns_with_ty(compiler, narrower_type_id, val_id));
        for target in ["shorter", "wrong_order", "wrong_nested"] {
            let target_type_id = named_comparison_type(&resolution, target);
            assert!(
                !check_val_aligns_with_ty(compiler, target_type_id, val_id),
                "{name} matched {target}"
            );
        }
    }
    let widened = val_info("WIDENED");
    assert!(is_same_ty(
        &compiler.types,
        widened.type_id,
        named_comparison_type(&resolution, "widened"),
    ));
    let from_list = val_info("FROM_LIST");
    assert!(is_same_ty(
        &compiler.types,
        from_list.type_id,
        expected_type_id
    ));
    assert_eq!(from_list.const_val_id, val_info("PENDING").const_val_id);
}

#[test]
fn is_same_ty_accepts_identical_and_matching_tuples() {
    let resolution = resolve_single_module(
        "front->
            first: Tuple<i32, str, Tuple<List<i32>, Map<str, i32>>>
            second: Tuple<i32, str, Tuple<List<i32>, Map<str, i32>>>",
        Stage::Type,
    )
    .expect_ok();
    let types = &resolution.compiler.types;
    let first = named_comparison_type(&resolution, "first");
    let second = named_comparison_type(&resolution, "second");
    assert_ne!(first, second, "exercise separately allocated tuple types");

    assert!(is_same_ty(types, first, first), "a tuple must equal itself");
    assert!(
        is_same_ty(types, first, second),
        "matching tuple elements must compare equal recursively"
    );
}

#[test]
fn is_same_ty_rejects_tuple_length_order_and_element_mismatches() {
    let resolution = resolve_single_module(
        "front->
            first: Tuple<i32, str, Tuple<List<i32>, Map<str, i32>>>
            shorter: Tuple<i32, str>
            swapped: Tuple<str, i32, Tuple<List<i32>, Map<str, i32>>>
            different_last: Tuple<i32, str, str>
            different_nested: Tuple<i32, str, Tuple<List<str>, Map<str, i32>>>",
        Stage::Type,
    )
    .expect_ok();
    let types = &resolution.compiler.types;
    let first = named_comparison_type(&resolution, "first");

    for name in ["shorter", "swapped", "different_last", "different_nested"] {
        let other = named_comparison_type(&resolution, name);
        assert!(
            !is_same_ty(types, first, other),
            "tuple comparison must reject {name}"
        );
        assert!(
            !is_same_ty(types, other, first),
            "tuple comparison must reject {name} in the reverse direction"
        );
    }
}

#[test]
fn is_same_ty_preserves_nominal_identity_inside_collections() {
    let resolution = resolve_single_module(
        "nest->
            struct Item {}
            enum Color { Red Blue }
         front->
            items: List<Item>
            more_items: List<Item>
            colors: List<Color>
            more_colors: List<Color>
            numbers: List<i32>
            more_numbers: List<i32>
            number: i32",
        Stage::Type,
    )
    .expect_ok();
    let types = &resolution.compiler.types;
    let named = |name| named_comparison_type(&resolution, name);

    assert!(!is_same_ty(types, named("numbers"), named("number")));
    assert!(is_same_ty(types, named("numbers"), named("more_numbers")));
    assert!(!is_same_ty(types, named("Item"), named("Color")));
    assert!(!is_same_ty(types, named("items"), named("colors")));

    let comparisons = [
        is_same_ty(types, named("Item"), named("Item")),
        is_same_ty(types, named("Color"), named("Color")),
        is_same_ty(types, named("items"), named("more_items")),
        is_same_ty(types, named("colors"), named("more_colors")),
    ];
    assert_eq!(
        comparisons, [true; 4],
        "the same struct, enum, List<struct>, and List<enum> must compare equal"
    );
}
