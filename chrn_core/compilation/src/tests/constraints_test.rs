use dashu_float::DBig;
use dashu_int::IBig;
use lang::types::builtins::{
    BuiltinType, BuiltinTypeKind, FloatMetadataValue, FloatMetadataValueRange,
    IntegerMetadataValue, IntegerMetadataValueRange,
};

use crate::{
    constraints::can_be_type_builtin,
    semantic::{
        arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
        hir::hir_symbols::hir_funcs::{
            FloatMetadataValueRangeWithInterval, IntegerConstraint, IntervalKind,
        },
        type_metadata,
        values::Value,
    },
};

#[test]
fn builtin_integer_ranges_accept_endpoints_and_reject_adjacent_values() {
    let cases = [
        (
            BuiltinType::I128,
            IBig::from(i128::MIN),
            IBig::from(i128::MAX),
        ),
        (BuiltinType::U128, IBig::from(0), IBig::from(u128::MAX)),
    ];

    for (ty, min, max) in cases {
        let meta = type_metadata::get_type_metadata_builtin(&ty);
        for (val, expected) in [
            (&min - 1, false),
            (&min + 1, true),
            (min, true),
            (&max - 1, true),
            (max.clone(), true),
            (&max + 1, false),
        ] {
            let val = Value::ArbitraryInt(ArbitraryIntKind::BigInt(val));
            assert_eq!(
                can_be_type_builtin(&meta, &val),
                expected,
                "{ty:?}: {val:?}"
            );
        }
    }

    let meta = type_metadata::get_type_metadata_builtin(&BuiltinType::BigInt);
    for val in [IBig::from(1) << 256, -(IBig::from(1) << 256)] {
        assert!(can_be_type_builtin(
            &meta,
            &Value::ArbitraryInt(ArbitraryIntKind::BigInt(val))
        ));
    }
}

#[test]
fn integer_argument_range_includes_both_endpoints() {
    let constraint = IntegerConstraint::new(Some(IntegerMetadataValueRange::new(
        IntegerMetadataValue::I128(i128::MIN),
        IntegerMetadataValue::U128(u128::MAX),
    )));
    let min = IBig::from(i128::MIN);
    let max = IBig::from(u128::MAX);
    for (val, in_left, in_right) in [
        (&min - 1, false, true),
        (min, true, true),
        (max.clone(), true, true),
        (max + 1, true, false),
    ] {
        let val = ArbitraryIntKind::BigInt(val);
        assert_eq!(constraint.in_left_range(&val), in_left, "{val:?}");
        assert_eq!(constraint.in_right_range(&val), in_right, "{val:?}");
    }
}

#[test]
fn builtin_float_ranges_use_both_bounds_and_keep_bigfloat_unbounded() {
    let meta = type_metadata::get_type_metadata_builtin(&BuiltinType::F16);
    for (val, expected) in [
        (-65505.0, false),
        (-65504.0, true),
        (0.0, true),
        (65504.0, true),
        (65505.0, false),
    ] {
        let val = Value::ArbitraryFloat(ArbitraryFloatKind::F64(val));
        assert_eq!(can_be_type_builtin(&meta, &val), expected, "f16: {val:?}");
    }

    let max = (IBig::from(1) << 16384) - (IBig::from(1) << 16271);
    let meta = type_metadata::get_type_metadata_builtin(&BuiltinType::F128);
    for (val, expected) in [
        (-&max - 1, false),
        (-&max, true),
        (-&max + 1, true),
        (IBig::from(0), true),
        (&max - 1, true),
        (max.clone(), true),
        (&max + 1, false),
    ] {
        let val = Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(DBig::from(val)));
        assert_eq!(can_be_type_builtin(&meta, &val), expected, "f128: {val:?}");
    }

    let meta = type_metadata::get_type_metadata_builtin(&BuiltinType::BigFloat);
    for val in [&max * 2, -&max * 2] {
        let val = Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(DBig::from(val)));
        assert!(can_be_type_builtin(&meta, &val));
    }
}

#[test]
fn float_argument_range_skips_unbounded_endpoints() {
    let upper_bounded = FloatMetadataValueRangeWithInterval::new(
        IntervalKind::Exclusive,
        IntervalKind::Exclusive,
        FloatMetadataValueRange::new(FloatMetadataValue::Inf, FloatMetadataValue::F64(0.0)),
    );
    let lower_bounded = FloatMetadataValueRangeWithInterval::new(
        IntervalKind::Exclusive,
        IntervalKind::Exclusive,
        FloatMetadataValueRange::new(FloatMetadataValue::F64(0.0), FloatMetadataValue::Inf),
    );

    assert!(upper_bounded.in_left_range(&ArbitraryFloatKind::F64(f64::NEG_INFINITY)));
    assert!(lower_bounded.in_right_range(&ArbitraryFloatKind::F64(f64::INFINITY)));
    assert!(!upper_bounded.in_right_range(&ArbitraryFloatKind::F64(0.0)));
    assert!(!lower_bounded.in_left_range(&ArbitraryFloatKind::F64(0.0)));
}
