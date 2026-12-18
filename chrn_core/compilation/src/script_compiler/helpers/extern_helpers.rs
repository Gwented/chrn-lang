//! Holds `ExternType` instantiation helpers
use chrn_utils::{id_types::InternedId, intern::UTF8Tag};
pub mod java_helpers;
pub mod rust_helpers;
use lang::types::externs::ExternPlatformType;

use crate::{
    lookup::scopes::scopes_concepts::ScopeType,
    script_compiler::helpers::instantiation_symbols::{
        InstantiationNamespace, InstantiationSymbolBase, InstantiationSymbolKind,
        InstantiationSymbolOrigin,
    },
};

//NOTE: The "entry" naming is so that `register_all_instantiation_bases(...)` can conveniently
//iterate over a dataset that has different initial namespaces.

/// All known namespaces for external types like for "c::unsinged_long_long_int" and "java::int"
pub static ALL_EXTERN_NAMESPACES_DATASET: [&[InstantiationSymbolBase]; 2] = [
    &java_helpers::JAVA_NAMESPACE_ENTRY,
    &rust_helpers::RUST_NAMESPACE_ENTRY,
];

// Expected defaults for extern types
const EXTERN_SYM_ORIGIN: InstantiationSymbolOrigin = InstantiationSymbolOrigin::Compiler;
const EXTERN_SCOPE_TYPE: ScopeType = ScopeType::Compiler;
const EXTERN_IS_PRIV: bool = true;

/// Constructor helper for `InstantiationSymbolBase` namespaces in an extern type context
const fn new_extern_namespace(
    name_id: InternedId,
    syms: &'static [InstantiationSymbolBase],
) -> InstantiationSymbolBase {
    InstantiationSymbolBase::new(
        name_id.into_tagged::<UTF8Tag>(),
        EXTERN_SYM_ORIGIN,
        EXTERN_SCOPE_TYPE,
        Some(InstantiationNamespace::new(syms)),
        EXTERN_IS_PRIV,
        InstantiationSymbolKind::Namespace,
    )
}

/// Constructor helper for `InstantiationSymbolBase` extern types
const fn new_extern_sym(
    name_id: InternedId,
    extern_ty: ExternPlatformType,
) -> InstantiationSymbolBase {
    InstantiationSymbolBase::new(
        name_id.into_tagged::<UTF8Tag>(),
        EXTERN_SYM_ORIGIN,
        EXTERN_SCOPE_TYPE,
        None,
        EXTERN_IS_PRIV,
        InstantiationSymbolKind::ExternType(extern_ty),
    )
}

// /// Frame data retention for loading extern kinds iteratively
// pub struct ExternFrame {
//     pub scope_id: ScopeId,
//     pub extern_kinds: &'static [ExternKind],
//     pub pos: usize,
// }
//
// impl ExternFrame {
//     pub fn new(scope_id: ScopeId, extern_kinds: &'static [ExternKind], pos: usize) -> Self {
//         Self {
//             scope_id,
//             extern_kinds,
//             pos,
//         }
//     }
// }
