//TEST:

use chrn_utils::intern::{self, UTF8Tag};

//// If a new directive is added ensure this is updated

//Should this just store it's interned ids?
/// All directive identifiers
pub static BUILTIN_DIRECTIVE_STRS: [&str; 4] = [
    intern::index_interner_typed(intern::INTERNED_WARN.into_tagged::<UTF8Tag>()),
    intern::index_interner_typed(intern::INTERNED_IGNORE.into_tagged::<UTF8Tag>()),
    intern::index_interner_typed(intern::INTERNED_MAX_NUMERIC_BITS.into_tagged::<UTF8Tag>()),
    intern::index_interner_typed(intern::INTERNED_IGNORE_IDENT.into_tagged::<UTF8Tag>()),
];
