use crate::{
    resolvers::typechecker::typechecker_concepts::ExpectedKindType, semantic::values::Value,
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
    pub constraints: Vec<FuncArgConstraint>,
}

impl FuncArg {
    pub const fn new(constraints: Vec<FuncArgConstraint>) -> Self {
        Self { constraints }
    }
}

/// Constraint that depends on more than one argument to be satisfied
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HigherFuncArgConstraint {
    /// All `InstanceType`s are the same
    AllSameInstanceType,
    // Ordering(OrderingType),
}

/// Constraint applied an individual argument
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncArgConstraint {
    /// Must align with the exact type supplied
    ExpectedType(ExpectedKindType),
    /// Must be the same type as the type the condition is made for
    SameTypeAsSelf,
    // Suspicious
    // Variadic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderingType {
    Greater,
    GreaterOrEq,
    LessThan,
    LessOrEq,
    Eq,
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
