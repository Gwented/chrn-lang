use dashu_float::DBig;
use dashu_int::IBig;
use lang::types::builtins::{
    FloatMetadataValue, FloatMetadataValueRange, IntegerMetadataValue, IntegerMetadataValueRange,
};

use crate::{
    resolvers::typechecker::typechecker_concepts::ExpectedKindType,
    semantic::arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
};

/// Metadata for a set of arguments
#[derive(Debug)]
pub struct FuncArgLayout {
    // Variadic will change this.
    /// Arguments are in order with how checks should be done, i.e.,
    /// args[0] = arg1, args[1] = arg2, etc., unless a variadic constraint expresses otherwise.
    pub args: Vec<FuncArg>,
    // pub arg_len: u32,
    // I think this is fine because we can do the same as before where first we check the
    // individiuals args and their constraints. After we can check the highers where if it's
    // expecting arg1 and 2 to be ascending order we can just check it there. But not sure about it
    // being that specific in requesting specific arguments be a specific- well why not though?
    // :(
    /// Constraints that need to apply relationship checks across several arguments, such
    /// as arg1 should be the same type as arg2.
    pub higher_arg_constraints: Vec<HigherFuncArgConstraint>,
}

impl FuncArgLayout {
    pub const fn new(
        args: Vec<FuncArg>,
        // arg_len: u32,
        higher_arg_constraints: Vec<HigherFuncArgConstraint>,
    ) -> Self {
        Self {
            args,
            // arg_len,
            higher_arg_constraints,
        }
    }
}

/// Individual function argument
#[derive(Debug)]
pub struct FuncArg {
    /// Constraints specifically applied to types
    pub ty_constraints: Vec<FuncArgTypeConstraint>,
    /// Constraints specifically applied to values
    pub val_constraints: Vec<FuncArgValConstraint>,
}

impl FuncArg {
    pub const fn new(
        ty_constraints: Vec<FuncArgTypeConstraint>,
        val_constraints: Vec<FuncArgValConstraint>,
    ) -> Self {
        Self {
            ty_constraints,
            val_constraints,
        }
    }
}

/// Constraint that depends on more than one argument to be satisfied
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HigherFuncArgConstraint {
    /// All args are the same `FuncSpecificType`
    AllSameFuncType,
    // Ordering(OrderingType),
}

// Maybe ordering should be given to indiviudal arguments where they say
// "MustBeGreaterThan::Idx(0)"
// Sure.
/// Constraint applied an individual argument only accounting for type rules
#[derive(Debug, Clone, PartialEq)]
pub enum FuncArgTypeConstraint {
    /// Must align with the exact type supplied
    ExpectedType(ExpectedKindType),
    /// Must be the same type as the type the condition is made for
    SameTypeAsSelf,
    // Suspicious
    // Variadic,
}

/// Constraint applied an individual argument only value semantics
#[derive(Debug, Clone)]
pub enum FuncArgValConstraint {
    IntegerConstraint(IntegerConstraint),
    FloatConstraint(FloatConstraint),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum IntervalKind {
    Inclusive,
    Exclusive,
}

// Has these explicit constriant types since having individual outer variants if any other
// integer/float checks are added wouldn;t ecanpsulates clasese jdla
#[derive(Debug, Clone)]
pub struct IntegerConstraint {
    pub range: Option<IntegerMetadataValueRange>,
}

impl IntegerConstraint {
    pub const fn new(range: Option<IntegerMetadataValueRange>) -> Self {
        Self { range }
    }

    pub fn in_left_range(&self, val: &ArbitraryIntKind) -> bool {
        self.range
            .and_then(|range| Self::int_bound(range.start))
            .is_none_or(|bound| val >= &bound)
    }

    pub fn in_right_range(&self, val: &ArbitraryIntKind) -> bool {
        self.range
            .and_then(|range| Self::int_bound(range.end))
            .is_none_or(|bound| val <= &bound)
    }

    fn int_bound(bound: IntegerMetadataValue) -> Option<ArbitraryIntKind> {
        let bound = match bound {
            IntegerMetadataValue::I64(bound) => ArbitraryIntKind::I64(bound),
            IntegerMetadataValue::U64(bound) => ArbitraryIntKind::U64(bound),
            IntegerMetadataValue::I128(bound) => ArbitraryIntKind::BigInt(IBig::from(bound)),
            IntegerMetadataValue::U128(bound) => ArbitraryIntKind::BigInt(IBig::from(bound)),
            IntegerMetadataValue::Inf => return None,
        };
        Some(bound)
    }
}

// Lost it.
#[derive(Debug, Clone)]
pub struct FloatMetadataValueRangeWithInterval {
    pub left: IntervalKind,
    pub right: IntervalKind,
    pub range: FloatMetadataValueRange,
}

impl FloatMetadataValueRangeWithInterval {
    pub const fn new(
        left: IntervalKind,
        right: IntervalKind,
        range: FloatMetadataValueRange,
    ) -> Self {
        Self { left, right, range }
    }

    pub fn in_left_range(&self, val: &ArbitraryFloatKind) -> bool {
        let Some(bound) = Self::float_bound(self.range.start) else {
            return true;
        };
        match self.left {
            IntervalKind::Inclusive => val >= &bound,
            IntervalKind::Exclusive => val > &bound,
        }
    }

    pub fn in_right_range(&self, val: &ArbitraryFloatKind) -> bool {
        let Some(bound) = Self::float_bound(self.range.end) else {
            return true;
        };
        match self.right {
            IntervalKind::Inclusive => val <= &bound,
            IntervalKind::Exclusive => val < &bound,
        }
    }

    fn float_bound(bound: FloatMetadataValue) -> Option<ArbitraryFloatKind> {
        let bound = match bound {
            FloatMetadataValue::F64(bound) => ArbitraryFloatKind::F64(bound),
            FloatMetadataValue::Binary { significand, exp } => {
                let bound = IBig::from(significand) << exp as usize;
                ArbitraryFloatKind::BigFloat(DBig::from(bound))
            }
            FloatMetadataValue::Inf => return None,
        };
        Some(bound)
    }
}

#[derive(Debug, Clone)]
pub struct FloatConstraint {
    pub range: Option<FloatMetadataValueRangeWithInterval>,
}

impl FloatConstraint {
    pub const fn new(range: Option<FloatMetadataValueRangeWithInterval>) -> Self {
        Self { range }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderingType {
    Greater,
    GreaterOrEq,
    LessThan,
    LessOrEq,
    Eq,
}

pub fn intrinsic_is_empty() {
    todo!()
}

// Probably no longer valid
// impl std::fmt::Display for FuncArgConstraint {
//     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
//         match self {
//             FuncArgConstraint::Variadic => write!(f, "variadic"),
//             FuncArgConstraint::SameTypeAsSelf => write!(f, "Same type as self"),
//             FuncArgConstraint::ExpectedType(expected_kind_type) => todo!(),
//         }
//     }
// }
