//! Document and import analysis, diagnostic conversion, and publication.
//!
//! Background diagnostics and interactive requests share the blocking analysis
//! path. Only current, fully analyzed states and their dependency edges enter the
//! cache. Background tasks publish only while their generation is current.

use chrn_utils::source_utils::source_diagnostic::DiagnosticLevel;
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_manager::SourceManager;
use compilation::config_loader::{ConfigLoader, ConfigLoaderOutput};
use compilation::lexer::Lexer;
use compilation::module::{
    ensure_not_reserved,
    module_concepts::{
        ImportKind, Module, ModuleFlagMetadata, ModuleKind, ModuleState, UserModuleMetadata,
    },
    module_finder::ModuleFinder,
};
use parking_lot::RwLock;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_lsp::Client;
use tower_lsp::lsp_types;

use chrn_utils::arena::Arena;
use chrn_utils::core_error::{self, ConfigLoadError};
use chrn_utils::err_codes::ErrorCode;
use chrn_utils::id_types::{InternedIdUTF8, ModuleId, SourceId, SourceRegionId};
use chrn_utils::intern::Intern;
use chrn_utils::source_utils::source_diagnostic::SourceDiagnostic;
use chrn_utils::source_utils::source_diagnostic::{SourceDiagnosticSink, SourceDiagnosticSummary};
use chrn_utils::source_utils::source_manager::SourceKind;
use chrn_utils::source_utils::source_region::SourceRegion;
use chrn_utils::source_utils::source_span::SourceSpan;
use compilation::chrn_config::ChrnConfig;
use std::io::Cursor;
use tower_lsp::lsp_types::Url;

use crate::state::{DocumentCache, DocumentState, STATE_LOCK_TIMEOUT};

const MAX_DIAGS_CACHE_SIZE: usize = 100;

/// Most core diagnostics converted for a single publish.
///
/// The CLI budgets its `Reporter` at 80 (`chrn::MAX_DIAGNOSTICS`) because it dumps
/// every diagnostic into a terminal. An editor renders them into a scrollable panel
/// and jumps between them, so the ceiling here is higher — but there still has to be
/// one: a publish serialises the whole set, and an unbounded list is both a memory
/// and a notification-size problem on a pathological file.
pub(crate) const MAX_DIAGNOSTICS: usize = 500;

/// Evicts entries from the diagnostics cache if it has reached [`MAX_DIAGS_CACHE_SIZE`].
///
/// When the cache is full, ten extra entries are removed so the eviction does not
/// happen on every subsequent insert.  The eviction order is unspecified (HashMap
/// iteration order).
fn evict_cache_if_needed(cache: &mut HashMap<String, u64>) {
    if cache.len() >= MAX_DIAGS_CACHE_SIZE {
        let to_remove = cache.len() - MAX_DIAGS_CACHE_SIZE + 10;
        let keys_to_remove: Vec<String> = cache.keys().take(to_remove).cloned().collect();
        for key in keys_to_remove {
            cache.remove(&key);
        }
    }
}

/// Converts a config loader failure for the entry source.
pub(crate) fn config_load_error_to_diagnostics(
    err: ConfigLoadError,
    text: &str,
    script_start: usize,
) -> Vec<lsp_types::Diagnostic> {
    let source = "chrn-config";
    match err {
        ConfigLoadError::Diagnostic(diag) => {
            let script_starts = HashMap::from([(diag.src_id, script_start)]);
            let lines = crate::text::LineIndex::new(text);
            let mut diagnostics = Vec::new();
            push_diagnostic_inner(
                &mut diagnostics,
                &[diag],
                &script_starts,
                &lines,
                text.len(),
                source,
                None,
            );
            diagnostics
        }
        ConfigLoadError::IO(io) => vec![lsp_types::Diagnostic {
            severity: Some(lsp_types::DiagnosticSeverity::ERROR),
            source: Some(source.to_string()),
            message: io.to_string(),
            ..Default::default()
        }],
    }
}

/// Module-resolution results gathered outside the [`DocumentState`] write lock.
///
/// Keeping this work out of `ensure_analyzed` breaks the lock-order inversion that
/// caused deadlocks: `ensure_analyzed` used to hold the per-document write lock while
/// calling back into `DocumentCache::get_text`.
pub(crate) struct ModuleResolution {
    /// Main module region (id 0).
    pub main_region: SourceRegion,
    /// Main module descriptor.
    pub main_mod: Module,
    /// Imported module descriptors; indexed by `ModuleId::id - 1`.
    pub sub_mods: Vec<Module>,
    /// Imported module regions; ids are `1..=sub_mods.len()`.
    pub sub_regions: Vec<SourceRegion>,
    /// Config/import diagnostics collected during resolution.
    pub config_errors: SourceDiagnosticSummary,
    /// URI strings of every imported module, for dependency registration.
    pub imported_uris: Vec<String>,
}

/// The filesystem path a document URI names.
///
/// [`Url::path`] stays percent-encoded, so it is not the path to register: a document
/// under `/my dir/a.chrn` comes back as `/my%20dir/a.chrn`. Every entry point that
/// registers a document path must go through here, or the same file is registered twice
/// under two different [`PathId`]s and region lookup, definition paths and self-import
/// detection all split depending on which entry point analyzed the document.
///
/// The encoded form is the fallback for a URI that names no file at all (a
/// non-`file:` scheme), which keeps a path id available for diagnostics.
pub(crate) fn uri_to_path(uri: &Url) -> PathBuf {
    uri.to_file_path()
        .unwrap_or_else(|_| PathBuf::from(uri.path()))
}

/// A document whose lexical data and imported modules have been resolved, but whose
/// compiler pipeline has not yet run.
pub(crate) struct PreparedDocument {
    pub state: DocumentState,
    pub resolution: ModuleResolution,
    pub dependency_snapshots: Vec<(String, Option<Arc<String>>)>,
}

fn same_text(left: &Arc<String>, right: &Arc<String>) -> bool {
    Arc::ptr_eq(left, right) || left == right
}

fn dependency_snapshots_are_current(
    snapshots: &[(String, Option<Arc<String>>)],
    open_docs: &RwLock<HashMap<String, Arc<String>>>,
) -> bool {
    let docs = open_docs.read();
    snapshots.iter().all(|(uri, observed)| {
        let current = docs.get(uri);
        match (observed, current) {
            (Some(observed), Some(current)) => same_text(observed, current),
            (None, None) => true,
            _ => false,
        }
    })
}

/// Resolves all imported modules for `text` and builds a pre-analysis [`DocumentState`].
///
/// This function performs all work that needs to touch [`DocumentCache`] (for in-memory
/// copies of imported files) or disk.  It is intentionally synchronous and does NOT
/// acquire any `DocumentState` lock, so it can safely call `DocumentCache::get_text`
/// without risking the deadlock described in [`ModuleResolution`].
///
/// The source manager is the one used for the initial config load of `main_region`.
/// Keep it through module resolution and move it into the resulting `DocumentState`,
/// so every region and diagnostic retains the same source identity.
///
/// `main_state` must reflect the outcome of the caller's config load (`Loaded` on
/// `Success`, `BrokenRegion` on `Broken`), matching how `extract_main` states the
/// main module.  Later stages treat a non-`Loaded` module exactly like the
/// orchestrator does: its region is not re-lexed/parsed, so config diagnostics are
/// not duplicated by parser cascades over the malformed region bytes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_document_modules(
    text: Arc<String>,
    main_region: SourceRegion,
    main_state: ModuleState,
    chrn_cfg: &mut ChrnConfig,
    doc_cache: &DocumentCache,
    open_docs: &RwLock<HashMap<String, Arc<String>>>,
    version: u64,
    mut interner: Intern,
    mut src_manager: SourceManager,
) -> PreparedDocument {
    let main_src_id = main_region.src_id;

    // The lexer is given the *relative* `src_bytes` (the script section only) and
    // the *absolute* `script_start` (the byte position in the file where the
    // script section starts). Token spans are produced relative to `src_bytes`,
    // which is what the parser/compiler expect. The LSP later converts these
    // relative spans to absolute file positions using `script_start` whenever it
    // needs to surface them as LSP `Position`s.
    let lex_output = Lexer::new(
        SourceRegionId::new(0),
        main_src_id,
        &main_region.src_bytes,
        main_region.script_start,
        chrn_cfg,
    )
    .tokenize(&mut interner);
    let tokens = lex_output.toks;
    let trivia = lex_output.trivia;

    let name_id = match src_manager.extract_source(main_src_id) {
        SourceKind::Path(source) => {
            // Match core extraction: dotted file names bind their first prefix.
            let name = source
                .path
                .file_prefix()
                .and_then(|s| s.to_str())
                .unwrap_or("<unnamed>");
            interner.intern_str(name)
        }
        SourceKind::InMemory(source) => source.name_id,
    };

    let (bind, main_imports, mut finder_summary) =
        ModuleFinder::new(&main_region.src_bytes, chrn_cfg, &main_region)
            .collect_imports(&mut interner, &mut src_manager);

    let mut config_errors = SourceDiagnosticSummary::default();
    if let Err(builder) = ensure_not_reserved(name_id, main_src_id) {
        config_errors.push_diag(builder.build());
    }
    if !finder_summary.diags.is_empty() {
        config_errors.append_summary(&mut finder_summary);
    }

    let main_mod = Module::new(
        name_id,
        main_state,
        ModuleFlagMetadata::FLAG_DEFAULT,
        ModuleId::new(0),
        bind,
        main_imports,
        ModuleKind::User(UserModuleMetadata::new(SourceRegionId::new(0))),
    );

    let mut sub_diags = Vec::new();
    let mut dependency_snapshots = Vec::new();
    let (main_mod, sub_mods, sub_regions) = resolve_modules_lsp(
        main_mod,
        main_src_id,
        chrn_cfg,
        &mut interner,
        &mut src_manager,
        doc_cache,
        open_docs,
        &mut dependency_snapshots,
        &mut sub_diags,
    );

    if !sub_diags.is_empty() {
        absorb_diags(&mut config_errors, &mut sub_diags);
    }

    // Failed loads are dependencies too: repairing their source must invalidate
    // the importer even when no child module could be created.
    let imported_uris = dependency_snapshots
        .iter()
        .map(|(uri, _)| uri.clone())
        .collect();

    let state = DocumentState::new(
        Arc::clone(&text),
        tokens,
        trivia,
        interner,
        src_manager,
        main_region.script_start,
        main_region.serial_start,
        version,
    );

    PreparedDocument {
        state,
        dependency_snapshots,
        resolution: ModuleResolution {
            main_region,
            main_mod,
            sub_mods,
            sub_regions,
            config_errors,
            imported_uris,
        },
    }
}

/// Runs background analysis on the bounded blocking pool and publishes diagnostics.
#[allow(clippy::too_many_arguments)]
pub async fn analyze_and_publish_task(
    client: Client,
    uri: Url,
    text: Arc<String>,
    diags_cache: Arc<Mutex<HashMap<String, u64>>>,
    doc_cache: Arc<DocumentCache>,
    pending_versions: Arc<RwLock<HashMap<String, u64>>>,
    open_docs: Arc<RwLock<HashMap<String, Arc<String>>>>,
    analysis_slots: Arc<tokio::sync::Semaphore>,
    version: u64,
) {
    let Ok(permit) = analysis_slots.acquire_owned().await else {
        return;
    };
    let publish_uri = uri.clone();
    let publish_versions = Arc::clone(&pending_versions);
    let analysis = tokio::task::spawn_blocking(move || {
        // Keep the permit in the blocking job. Aborting the async owner detaches a
        // running blocking task, so dropping it in the outer future would allow
        // later jobs to exceed the concurrency bound.
        let _permit = permit;
        match analyze_document(
            &uri,
            text,
            &doc_cache,
            &pending_versions,
            &open_docs,
            Some(version),
        )? {
            Ok(state) => Some(
                state
                    .try_read_for(STATE_LOCK_TIMEOUT)?
                    .get_lsp_diagnostics(),
            ),
            Err(diagnostics) => Some(diagnostics),
        }
    })
    .await;

    let Ok(Some(lsp_diags)) = analysis else {
        return;
    };
    publish_if_current(
        &client,
        &publish_uri,
        lsp_diags,
        &diags_cache,
        &publish_versions,
        version,
    )
    .await;
}

pub(crate) fn version_is_current(
    pending_versions: &RwLock<HashMap<String, u64>>,
    uri: &Url,
    version: u64,
) -> bool {
    matches!(pending_versions.read().get(uri.as_ref()), Some(&current) if current == version)
}

/// Analyze a coherent text and import snapshot before making it visible to readers.
pub(crate) fn analyze_document(
    uri: &Url,
    text: Arc<String>,
    doc_cache: &DocumentCache,
    pending_versions: &RwLock<HashMap<String, u64>>,
    open_docs: &RwLock<HashMap<String, Arc<String>>>,
    generation: Option<u64>,
) -> Option<Result<Arc<RwLock<DocumentState>>, Vec<lsp_types::Diagnostic>>> {
    let is_current = || {
        let docs = open_docs.read();
        let current_generation = pending_versions.read().get(uri.as_ref()).copied();
        current_generation == generation
            && match docs.get(uri.as_ref()) {
                Some(current) => generation.is_some() && same_text(current, &text),
                None => generation.is_none(),
            }
    };
    loop {
        if !is_current() {
            return None;
        }
        if let Some(state) = doc_cache.get_analyzed(uri.as_ref(), &text) {
            return Some(Ok(state));
        }

        let mut chrn_cfg = ChrnConfig::default();
        let interner = Intern::init();
        let mut src_manager = SourceManager::new();
        let src_id = src_manager.register_path(&uri_to_path(uri)).inner();
        let (region, main_state, mut config_errors) = match ConfigLoader::new(
            SourceRegionId::new(0),
            Cursor::new(text.as_bytes()),
            src_id,
            &chrn_cfg,
        )
        .load_config()
        {
            ConfigLoaderOutput::Success(region, summary) => (region, ModuleState::Loaded, summary),
            ConfigLoaderOutput::Broken(region, err) => {
                let mut summary = SourceDiagnosticSummary::default();
                match err {
                    ConfigLoadError::Diagnostic(diag) => summary.push_diag(diag),
                    ConfigLoadError::IO(err) => summary.push_diag(
                        SourceDiagnostic::builder(
                            None,
                            DiagnosticLevel::Error,
                            err.to_string(),
                            src_id,
                        )
                        .build(),
                    ),
                }
                (region, ModuleState::BrokenRegion, summary)
            }
            ConfigLoaderOutput::UnrecoverableErr(err) => {
                return is_current().then(|| Err(config_load_error_to_diagnostics(err, &text, 0)));
            }
        };

        let mut prepared = resolve_document_modules(
            Arc::clone(&text),
            region,
            main_state,
            &mut chrn_cfg,
            doc_cache,
            open_docs,
            generation.unwrap_or_default(),
            interner,
            src_manager,
        );
        config_errors.append_summary(&mut prepared.resolution.config_errors);
        prepared.resolution.config_errors = config_errors;
        let dependencies = prepared
            .state
            .ensure_analyzed(prepared.resolution)
            .unwrap_or_default();

        // Commit the state and its dependency edges together. If a dependency
        // changed before the commit, retry: the edit may have had no edge to
        // invalidate yet.
        if let Some(state) = doc_cache.insert_analyzed_when(
            uri.as_ref(),
            prepared.state,
            dependencies,
            generation.is_some(),
            || {
                is_current()
                    && dependency_snapshots_are_current(&prepared.dependency_snapshots, open_docs)
            },
        ) {
            return Some(Ok(state));
        }
    }
}

/// Publish only current results. Serialize sending and recording the digest
/// so the cache always describes the last notification, even if an edit lands
/// during the send.
async fn publish_if_current(
    client: &Client,
    uri: &Url,
    lsp_diags: Vec<lsp_types::Diagnostic>,
    diags_cache: &Mutex<HashMap<String, u64>>,
    pending_versions: &RwLock<HashMap<String, u64>>,
    version: u64,
) {
    let digest = serde_json::to_string(&lsp_diags).ok().map(|serialized| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serialized.hash(&mut hasher);
        hasher.finish()
    });

    let mut cache = diags_cache.lock().await;
    if !version_is_current(pending_versions, uri, version)
        || digest.is_some_and(|digest| cache.get(uri.as_str()) == Some(&digest))
    {
        return;
    }

    // Cancellation can interrupt the send after the transport enqueues it.
    // Until the send completes, the previous digest cannot deduplicate a publish.
    cache.remove(uri.as_str());
    client
        .publish_diagnostics(uri.clone(), lsp_diags, None)
        .await;
    if let Some(digest) = digest {
        evict_cache_if_needed(&mut cache);
        cache.insert(uri.to_string(), digest);
    }
}

/// Folds loose diagnostics into `summary`, keeping its warn/error counts in step.
///
/// `SourceDiagnosticSummary` only absorbs other summaries, but the import worklist
/// accumulates bare `SourceDiagnostic`s from several sources, so the counts have to
/// be re-derived from each diagnostic's own level.
pub(crate) fn absorb_diags(
    summary: &mut SourceDiagnosticSummary,
    diags: &mut Vec<SourceDiagnostic>,
) {
    for diag in diags.iter() {
        summary.increment_from_level(diag.level);
    }
    summary.diags.append(diags);
}

/// Indexes each region's absolute script start by its owning source ID.
/// Regions and diagnostics must use the same source manager. Sources without a
/// region retain the caller's zero-offset fallback.
pub(crate) fn region_script_starts(
    arena: &Arena<SourceRegion, SourceRegionId>,
) -> HashMap<SourceId, usize> {
    let mut starts = HashMap::with_capacity(arena.items.len());
    for region in &arena.items {
        starts.entry(region.src_id).or_insert(region.script_start);
    }
    starts
}

/// Converts a slice of core [`SourceDiagnostic`] values and appends the resulting LSP
/// diagnostics to `lsp_diags`.
///
/// For each core diagnostic the function emits:
/// * One primary diagnostic at the primary annotation span (or `(0,0)` if absent).
/// * One additional diagnostic per secondary annotation with its span.
/// * One `INFORMATION`-severity diagnostic per note (at the primary span).
/// * One `HINT`-severity diagnostic per help message (at the primary span).
///
/// # Region resolution
///
/// Each `SourceDiagnostic` carries a `src_id` identifying which source the
/// diagnostic came from. The byte spans in its annotations are offsets into
/// *that* file's bytes, not the main document's. To produce a correct LSP
/// range, we look up the matching [`SourceRegion`](chrn_utils::source_utils::source_region::SourceRegion)
/// in `arena` and convert the span against that region's text.
///
/// Diagnostics whose `src_id` does not match any region (e.g., compiler-intrinsic
/// diagnostics, or regions that have been evicted) fall back to `fallback_text`.
///
/// # Parameters
/// * `lsp_diags`        — Output vector; diagnostics are appended, not replaced.
/// * `diags`            — Core diagnostics produced by parsing / name-resolution / type-checking.
/// * `arena`            — Region arena for the document being analyzed; used to resolve
///   the correct source text per diagnostic.
/// * `fallback_text`    — Main document text, used when no matching region is found.
/// * `fallback_doc_len` — Length of the main document, used to clamp spans safely.
/// * `source`           — Value for the LSP `source` field (e.g., `"chrn-parser"`).
///
/// Production callers convert whole stage batches through
/// [`push_diagnostic_inner`] with one shared line table; this wrapper exists for
/// callers converting a single diagnostic list in isolation (the tests).
#[cfg(test)]
pub(crate) fn push_diagnostic(
    lsp_diags: &mut Vec<tower_lsp::lsp_types::Diagnostic>,
    diags: &[SourceDiagnostic],
    arena: &Arena<SourceRegion, SourceRegionId>,
    fallback_text: &str,
    fallback_doc_len: usize,
    source: &str,
) {
    if diags.is_empty() {
        return;
    }

    let script_starts = region_script_starts(arena);
    let lines = crate::text::LineIndex::new(fallback_text);
    push_diagnostic_inner(
        lsp_diags,
        diags,
        &script_starts,
        &lines,
        fallback_doc_len,
        source,
        None,
    );
}

/// Where a diagnostic that belongs to another file is shown, and how it is labelled.
///
/// Diagnostics carry spans into their *own* region, so an imported module's spans are
/// meaningless against the document being published. Rather than convert them anyway,
/// the diagnostic is anchored on the import in this document that pulls that module
/// in, and its message names the file it actually came from.
pub(crate) struct ForeignOrigin {
    /// Span, relative to this document's region, of the import that (possibly
    /// transitively) pulls the owning module in. `None` anchors at the file start.
    pub anchor: Option<SourceSpan>,
    /// File name the diagnostic actually belongs to, prefixed onto the message.
    pub label: String,
}

/// The main document's identity plus every foreign file it can attribute a diagnostic to.
///
/// A `src_id` absent from `origins` is not foreign — it is a compiler-intrinsic
/// diagnostic with no region of its own, which keeps the existing fallback.
pub(crate) struct ForeignContext<'a> {
    pub main_src_id: SourceId,
    pub origins: &'a HashMap<SourceId, ForeignOrigin>,
}

/// Converts one diagnostic that belongs to another file into a single LSP diagnostic
/// anchored in the document being published.
///
/// Annotations are dropped: they point into the other file, so re-anchoring each of
/// them here would stack duplicates on the import. Notes and help are folded into the
/// message instead, where they stay readable without a position of their own.
fn push_foreign_diagnostic(
    lsp_diags: &mut Vec<tower_lsp::lsp_types::Diagnostic>,
    core_diag: &SourceDiagnostic,
    origin: &ForeignOrigin,
    main_script_start: usize,
    lines: &crate::text::LineIndex,
    doc_len: usize,
    source: &str,
) {
    let (start_byte, end_byte) = match origin.anchor {
        Some(span) => (
            (crate::text::rel_to_abs_offset(span.start, main_script_start) as usize).min(doc_len),
            (crate::text::rel_to_abs_offset(span.end, main_script_start) as usize).min(doc_len),
        ),
        None => (0, 0),
    };

    let mut message = format!("{}: {}", origin.label, core_diag.core_msg);
    for note in &core_diag.notes {
        message.push_str("\nnote: ");
        message.push_str(note);
    }
    for help_msg in &core_diag.help {
        message.push_str("\nhelp: ");
        message.push_str(help_msg);
    }

    let severity = match core_diag.level {
        DiagnosticLevel::Error => lsp_types::DiagnosticSeverity::ERROR,
        DiagnosticLevel::Warn => lsp_types::DiagnosticSeverity::WARNING,
        DiagnosticLevel::Note => lsp_types::DiagnosticSeverity::INFORMATION,
        DiagnosticLevel::Help => lsp_types::DiagnosticSeverity::HINT,
    };

    lsp_diags.push(tower_lsp::lsp_types::Diagnostic {
        range: lsp_types::Range {
            start: lines.position(start_byte),
            end: lines.position(end_byte),
        },
        severity: Some(severity),
        source: Some(source.to_string()),
        message,
        ..Default::default()
    });
}

/// Stage-shared core of [`push_diagnostic`].
///
/// The region-start map and the document [`LineIndex`] are passed in so a caller
/// converting several stage summaries in one go (see
/// `DocumentState::get_lsp_diagnostics`) builds each of them once instead of once
/// per stage.
pub(crate) fn push_diagnostic_inner(
    lsp_diags: &mut Vec<tower_lsp::lsp_types::Diagnostic>,
    diags: &[SourceDiagnostic],
    script_starts: &HashMap<SourceId, usize>,
    lines: &crate::text::LineIndex,
    doc_len: usize,
    source: &str,
    foreign: Option<&ForeignContext>,
) {
    for core_diag in diags {
        // A diagnostic that belongs to another file cannot be converted here: `lines`
        // and `doc_len` describe the document being published, so its byte offsets
        // would land at an unrelated position in the wrong file. Shifting by the
        // owning region's `script_start` alone does not fix that. Anchor it on the
        // import instead.
        if let Some(ctx) = foreign
            && core_diag.src_id != ctx.main_src_id
            && let Some(origin) = ctx.origins.get(&core_diag.src_id)
        {
            let main_script_start = script_starts.get(&ctx.main_src_id).copied().unwrap_or(0);
            push_foreign_diagnostic(
                lsp_diags,
                core_diag,
                origin,
                main_script_start,
                lines,
                doc_len,
                source,
            );
            continue;
        }

        // A diagnostic originating in an imported module has spans relative to
        // that module's region, so the shift has to come from the region matching
        // this diagnostic's `src_id`, not from the main document's.
        let script_start = script_starts.get(&core_diag.src_id).copied().unwrap_or(0);

        let severity = match core_diag.level {
            DiagnosticLevel::Error => lsp_types::DiagnosticSeverity::ERROR,
            DiagnosticLevel::Warn => lsp_types::DiagnosticSeverity::WARNING,
            DiagnosticLevel::Note => lsp_types::DiagnosticSeverity::INFORMATION,
            DiagnosticLevel::Help => lsp_types::DiagnosticSeverity::HINT,
        };

        let (start_byte, end_byte) = if let Some(annotation) = core_diag
            .annotations
            .iter()
            .find(|a| matches!(a.kind, AnnotationKind::Primary))
            .or_else(|| core_diag.annotations.first())
        {
            // `annotation.span` is relative to the region's `src_bytes`; shift
            // to absolute file coordinates and clamp to the document length.
            let s = (crate::text::rel_to_abs_offset(annotation.span.start, script_start) as usize)
                .min(doc_len);
            let e = (crate::text::rel_to_abs_offset(annotation.span.end, script_start) as usize)
                .min(doc_len);
            (s, e)
        } else {
            (0, 0)
        };

        let start_pos = lines.position(start_byte);
        let end_pos = lines.position(end_byte);

        lsp_diags.push(tower_lsp::lsp_types::Diagnostic {
            range: lsp_types::Range {
                start: start_pos,
                end: end_pos,
            },
            severity: Some(severity),
            source: Some(source.to_string()),
            message: core_diag.core_msg.clone(),
            ..Default::default()
        });

        for annotation in &core_diag.annotations {
            let msg = match &annotation.label {
                Some(label) => label.clone(),
                None => match annotation.kind {
                    AnnotationKind::Primary => continue,
                    AnnotationKind::Secondary => "".to_string(),
                    AnnotationKind::Note => "note: ".to_string(),
                    AnnotationKind::Help => "help: ".to_string(),
                },
            };

            // The annotation span is relative to the region's `src_bytes`;
            // shift to absolute file coordinates (using the resolved
            // `script_start`) and clamp to the document length.
            //
            // When the region is the main document, `script_start` may be 0
            // (no `@def`) or the position of `@` (with `@def`); in both
            // cases the shift lands the byte offset in absolute coordinates
            // against the full document text.
            let ann_start = (crate::text::rel_to_abs_offset(annotation.span.start, script_start)
                as usize)
                .min(doc_len);
            let ann_end = (crate::text::rel_to_abs_offset(annotation.span.end, script_start)
                as usize)
                .min(doc_len);
            let ann_sev = match annotation.kind {
                AnnotationKind::Primary => severity,
                AnnotationKind::Secondary | AnnotationKind::Help => {
                    lsp_types::DiagnosticSeverity::HINT
                }
                AnnotationKind::Note => lsp_types::DiagnosticSeverity::INFORMATION,
            };
            lsp_diags.push(tower_lsp::lsp_types::Diagnostic {
                range: lsp_types::Range {
                    start: lines.position(ann_start),
                    end: lines.position(ann_end),
                },
                severity: Some(ann_sev),
                source: Some(source.to_string()),
                message: msg,
                ..Default::default()
            });
        }

        for note in &core_diag.notes {
            lsp_diags.push(tower_lsp::lsp_types::Diagnostic {
                range: lsp_types::Range {
                    start: start_pos,
                    end: end_pos,
                },
                severity: Some(lsp_types::DiagnosticSeverity::INFORMATION),
                source: Some(source.to_string()),
                message: note.clone(),
                ..Default::default()
            });
        }

        for help_msg in &core_diag.help {
            lsp_diags.push(tower_lsp::lsp_types::Diagnostic {
                range: lsp_types::Range {
                    start: start_pos,
                    end: end_pos,
                },
                severity: Some(lsp_types::DiagnosticSeverity::HINT),
                source: Some(source.to_string()),
                message: help_msg.clone(),
                ..Default::default()
            });
        }
    }
}

/// Resolve imports breadth-first. The queue owns modules until all of their
/// import kinds have been resolved, then moves them to their dense arena slots.
#[allow(clippy::too_many_arguments)]
fn resolve_modules_lsp(
    main_mod: Module,
    main_src_id: SourceId,
    settings: &ChrnConfig,
    interner: &mut Intern,
    src_manager: &mut SourceManager,
    doc_cache: &DocumentCache,
    open_docs: &RwLock<HashMap<String, Arc<String>>>,
    dependency_snapshots: &mut Vec<(String, Option<Arc<String>>)>,
    diags: &mut Vec<SourceDiagnostic>,
) -> (Module, Vec<Module>, Vec<SourceRegion>) {
    let mut worklist = VecDeque::from([(main_mod, main_src_id)]);
    let mut modules = Vec::new();
    let mut sub_regions = Vec::new();
    // A discovered source without a module ID failed to load. Later imports of
    // that source become ErrorSource without retrying.
    let mut discovered = HashMap::from([(main_src_id, Some(ModuleId::new(0)))]);
    let mut limit_exceeded = false;

    while let Some((mut importer_mod, current_src_id)) = worklist.pop_front() {
        if limit_exceeded {
            modules.push(importer_mod);
            continue;
        }
        // Per-importer duplicate tracking, mirroring the compiler's
        // `DuplicateTracker<ModuleIdent>`: a module binds its own name (no span),
        // and every import binds exactly one identifier — its alias when present,
        // otherwise the source name.  Only the identifier is compared; the first
        // occurrence is kept as the original for reporting.
        let mut bound_idents = HashMap::with_capacity(importer_mod.imports.len() + 1);
        bound_idents.insert(importer_mod.name_id, None);
        let mut dup_records: Vec<(InternedIdUTF8, bool, SourceSpan, Option<SourceSpan>)> =
            Vec::new();

        for import in &mut importer_mod.imports {
            let ImportKind::UnresolvedSource(sp_src_id) = &import.kind else {
                continue;
            };
            let src_id = sp_src_id.inner;
            let path_span = sp_src_id.span;

            if let Err(builder) = ensure_not_reserved(import.name_id, current_src_id) {
                diags.push(
                    builder
                        .add_annotation(path_span, AnnotationKind::Primary, None)
                        .build(),
                );
                import.kind = ImportKind::ErrorSource(sp_src_id.clone());
                continue;
            }
            if let Some(alias) = &import.sp_alias_id
                && let Err(builder) = ensure_not_reserved(alias.inner, current_src_id)
            {
                diags.push(
                    builder
                        .add_annotation(alias.span, AnnotationKind::Primary, None)
                        .build(),
                );
                import.kind = ImportKind::ErrorSource(sp_src_id.clone());
                continue;
            }

            // A no-alias import of the file itself is a self-import: it resolves to
            // the importer's own module id and only earns a warning, never a
            // duplicate-identifier error (mirrors the compiler's `is_importer`).
            let is_importer = src_id == current_src_id && import.sp_alias_id.is_none();

            // The identifier of an import is mutually exclusive: an alias replaces
            // the source name.
            let (official_ident, official_span) = if let Some(sp_alias_id) = &import.sp_alias_id {
                (sp_alias_id.inner, sp_alias_id.span)
            } else {
                (import.name_id, path_span)
            };

            if !is_importer {
                match bound_idents.entry(official_ident) {
                    std::collections::hash_map::Entry::Occupied(original) => {
                        dup_records.push((
                            official_ident,
                            import.sp_alias_id.is_some(),
                            official_span,
                            *original.get(),
                        ));
                    }
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        slot.insert(Some(official_span));
                    }
                }
            } else {
                // We just warn on self import because it's not useful but it's not an error
                let core_msg = "Self imports have no effect";
                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Warn,
                    core_msg,
                    current_src_id,
                )
                .add_annotation(
                    official_span,
                    AnnotationKind::Secondary,
                    "Does nothing".to_string().into(),
                );
                diags.push(builder.build());
            }

            if let Some(module) = discovered.get(&src_id) {
                import.kind = match module {
                    Some(id) => ImportKind::Source(sp_src_id.clone(), *id),
                    None => ImportKind::ErrorSource(sp_src_id.clone()),
                };
                continue;
            }

            // The entry module occupies slot zero, and every loaded import
            // already has a region even when its module is still in the queue.
            let next_id = sub_regions.len() + 1;
            if next_id >= chrn_utils::MAX_MODULES as usize {
                let core_msg = format!("exceeded max module count of {}", chrn_utils::MAX_MODULES);
                diags.push(
                    SourceDiagnostic::builder(
                        ErrorCode::CompilerInternals.into(),
                        DiagnosticLevel::Error,
                        core_msg,
                        current_src_id,
                    )
                    .add_annotation(path_span, AnnotationKind::Primary, None)
                    .build(),
                );
                limit_exceeded = true;
                break;
            }

            discovered.insert(src_id, None);

            // File sources use the latest editor overlay before falling back to disk.
            // Virtual sources retain their registered bytes and never acquire a path tag.
            let sub_region_id = SourceRegionId::new(next_id as u32);
            let source = src_manager.extract_source(src_id);
            let loader_output = match source {
                SourceKind::Path(path_source) => {
                    let uri = Url::from_file_path(&path_source.path)
                        .expect("registered import paths are canonical absolute paths");
                    let open_text = open_docs.read().get(uri.as_ref()).map(Arc::clone);
                    dependency_snapshots.push((uri.to_string(), open_text.clone()));
                    let cached_text = open_text.or_else(|| doc_cache.get_text(uri.as_ref()));
                    match cached_text {
                        Some(text) => ConfigLoader::new(
                            sub_region_id,
                            Cursor::new(text.as_bytes()),
                            src_id,
                            settings,
                        )
                        .load_config(),
                        None => compilation::module::load_source(
                            source,
                            src_id,
                            sub_region_id,
                            settings,
                        ),
                    }
                }
                SourceKind::InMemory(_) => {
                    compilation::module::load_source(source, src_id, sub_region_id, settings)
                }
            };

            let (sub_region, sub_state) = match loader_output {
                ConfigLoaderOutput::Success(region, summary) => {
                    diags.extend(summary.diags);
                    (region, ModuleState::Loaded)
                }
                ConfigLoaderOutput::Broken(region, err) => {
                    diags.push(import_load_diagnostic(
                        err,
                        source,
                        current_src_id,
                        path_span,
                    ));
                    (region, ModuleState::BrokenRegion)
                }
                ConfigLoaderOutput::UnrecoverableErr(err) => {
                    diags.push(import_load_diagnostic(
                        err,
                        source,
                        current_src_id,
                        path_span,
                    ));
                    import.kind = ImportKind::ErrorSource(sp_src_id.clone());
                    continue;
                }
            };

            let current_mod_id = ModuleId::new(next_id as u32);
            discovered.insert(src_id, Some(current_mod_id));

            let (bind, sub_imports, mut finder_summary) =
                ModuleFinder::new(&sub_region.src_bytes, settings, &sub_region)
                    .collect_imports(interner, src_manager);

            diags.append(&mut finder_summary.diags);

            // Resolve the import in the importer module (mirrors the compiler's
            // extract_modules behaviour exactly: imports are only set to Source
            // when the target module is successfully created).
            import.kind = ImportKind::Source(sp_src_id.clone(), current_mod_id);

            sub_regions.push(sub_region);
            let sub_mod = Module::new(
                import.name_id,
                sub_state,
                ModuleFlagMetadata::FLAG_DEFAULT,
                current_mod_id,
                bind,
                sub_imports,
                ModuleKind::User(UserModuleMetadata::new(sub_region_id)),
            );
            worklist.push_back((sub_mod, src_id));
        }

        // Duplicate-identifier diagnostics are emitted only after every import of
        // this module has been processed, matching the compiler's drain of
        // `found_dups` at the end of the importer iteration.  The original keeps a
        // span unless it is the root module's own name, in which case a note
        // replaces the secondary annotation.
        for (dup_ident, dup_is_alias, dup_span, original_span) in dup_records {
            let dup_name = interner.extract_utf8_str(dup_ident);

            // An alias is already present so changes msg
            let add_help = !dup_is_alias;

            let core_msg = if dup_is_alias {
                format!("duplicate import alias `{dup_name}`")
            } else {
                format!("duplicate identifier `{dup_name}` generated by this import")
            };

            let mut builder = SourceDiagnostic::builder(
                ErrorCode::ImportErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                current_src_id,
            )
            .add_annotation(dup_span, AnnotationKind::Primary, None);

            if let Some(original_span) = original_span {
                builder = builder.add_annotation(
                    original_span,
                    AnnotationKind::Secondary,
                    "identifier first generated here".to_string().into(),
                );
            } else {
                builder = builder.add_note("Original generated identifier is from the root module");
            }

            if add_help {
                builder = builder.add_help("Consider giving the import an alias");
            }

            diags.push(builder.build());
        }

        debug_assert_eq!(importer_mod.self_id.id as usize, modules.len());
        modules.push(importer_mod);
    }

    // The limit may leave imports in the current or queued modules unresolved.
    // The compiler requires every import to be resolved or marked as an error.
    if limit_exceeded {
        for module in &mut modules {
            for import in &mut module.imports {
                if let ImportKind::UnresolvedSource(source) = &import.kind {
                    import.kind = ImportKind::ErrorSource(source.clone());
                }
            }
        }
    }

    let mut modules = modules.into_iter();
    let main_mod = modules
        .next()
        .expect("the worklist starts with the main module");
    (main_mod, modules.collect(), sub_regions)
}

fn import_load_diagnostic(
    err: ConfigLoadError,
    source: &SourceKind,
    importer: SourceId,
    path_span: SourceSpan,
) -> SourceDiagnostic {
    match err {
        ConfigLoadError::Diagnostic(diag) => diag,
        ConfigLoadError::IO(err) => {
            let SourceKind::Path(source) = source else {
                unreachable!("in-memory source readers cannot produce I/O errors");
            };
            let message = core_error::form_string_from_io_err(&err, &source.path)
                .unwrap_or_else(|| format!("could not read source: {err}"));
            SourceDiagnostic::builder(None, DiagnosticLevel::Error, message, importer)
                .add_annotation(path_span, AnnotationKind::Primary, None)
                .build()
        }
    }
}
