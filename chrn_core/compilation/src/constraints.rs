use std::fmt::Display;

use dashu_float::DBig;
use dashu_int::IBig;

use chrn_utils::{id_types::TypeId, source_utils::source_span::SourceSpan};
use lang::{
    chrn_classifier::ChrnClassifiable,
    types::{
        boundaries::TypeBoundaryFlags,
        builtins::{BuiltinTypeMetadataKind, FloatMetadataValue, IntegerMetadataValue},
    },
};

use crate::{
    script_compiler::ScriptCompiler,
    semantic::{
        arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
        hir::hir_concepts::Type,
        preset_reporter::preset_err::PresetErr,
        type_metadata::TypeMetadataKind,
        values::Value,
    },
};

//TEST:
/// Checks if `TypeMetadataKind` can hold `Value`
pub(super) fn can_be_type(meta: &TypeMetadataKind, val: &Value) -> bool {
    match meta {
        TypeMetadataKind::Builtin(meta) => can_be_type_builtin(meta, val),
        // None of these cases should be met yet
        TypeMetadataKind::TypeDef => todo!(),
        TypeMetadataKind::Struct => todo!(),
        TypeMetadataKind::Func => todo!(),
        TypeMetadataKind::Alias => todo!(),
        TypeMetadataKind::Boundaries => todo!(),
        TypeMetadataKind::Enum => todo!(),
        TypeMetadataKind::Unknown => todo!(),
    }
}

/// Checks if `BuiltinTypeMetadataKind` can hold `Value`
///
/// NOTE: Since `BuiltinTypeMetadataKind` is purely intrinsic this does not differentiate between
/// data structures in any form, making this not the right layer for that check.
pub(super) fn can_be_type_builtin(meta: &BuiltinTypeMetadataKind, val: &Value) -> bool {
    match (meta, val) {
        // -- CUT --
        (BuiltinTypeMetadataKind::Integer(int_meta), Value::ArbitraryInt(int_val)) => {
            let fits_min = match int_meta.min {
                IntegerMetadataValue::I64(min) => *int_val >= ArbitraryIntKind::I64(min),
                IntegerMetadataValue::U64(min) => *int_val >= ArbitraryIntKind::U64(min),
                IntegerMetadataValue::I128(min) => {
                    *int_val >= ArbitraryIntKind::BigInt(IBig::from(min))
                }
                IntegerMetadataValue::U128(min) => {
                    *int_val >= ArbitraryIntKind::BigInt(IBig::from(min))
                }
                IntegerMetadataValue::Inf => true,
            };
            if !fits_min {
                return false;
            }
            let fits_max = match int_meta.max {
                IntegerMetadataValue::I64(max) => *int_val <= ArbitraryIntKind::I64(max),
                IntegerMetadataValue::U64(max) => *int_val <= ArbitraryIntKind::U64(max),
                IntegerMetadataValue::I128(max) => {
                    *int_val <= ArbitraryIntKind::BigInt(IBig::from(max))
                }
                IntegerMetadataValue::U128(max) => {
                    *int_val <= ArbitraryIntKind::BigInt(IBig::from(max))
                }
                IntegerMetadataValue::Inf => true,
            };
            fits_max
        }
        (BuiltinTypeMetadataKind::Float(float_meta), Value::ArbitraryFloat(float_val)) => {
            let fits_min = match float_meta.min {
                FloatMetadataValue::F64(min) => *float_val >= ArbitraryFloatKind::F64(min),
                FloatMetadataValue::Binary {
                    significand,
                    exp: exponent,
                } => {
                    let bound = DBig::from(IBig::from(significand) << exponent as usize);
                    *float_val >= ArbitraryFloatKind::BigFloat(bound)
                }
                FloatMetadataValue::Inf => true,
            };
            if !fits_min {
                return false;
            }
            let fits_max = match float_meta.max {
                FloatMetadataValue::F64(max) => *float_val <= ArbitraryFloatKind::F64(max),
                FloatMetadataValue::Binary { significand, exp } => {
                    let bound = DBig::from(IBig::from(significand) << exp as usize);
                    *float_val <= ArbitraryFloatKind::BigFloat(bound)
                }
                FloatMetadataValue::Inf => true,
            };
            fits_max
        }
        (BuiltinTypeMetadataKind::Str, Value::InternedStr(_))
        | (BuiltinTypeMetadataKind::Str, Value::RuntimeStr(_))
        | (BuiltinTypeMetadataKind::Char, Value::Char(_))
        | (BuiltinTypeMetadataKind::Bool, Value::Bool(_)) => true,
        // -- CUT --
        _ => false,
    }
}

//TEST:
/// Checks given type against the constraints given
pub(super) fn check_type_constraint(
    compiler: &ScriptCompiler,
    type_id: TypeId,
    ty_span: SourceSpan,
    cond_span: SourceSpan,
    visited: &mut Vec<TypeId>,
    given_constraints: TypeBoundaryFlags,
) -> Result<(), PresetErr> {
    let ty = &compiler.types[type_id].ty;
    // And here
    match ty {
        Type::Struct(struct_def) => {
            // let symbol = &script_compiler.symbols[struct_def.sym_id ];
            // let ast_id = symbol.ast_id.expect("Core should not be resolved");
            // let abs_struct = &self.ast_info.get_struct(ast_id);
            visited.push(type_id);

            // No cross module reporting so all messages are shallow in spanning
            for memb_id in &struct_def.fields {
                let field = compiler.get_field(*memb_id);
                // Not sure if this incurs any errors this time
                if visited.contains(&field.type_id) {
                    // if spanned_directive.arg.has_restrictions() {
                    //     let name = self.interner.extract_utf8_str(symbol.name_id );
                    //
                    //     let msg = format!(
                    //         "The type `{name}` cannot have `#{}` applied due to recursively relying on itself satisfying the argument",
                    //         spanned_directive.arg
                    //     );
                    //
                    //     return Err(SemanticError::General(
                    //         msg,
                    //         vec![spanned_directive.span, active_span],
                    //     ));
                    // }

                    continue;
                }

                visited.push(field.type_id);

                check_type_constraint(
                    compiler,
                    field.type_id,
                    ty_span,
                    cond_span,
                    visited,
                    given_constraints,
                )?;
            }

            Ok(())
        }
        Type::Enum(enum_def) => {
            visited.push(type_id);

            for memb_id in &enum_def.variants {
                let variant = compiler.get_variant(*memb_id);
                if let Some(inner_id) = variant.type_id {
                    visited.push(inner_id);

                    // Checking if one of it's variants are self referencing, or if the type we
                    // just came from, possibly a tuple, is referring to itself from a
                    // different context.
                    if visited.contains(&inner_id) {
                        continue;
                    }

                    check_type_constraint(
                        compiler,
                        inner_id,
                        ty_span,
                        cond_span,
                        visited,
                        given_constraints,
                    )?;
                }
            }

            Ok(())
        }
        //WARN: Suspicious
        Type::Func(_) => todo!(),
        // Not quite sure about this
        Type::Alias(alias_def) => {
            // Misleading error message
            if given_constraints.overlaps(alias_def.ty_constraints) {
                return Err(PresetErr::TypeBoundaryBoundConflict {
                    inferred: given_constraints,
                    conflicting: alias_def.ty_constraints,
                    spans: vec![ty_span, cond_span],
                });
            }
            panic!("Is does not contain given");

            Ok(())
        }
        Type::BuiltinTypeInfo(builtin_ty) => {
            //TODO: Allow optionally to choose if a condition should be shallow or not

            let constraints = builtin_ty.ty.kind().boundaries();

            if !given_constraints.overlaps(constraints) {
                return Err(PresetErr::TypeBoundaryMismatch {
                    given_constraints,
                    found_ty: builtin_ty.ty.kind().to_classified(),
                    spans: vec![ty_span, cond_span],
                });
            }

            Ok(())
        }
        Type::Boundaries(constraints) => {
            if !given_constraints.overlaps(*constraints) {
                return Err(PresetErr::TypeBoundaryBoundConflict {
                    inferred: given_constraints,
                    conflicting: *constraints,
                    spans: vec![ty_span, cond_span],
                });
            }

            Ok(())
        }
        // Type::TypeDef(type_def) => {},
        // Type::Unknown => todo!(),
        _ => unreachable!("Unreachable I think?"),
    }
}

pub fn get_type_constraints(
    compiler: &ScriptCompiler,
    type_id: TypeId,
    ty_span: SourceSpan,
    is_rec: bool,
) -> Option<TypeBoundaryFlags> {
    // Strike here
    let ty = &compiler.types[type_id].ty;
    match ty {
        Type::BuiltinTypeInfo(builtin_info) => Some(builtin_info.ty.kind().boundaries()),
        // Is it?
        Type::Struct(_) | Type::Enum(_) if !is_rec => None,
        // Have to check if every field in a given struct or enum is aligned under a constraint
        Type::Struct(struct_def) => todo!(),
        Type::Enum(enum_def) => todo!(),
        Type::Func(func_def) => Some(func_def.type_constraints),
        Type::Alias(alias_def) => todo!(),
        Type::Boundaries(ty_constraint_flags) => Some(*ty_constraint_flags),
        // Wait should this?
        Type::TypeDef(type_def) => {
            get_type_constraints(compiler, type_def.type_id, ty_span, is_rec)
        }
        Type::Deferred(deferred_ty_id) => {
            get_type_constraints(compiler, *deferred_ty_id, ty_span, is_rec)
        }
        Type::Unknown => None,
    }
}

// Nat
// Real
// Prime
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncArgConstraint {
    ArgCount(u32),
    // Ordering(OrderingType),
    DynType,
    MatchingArgumentTypes,
    /// Must be the same type as the type the condition is made for
    Numeric,
    Integer,
    Float,
    CharacterMappable,
    Bool,
    Str,
    Comparable,
    // Ok?
    SameTypeAsSelf,
    // Collection,
    // Suspicious
    Variadic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderingType {
    Greater,
    GreaterOrEq,
    LessThan,
    LessOrEq,
    Eq,
}

// impl ArgConstraint {
//     // TODO: Composable constraints for aliases
//     /// Takes in a function kind that is built in and returns it's constraints
//     pub fn from_builtin(kind: BuiltinFuncKind) -> Vec<ArgConstraint> {
//         match kind {
//             BuiltinFuncKind::IsEmpty => vec![ArgConstraint::ArgCount(0), ArgConstraint::Str],
//             BuiltinFuncKind::StartsW => {
//                 // Maybe if we got something like 0x1FF it could StartsW(0x1FF)?
//                 vec![ArgConstraint::ArgCount(1), ArgConstraint::DynType]
//             }
//             BuiltinFuncKind::EndsW => {
//                 vec![ArgConstraint::ArgCount(1), ArgConstraint::DynType]
//             }
//             BuiltinFuncKind::Contains => {
//                 vec![ArgConstraint::ArgCount(1), ArgConstraint::DynType]
//             }
//             BuiltinFuncKind::Range => {
//                 vec![
//                     ArgConstraint::ArgCount(2),
//                     ArgConstraint::Numeric,
//                     ArgConstraint::MatchingArgumentTypes,
//                 ]
//             }
//             BuiltinFuncKind::Equals => {
//                 vec![ArgConstraint::Variadic]
//             }
//             BuiltinFuncKind::IsWhitespace => {
//                 vec![ArgConstraint::ArgCount(0), ArgConstraint::CharacterMappable]
//             }
//         }
//     }
// }

impl Display for FuncArgConstraint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FuncArgConstraint::DynType => write!(f, "DynamicType"),
            FuncArgConstraint::MatchingArgumentTypes => write!(f, "MatchingArgumentType"),
            FuncArgConstraint::Numeric => write!(f, "Numeric"),
            FuncArgConstraint::Integer => write!(f, "Integer"),
            FuncArgConstraint::Float => write!(f, "Float"),
            FuncArgConstraint::Str => write!(f, "str"),
            FuncArgConstraint::ArgCount(count) => {
                if *count == 0 || *count > 1 {
                    write!(f, "{count} arguments")
                } else {
                    write!(f, "{count} argument")
                }
            }
            FuncArgConstraint::CharacterMappable => write!(f, "CharacterMappable"),
            FuncArgConstraint::Variadic => write!(f, "variadic"),
            FuncArgConstraint::Bool => write!(f, "bool"),
            FuncArgConstraint::Comparable => write!(f, "Comparable"),
            FuncArgConstraint::SameTypeAsSelf => write!(f, "Same type as self"),
        }
    }
}

// Can't really use AstId since it's not an ExprId and it would pretty much be a guess as to what
// typeexpr it came from
