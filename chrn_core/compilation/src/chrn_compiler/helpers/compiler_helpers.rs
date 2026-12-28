// Not really a deep distinction from core since core is compiler generated, but core is a library
// intrinsically needed by the compiler. Directives are not a part of a library of any kind, but
// what if it was?
// Beep

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::{
    chrn_compiler::compiler_consts, semantic::hir::hir_directives::DirectiveUnparameterized,
};

/// Unparameterized directives dataset
pub static UNPARAMETERIZED_DIRECTIVES_DATASET: [(InternedIdUTF8, DirectiveUnparameterized);
    compiler_consts::DIRECTIVE_PRELOAD_LEN] = [
    (
        intern::INTERNED_WARN_ON_ERR,
        DirectiveUnparameterized::WarnOnErr,
    ),
    (intern::INTERNED_IGNORE, DirectiveUnparameterized::Ignore),
    (
        intern::INTERNED_IGNORE_IDENT,
        DirectiveUnparameterized::IgnoreIdent,
    ),
    (
        intern::INTERNED_ERR_ON_WARN,
        DirectiveUnparameterized::ErrOnWarn,
    ),
];

const _: () = {
    let mut i = 0;
    while i < UNPARAMETERIZED_DIRECTIVES_DATASET.len() {
        assert!(
            compiler_consts::directive_to_id_const(&UNPARAMETERIZED_DIRECTIVES_DATASET[i].1).id
                as usize
                == i
        );
        i += 1;
    }
};
