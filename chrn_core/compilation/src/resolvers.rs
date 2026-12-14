pub mod constraint_resolver;
pub mod member_resolver;
pub mod name_resolver;
pub mod resolver_env;
pub mod resolver_state;
pub mod type_resolver;
pub mod typechecker;

const USER_SYMBOL_EXPECTED: &str = "Should be user symbols only";
const USER_DEFINED_TYPE_EXPECTED: &str = "Should be user defined";
