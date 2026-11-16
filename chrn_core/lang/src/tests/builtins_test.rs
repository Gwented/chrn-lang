use crate::types::{
    BuiltinTypeMetadataKind, FloatMetadata, FloatMetadataValue, IntegerMetadata,
    IntegerMetadataValue, builtins::BuiltinTypeKind,
};

#[test]
fn integer_metadata_preserves_finite_and_unbounded_domains() {
    let cases = [
        (
            BuiltinTypeKind::I8,
            IntegerMetadataValue::I64(-128),
            IntegerMetadataValue::I64(127),
        ),
        (
            BuiltinTypeKind::U8,
            IntegerMetadataValue::U64(0),
            IntegerMetadataValue::U64(255),
        ),
        (
            BuiltinTypeKind::I16,
            IntegerMetadataValue::I64(-32768),
            IntegerMetadataValue::I64(32767),
        ),
        (
            BuiltinTypeKind::U16,
            IntegerMetadataValue::U64(0),
            IntegerMetadataValue::U64(65535),
        ),
        (
            BuiltinTypeKind::I32,
            IntegerMetadataValue::I64(-2147483648),
            IntegerMetadataValue::I64(2147483647),
        ),
        (
            BuiltinTypeKind::U32,
            IntegerMetadataValue::U64(0),
            IntegerMetadataValue::U64(4294967295),
        ),
        (
            BuiltinTypeKind::I64,
            IntegerMetadataValue::I64(i64::MIN),
            IntegerMetadataValue::I64(i64::MAX),
        ),
        (
            BuiltinTypeKind::U64,
            IntegerMetadataValue::U64(0),
            IntegerMetadataValue::U64(u64::MAX),
        ),
        (
            BuiltinTypeKind::I128,
            IntegerMetadataValue::I128(i128::MIN),
            IntegerMetadataValue::I128(i128::MAX),
        ),
        (
            BuiltinTypeKind::U128,
            IntegerMetadataValue::U128(0),
            IntegerMetadataValue::U128(u128::MAX),
        ),
        (
            BuiltinTypeKind::IPtr,
            IntegerMetadataValue::I64(isize::MIN as i64),
            IntegerMetadataValue::I64(isize::MAX as i64),
        ),
        (
            BuiltinTypeKind::UPtr,
            IntegerMetadataValue::U64(0),
            IntegerMetadataValue::U64(usize::MAX as u64),
        ),
        (
            BuiltinTypeKind::BigInt,
            IntegerMetadataValue::Inf,
            IntegerMetadataValue::Inf,
        ),
    ];

    for (ty, min, max) in cases {
        let BuiltinTypeMetadataKind::Integer(meta) = ty.type_metadata() else {
            panic!("{ty:?}: expected integer metadata");
        };
        assert_eq!(meta, IntegerMetadata::new(min, max), "{ty:?}");
    }
}

#[test]
fn float_metadata_preserves_finite_and_unbounded_domains() {
    let cases = [
        (
            BuiltinTypeKind::F16,
            FloatMetadataValue::F64(-65504.0),
            FloatMetadataValue::F64(65504.0),
        ),
        (
            BuiltinTypeKind::F32,
            FloatMetadataValue::F64(f32::MIN as f64),
            FloatMetadataValue::F64(f32::MAX as f64),
        ),
        (
            BuiltinTypeKind::F64,
            FloatMetadataValue::F64(f64::MIN),
            FloatMetadataValue::F64(f64::MAX),
        ),
        (
            BuiltinTypeKind::F128,
            FloatMetadataValue::Binary {
                significand: -10384593717069655257060992658440191,
                exponent: 16271,
            },
            FloatMetadataValue::Binary {
                significand: 10384593717069655257060992658440191,
                exponent: 16271,
            },
        ),
        (
            BuiltinTypeKind::BigFloat,
            FloatMetadataValue::Inf,
            FloatMetadataValue::Inf,
        ),
    ];

    for (ty, min, max) in cases {
        let BuiltinTypeMetadataKind::Float(meta) = ty.type_metadata() else {
            panic!("{ty:?}: expected float metadata");
        };
        assert_eq!(meta, FloatMetadata::new(min, max), "{ty:?}");
    }
}

#[test]
fn non_numeric_metadata_preserves_builtin_kind() {
    let cases = [
        (BuiltinTypeKind::Str, BuiltinTypeMetadataKind::Str),
        (BuiltinTypeKind::Char, BuiltinTypeMetadataKind::Char),
        (BuiltinTypeKind::Bool, BuiltinTypeMetadataKind::Bool),
        (BuiltinTypeKind::Nil, BuiltinTypeMetadataKind::Nil),
        (BuiltinTypeKind::List, BuiltinTypeMetadataKind::List),
        (BuiltinTypeKind::Set, BuiltinTypeMetadataKind::Set),
        (BuiltinTypeKind::Map, BuiltinTypeMetadataKind::Map),
        (BuiltinTypeKind::Tuple, BuiltinTypeMetadataKind::Tuple),
        (BuiltinTypeKind::Runtime, BuiltinTypeMetadataKind::Runtime),
    ];

    for (ty, expected) in cases {
        assert_eq!(
            std::mem::discriminant(&ty.type_metadata()),
            std::mem::discriminant(&expected),
            "{ty:?}",
        );
    }
}
