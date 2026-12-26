//! This module (em-dash) contains free functions that type check given a particular context.
// Maybe use some sort of candidate enum eventually where we can have some sort of general typecheck
// failure preset error, which takes in a sort of candidate or encoded expected information so that
// the dynamic help and notes can still be used with the engine and stoof.

pub mod typechecker_concepts;

use chrn_utils::{
    arena::Arena,
    id_types::{ExprId, SymbolId, TypeId, ValueId, ValueInfoId},
    intern::Intern,
};
use lang::types::builtins::BuiltinType;

use crate::{
    chrn_compiler::ChrnCompiler,
    constraints,
    lookup::scopes::scopes_concepts::AssociatedScopeKind,
    parser::ast::ast_concepts::{BinaryOp, UnaryOp},
    resolvers::typechecker::typechecker_concepts::{ExpectedKind, ExpectedKindType},
    semantic::{
        arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
        hir::{
            hir_concepts::{Type, TypeInfo, TypeKind},
            hir_exprs::ExprHir,
            hir_symbols::{SymbolKind, VariableState},
        },
        values::Value,
    },
    walk_ty_id_deferred,
};

//TODO: Need to figure out if these functions shoudl default to ids or just get a ref to the actual
//`Type`, `Value`, etc.
pub fn is_same_val(
    compiler: &ChrnCompiler,
    interner: &Intern,
    val_a: &Value,
    val_b: &Value,
) -> bool {
    match (val_a, val_b) {
        (Value::ArbitraryInt(a), Value::ArbitraryInt(b)) => a == b,
        // NOTE: But does function make sense at all here? A value of function doesn't really make sense
        // since the function is supposed to ouptut the value itself. Are functions SUPPOSED to be
        // values? I don't think they are. Should maybe remove Value::Func.
        // For typechecking return type yes. For a literal value function no.
        // (Value::ArbitraryInt(arbitrary_int_kind), Value::Func(symbol_id)) => todo!(),
        (Value::ArbitraryFloat(a), Value::ArbitraryFloat(b)) => a == b,
        // (Value::ArbitraryFloat(arbitrary_float_kind), Value::Func(symbol_id)) => todo!(),
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Char(a), Value::Char(b)) => a == b,
        // Maybe
        // (Value::Char(_), Value::InternedStr(tagged_id)) => todo!(),
        // (Value::Char(_), Value::RuntimeStr(_)) => todo!(),
        (Value::Func(a_sym_id), Value::Func(b_sym_id)) => todo!("Why?"),
        // (Value::List(value_info_ids), Value::Func(symbol_id)) => todo!(),
        (Value::Tuple(a_val_info_ids), Value::Tuple(b_val_info_ids))
        | (Value::List(a_val_info_ids), Value::List(b_val_info_ids)) => {
            if a_val_info_ids.len() != b_val_info_ids.len() {
                return false;
            }

            for i in 0..a_val_info_ids.len() {
                let a_val_info_id = a_val_info_ids[i];
                let b_val_info_id = b_val_info_ids[i];

                let a_val_info = &compiler.val_infos[a_val_info_id];
                let b_val_info = &compiler.val_infos[b_val_info_id];

                let Some(a_const_val_id) = a_val_info.const_val_id else {
                    return false;
                };
                let Some(b_const_val_id) = b_val_info.const_val_id else {
                    return false;
                };

                let a_const = &compiler.vals[a_const_val_id];
                let b_const = &compiler.vals[b_const_val_id];

                if !is_same_val(compiler, interner, a_const, b_const) {
                    return false;
                }
            }
            true
        }
        // Maybe
        // (Value::List(value_info_ids), Value::InternedStr(tagged_id)) => todo!(),
        // (Value::List(value_info_ids), Value::RuntimeStr(_)) => todo!(),
        // (Value::InternedStr(tagged_id), Value::Char(_)) => todo!(),
        // (Value::InternedStr(tagged_id), Value::List(value_info_ids)) => todo!(),
        // (Value::InternedStr(tagged_id), Value::Func(symbol_id)) => todo!(),
        (Value::InternedStr(a), Value::InternedStr(b)) => a == b,
        // (Value::RuntimeStr(_), Value::List(value_info_ids)) => todo!(),
        (Value::InternedStr(a_interned), Value::RuntimeStr(b_runtime)) => {
            let a_str = interner.extract_utf8_str(*a_interned);
            a_str == b_runtime
        }
        (Value::RuntimeStr(a_runtime), Value::InternedStr(b_interned)) => {
            let b_str = interner.extract_utf8_str(*b_interned);
            a_runtime == b_str
        }
        (Value::RuntimeStr(a), Value::RuntimeStr(b)) => a == b,
        // WARN: If nil is ever used this would be of concern of if nil should equal nil
        (Value::Nil, Value::Nil) => true,
        _ => false,
    }
}

/// Returns `true` if the given `ValueId` satisfies the constraints of the given `TypeId`
pub fn check_val_aligns_with_ty(
    compiler: &ChrnCompiler,
    mut required_ty_id: TypeId,
    constrained_val_id: ValueId,
) -> bool {
    loop {
        let ground_required_ty_id = Type::grind_type(&compiler.types, required_ty_id);
        let ty = &compiler.types[ground_required_ty_id].ty;
        let val = &compiler.vals[constrained_val_id];
        match (ty, val) {
            (Type::BuiltinTypeInfo(info), _) => {
                break check_val_aligns_with_ty_builtin(compiler, &info.ty, constrained_val_id);
            }
            // TODO:
            // (Type::Func(func_def), Value::ArbitraryInt(arbitrary_int_kind)) => todo!(),
            // (Type::Func(func_def), Value::ArbitraryFloat(arbitrary_float_kind)) => todo!(),
            // (Type::Func(func_def), Value::Bool(_)) => todo!(),
            // (Type::Func(func_def), Value::Char(_)) => todo!(),
            // (Type::Func(func_def), Value::Func(symbol_id)) => todo!(),
            // (Type::Func(func_def), Value::Tuple(value_info_ids)) => todo!(),
            // (Type::Func(func_def), Value::List(value_info_ids)) => todo!(),
            // (Type::Func(func_def), Value::InternedStr(tagged_id)) => todo!(),
            // (Type::Func(func_def), Value::RuntimeStr(_)) => todo!(),
            // (Type::Func(func_def), Value::Nil) => todo!(),
            // Aliases are SUPPOSED to be a construct that always evaluates to a boolean
            (Type::Alias(alias_def), Value::Bool(_)) => todo!(),
            (Type::TypeDef(type_def), _) => {
                // Grind type being used initially makes this impossible to match
                required_ty_id = type_def.ty_id;
            }
            // Should probably be its own function like builtin
            (Type::Boundaries(type_boundary_flags), Value::ArbitraryInt(arbitrary_int_kind)) => {
                todo!()
            }
            (
                Type::Boundaries(type_boundary_flags),
                Value::ArbitraryFloat(arbitrary_float_kind),
            ) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::Bool(_)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::Char(_)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::Func(symbol_id)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::Tuple(value_info_ids)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::List(value_info_ids)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::InternedStr(tagged_id)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::RuntimeStr(_)) => todo!(),
            (Type::Boundaries(type_boundary_flags), Value::Nil) => todo!(),
            // (Type::Unknown, Value::Unknown) => todo!(),
            _ => todo!(),
        }
    }
}

/// Returns `true` if the given `ValueId` satisfies the constraints of the given `BuiltinType`
pub fn check_val_aligns_with_ty_builtin(
    compiler: &ChrnCompiler,
    required_builtin: &BuiltinType,
    constrained_val_id: ValueId,
) -> bool {
    let val = &compiler.vals[constrained_val_id];
    match (required_builtin, val) {
        // Type metadata can be compared directly for these select matches
        (
            BuiltinType::I8
            | BuiltinType::U8
            | BuiltinType::I16
            | BuiltinType::U16
            | BuiltinType::I32
            | BuiltinType::U32
            | BuiltinType::I64
            | BuiltinType::U64
            | BuiltinType::I128
            | BuiltinType::U128
            | BuiltinType::IPtr
            | BuiltinType::UPtr
            | BuiltinType::BigInt,
            Value::ArbitraryInt(_),
        )
        | (
            BuiltinType::F16
            | BuiltinType::F32
            | BuiltinType::F64
            | BuiltinType::F128
            | BuiltinType::BigFloat,
            Value::ArbitraryFloat(_),
        )
        | (BuiltinType::Char, Value::Char(_))
        | (BuiltinType::Bool, Value::Bool(_))
        | (BuiltinType::Str, Value::InternedStr(_) | Value::RuntimeStr(_)) => {
            // This is a little weirdly complicated. This type & value comparison exists because
            // the intrinsic type metadata comparison is extremely lossy by itself.
            //
            // Maybe should mark panics for if something uses this can_be_type_builtin is used
            // incorrectly since it should NOT be used for lists and others. Maybe the
            // non-existent intrinsic type metadatas will be removed so that this becomes Option.
            let meta = required_builtin.kind().type_metadata();
            constraints::can_be_type_builtin(&meta, val)
        }
        // We probably do want nil to be a value eventually
        // BuiltinType::Nil => todo!(),
        (BuiltinType::List(new_required_ty_id), Value::List(val_info_ids)) => {
            for val_info_id in val_info_ids.iter().copied() {
                let Some(new_constrained_val_id) = compiler.val_infos[val_info_id].const_val_id
                else {
                    return false;
                };
                // Need to at least return the val info failed at
                if !check_val_aligns_with_ty(compiler, *new_required_ty_id, new_constrained_val_id)
                {
                    return false;
                }
            }
            true
        }
        // NOTE: Map may be counted as a type `Tuple<k, v>` where all it expects is a len 2 tuple, instead
        // of getting it's own syntax. It would be more so, a 2 len tuple CAN be a map, but it is
        // still just a tuple, it's only a map when it needs to be.
        (BuiltinType::Map(ty_id, ty_id1), _) => todo!(),
        // Maybe not sets as values we'll see
        (BuiltinType::Set(ty_id), _) => todo!(),
        (BuiltinType::Tuple(ty_ids), Value::Tuple(val_info_ids)) => {
            if ty_ids.len() != val_info_ids.len() {
                return false;
            }
            for (new_required_ty_id, &val_info_id) in ty_ids.iter().zip(val_info_ids) {
                let Some(new_constrained_val_id) = compiler.val_infos[val_info_id].const_val_id
                else {
                    return false;
                };
                if !check_val_aligns_with_ty(compiler, *new_required_ty_id, new_constrained_val_id)
                {
                    return false;
                }
            }
            true
        }
        _ => return false,
        // BuiltinType::Runtime => todo!(),
    }
    // match val {
    //     Value::ArbitraryInt(arbitrary_int_kind) => todo!(),
    //     Value::ArbitraryFloat(arbitrary_float_kind) => todo!(),
    //     Value::Bool(_) => todo!(),
    //     Value::Char(_) => todo!(),
    //     Value::Func(symbol_id) => todo!(),
    //     Value::Tuple(value_info_ids) => todo!(),
    //     Value::List(value_info_ids) => todo!(),
    //     Value::InternedStr(tagged_id) => todo!(),
    //     Value::RuntimeStr(_) => todo!(),
    //     Value::Unknown => todo!(),
    // }
}

//TODO: Typechecker helpers?
/// Returns `true` if both types are the same
pub fn is_same_ty(types: &Arena<TypeInfo, TypeId>, mut a_id: TypeId, mut b_id: TypeId) -> bool {
    loop {
        let checked_a = walk_ty_id_deferred!(types, a_id);
        let checked_b = walk_ty_id_deferred!(types, b_id);

        let a_ty = &types[checked_a.inner].ty;
        let b_ty = &types[checked_b.inner].ty;

        //If both have the same id and aren't data structures then must be valid
        if checked_a.inner == checked_b.inner {
            //TODO: Format the err msg so that it displays the data structure and type.
            if let (Type::BuiltinTypeInfo(a_info), Type::BuiltinTypeInfo(b_info)) = (a_ty, b_ty) {
                match (&a_info.ty, &b_info.ty) {
                    //WARN: Recursion usage.
                    (BuiltinType::List(a_inner), BuiltinType::List(b_inner))
                    | (BuiltinType::Set(a_inner), BuiltinType::Set(b_inner)) => {
                        // Avoids recursion
                        a_id = *a_inner;
                        b_id = *b_inner;
                    }
                    (BuiltinType::Tuple(a_tup), BuiltinType::Tuple(b_tup)) => {
                        if a_tup.len() != b_tup.len() {
                            return false;
                        }

                        for i in 0..a_tup.len() {
                            let a_elem = a_tup[i];
                            let b_elem = b_tup[i];
                            if !is_same_ty(types, a_elem, b_elem) {
                                return false;
                            }
                        }
                        return true;
                    }
                    (BuiltinType::Map(a_key, a_val), BuiltinType::Map(b_key, b_val)) => {
                        return is_same_ty(types, *a_key, *b_key)
                            && is_same_ty(types, *a_val, *b_val);
                    }
                    // If no inner is had by the given `BuiltinType` then it must be valid since
                    // `TypeId` aligns
                    _ => return true,
                }
            } else {
                // If !builtin && same type id then must be valid
                return true;
            }
        } else {
            // If they DON'T have the same id, they can ONLY be valid as data structures
            //WARN: Temp Code duplication
            if let (Type::BuiltinTypeInfo(a_info), Type::BuiltinTypeInfo(b_info)) = (a_ty, b_ty) {
                match (&a_info.ty, &b_info.ty) {
                    (BuiltinType::List(a_inner), BuiltinType::List(b_inner))
                    | (BuiltinType::Set(a_inner), BuiltinType::Set(b_inner)) => {
                        // Avoids recursion
                        a_id = *a_inner;
                        b_id = *b_inner;
                    }
                    (BuiltinType::Tuple(a_tup), BuiltinType::Tuple(b_tup)) => {
                        if a_tup.len() != b_tup.len() {
                            return false;
                        }

                        for i in 0..a_tup.len() {
                            let a_elem = a_tup[i];
                            let b_elem = b_tup[i];
                            if !is_same_ty(types, a_elem, b_elem) {
                                return false;
                            };
                        }
                        return true;
                    }
                    (BuiltinType::Map(a_key, a_val), BuiltinType::Map(b_key, b_val)) => {
                        return is_same_ty(types, *a_key, *b_key)
                            && is_same_ty(types, *a_val, *b_val);
                    }
                    // Must be invalid since built-in type ids must match
                    _ => return false,
                }
            } else {
                // Must be a built-in for type ids not being the same to be a valid possibility
                return false;
            }
        }
    }
}

/// Returns `true` if the expected `ExpectedKind` aligns with the given `SymbolId`
pub fn is_expected_sym<E>(compiler: &ChrnCompiler, expected: E, sym_id: SymbolId) -> bool
where
    E: Into<ExpectedKind>,
{
    match expected.into() {
        ExpectedKind::Symbol(expected_sym) => {
            let sym = &compiler.syms[sym_id];
            sym.kind.to_flat() == expected_sym
        }
        ExpectedKind::Type(expected) => {
            let Some(ty_id) = compiler.get_ty_id_from_sym_id(sym_id) else {
                return false;
            };
            is_expected_ty(compiler, expected, ty_id)
        }
    }
}

/// Returns `true` if the expected `ExpectedKindType` aligns with the given `TypeId`.
/// Type version of `is_expected`
pub fn is_expected_ty<E>(compiler: &ChrnCompiler, expected: E, ty_id: TypeId) -> bool
where
    E: Into<ExpectedKindType>,
{
    match expected.into() {
        ExpectedKindType::AnyBuiltin => compiler.check_builtin(ty_id),
        ExpectedKindType::Kind(TypeKind::Boundaries(expected_boundaries)) => {
            let Some(boundaries) = Type::boundaries(compiler, ty_id) else {
                return false;
            };
            boundaries.overlaps(expected_boundaries)
        }
        ExpectedKindType::Callable => {
            let given_kind = Type::to_kind(compiler, ty_id);
            given_kind == TypeKind::Func || given_kind == TypeKind::Alias
        }
        ExpectedKindType::Kind(expected_ty) => Type::to_kind(compiler, ty_id) == expected_ty,
    }
}

// TODO: Rename to check_field_like?
/// Fields and variants encode the same type semantics so this is shared.
///
/// Returns `true` if the type is a valid field or variant candidate, `false` if invalid
pub fn check_field_or_variant(types: &Arena<TypeInfo, TypeId>, mut ty_id: TypeId) -> bool {
    let checked = walk_ty_id_deferred!(types, ty_id);
    match &types[checked.inner].ty {
        Type::Struct(_) | Type::Enum(_) | Type::BuiltinTypeInfo(_) => true,
        Type::Unknown | Type::Boundaries(_) | Type::Alias(_) | Type::TypeDef(_) | Type::Func(_) => {
            false
        }
        Type::Deferred(_) => unreachable!(),
    }
}

/// Returns `true` if the type is a valid config root candidate, `false` if invalid
pub fn check_cfg_root(compiler: &ChrnCompiler, sym_id: SymbolId) -> bool {
    let sym = &compiler.syms[sym_id];
    match sym.kind {
        SymbolKind::Type(mut ty_id) => {
            let checked = walk_ty_id_deferred!(&compiler.types, ty_id);
            match &compiler.types[checked.inner].ty {
                Type::TypeDef(_) | Type::Struct(_) | Type::Enum(_) => return true,
                Type::BuiltinTypeInfo(_)
                | Type::Unknown
                | Type::Boundaries(_)
                | Type::Func(_)
                | Type::Alias(_) => return false,
                Type::Deferred(_) => unreachable!(),
            }
        }
        // Can only accept scope, needs to prevent "for module {}" from being possible as a root
        SymbolKind::Namespace
            if matches!(sym.associated_scope, Some(AssociatedScopeKind::Scope(_))) =>
        {
            true
        }
        SymbolKind::Namespace | SymbolKind::Variable(_) | SymbolKind::ExternType(_) => false,
    }
}

// This doesn't really have use because config members are required to search for other intrinsics
// anyways so a failure to find a symbol is the only type of failure. As of right now.
/// Returns `true` if the type is a valid override config member candidate, `false` if invalid
pub fn check_cfg_memb_override(compiler: &ChrnCompiler, sym_id: SymbolId) -> bool {
    let sym = &compiler.syms[sym_id];
    match sym.kind {
        // Only override section symbols can access a namespace in it's config root.
        SymbolKind::Namespace => true,
        SymbolKind::Variable(_) | SymbolKind::Type(_) | SymbolKind::ExternType(_) => false,
    }
}

// Not used either...
/// Returns `true` if the type is a valid complex config member candidate, `false` if invalid
pub fn check_cfg_memb_complex(compiler: &ChrnCompiler, sym_id: SymbolId) -> bool {
    let sym = &compiler.syms[sym_id];
    match sym.kind {
        SymbolKind::Type(mut ty_id) => {
            let checked = walk_ty_id_deferred!(&compiler.types, ty_id);
            match &compiler.types[checked.inner].ty {
                Type::TypeDef(_) | Type::Struct(_) | Type::Enum(_) => return true,
                // Brain failing here
                Type::BuiltinTypeInfo(_)
                | Type::Unknown
                | Type::Boundaries(_)
                | Type::Func(_)
                | Type::Alias(_) => return false,
                Type::Deferred(_) => unreachable!(),
            }
        }
        // Only override section symbols can access a namespace in it's config root.
        SymbolKind::Namespace => true,
        SymbolKind::Variable(_) | SymbolKind::ExternType(_) => false,
    }
}

/// Returns `true` if anything within the given `expr_id` is `Type::Unknown`
pub fn has_any_unknown(compiler: &ChrnCompiler, expr_id: ExprId) -> bool {
    has_unknown_expr(compiler, expr_id, false)
}

/// Checks whether a single type can be used as either operand of a binary operator
pub fn check_binary_op_aligns_with_single_ty(
    compiler: &ChrnCompiler,
    ty_id: TypeId,
    op: BinaryOp,
) -> bool {
    let ty_id = Type::grind_type(&compiler.types, ty_id);
    match &compiler.types[ty_id].ty {
        Type::BuiltinTypeInfo(info) => {
            check_binary_op_aligns_with_ty_builtin(&info.ty, op, &info.ty)
        }
        Type::Boundaries(flags) => op.boundaries().overlaps(*flags),
        // From how calls are resolved we don't actually "apply" anything to the call's type itself.
        // The `Call` just knows it HAS a function type. `-abs(2)` interacts with the output not the
        // call's type.
        Type::Struct(_) | Type::Enum(_) | Type::Func(_) | Type::Alias(_) | Type::Unknown => false,
        Type::TypeDef(_) | Type::Deferred(_) => unreachable!(),
    }
}

/// Checks whether two types are compatible with the given binary operator
pub fn check_binary_op_aligns_with_ty(
    compiler: &ChrnCompiler,
    lhs_ty_id: TypeId,
    op: BinaryOp,
    rhs_ty_id: TypeId,
) -> bool {
    let lhs_ty_id = Type::grind_type(&compiler.types, lhs_ty_id);
    let rhs_ty_id = Type::grind_type(&compiler.types, rhs_ty_id);
    match (&compiler.types[lhs_ty_id].ty, &compiler.types[rhs_ty_id].ty) {
        (Type::BuiltinTypeInfo(lhs_info), Type::BuiltinTypeInfo(rhs_info)) => {
            check_binary_op_aligns_with_ty_builtin(&lhs_info.ty, op, &rhs_info.ty)
        }
        (Type::Boundaries(lhs_flags), Type::Boundaries(rhs_flags)) => {
            op.boundaries().overlaps(*lhs_flags) && op.boundaries().overlaps(*rhs_flags)
        }
        (Type::Boundaries(flags), Type::BuiltinTypeInfo(info))
        | (Type::BuiltinTypeInfo(info), Type::Boundaries(flags)) => {
            op.boundaries().overlaps(*flags)
                && check_binary_op_aligns_with_ty_builtin(&info.ty, op, &info.ty)
        }
        (Type::Struct(_) | Type::Enum(_) | Type::Func(_) | Type::Alias(_) | Type::Unknown, _)
        | (_, Type::Struct(_) | Type::Enum(_) | Type::Func(_) | Type::Alias(_) | Type::Unknown) => {
            false
        }
        (Type::TypeDef(_) | Type::Deferred(_), _) | (_, Type::TypeDef(_) | Type::Deferred(_)) => {
            unreachable!()
        }
    }
}

// Need to check if the rhs in a bitwise is negative, which should err
/// Catches `1 << -1` OR ` 1 >> -1`. Returns `true` if `rhs` is positive, `false` otherwise
pub fn is_valid_bitwise_rhs(rhs: &Value) -> bool {
    match rhs {
        Value::ArbitraryInt(int) => *int >= ArbitraryIntKind::I64(0),
        Value::ArbitraryFloat(float) => *float >= ArbitraryFloatKind::F64(0.0),
        _ => false,
    }
}

/// Checks whether two builtin types are compatible with the given binary operator
fn check_binary_op_aligns_with_ty_builtin(
    lhs: &BuiltinType,
    op: BinaryOp,
    rhs: &BuiltinType,
) -> bool {
    let lhs_kind = lhs.kind();
    let rhs_kind = rhs.kind();
    let both_int = lhs_kind.is_int() && rhs_kind.is_int();
    let both_float = lhs_kind.is_float() && rhs_kind.is_float();

    match op {
        BinaryOp::Add => {
            both_int || both_float || matches!((lhs, rhs), (BuiltinType::Str, BuiltinType::Str))
        }
        BinaryOp::Sub | BinaryOp::Mult | BinaryOp::Div | BinaryOp::Mod => both_int || both_float,
        BinaryOp::Greater | BinaryOp::Less | BinaryOp::GreaterOrEq | BinaryOp::LessOrEq => {
            both_int
                || both_float
                || matches!(
                    (lhs, rhs),
                    (BuiltinType::Char, BuiltinType::Char) | (BuiltinType::Str, BuiltinType::Str)
                )
        }
        BinaryOp::And | BinaryOp::Or => {
            matches!((lhs, rhs), (BuiltinType::Bool, BuiltinType::Bool))
        }
        BinaryOp::EqTo | BinaryOp::NotEq => {
            both_int
                || both_float
                || matches!(
                    (lhs, rhs),
                    (BuiltinType::Bool, BuiltinType::Bool)
                        | (BuiltinType::Char, BuiltinType::Char)
                        | (BuiltinType::Str, BuiltinType::Str)
                        | (BuiltinType::List(_), BuiltinType::List(_))
                        | (BuiltinType::Tuple(_), BuiltinType::Tuple(_))
                )
        }
        BinaryOp::BitOr | BinaryOp::BitAnd => {
            both_int || matches!((lhs, rhs), (BuiltinType::Bool, BuiltinType::Bool))
        }
        BinaryOp::BitRightShift | BinaryOp::BitLeftShift | BinaryOp::BitXor => both_int,
    }
}

/// Checks whether a type can be used as the operand of a unary operator.
pub fn check_unary_op_aligns_with_ty(compiler: &ChrnCompiler, ty_id: TypeId, op: UnaryOp) -> bool {
    let ty_id = Type::grind_type(&compiler.types, ty_id);
    match &compiler.types[ty_id].ty {
        Type::BuiltinTypeInfo(info) => check_unary_op_aligns_with_ty_builtin(&info.ty, op),
        Type::Boundaries(flags) => op.boundaries_actual().overlaps(*flags),
        // From how calls are resolved we don't actually "apply" anything to the call's type itself.
        // The `Call` just knows it HAS a function type. `-abs(2)` interacts with the output not the
        // call's type.
        Type::Struct(_) | Type::Enum(_) | Type::Func(_) | Type::Alias(_) | Type::Unknown => false,
        Type::TypeDef(_) | Type::Deferred(_) => unreachable!(),
    }
}

/// Checks whether a type can be used as the operand of a unary operator.
fn check_unary_op_aligns_with_ty_builtin(builtin: &BuiltinType, op: UnaryOp) -> bool {
    match (builtin, op) {
        (BuiltinType::Bool, UnaryOp::Not) => true,
        (
            BuiltinType::I8
            | BuiltinType::I16
            | BuiltinType::I32
            | BuiltinType::I64
            | BuiltinType::I128
            | BuiltinType::IPtr
            | BuiltinType::BigInt,
            UnaryOp::Negate | UnaryOp::BitNot,
        ) => true,
        (
            BuiltinType::U8
            | BuiltinType::U16
            | BuiltinType::U32
            | BuiltinType::U64
            | BuiltinType::U128
            | BuiltinType::UPtr,
            UnaryOp::BitNot,
        ) => true,
        (
            BuiltinType::F16
            | BuiltinType::F32
            | BuiltinType::F64
            | BuiltinType::F128
            | BuiltinType::BigFloat,
            UnaryOp::Negate,
        ) => true,
        _ => false,
    }
}

fn has_unknown_expr(compiler: &ChrnCompiler, expr_id: ExprId, check_call_res: bool) -> bool {
    let expr = &compiler.exprs[expr_id];
    let has_unknown_input = |expr_id| has_unknown_expr(compiler, expr_id, true);
    let type_is_unknown = || compiler.check_unknown(expr.ty_id);

    match &expr.expr_hir {
        ExprHir::LiteralVal(val_info_id) => {
            compiler.check_unknown(compiler.val_infos[*val_info_id].ty_id)
        }
        ExprHir::Var(sym_id) => match compiler.syms[*sym_id].kind {
            SymbolKind::Type(ty_id) => compiler.check_unknown(ty_id),
            SymbolKind::Variable(var_id) => match compiler.vars[var_id].state {
                VariableState::ReservedTypeSlot(_) => true,
                VariableState::ValueInfo(val_info_id) => {
                    // A forward reference can still be pending after its declaration is resolved.
                    type_is_unknown()
                        || compiler.check_unknown(compiler.val_infos[val_info_id].ty_id)
                }
            },
            SymbolKind::Namespace | SymbolKind::ExternType(_) => false,
        },
        ExprHir::Call { caller, args } => {
            // The root call starts with an unknown result while its inputs are checked.
            // A nested call's result is itself an input, so its type must be known.
            // For example, add(unknown_fn(4), 5) needs to account for the nested function since if
            // it's input is unknown then the overall call is unknown.
            (check_call_res && type_is_unknown())
                || compiler.check_unknown(compiler.exprs[*caller].ty_id)
                || has_unknown_input(*caller)
                || args.iter().copied().any(has_unknown_input)
        }
        ExprHir::Unary { operand, .. } => type_is_unknown() || has_unknown_input(*operand),
        ExprHir::Index { base, idx, .. } => {
            type_is_unknown() || has_unknown_input(*base) || has_unknown_input(*idx)
        }
        ExprHir::BinaryExpr { lhs, rhs, .. } => {
            type_is_unknown() || has_unknown_input(*lhs) || has_unknown_input(*rhs)
        }
        ExprHir::Array(expr_ids) | ExprHir::Tuple(expr_ids) => {
            type_is_unknown() || expr_ids.iter().copied().any(has_unknown_input)
        }
        // Should always be `false`. Maybe assert
        ExprHir::Self_ => {
            debug_assert!(!type_is_unknown());
            false
        }
    }
}
