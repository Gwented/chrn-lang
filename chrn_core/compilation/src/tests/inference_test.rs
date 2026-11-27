use super::helpers::*;
use crate::parser::ast::ast_concepts::BinaryOp;
use crate::script_compiler::compiler_consts::{
    CORE_BOOL, CORE_CHAR, CORE_F64, CORE_I64, CORE_STR, CORE_UNKNOWN,
};
use crate::script_compiler::helpers::core_helpers::core_helpers_dataset::core_instantiation_reservations;
use crate::semantic::hir::hir_concepts::Type;
use crate::semantic::hir::hir_symbols::SymbolKind;
use crate::semantic::inference::{infer_type_from_binary_op, infer_type_from_val};
use crate::semantic::values::ValueInfo;
use chrn_utils::arena::Arena;
use chrn_utils::{
    id_types::{ExprId, InternedId},
    intern::UTF8Tag,
};
use chrn_utils::{
    id_types::{SymbolId, TypeId},
    intern,
};
use lang::types::builtins::BuiltinType;

// -- Helpers --

/// A compiler holding only the implicit `core` module, which is all `infer_type_from_val` needs.
fn core_only_compiler() -> ScriptCompiler {
    ScriptCompiler::init(Arena::new())
}

fn push_const_val(compiler: &mut ScriptCompiler, val: Value) -> ValueInfoId {
    let type_id = infer_type_from_val(compiler, &val).unwrap_or(TypeId::new(CORE_UNKNOWN));
    let val_id = compiler.vals.push(val);
    compiler
        .val_infos
        .push(ValueInfo::new(type_id, ExprId::default(), Some(val_id)))
}

/// Returns the symbol id of the first core function alongside its declared return type.
fn first_core_func(compiler: &ScriptCompiler) -> (SymbolId, TypeId) {
    for symbol in compiler.syms.iter() {
        if let SymbolKind::Type(type_id) = &symbol.kind {
            if let Type::Func(func_def) = &compiler.types[*type_id].ty {
                return (symbol.self_id, func_def.ret_type);
            }
        }
    }
    panic!("core should load at least one function");
}

/// Type id of a resolved `let` variable's value, the end product of inference.
fn type_of(compiler: &ScriptCompiler, interner: &Intern, name: &str) -> TypeId {
    let name_id = interner
        .get_interned_id_from_str(name)
        .unwrap_or_else(|| panic!("Variable '{}' was not interned", name));
    let var_def = find_user_var(compiler, name_id);

    match &var_def.state {
        VariableState::Known(val_info_id) => compiler.val_infos[*val_info_id].type_id,
        VariableState::ReservedTypeSlot(_) => {
            panic!("Variable '{}' is still a reserved type slot", name)
        }
    }
}

/// Every op that produces a bool regardless of operand types.
const BOOL_PRODUCING: [BinaryOp; 8] = [
    BinaryOp::Greater,
    BinaryOp::Less,
    BinaryOp::GreaterOrEq,
    BinaryOp::LessOrEq,
    BinaryOp::And,
    BinaryOp::Or,
    BinaryOp::EqTo,
    BinaryOp::NotEq,
];

/// Every op that propagates an operand type rather than producing a fixed one.
const ARITHMETIC: [BinaryOp; 5] = [
    BinaryOp::Add,
    BinaryOp::Sub,
    BinaryOp::Mult,
    BinaryOp::Div,
    BinaryOp::Mod,
];

const BITWISE: [BinaryOp; 5] = [
    BinaryOp::BitOr,
    BinaryOp::BitAnd,
    BinaryOp::BitRightShift,
    BinaryOp::BitLeftShift,
    BinaryOp::BitXor,
];

fn assert_list_type(compiler: &ScriptCompiler, mut type_id: TypeId, depth: usize, scalar: u32) {
    for layer in 0..depth {
        let Type::BuiltinTypeInfo(info) = &compiler.types[type_id].ty else {
            panic!(
                "expected List at layer {layer}, got {:?}",
                compiler.types[type_id].ty
            );
        };
        let BuiltinType::List(inner) = info.ty else {
            panic!("expected List at layer {layer}, got {:?}", info.ty);
        };
        type_id = inner;
    }
    assert_eq!(type_id, TypeId::new(scalar));
}

// -- infer_type_from_val --

#[test]
fn infer_val_maps_scalars_to_core_types() {
    let mut compiler = core_only_compiler();

    let cases = [
        (Value::ArbitraryInt(ArbitraryIntKind::I64(7)), CORE_I64),
        (
            Value::ArbitraryFloat(ArbitraryFloatKind::F64(7.5)),
            CORE_F64,
        ),
        (Value::Bool(true), CORE_BOOL),
        (Value::Char('x'), CORE_CHAR),
        (
            Value::InternedStr(InternedId::new(0).into_tagged::<UTF8Tag>()),
            CORE_STR,
        ),
    ];

    for (val, expected) in cases {
        assert_eq!(
            infer_type_from_val(&mut compiler, &val),
            Some(TypeId::new(expected)),
            "{:?} should infer core type {}",
            val,
            expected
        );
    }
}

/// The scalar arms are width-agnostic: every integer literal lands on `i64` and every float on
/// `f64`, because `Value` carries no width. Narrowing is not inference's job.
#[test]
fn infer_val_ignores_literal_width() {
    let mut compiler = core_only_compiler();

    assert_eq!(
        infer_type_from_val(
            &mut compiler,
            &Value::ArbitraryInt(ArbitraryIntKind::I64(0))
        ),
        infer_type_from_val(
            &mut compiler,
            &Value::ArbitraryInt(ArbitraryIntKind::I64(i64::MAX))
        )
    );
    assert_eq!(
        infer_type_from_val(
            &mut compiler,
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(0.0))
        ),
        infer_type_from_val(
            &mut compiler,
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(f64::MAX))
        )
    );
}

/// Interning is not consulted: any `InternedIdUTF8` is `str`, valid or not.
#[test]
fn infer_val_str_does_not_read_the_interner() {
    let mut compiler = core_only_compiler();

    let out_of_range = InternedId::new(u32::MAX).into_tagged::<UTF8Tag>();
    assert_eq!(
        infer_type_from_val(&mut compiler, &Value::InternedStr(out_of_range)),
        Some(TypeId::new(CORE_STR))
    );
}

#[test]
fn infer_val_unknown_is_none() {
    let mut compiler = core_only_compiler();

    assert_eq!(infer_type_from_val(&mut compiler, &Value::Unknown), None);
}

/// Arrays retain their collection type around the inferred element type.
#[test]
fn infer_val_array_yields_list_type() {
    let mut compiler = core_only_compiler();

    let ints = Value::List(vec![
        push_const_val(&mut compiler, Value::ArbitraryInt(ArbitraryIntKind::I64(1))),
        push_const_val(&mut compiler, Value::ArbitraryInt(ArbitraryIntKind::I64(2))),
    ]);
    let type_id = infer_type_from_val(&mut compiler, &ints).unwrap();
    assert_list_type(&compiler, type_id, 1, CORE_I64);

    let strs = Value::List(vec![push_const_val(
        &mut compiler,
        Value::InternedStr(InternedId::new(0).into_tagged::<UTF8Tag>()),
    )]);
    let type_id = infer_type_from_val(&mut compiler, &strs).unwrap();
    assert_list_type(&compiler, type_id, 1, CORE_STR);
}

/// Arrays infer a List using only the first element's type. Element agreement is checked elsewhere.
#[test]
fn infer_val_array_only_reads_first_element() {
    let mut compiler = core_only_compiler();

    let mixed = Value::List(vec![
        push_const_val(&mut compiler, Value::Bool(true)),
        push_const_val(&mut compiler, Value::ArbitraryInt(ArbitraryIntKind::I64(1))),
        push_const_val(&mut compiler, Value::Char('c')),
    ]);
    let type_id = infer_type_from_val(&mut compiler, &mixed).unwrap();
    assert_list_type(&compiler, type_id, 1, CORE_BOOL);
}

/// Every nested array contributes one List layer.
#[test]
fn infer_val_nested_array_preserves_list_layers() {
    let mut compiler = core_only_compiler();

    let leaf = push_const_val(
        &mut compiler,
        Value::ArbitraryFloat(ArbitraryFloatKind::F64(1.0)),
    );
    let inner = push_const_val(&mut compiler, Value::List(vec![leaf]));
    let middle = push_const_val(&mut compiler, Value::List(vec![inner]));
    let nested = Value::List(vec![middle]);
    let type_id = infer_type_from_val(&mut compiler, &nested).unwrap();
    assert_list_type(&compiler, type_id, 3, CORE_F64);
}

#[test]
fn infer_val_empty_array_is_none() {
    let mut compiler = core_only_compiler();

    assert_eq!(
        infer_type_from_val(&mut compiler, &Value::List(vec![])),
        None
    );
}

/// An empty array nested inside another array poisons the outer inference, since the recursive
/// element type remains unknown.
#[test]
fn infer_val_nested_empty_array_is_none() {
    let mut compiler = core_only_compiler();

    let empty = push_const_val(&mut compiler, Value::List(vec![]));
    let nested_empty = Value::List(vec![empty]);
    assert_eq!(infer_type_from_val(&mut compiler, &nested_empty), None);
}

/// A function value infers to its return type, not to the function type itself.
#[test]
fn infer_val_func_yields_return_type() {
    let mut compiler = core_only_compiler();
    let (sym_id, ret_type) = first_core_func(&compiler);

    assert_eq!(
        infer_type_from_val(&mut compiler, &Value::Func(sym_id)),
        Some(ret_type)
    );
}

/// Tuples exist only to express type constraints and never reach inference as a value.
#[test]
#[should_panic]
fn infer_val_tuple_is_unreachable() {
    let mut compiler = core_only_compiler();

    let element = push_const_val(&mut compiler, Value::ArbitraryInt(ArbitraryIntKind::I64(1)));
    infer_type_from_val(&mut compiler, &Value::Tuple(vec![element]));
}

/// There are no runtime values at compile time, so a `RuntimeStr` reaching here is a compiler bug.
#[test]
#[should_panic]
fn infer_val_runtime_str_is_unreachable() {
    let mut compiler = core_only_compiler();

    infer_type_from_val(&mut compiler, &Value::RuntimeStr(String::from("hi")));
}

// -- infer_type_from_binary_op --

/// With both operand types known, arithmetic adopts the *right* operand's type.
#[test]
fn infer_binary_arithmetic_takes_rhs_when_both_known() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);

    for op in ARITHMETIC {
        assert_eq!(
            infer_type_from_binary_op(lhs, rhs, false, op, false),
            Some(rhs),
            "{:?} should adopt the rhs type",
            op
        );
    }
}

/// An unknown rhs falls back to the lhs type, which is the only usable one left.
#[test]
fn infer_binary_arithmetic_falls_back_to_lhs_when_rhs_unknown() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);

    for op in ARITHMETIC {
        assert_eq!(
            infer_type_from_binary_op(lhs, rhs, false, op, true),
            Some(lhs),
            "{:?} should fall back to the lhs type",
            op
        );
    }
}

/// An unknown lhs still yields the rhs type, since rhs is the default branch.
#[test]
fn infer_binary_arithmetic_takes_rhs_when_lhs_unknown() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);

    for op in ARITHMETIC {
        assert_eq!(
            infer_type_from_binary_op(lhs, rhs, true, op, false),
            Some(rhs),
            "{:?} should adopt the rhs type",
            op
        );
    }
}

/// Nothing to propagate when neither side is known. Callers allocate an `Unknown` type on `None`.
#[test]
fn infer_binary_arithmetic_both_unknown_is_none() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);

    for op in ARITHMETIC {
        assert_eq!(
            infer_type_from_binary_op(lhs, rhs, true, op, true),
            None,
            "{:?} should not infer a type",
            op
        );
    }
}

/// Comparisons and logical ops produce `bool` no matter what the operands are, including when
/// both are unknown — the result type does not depend on them.
#[test]
fn infer_binary_comparisons_always_produce_bool() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);
    let expected = Some(TypeId::new(CORE_BOOL));

    for op in BOOL_PRODUCING {
        for (lhs_unknown, rhs_unknown) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            assert_eq!(
                infer_type_from_binary_op(lhs, rhs, lhs_unknown, op, rhs_unknown),
                expected,
                "{:?} should produce bool (lhs_unknown={}, rhs_unknown={})",
                op,
                lhs_unknown,
                rhs_unknown
            );
        }
    }
}

/// Bitwise ops are pinned to `i64` rather than being endomorphic over the operand type, so a
/// bitwise op on narrower integers still reports `i64`.
#[test]
fn infer_binary_bitwise_always_produces_i64() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);
    let expected = Some(TypeId::new(CORE_I64));

    for op in BITWISE {
        for (lhs_unknown, rhs_unknown) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            assert_eq!(
                infer_type_from_binary_op(lhs, rhs, lhs_unknown, op, rhs_unknown),
                expected,
                "{:?} should produce i64 (lhs_unknown={}, rhs_unknown={})",
                op,
                lhs_unknown,
                rhs_unknown
            );
        }
    }
}

/// Only arithmetic consults the unknown flags. Every other op returns a type even when both
/// operands are unknown, so `None` is exclusive to the arithmetic path.
#[test]
fn infer_binary_only_arithmetic_returns_none() {
    let lhs = TypeId::new(100);
    let rhs = TypeId::new(200);

    for op in BOOL_PRODUCING.into_iter().chain(BITWISE) {
        assert!(
            infer_type_from_binary_op(lhs, rhs, true, op, true).is_some(),
            "{:?} should infer a type even with unknown operands",
            op
        );
    }
}

// -- Through the pipeline --

/// The const-folded path: a fully evaluated binary expression infers from the resulting value,
/// not from the operand types.
#[test]
fn inference_through_type_resolution() {
    let (compiler, interner) = compile_and_resolve_single_module(
        "
            let SUM = 1 + 2
            let QUOT = 9 / 3
            let CMP = 1 < 2
            let LOGIC = true == false
            let MASK = 6 | 1
            let FLOAT = 1.5 + 2.5
        ",
    );

    let cases = [
        ("SUM", CORE_I64),
        ("QUOT", CORE_I64),
        ("CMP", CORE_BOOL),
        ("LOGIC", CORE_BOOL),
        ("MASK", CORE_I64),
        ("FLOAT", CORE_F64),
    ];

    for (name, expected) in cases {
        assert_eq!(
            type_of(&compiler, &interner, name),
            TypeId::new(expected),
            "'{}' should infer core type {}",
            name,
            expected
        );
    }
}

/// A chain of const dependencies keeps the inferred type through every step, so inference does
/// not decay across the resolution order.
#[test]
fn inference_survives_const_dependency_chain() {
    let (compiler, interner) = compile_and_resolve_single_module(
        "
            let A = B + 1
            let B = C * 2
            let C = 3
        ",
    );

    for name in ["A", "B", "C"] {
        assert_eq!(
            type_of(&compiler, &interner, name),
            TypeId::new(CORE_I64),
            "'{}' should infer i64",
            name
        );
    }
}

// -- Intrinsic namespace constants --

/// Representative intrinsic constants spanning integer, float, character, and string values.
fn intrinsic_constants() -> [(&'static str, TypeId, Value); 4] {
    [
        (
            "i8::MIN",
            TypeId::new(CORE_I64),
            Value::ArbitraryInt(ArbitraryIntKind::I64(-128)),
        ),
        (
            "f16::PI",
            TypeId::new(CORE_F64),
            Value::ArbitraryFloat(ArbitraryFloatKind::F64(3.140625)),
        ),
        ("char::NUL", TypeId::new(CORE_CHAR), Value::Char('\0')),
        (
            "str::NEWLINE",
            TypeId::new(CORE_STR),
            Value::InternedStr(
                InternedId::new(intern::INTERNED_NEWLINE_VALUE).into_tagged::<UTF8Tag>(),
            ),
        ),
    ]
}

//NOTE: Out-dated {crab_emoji}

/// Intrinsic constants resolve through a built-in namespace with their declared type and value.
#[test]
fn infer_intrinsic_namespace_constant_test() {
    for (path, type_id, expected) in intrinsic_constants() {
        let text = format!("let CONSTANT = {path}");
        let (compiler, interner) = resolve_single_module(&text, Stage::Constraint)
            .expect_ok()
            .into_state();

        let name_id = interner
            .get_interned_id_from_str("CONSTANT")
            .expect("`CONSTANT` should be interned");
        let var_def = find_user_var(&compiler, name_id);

        let VariableState::Known(val_info_id) = var_def.state else {
            panic!("`{path}` did not resolve to a known value");
        };

        let val_info = &compiler.val_infos[val_info_id];

        assert_eq!(val_info.type_id, type_id, "type of `{path}`");

        let found = &compiler.vals[val_info
            .const_val_id
            .unwrap_or_else(|| panic!("`{path}` has no constant value"))];

        assert!(
            values_eq(found, &expected),
            "`{path}` is {found:?}, expected {expected:?}"
        );
    }
}

/// A `let` bound to an intrinsic constant aliases that constant's `ValueId` rather than copying
/// it, so every user expression shares the slot `i8::MAX` lives in. Nothing a user writes may
/// write back through that slot, or one script would rewrite a bound for the rest of the run.
#[test]
fn intrinsic_namespace_constants_are_not_rewritten_test() {
    let generated = core_instantiation_reservations().variables;
    let baseline = core_only_compiler();

    let sources = [
        ("let CONSTANT = i8::MAX", Stage::Constraint),
        ("let CONSTANT = -i8::MAX", Stage::Constraint),
        ("let CONSTANT = i8::MAX + 1", Stage::Constraint),
        (
            "let FIRST = SECOND\nlet SECOND = u32::MAX",
            Stage::Constraint,
        ),
        // Predicate constraint checking is not implemented; type resolution still exercises
        // intrinsic constants used as predicate arguments.
        (
            "let CONSTANT = f64::MIN\nfront->\n    field: i8 [Range(i8::MIN, i8::MAX)]",
            Stage::Type,
        ),
    ];

    for (text, stage) in sources {
        let (compiler, _) = resolve_single_module(text, stage).expect_ok().into_state();

        for idx in 0..generated {
            let val_info_id = ValueInfoId::new(idx as u32);
            let found = &compiler.val_infos[val_info_id];
            let expected = &baseline.val_infos[val_info_id];

            assert_eq!(
                found.type_id, expected.type_id,
                "{text:?} changed the type of intrinsic {val_info_id:?}"
            );

            match (&found.const_val_id, &expected.const_val_id) {
                (Some(found_val), Some(expected_val)) => assert!(
                    values_eq(&compiler.vals[*found_val], &baseline.vals[*expected_val]),
                    "{text:?} changed intrinsic {val_info_id:?} to {found_val:?}, was {expected_val:?}"
                ),
                (found_opt, expected_opt) => panic!(
                    "{text:?} changed intrinsic {val_info_id:?} from {expected_opt:?} to {found_opt:?}"
                ),
            }

            // The built-in each constant is typed as must still be that built-in, since the
            // repair path for forward references writes `Deferred` through a value's type slot
            assert!(
                matches!(compiler.types[found.type_id].ty, Type::BuiltinTypeInfo(_)),
                "{text:?} overwrote the builtin at {:?}",
                found.type_id
            );
        }
    }
}
