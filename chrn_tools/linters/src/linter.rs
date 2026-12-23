pub mod inconsistent_comma;
use chrn_utils::source_utils::source_diagnostic::SourceDiagnostic;
use compilation::chrn_compiler::{ChrnCompiler, chrn_compiler_store::ChrnCompilerStore};

use crate::linter_config::LinterConfig;

pub(crate) const INCONSISTENT_COMMA: u16 = 0;

pub(crate) static LINT_ARRAY: [u16; 1] = [INCONSISTENT_COMMA];

#[derive(Debug, Clone, Copy)]
pub(crate) struct LintId {
    id: u16,
}

// Not sure if this is needed since these should all be warns, probably.
#[derive(Debug, Clone, Copy)]
pub struct LintInfo {
    lint_id: LintId,
}

//TEST:
// Linterable </3
pub trait Lintable {
    fn lint(&self) -> Vec<SourceDiagnostic>;
}

pub fn run_linters(
    compiler: &ChrnCompiler,
    compiler_store: &ChrnCompilerStore,
    lint_cfg: &LinterConfig,
) {
    todo!()
}
