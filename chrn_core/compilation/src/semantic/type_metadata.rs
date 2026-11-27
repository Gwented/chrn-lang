use chrn_utils::{arena::Arena, id_types::TypeId};
use lang::types::builtins::{
    BuiltinType, BuiltinTypeKind, BuiltinTypeMetadataKind, FloatMetadata, FloatMetadataValue,
    IntegerMetadata, IntegerMetadataValue,
};

use crate::semantic::hir::hir_concepts::{Type, TypeInfo};

// pub const fn new_list(elems: &'static BuiltinTypeMetadataKind) -> TypeMetadataKind {
//     TypeMetadataKind::Builtin(BuiltinTypeMetadataKind::List(elems))
// }

//TEST: Not sure what `TypeMetadataKind` will turn into so this is extremely theoritcal
// This is just to get through what is needed currently.
pub fn get_type_metadata(types: &Arena<TypeInfo, TypeId>, mut type_id: TypeId) -> TypeMetadataKind {
    let type_id = Type::grind_type(types, type_id);
    match &types[type_id].ty {
        Type::BuiltinTypeInfo(info) => {
            TypeMetadataKind::Builtin(get_type_metadata_builtin(&info.ty))
        }
        Type::Func(func_def) => todo!(),
        // Neither of these bottom should be possible currently.
        Type::Alias(alias_def) => todo!(),
        Type::Enum(enum_def) => todo!(),
        Type::Struct(struct_def) => todo!(),
        Type::Boundaries(boundaries) => todo!(),
        Type::Unknown => todo!(),
        // Grind handles `TypeDef`
        Type::TypeDef(_) | Type::Deferred(_) => unreachable!(),
    }
}

pub const fn get_type_metadata_builtin(ty: &BuiltinType) -> BuiltinTypeMetadataKind {
    match ty {
        BuiltinType::I8 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I64(i8::MIN as i64),
                IntegerMetadataValue::I64(i8::MAX as i64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::U8 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U64(u8::MIN as u64),
                IntegerMetadataValue::U64(u8::MAX as u64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::I16 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I64(i16::MIN as i64),
                IntegerMetadataValue::I64(i16::MAX as i64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::U16 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U64(u16::MIN as u64),
                IntegerMetadataValue::U64(u16::MAX as u64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::I32 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I64(i32::MIN as i64),
                IntegerMetadataValue::I64(i32::MAX as i64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::U32 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U64(u32::MIN as u64),
                IntegerMetadataValue::U64(u32::MAX as u64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::I64 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I64(i64::MIN),
                IntegerMetadataValue::I64(i64::MAX),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::U64 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U64(u64::MIN),
                IntegerMetadataValue::U64(u64::MAX),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::I128 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I128(i128::MIN),
                IntegerMetadataValue::I128(i128::MAX),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        // Would rather not hold "i128" plainly
        BuiltinType::U128 => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U128(u128::MIN),
                IntegerMetadataValue::U128(u128::MAX),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::IPtr => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::I64(isize::MIN as i64),
                IntegerMetadataValue::I64(isize::MAX as i64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::UPtr => {
            let meta = IntegerMetadata::new(
                IntegerMetadataValue::U64(usize::MIN as u64),
                IntegerMetadataValue::U64(usize::MAX as u64),
            );
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::F16 => {
            let meta = FloatMetadata::new(
                FloatMetadataValue::F64(-65504.0),
                FloatMetadataValue::F64(65504.0),
            );
            BuiltinTypeMetadataKind::Float(meta)
        }
        BuiltinType::F32 => {
            let meta = FloatMetadata::new(
                FloatMetadataValue::F64(f32::MIN as f64),
                FloatMetadataValue::F64(f32::MAX as f64),
            );
            BuiltinTypeMetadataKind::Float(meta)
        }
        BuiltinType::F64 => {
            let meta = FloatMetadata::new(
                FloatMetadataValue::F64(f64::MIN),
                FloatMetadataValue::F64(f64::MAX),
            );
            BuiltinTypeMetadataKind::Float(meta)
        }
        //TODO:
        BuiltinType::F128 => {
            let significand = (1_i128 << 113) - 1;
            let meta = FloatMetadata::new(
                FloatMetadataValue::Binary {
                    significand: -significand,
                    exp: 16271,
                },
                FloatMetadataValue::Binary {
                    significand,
                    exp: 16271,
                },
            );
            BuiltinTypeMetadataKind::Float(meta)
        }
        BuiltinType::BigInt => {
            let meta = IntegerMetadata::new(IntegerMetadataValue::Inf, IntegerMetadataValue::Inf);
            BuiltinTypeMetadataKind::Integer(meta)
        }
        BuiltinType::BigFloat => {
            let meta = FloatMetadata::new(FloatMetadataValue::Inf, FloatMetadataValue::Inf);
            BuiltinTypeMetadataKind::Float(meta)
        }
        BuiltinType::Str => BuiltinTypeMetadataKind::Str,
        BuiltinType::Char => BuiltinTypeMetadataKind::Char,
        BuiltinType::Nil => BuiltinTypeMetadataKind::Nil,
        BuiltinType::Bool => BuiltinTypeMetadataKind::Bool,
        BuiltinType::Runtime => BuiltinTypeMetadataKind::Runtime,
        //TODO:
        BuiltinType::List(_) => BuiltinTypeMetadataKind::List,

        BuiltinType::Set(_) => BuiltinTypeMetadataKind::Set,
        BuiltinType::Map(_, _) => BuiltinTypeMetadataKind::Map,
        BuiltinType::Tuple(_) => BuiltinTypeMetadataKind::Tuple,
    }
}

#[derive(Debug)]
pub enum TypeMetadataKind {
    Builtin(BuiltinTypeMetadataKind),
    // TODO:
    TypeDef,
    Struct,
    Func,
    Alias,
    Boundaries,
    Enum,
    // Should this be a `None` instead of explicitly depicted?
    Unknown,
}
