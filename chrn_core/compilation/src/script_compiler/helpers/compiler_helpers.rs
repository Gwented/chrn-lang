use chrn_utils::intern::UTF8Tag;
// Not really a deep distinction from core since core is compiler generated, but core is a library
// intrinsically needed by the compiler. Directives are not a part of a library of any kind, but
// what if it was?
// Beep

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::{
    script_compiler::compiler_consts, semantic::hir::hir_directives::DirectiveUnparameterized,
};

/// Unparameterized directives dataset
pub static UNPARAMETERIZED_DIRECTIVES_DATASET: [(InternedIdUTF8, DirectiveUnparameterized);
    compiler_consts::DIRECTIVE_IGNORE_IDENT_IDX + 1] = [
    (
        intern::INTERNED_WARN.into_tagged::<UTF8Tag>(),
        DirectiveUnparameterized::Warn,
    ),
    (
        intern::INTERNED_IGNORE.into_tagged::<UTF8Tag>(),
        DirectiveUnparameterized::Ignore,
    ),
    (
        intern::INTERNED_IGNORE_IDENT.into_tagged::<UTF8Tag>(),
        DirectiveUnparameterized::IgnoreIdent,
    ),
];
