use chrn_utils::id_types::InternedId;
use chrn_utils::intern::UTF8Tag;
use chrn_utils::{
    id_types::{InternedIdUTF8, TypeId},
    intern,
};

use crate::{
    chrn_classifier::{ChrnClassifiable, ChrnClassified},
    types::boundaries::TypeBoundaryFlags,
};

pub static BUILTIN_TYPE_ARRAY: [&str; 27] = [
    "i8", "u8", "i16", "u16", "f16", "i32", "u32", "f32", "i64", "u64", "f64", "i128", "u128",
    "f128", "iptr", "uptr", "char", "str", "bool", "nil", "BigInt", "BigFloat", "List", "Map",
    "Set", "Tuple", "Runtime",
];

#[derive(Debug, Clone)]
pub enum BuiltinType {
    I8,
    U8,
    I16,
    U16,
    F16,
    I32,
    U32,
    F32,
    I64,
    U64,
    F64,
    I128,
    U128,
    F128,
    IPtr,
    UPtr,
    Bool,
    Nil,
    Char,
    Str,
    BigInt,
    BigFloat,
    List(TypeId),
    Map(TypeId, TypeId),
    Set(TypeId),
    Tuple(Vec<TypeId>),
    //TODO: Runtime should either disallow all conditions and only take in unrestricted arguments, or
    //be type inferred, given arguments or conditions
    Runtime,
}

impl BuiltinType {
    /// Returns the corresponding builtin type from a pre-determined interned id (Excluding data
    /// structures)
    pub fn try_from_interned_id(id: u32) -> Option<BuiltinType> {
        match id {
            intern::INTERNED_I8 => Some(BuiltinType::I8),
            intern::INTERNED_U8 => Some(BuiltinType::U8),
            intern::INTERNED_I16 => Some(BuiltinType::I16),
            intern::INTERNED_U16 => Some(BuiltinType::U16),
            intern::INTERNED_F16 => Some(BuiltinType::F16),
            intern::INTERNED_I32 => Some(BuiltinType::I32),
            intern::INTERNED_U32 => Some(BuiltinType::U32),
            intern::INTERNED_F32 => Some(BuiltinType::F32),
            intern::INTERNED_I64 => Some(BuiltinType::I64),
            intern::INTERNED_U64 => Some(BuiltinType::U64),
            intern::INTERNED_F64 => Some(BuiltinType::F64),
            intern::INTERNED_I128 => Some(BuiltinType::I128),
            intern::INTERNED_U128 => Some(BuiltinType::U128),
            intern::INTERNED_F128 => Some(BuiltinType::F128),
            intern::INTERNED_IPTR => Some(BuiltinType::IPtr),
            intern::INTERNED_UPTR => Some(BuiltinType::UPtr),
            intern::INTERNED_BOOL => Some(BuiltinType::Bool),
            intern::INTERNED_NIL => Some(BuiltinType::Nil),
            intern::INTERNED_CHAR => Some(BuiltinType::Char),
            intern::INTERNED_STR => Some(BuiltinType::Str),
            intern::INTERNED_BIGINT => Some(BuiltinType::BigInt),
            intern::INTERNED_BIGFLOAT => Some(BuiltinType::BigFloat),
            intern::INTERNED_RUNTIME => Some(BuiltinType::Runtime),
            _ => None,
        }
    }

    // pub const fn type_metadata(&self) -> BuiltinTypeMetadataKind {
    //     match self {
    //         BuiltinType::I8 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I64(i8::MIN as i64),
    //                 IntegerMetadataValue::I64(i8::MAX as i64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::U8 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U64(u8::MIN as u64),
    //                 IntegerMetadataValue::U64(u8::MAX as u64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::I16 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I64(i16::MIN as i64),
    //                 IntegerMetadataValue::I64(i16::MAX as i64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::U16 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U64(u16::MIN as u64),
    //                 IntegerMetadataValue::U64(u16::MAX as u64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::I32 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I64(i32::MIN as i64),
    //                 IntegerMetadataValue::I64(i32::MAX as i64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::U32 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U64(u32::MIN as u64),
    //                 IntegerMetadataValue::U64(u32::MAX as u64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::I64 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I64(i64::MIN),
    //                 IntegerMetadataValue::I64(i64::MAX),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::U64 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U64(u64::MIN),
    //                 IntegerMetadataValue::U64(u64::MAX),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::I128 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I128(i128::MIN),
    //                 IntegerMetadataValue::I128(i128::MAX),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         // Would rather not hold "i128" plainly
    //         BuiltinType::U128 => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U128(u128::MIN),
    //                 IntegerMetadataValue::U128(u128::MAX),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::IPtr => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::I64(isize::MIN as i64),
    //                 IntegerMetadataValue::I64(isize::MAX as i64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::UPtr => {
    //             let meta = IntegerMetadata::new(
    //                 IntegerMetadataValue::U64(usize::MIN as u64),
    //                 IntegerMetadataValue::U64(usize::MAX as u64),
    //             );
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::F16 => {
    //             let meta = FloatMetadata::new(
    //                 FloatMetadataValue::F64(-65504.0),
    //                 FloatMetadataValue::F64(65504.0),
    //             );
    //             BuiltinTypeMetadataKind::Float(meta)
    //         }
    //         BuiltinType::F32 => {
    //             let meta = FloatMetadata::new(
    //                 FloatMetadataValue::F64(f32::MIN as f64),
    //                 FloatMetadataValue::F64(f32::MAX as f64),
    //             );
    //             BuiltinTypeMetadataKind::Float(meta)
    //         }
    //         BuiltinType::F64 => {
    //             let meta = FloatMetadata::new(
    //                 FloatMetadataValue::F64(f64::MIN),
    //                 FloatMetadataValue::F64(f64::MAX),
    //             );
    //             BuiltinTypeMetadataKind::Float(meta)
    //         }
    //         //TODO:
    //         BuiltinType::F128 => {
    //             let significand = (1_i128 << 113) - 1;
    //             let meta = FloatMetadata::new(
    //                 FloatMetadataValue::Binary {
    //                     significand: -significand,
    //                     exponent: 16271,
    //                 },
    //                 FloatMetadataValue::Binary {
    //                     significand,
    //                     exponent: 16271,
    //                 },
    //             );
    //             BuiltinTypeMetadataKind::Float(meta)
    //         }
    //         BuiltinType::BigInt => {
    //             let meta =
    //                 IntegerMetadata::new(IntegerMetadataValue::Inf, IntegerMetadataValue::Inf);
    //             BuiltinTypeMetadataKind::Integer(meta)
    //         }
    //         BuiltinType::BigFloat => {
    //             let meta = FloatMetadata::new(FloatMetadataValue::Inf, FloatMetadataValue::Inf);
    //             BuiltinTypeMetadataKind::Float(meta)
    //         }
    //         BuiltinType::Str => BuiltinTypeMetadataKind::Str,
    //         BuiltinType::Char => BuiltinTypeMetadataKind::Char,
    //         BuiltinType::Nil => BuiltinTypeMetadataKind::Nil,
    //         BuiltinType::Bool => BuiltinTypeMetadataKind::Bool,
    //         BuiltinType::Runtime => BuiltinTypeMetadataKind::Runtime,
    //         //TODO:
    //         BuiltinType::List(type_id) => todo!(),
    //         BuiltinType::Set(type_id) => BuiltinTypeMetadataKind::Set,
    //         BuiltinType::Map(k, v) => BuiltinTypeMetadataKind::Map,
    //         BuiltinType::Tuple(type_ids) => BuiltinTypeMetadataKind::Tuple,
    //     }
    // }

    /// Returns corresponding `BuiltinTypeKind`
    pub const fn kind(&self) -> BuiltinTypeKind {
        match self {
            BuiltinType::I8 => BuiltinTypeKind::I8,
            BuiltinType::U8 => BuiltinTypeKind::U8,
            BuiltinType::I16 => BuiltinTypeKind::I16,
            BuiltinType::U16 => BuiltinTypeKind::U16,
            BuiltinType::F16 => BuiltinTypeKind::F16,
            BuiltinType::I32 => BuiltinTypeKind::I32,
            BuiltinType::U32 => BuiltinTypeKind::U32,
            BuiltinType::F32 => BuiltinTypeKind::F32,
            BuiltinType::I64 => BuiltinTypeKind::I64,
            BuiltinType::U64 => BuiltinTypeKind::U64,
            BuiltinType::F64 => BuiltinTypeKind::F64,
            BuiltinType::I128 => BuiltinTypeKind::I128,
            BuiltinType::U128 => BuiltinTypeKind::U128,
            BuiltinType::F128 => BuiltinTypeKind::F128,
            BuiltinType::IPtr => BuiltinTypeKind::IPtr,
            BuiltinType::UPtr => BuiltinTypeKind::UPtr,
            BuiltinType::Bool => BuiltinTypeKind::Bool,
            BuiltinType::Nil => BuiltinTypeKind::Nil,
            BuiltinType::Char => BuiltinTypeKind::Char,
            BuiltinType::Str => BuiltinTypeKind::Str,
            BuiltinType::BigInt => BuiltinTypeKind::BigInt,
            BuiltinType::BigFloat => BuiltinTypeKind::BigFloat,
            BuiltinType::Runtime => BuiltinTypeKind::Runtime,
            BuiltinType::List(_) => BuiltinTypeKind::List,
            BuiltinType::Set(_) => BuiltinTypeKind::Set,
            BuiltinType::Map(_, _) => BuiltinTypeKind::Map,
            BuiltinType::Tuple(_) => BuiltinTypeKind::Tuple,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinTypeKind {
    I8,
    U8,
    I16,
    U16,
    F16,
    I32,
    U32,
    F32,
    I64,
    U64,
    F64,
    I128,
    U128,
    F128,
    IPtr,
    UPtr,
    Str,
    Char,
    Nil,
    Bool,
    BigInt,
    BigFloat,
    List,
    Set,
    Map,
    Tuple,
    Runtime,
}

impl ChrnClassifiable for BuiltinTypeKind {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            BuiltinTypeKind::I8 => ChrnClassified::I8,
            BuiltinTypeKind::U8 => ChrnClassified::U8,
            BuiltinTypeKind::I16 => ChrnClassified::I16,
            BuiltinTypeKind::U16 => ChrnClassified::U16,
            BuiltinTypeKind::F16 => ChrnClassified::F16,
            BuiltinTypeKind::I32 => ChrnClassified::I32,
            BuiltinTypeKind::U32 => ChrnClassified::U32,
            BuiltinTypeKind::F32 => ChrnClassified::F32,
            BuiltinTypeKind::I64 => ChrnClassified::I64,
            BuiltinTypeKind::U64 => ChrnClassified::U64,
            BuiltinTypeKind::F64 => ChrnClassified::F64,
            BuiltinTypeKind::I128 => ChrnClassified::I128,
            BuiltinTypeKind::U128 => ChrnClassified::U128,
            BuiltinTypeKind::F128 => ChrnClassified::F128,
            BuiltinTypeKind::IPtr => ChrnClassified::IPtr,
            BuiltinTypeKind::UPtr => ChrnClassified::UPtr,
            BuiltinTypeKind::Str => ChrnClassified::Str,
            BuiltinTypeKind::Char => ChrnClassified::Char,
            BuiltinTypeKind::Nil => ChrnClassified::Nil,
            BuiltinTypeKind::Bool => ChrnClassified::Bool,
            BuiltinTypeKind::BigInt => ChrnClassified::BigInt,
            BuiltinTypeKind::BigFloat => ChrnClassified::BigFloat,
            BuiltinTypeKind::List => ChrnClassified::List,
            BuiltinTypeKind::Set => ChrnClassified::Set,
            BuiltinTypeKind::Map => ChrnClassified::Map,
            BuiltinTypeKind::Runtime => ChrnClassified::Runtime,
            BuiltinTypeKind::Tuple => ChrnClassified::Tuple,
        }
    }
}

impl BuiltinTypeKind {
    //TODO: Since type metadata needs to reflect more complicated type constraints, it may need to
    //naturally be the "bits: u32, signed,...." for numerics since we need to be able to return
    //metadata that extends to big values accurately
    //Also maybe consider making consts instead of rebuilding these everytime? If it matters.
    /// Returns intrinsic `BuiltinTypeMetadataKind`
    pub const fn type_metadata(&self) -> BuiltinTypeMetadataKind {
        match self {
            BuiltinTypeKind::I8 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I64(i8::MIN as i64),
                    IntegerMetadataValue::I64(i8::MAX as i64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::U8 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U64(u8::MIN as u64),
                    IntegerMetadataValue::U64(u8::MAX as u64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::I16 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I64(i16::MIN as i64),
                    IntegerMetadataValue::I64(i16::MAX as i64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::U16 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U64(u16::MIN as u64),
                    IntegerMetadataValue::U64(u16::MAX as u64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::I32 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I64(i32::MIN as i64),
                    IntegerMetadataValue::I64(i32::MAX as i64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::U32 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U64(u32::MIN as u64),
                    IntegerMetadataValue::U64(u32::MAX as u64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::I64 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I64(i64::MIN),
                    IntegerMetadataValue::I64(i64::MAX),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::U64 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U64(u64::MIN),
                    IntegerMetadataValue::U64(u64::MAX),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::I128 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I128(i128::MIN),
                    IntegerMetadataValue::I128(i128::MAX),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            // Would rather not hold "i128" plainly
            BuiltinTypeKind::U128 => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U128(u128::MIN),
                    IntegerMetadataValue::U128(u128::MAX),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::IPtr => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::I64(isize::MIN as i64),
                    IntegerMetadataValue::I64(isize::MAX as i64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::UPtr => {
                let meta = IntegerMetadata::new(
                    IntegerMetadataValue::U64(usize::MIN as u64),
                    IntegerMetadataValue::U64(usize::MAX as u64),
                );
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::F16 => {
                let meta = FloatMetadata::new(
                    FloatMetadataValue::F64(-65504.0),
                    FloatMetadataValue::F64(65504.0),
                );
                BuiltinTypeMetadataKind::Float(meta)
            }
            BuiltinTypeKind::F32 => {
                let meta = FloatMetadata::new(
                    FloatMetadataValue::F64(f32::MIN as f64),
                    FloatMetadataValue::F64(f32::MAX as f64),
                );
                BuiltinTypeMetadataKind::Float(meta)
            }
            BuiltinTypeKind::F64 => {
                let meta = FloatMetadata::new(
                    FloatMetadataValue::F64(f64::MIN),
                    FloatMetadataValue::F64(f64::MAX),
                );
                BuiltinTypeMetadataKind::Float(meta)
            }
            BuiltinTypeKind::F128 => {
                // The largest finite binary128 value is (2^113 - 1) * 2^16271.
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
            BuiltinTypeKind::BigInt => {
                let meta =
                    IntegerMetadata::new(IntegerMetadataValue::Inf, IntegerMetadataValue::Inf);
                BuiltinTypeMetadataKind::Integer(meta)
            }
            BuiltinTypeKind::BigFloat => {
                let meta = FloatMetadata::new(FloatMetadataValue::Inf, FloatMetadataValue::Inf);
                BuiltinTypeMetadataKind::Float(meta)
            }
            BuiltinTypeKind::Str => BuiltinTypeMetadataKind::Str,
            BuiltinTypeKind::Char => BuiltinTypeMetadataKind::Char,
            BuiltinTypeKind::Nil => BuiltinTypeMetadataKind::Nil,
            BuiltinTypeKind::Bool => BuiltinTypeMetadataKind::Bool,
            //TODO: Who?
            BuiltinTypeKind::List => BuiltinTypeMetadataKind::List,
            BuiltinTypeKind::Set => BuiltinTypeMetadataKind::Set,
            BuiltinTypeKind::Map => BuiltinTypeMetadataKind::Map,
            BuiltinTypeKind::Tuple => BuiltinTypeMetadataKind::Tuple,
            BuiltinTypeKind::Runtime => BuiltinTypeMetadataKind::Runtime,
        }
    }

    pub fn name_id(self) -> InternedIdUTF8 {
        let id = match self {
            BuiltinTypeKind::I8 => intern::INTERNED_I8,
            BuiltinTypeKind::U8 => intern::INTERNED_U8,
            BuiltinTypeKind::I16 => intern::INTERNED_I16,
            BuiltinTypeKind::U16 => intern::INTERNED_U16,
            BuiltinTypeKind::F16 => intern::INTERNED_F16,
            BuiltinTypeKind::I32 => intern::INTERNED_I32,
            BuiltinTypeKind::U32 => intern::INTERNED_U32,
            BuiltinTypeKind::F32 => intern::INTERNED_F32,
            BuiltinTypeKind::I64 => intern::INTERNED_I64,
            BuiltinTypeKind::U64 => intern::INTERNED_U64,
            BuiltinTypeKind::F64 => intern::INTERNED_F64,
            BuiltinTypeKind::I128 => intern::INTERNED_I128,
            BuiltinTypeKind::U128 => intern::INTERNED_U128,
            BuiltinTypeKind::F128 => intern::INTERNED_F128,
            BuiltinTypeKind::IPtr => intern::INTERNED_IPTR,
            BuiltinTypeKind::UPtr => intern::INTERNED_UPTR,
            BuiltinTypeKind::Str => intern::INTERNED_STR,
            BuiltinTypeKind::Char => intern::INTERNED_CHAR,
            BuiltinTypeKind::Nil => intern::INTERNED_NIL,
            BuiltinTypeKind::Bool => intern::INTERNED_BOOL,
            BuiltinTypeKind::BigInt => intern::INTERNED_BIGINT,
            BuiltinTypeKind::BigFloat => intern::INTERNED_BIGFLOAT,
            BuiltinTypeKind::List => intern::INTERNED_LIST,
            BuiltinTypeKind::Set => intern::INTERNED_SET,
            BuiltinTypeKind::Map => intern::INTERNED_MAP,
            BuiltinTypeKind::Tuple => intern::INTERNED_TUPLE,
            BuiltinTypeKind::Runtime => intern::INTERNED_RUNTIME,
        };
        InternedId::new(id).into_tagged::<UTF8Tag>()
    }

    pub fn try_from_interned_id(id: u32) -> Option<BuiltinTypeKind> {
        match id {
            intern::INTERNED_I8 => Some(BuiltinTypeKind::I8),
            intern::INTERNED_U8 => Some(BuiltinTypeKind::U8),
            intern::INTERNED_I16 => Some(BuiltinTypeKind::I16),
            intern::INTERNED_U16 => Some(BuiltinTypeKind::U16),
            intern::INTERNED_F16 => Some(BuiltinTypeKind::F16),
            intern::INTERNED_I32 => Some(BuiltinTypeKind::I32),
            intern::INTERNED_U32 => Some(BuiltinTypeKind::U32),
            intern::INTERNED_F32 => Some(BuiltinTypeKind::F32),
            intern::INTERNED_I64 => Some(BuiltinTypeKind::I64),
            intern::INTERNED_U64 => Some(BuiltinTypeKind::U64),
            intern::INTERNED_F64 => Some(BuiltinTypeKind::F64),
            intern::INTERNED_I128 => Some(BuiltinTypeKind::I128),
            intern::INTERNED_U128 => Some(BuiltinTypeKind::U128),
            intern::INTERNED_F128 => Some(BuiltinTypeKind::F128),
            intern::INTERNED_IPTR => Some(BuiltinTypeKind::IPtr),
            intern::INTERNED_UPTR => Some(BuiltinTypeKind::UPtr),
            intern::INTERNED_BOOL => Some(BuiltinTypeKind::Bool),
            intern::INTERNED_NIL => Some(BuiltinTypeKind::Nil),
            intern::INTERNED_CHAR => Some(BuiltinTypeKind::Char),
            intern::INTERNED_STR => Some(BuiltinTypeKind::Str),
            intern::INTERNED_BIGINT => Some(BuiltinTypeKind::BigInt),
            intern::INTERNED_BIGFLOAT => Some(BuiltinTypeKind::BigFloat),
            intern::INTERNED_LIST => Some(BuiltinTypeKind::List),
            intern::INTERNED_MAP => Some(BuiltinTypeKind::Map),
            intern::INTERNED_SET => Some(BuiltinTypeKind::Set),
            intern::INTERNED_TUPLE => Some(BuiltinTypeKind::Tuple),
            _ => None,
        }
    }

    //NOTE: UPDATE WHEN NEW CONSTRAINT IS MADE
    //No
    /// Retrieves non-recursive constraints associated with type
    pub fn boundaries(self) -> TypeBoundaryFlags {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::BigInt => {
                TypeBoundaryFlags::SIGNED_INTEGER
                    | TypeBoundaryFlags::INTEGER
                    | TypeBoundaryFlags::RANGED
                    | TypeBoundaryFlags::NUMERIC
                    | TypeBoundaryFlags::COMPARABLE
            }
            BuiltinTypeKind::U8
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::UPtr => {
                TypeBoundaryFlags::UNSIGNED_INTEGER
                    | TypeBoundaryFlags::INTEGER
                    | TypeBoundaryFlags::RANGED
                    | TypeBoundaryFlags::NUMERIC
                    | TypeBoundaryFlags::COMPARABLE
            }
            BuiltinTypeKind::F16
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::BigFloat => {
                TypeBoundaryFlags::FLOAT
                    | TypeBoundaryFlags::RANGED
                    | TypeBoundaryFlags::NUMERIC
                    | TypeBoundaryFlags::COMPARABLE
            }
            BuiltinTypeKind::Str => {
                TypeBoundaryFlags::STR
                    | TypeBoundaryFlags::HAS_LEN
                    | TypeBoundaryFlags::RANGED
                    | TypeBoundaryFlags::COMPARABLE
                    | TypeBoundaryFlags::CHARACTER_MAPPABLE
            }
            BuiltinTypeKind::Char => {
                TypeBoundaryFlags::CHAR
                    | TypeBoundaryFlags::HAS_LEN
                    | TypeBoundaryFlags::RANGED
                    | TypeBoundaryFlags::COMPARABLE
                    | TypeBoundaryFlags::CHARACTER_MAPPABLE
            }
            BuiltinTypeKind::Bool => TypeBoundaryFlags::COMPARABLE,
            // "non-recursive" because may allow recursive finding of inner of list if labeled
            // explicitly but not sure
            BuiltinTypeKind::List | BuiltinTypeKind::Set | BuiltinTypeKind::Tuple => {
                TypeBoundaryFlags::HAS_LEN
                    | TypeBoundaryFlags::RANGED
                    // | type_constraints::COMPARABLE
                    | TypeBoundaryFlags::CHARACTER_MAPPABLE
                    | TypeBoundaryFlags::COLLECTION
            }
            BuiltinTypeKind::Map => {
                TypeBoundaryFlags::HAS_LEN
                    | TypeBoundaryFlags::RANGED
                    // | type_constraints::COMPARABLE
                    | TypeBoundaryFlags::COLLECTION
            }
            // Maybe make this a 0
            // type_constraints::SIGNED_INTEGER
            //     | type_constraints::UNSIGNED_INTEGER
            //     | type_constraints::FLOAT
            //     | type_constraints::BOOL
            //     | type_constraints::STR
            //     | type_constraints::CHAR
            //     | type_constraints::ANY
            //     | type_constraints::COMPARABLE
            //     | type_constraints::CHARACTER_MAPPABLE
            //     | type_constraints::HAS_LEN
            //     | type_constraints::INTEGER
            //     | type_constraints::NUMERIC
            //     | type_constraints::RANGED
            //     | type_constraints::COLLECTION
            //     | type_constraints::ORDERED
            // Not sure about this
            BuiltinTypeKind::Nil => TypeBoundaryFlags::NIL,
            BuiltinTypeKind::Runtime => TypeBoundaryFlags::RUNTIME,
        }
    }

    pub fn metadata(&self) {}

    pub fn is_numeric(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::U8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::F16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::UPtr
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::BigFloat
            | BuiltinTypeKind::Runtime => true,
            BuiltinTypeKind::Bool
            | BuiltinTypeKind::Nil
            | BuiltinTypeKind::Char
            | BuiltinTypeKind::Str
            | BuiltinTypeKind::List
            | BuiltinTypeKind::Set
            | BuiltinTypeKind::Map
            | BuiltinTypeKind::Tuple => false,
        }
    }

    pub fn is_integer(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::U8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::UPtr
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_signed_integer(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_unsigned_integer(&self) -> bool {
        match self {
            BuiltinTypeKind::U8
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::UPtr
            // Shoult this be included? UnsignedBigInt? WHAT?
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_ranged(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::U8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::F16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::UPtr
            | BuiltinTypeKind::Str
            | BuiltinTypeKind::Char
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::BigFloat
            | BuiltinTypeKind::List
            | BuiltinTypeKind::Set
            | BuiltinTypeKind::Map
            | BuiltinTypeKind::Tuple
            | BuiltinTypeKind::Runtime => true,
            BuiltinTypeKind::Nil | BuiltinTypeKind::Bool => false,
        }
    }

    pub fn is_comparable(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::U8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::F16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::UPtr
            | BuiltinTypeKind::Str
            | BuiltinTypeKind::Char
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::BigFloat
            | BuiltinTypeKind::Nil
            | BuiltinTypeKind::Bool
            | BuiltinTypeKind::Runtime => true,
            BuiltinTypeKind::List
            | BuiltinTypeKind::Set
            | BuiltinTypeKind::Map
            | BuiltinTypeKind::Tuple => false,
        }
    }

    pub fn is_float(&self) -> bool {
        match self {
            BuiltinTypeKind::F16
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::BigFloat
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_character_mappable(&self) -> bool {
        match self {
            BuiltinTypeKind::Str | BuiltinTypeKind::Char | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn has_len(&self) -> bool {
        match self {
            BuiltinTypeKind::Str
            | BuiltinTypeKind::Char
            | BuiltinTypeKind::List
            | BuiltinTypeKind::Set
            | BuiltinTypeKind::Map
            | BuiltinTypeKind::Tuple
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_collection(&self) -> bool {
        match self {
            BuiltinTypeKind::Str
            | BuiltinTypeKind::List
            | BuiltinTypeKind::Set
            | BuiltinTypeKind::Map
            | BuiltinTypeKind::Tuple
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }

    pub fn is_ordered(&self) -> bool {
        match self {
            BuiltinTypeKind::I8
            | BuiltinTypeKind::U8
            | BuiltinTypeKind::I16
            | BuiltinTypeKind::U16
            | BuiltinTypeKind::F16
            | BuiltinTypeKind::I32
            | BuiltinTypeKind::U32
            | BuiltinTypeKind::F32
            | BuiltinTypeKind::I64
            | BuiltinTypeKind::U64
            | BuiltinTypeKind::F64
            | BuiltinTypeKind::I128
            | BuiltinTypeKind::U128
            | BuiltinTypeKind::F128
            | BuiltinTypeKind::IPtr
            | BuiltinTypeKind::UPtr
            | BuiltinTypeKind::BigInt
            | BuiltinTypeKind::BigFloat
            | BuiltinTypeKind::Runtime => true,
            _ => false,
        }
    }
}

//TEST: Since ids can't be stored for types -DW@$ should the type ids even be storing data structure
//data? Str doesn't store the data for a reason, so..
enum DataStructureKind {
    List,
    Map,
    Set,
    Tuple,
}

#[derive(Debug)]
pub enum BuiltinTypeMetadataKind {
    Integer(IntegerMetadata),
    Float(FloatMetadata),
    // May do more with these
    Str,
    Char,
    Bool,
    Nil,
    List,
    Set,
    Map,
    Tuple,
    Runtime,
    //TODO: not sure yet
    // Func(SymbolId),
    // Tuple(Vec<ValueInfoId>),
    // List(Vec<ValueInfoId>),
    // Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegerMetadataValue {
    I64(i64),
    U64(u64),
    I128(i128),
    U128(u128),
    Inf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloatMetadataValue {
    F64(f64),
    // What if we instead used just an internal F128?
    // sign, exp, fract, exponent bias
    /// Exact value significand * 2^exp
    Binary {
        significand: i128,
        exp: u32,
    },
    Inf,
}

//NOTE: May re-use `IntegerRangeKind`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntegerMetadata {
    pub min: IntegerMetadataValue,
    pub max: IntegerMetadataValue,
}

impl IntegerMetadata {
    pub const fn new(min: IntegerMetadataValue, max: IntegerMetadataValue) -> Self {
        Self { min, max }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatMetadata {
    pub min: FloatMetadataValue,
    pub max: FloatMetadataValue,
}

impl FloatMetadata {
    pub const fn new(min: FloatMetadataValue, max: FloatMetadataValue) -> Self {
        Self { min, max }
    }
}

impl From<IntegerMetadata> for BuiltinTypeMetadataKind {
    fn from(v: IntegerMetadata) -> Self {
        BuiltinTypeMetadataKind::Integer(v)
    }
}

impl From<FloatMetadata> for BuiltinTypeMetadataKind {
    fn from(v: FloatMetadata) -> Self {
        BuiltinTypeMetadataKind::Float(v)
    }
}
