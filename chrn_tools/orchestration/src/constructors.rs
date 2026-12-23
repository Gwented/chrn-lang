use chrn_utils::{
    core_error::ModuleInitError,
    intern::Intern,
    source_utils::source_manager::{SourceKind, SourceManager},
};
use compilation::{
    chrn_config::ChrnConfig,
    module,
    chrn_compiler::{
        ChrnCompiler, reporter::Reporter, chrn_compiler_store::ChrnCompilerStore,
    },
};

use crate::chrn_compiler_cache::ChrnCompilerCache;

/// Performs the minimum operates to create a `ChrnCompiler` and `ChrnCompilerStore`.
///
/// Supply an interner initialized with `Intern::init()` that owns all in-memory names
/// in the source manager. Previously registered sources remain available for imports.
/// If the loading stage fails critically, returns `Err(ModuleInitError)`
pub fn create_compiler(
    src_kind: SourceKind,
    interner: Intern,
    src_manager: SourceManager,
    reporter: &mut Reporter,
    cfg: ChrnConfig,
) -> Result<(ChrnCompiler, ChrnCompilerStore), ModuleInitError> {
    let (compiler, store, new_summary) =
        module::extract_all_modules(src_kind, interner, src_manager, cfg, reporter)?;
    reporter.merge_summary_safe(new_summary);
    Ok((compiler, store))
}

// Not sure if this will stay
/// Performs the minimum operates to create a `ChrnCompiler` and `ChrnCompilerStore`, then
/// creates `ChrnCompilerCache` alongside it.
///
/// Supply an interner initialized with `Intern::init()` that owns all in-memory names
/// in the source manager. Previously registered sources remain available for imports.
/// If the loading stage fails critically, returns `Err(ModuleInitError)`
pub fn create_compiler_with_cache(
    src_kind: SourceKind,
    interner: Intern,
    src_manager: SourceManager,
    reporter: &mut Reporter,
    cfg: ChrnConfig,
) -> Result<(ChrnCompiler, ChrnCompilerStore, ChrnCompilerCache), ModuleInitError> {
    let (compiler, compiler_store, new_summary) =
        module::extract_all_modules(src_kind, interner, src_manager, cfg, reporter)?;
    reporter.merge_summary_safe(new_summary);

    let cache = ChrnCompilerCache {
        mod_cache: Default::default(),
    };

    Ok((compiler, compiler_store, cache))
}
