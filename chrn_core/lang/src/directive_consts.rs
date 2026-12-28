//TEST:

use chrn_utils::intern;

//// If a new directive is added ensure this is updated

//Should this just store it's interned ids?
/// All directive identifiers
pub static BUILTIN_DIRECTIVE_STRS: [&str; 5] = [
    intern::index_interner_typed(intern::INTERNED_WARN_ON_ERR),
    intern::index_interner_typed(intern::INTERNED_IGNORE),
    intern::index_interner_typed(intern::INTERNED_MAX_NUMERIC_BITS),
    intern::index_interner_typed(intern::INTERNED_IGNORE_IDENT),
    intern::index_interner_typed(intern::INTERNED_ERR_ON_WARN),
];
