use crate::analyser::{config_load_error_to_diagnostics, push_diagnostic, version_is_current};
use crate::tests::helpers::resolve_memory_sources;
use crate::tests::session::{Session, TempWorkspace, position_of};
use chrn_utils::arena::Arena;
use chrn_utils::core_error::ConfigLoadError;
use chrn_utils::id_types::{ModuleId, SourceId, SourceRegionId};
use chrn_utils::source_utils::source_diagnostic::DiagnosticLevel;
use chrn_utils::source_utils::source_diagnostic::SourceDiagnostic;
use chrn_utils::source_utils::source_diagnostic::SourceDiagnosticSink;
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_region::SourceRegion;
use chrn_utils::source_utils::source_span::SourceSpan;
use compilation::module::module_concepts::{ImportKind, ModuleState};
use tower_lsp::lsp_types::{DiagnosticSeverity, Position, Range};

#[test]
fn test_missing_or_replaced_generation_is_stale() {
    let uri = tower_lsp::lsp_types::Url::parse("file:///generation.chrn").unwrap();
    let versions = parking_lot::RwLock::new(std::collections::HashMap::new());

    assert!(
        !version_is_current(&versions, &uri, 7),
        "closing a document removes its generation, so detached work is stale"
    );

    versions.write().insert(uri.to_string(), 7);
    assert!(version_is_current(&versions, &uri, 7));

    versions.write().insert(uri.to_string(), 8);
    assert!(
        !version_is_current(&versions, &uri, 7),
        "work from an older generation is stale after replacement"
    );
}

#[test]
fn test_config_load_error_to_diagnostics_uses_absolute_positions() {
    let text = "@def\nlet x = 1\n";

    let primary_span = SourceSpan::new(SourceRegionId::new(0), 2, 6);
    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Error,
        "test error".to_string(),
        SourceId::new(0),
    )
    .add_annotation(primary_span, AnnotationKind::Primary, None)
    .build();

    let cfg_err = ConfigLoadError::Diagnostic(diag);
    let lsp_diags = config_load_error_to_diagnostics(cfg_err, text, 5);

    let primary = lsp_diags
        .first()
        .expect("at least one diagnostic should be produced");

    assert_eq!(
        primary.range.start,
        Position::new(1, 2),
        "primary diagnostic must start at the absolute line/col (script_start shift applied)"
    );
    assert_eq!(
        primary.range.end,
        Position::new(1, 6),
        "primary diagnostic must end at the absolute line/col (script_start shift applied)"
    );
}

#[test]
fn test_config_load_error_to_diagnostics_no_script_start_is_identity() {
    let text = "let x = 1\n";
    let primary_span = SourceSpan::new(SourceRegionId::new(0), 4, 5);
    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Error,
        "identity test".to_string(),
        SourceId::new(0),
    )
    .add_annotation(primary_span, AnnotationKind::Primary, None)
    .build();

    let cfg_err = ConfigLoadError::Diagnostic(diag);
    let lsp_diags = config_load_error_to_diagnostics(cfg_err, text, 0);

    let primary = lsp_diags.first().expect("diagnostic should be produced");
    assert_eq!(primary.range.start, Position::new(0, 4));
    assert_eq!(primary.range.end, Position::new(0, 5));
}

#[test]
fn test_config_load_error_to_diagnostics_secondary_annotation_shifted() {
    let text = "@def\nlet x = 1\n";
    let primary_span = SourceSpan::new(SourceRegionId::new(0), 0, 1);
    let secondary_span = SourceSpan::new(SourceRegionId::new(0), 4, 5);
    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Error,
        "secondary test".to_string(),
        SourceId::new(0),
    )
    .add_annotation(primary_span, AnnotationKind::Primary, None)
    .add_annotation(
        secondary_span,
        AnnotationKind::Secondary,
        Some("equals sign".to_string()),
    )
    .build();

    let cfg_err = ConfigLoadError::Diagnostic(diag);
    let lsp_diags = config_load_error_to_diagnostics(cfg_err, text, 5);

    assert!(
        lsp_diags.len() >= 2,
        "primary + secondary must each produce a diagnostic"
    );

    let primary = &lsp_diags[0];
    assert_eq!(primary.range.start, Position::new(1, 0));
    assert_eq!(primary.range.end, Position::new(1, 1));

    let secondary = lsp_diags
        .iter()
        .find(|d| d.message == "equals sign" || d.message.contains("related to this"))
        .expect("secondary diagnostic must be emitted");
    assert_eq!(
        secondary.range.start,
        Position::new(1, 4),
        "secondary diagnostic must use the script_start-shifted range"
    );
    assert_eq!(secondary.range.end, Position::new(1, 5));
}

#[test]
fn test_push_diagnostic_relative_to_absolute_via_region() {
    let full_text = "@def\nlet x = 1\n";
    let main_region = SourceRegion::new(
        1,
        1,
        b"let x = 1\n".to_vec(),
        SourceRegionId::new(0),
        SourceId::new(0),
        5,
        None,
    );

    let mut arena: Arena<SourceRegion, SourceRegionId> = Arena::new();
    arena.push(main_region);

    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Error,
        "type check failed".to_string(),
        SourceId::new(0),
    )
    .add_annotation(
        SourceSpan::new(SourceRegionId::new(0), 0, 1),
        AnnotationKind::Primary,
        None,
    )
    .build();

    let mut lsp_diags: Vec<tower_lsp::lsp_types::Diagnostic> = Vec::new();
    push_diagnostic(
        &mut lsp_diags,
        std::slice::from_ref(&diag),
        &arena,
        full_text,
        full_text.len(),
        "chrn-typecheck",
    );

    assert_eq!(lsp_diags.len(), 1, "one diagnostic expected");
    let d = &lsp_diags[0];
    assert_eq!(
        d.range.start,
        Position::new(1, 0),
        "push_diagnostic must shift the relative span by script_start"
    );
    assert_eq!(d.range.end, Position::new(1, 1));
    assert_eq!(d.message, "type check failed");
    assert_eq!(d.source.as_deref(), Some("chrn-typecheck"));
}

#[test]
fn test_push_diagnostic_import_error_uses_importing_module_region() {
    let full_text = "@def\nimport \"missing\"\n";
    let main_region = SourceRegion::new(
        1,
        1,
        b"import \"missing\"\n".to_vec(),
        SourceRegionId::new(0),
        SourceId::new(0),
        5,
        None,
    );
    let imported_region = SourceRegion::new(
        1,
        1,
        b"let unused = 0\n".to_vec(),
        SourceRegionId::new(1),
        SourceId::new(1),
        0,
        None,
    );

    let mut arena: Arena<SourceRegion, SourceRegionId> = Arena::new();
    arena.push(main_region);
    arena.push(imported_region);

    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Error,
        "import not found".to_string(),
        SourceId::new(0),
    )
    .add_annotation(
        SourceSpan::new(SourceRegionId::new(0), 8, 15),
        AnnotationKind::Primary,
        None,
    )
    .build();

    let mut lsp_diags: Vec<tower_lsp::lsp_types::Diagnostic> = Vec::new();
    push_diagnostic(
        &mut lsp_diags,
        std::slice::from_ref(&diag),
        &arena,
        full_text,
        full_text.len(),
        "chrn-config",
    );

    assert_eq!(lsp_diags.len(), 1, "one diagnostic expected");
    let d = &lsp_diags[0];
    assert_eq!(
        d.range.start,
        Position::new(1, 8),
        "import error must be shifted by the importing module's script_start"
    );
    assert_eq!(d.range.end, Position::new(1, 15));
    assert_eq!(d.message, "import not found");
    assert_eq!(d.source.as_deref(), Some("chrn-config"));
}

#[test]
fn test_push_diagnostic_no_matching_region_uses_fallback() {
    let full_text = "let x = 1\n";
    let main_region = SourceRegion::new(
        1,
        1,
        b"let x = 1\n".to_vec(),
        SourceRegionId::new(0),
        SourceId::new(1),
        0,
        None,
    );

    let mut arena: Arena<SourceRegion, SourceRegionId> = Arena::new();
    arena.push(main_region);

    let diag = SourceDiagnostic::builder(
        None,
        DiagnosticLevel::Warn,
        "fallback test".to_string(),
        SourceId::new(0),
    )
    .add_annotation(
        SourceSpan::new(SourceRegionId::new(0), 4, 5),
        AnnotationKind::Primary,
        None,
    )
    .build();

    let mut lsp_diags: Vec<tower_lsp::lsp_types::Diagnostic> = Vec::new();
    push_diagnostic(
        &mut lsp_diags,
        std::slice::from_ref(&diag),
        &arena,
        full_text,
        full_text.len(),
        "chrn-parser",
    );

    assert_eq!(lsp_diags.len(), 1);
    let d = &lsp_diags[0];
    assert_eq!(d.range.start, Position::new(0, 4));
    assert_eq!(d.range.end, Position::new(0, 5));
}

/// A document whose script lives in an embedded `@def` region must report parser
/// diagnostics at absolute file positions, not at positions relative to the region.
///
/// `let = 3` sits on line 2 of the file but line 0 of the region, so a missing
/// `script_start` addition would place the error on the data header instead.
#[tokio::test(start_paused = true)]
async fn test_session_publishes_parse_diagnostics_in_absolute_positions() {
    let workspace = TempWorkspace::new("absolute_parse_diagnostics");
    let text = "// data header\n@def\nlet = 3\n@end\ntrailing: data\n";
    let uri = workspace.uri("embedded.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;

    let parse_error = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.severity == Some(DiagnosticSeverity::ERROR))
        .expect("`let = 3` is a parse error");

    assert_eq!(
        parse_error.source.as_deref(),
        Some("chrn-parser"),
        "parser diagnostics keep their own source"
    );
    assert_eq!(
        parse_error.range,
        Range {
            start: Position {
                line: 2,
                character: 4
            },
            end: Position {
                line: 2,
                character: 5
            },
        },
        "the error points at the `=` on the third line of the file"
    );
}

/// Constraint checking must still inspect an option assignment when the same
/// config member contains a nested language override, as in `evil.chrn`.
#[tokio::test(start_paused = true)]
async fn test_session_reports_constraint_error_beside_nested_override() {
    let workspace = TempWorkspace::new("constraint_beside_nested_override");
    let invalid = "nest->\nstruct Structure { field1: i32 }\ncomplex->\nfor Structure {\n    field1 {\n        idents = 2\n        override JAVA=>types{change = java::char}\n    }\n}\n";
    let valid = invalid.replace("idents = 2", "idents = [\"field1\"]");
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, invalid).await;
    let error = diagnostics
        .iter()
        .find(|d| {
            d.message == "option `idents` expected `List<str>`, found `ArbitraryInt`"
        })
        .expect("the invalid option must produce its constraint diagnostic");
    assert_eq!(error.severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(error.source.as_deref(), Some("chrn-constraint"));
    assert!(
        diagnostics
            .iter()
            .all(|d| d.source.as_deref() == Some("chrn-constraint")),
        "the nested override introduces no unrelated errors, got {diagnostics:?}"
    );
    let mut start = position_of(invalid, "idents = 2", 0);
    start.character += "idents = ".len() as u32;
    assert_eq!(
        error.range,
        Range::new(start, Position::new(start.line, start.character + 1))
    );

    session.change_full(&uri, &valid).await;
    assert!(
        session.diagnostics(&uri).is_empty(),
        "fixing the option clears its diagnostic, got {:?}",
        session.diagnostics(&uri)
    );
}

/// An edit that fixes the only error must publish the now-empty diagnostic set.
///
/// This drives the full debounced `did_change` path: version bump, cache invalidation,
/// re-analysis, and republication.
#[tokio::test(start_paused = true)]
async fn test_session_republishes_after_an_edit_clears_the_error() {
    let workspace = TempWorkspace::new("republish_after_fix");
    let broken = "let = 3\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, broken).await;
    assert!(
        !diagnostics.is_empty(),
        "the initial document does not parse"
    );

    session.change_full(&uri, "let value = 3\n").await;

    assert!(
        session.diagnostics(&uri).is_empty(),
        "fixing the parse error republishes an empty diagnostic set, got {:?}",
        session.diagnostics(&uri)
    );
}

/// `publish_if_current` hashes the serialized diagnostics and skips a notification when
/// the digest is unchanged, so an edit that leaves the diagnostic set identical must not
/// republish.
///
/// The digest is only observable on the backend; the wire shows nothing at all, which is
/// exactly the behaviour under test.
#[tokio::test(start_paused = true)]
async fn test_session_suppresses_a_republish_when_diagnostics_are_unchanged() {
    let workspace = TempWorkspace::new("suppressed_republish");
    let text = "let value = 3\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let digest_before = session
        .backend()
        .diags_cache
        .lock()
        .await
        .get(uri.as_ref())
        .copied()
        .expect("the first publish caches a digest");

    session.change_full(&uri, "let value = 4\n").await;

    let digest_after = session
        .backend()
        .diags_cache
        .lock()
        .await
        .get(uri.as_ref())
        .copied()
        .expect("the digest entry survives the edit");

    assert_eq!(
        digest_before, digest_after,
        "both revisions are diagnostic-free, so nothing is republished"
    );
    assert_eq!(
        session
            .backend()
            .doc_cache
            .get_text(uri.as_ref())
            .map(|text| text.to_string())
            .as_deref(),
        Some("let value = 4\n"),
        "the edit still reached analysis despite the suppressed publish"
    );
}

/// A main module whose `@def` region is broken must not be re-parsed.
///
/// The compiler (`extract_main` + the orchestrator's `run_lexer`) marks such a module
/// `BrokenRegion` and skips it, because re-parsing the malformed bytes only duplicates
/// the config-load diagnostics as a parser cascade. The LSP now does the same: the
/// missing-`@end` error appears once, sourced from `chrn-config`, with no
/// `chrn-parser` follow-up.
#[tokio::test(start_paused = true)]
async fn test_session_broken_region_is_not_reparsed() {
    let workspace = TempWorkspace::new("broken_region_not_reparsed");
    let text = "@def\nlet = 3\n";
    let uri = workspace.uri("broken.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;

    assert!(
        diagnostics
            .iter()
            .any(|d| d.source.as_deref() == Some("chrn-config")),
        "the config loader reports the broken region, got {diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|d| d.source.as_deref() != Some("chrn-parser")),
        "the broken region must not be re-parsed into duplicate parser errors, got {diagnostics:?}"
    );
}

/// Parse errors inside an imported module must surface when the importing document is
/// analyzed, matching the orchestrator which merges every module's parser summary.
/// The LSP used to keep only the main module's parse diagnostics.
#[tokio::test(start_paused = true)]
async fn test_session_reports_parse_errors_from_imported_modules() {
    let workspace = TempWorkspace::new("imported_parse_errors");
    let sub_uri = workspace.write("sub.chrn", "let = 3\n");
    // Import paths canonicalize against the process cwd, so fixtures import by
    // absolute path (see `create_pathbuf` in `module_finder`).
    let text = format!("import \"{}\"\nlet value = 2\n", sub_uri.path());
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;

    assert!(
        diagnostics
            .iter()
            .any(|d| d.source.as_deref() == Some("chrn-parser")),
        "a parse error in an imported module must be reported, got {diagnostics:?}"
    );
}

/// Importing two modules under the same identifier must produce the compiler's
/// duplicate-identifier diagnostic. `create_module_symbols` silently drops one of the
/// colliding names, so without this check the LSP disagreed with the CLI about code
/// that the compiler rejects.
#[tokio::test(start_paused = true)]
async fn test_session_reports_duplicate_import_identifiers() {
    let workspace = TempWorkspace::new("duplicate_import_idents");
    let alpha_uri = workspace.write("alpha.chrn", "let a = 1\n");
    let beta_uri = workspace.write("beta.chrn", "let b = 2\n");
    // Import paths canonicalize against the process cwd, so fixtures import by
    // absolute path (see `create_pathbuf` in `module_finder`).
    let text = format!(
        "import \"{}\"\nimport \"{}\" as alpha\nlet x = 3\n",
        alpha_uri.path(),
        beta_uri.path()
    );
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;

    let dup = diagnostics
        .iter()
        .find(|d| d.message.contains("duplicate import"))
        .expect("the aliased collision must be reported as a duplicate import identifier");
    assert!(
        dup.message.contains("`alpha`"),
        "the diagnostic names the colliding identifier, got {}",
        dup.message
    );
}

/// A file whose stem binds the reserved `core` identifier must be rejected with the
/// compiler's reservation diagnostic instead of being loaded as a user module that
/// shadows the compiler-synthesized core namespace.
#[tokio::test(start_paused = true)]
async fn test_session_rejects_import_of_reserved_core_module() {
    let workspace = TempWorkspace::new("reserved_core_import");
    let core_uri = workspace.write("core.chrn", "let c = 1\n");
    // Import paths canonicalize against the process cwd, so fixtures import by
    // absolute path (see `create_pathbuf` in `module_finder`).
    let text = format!("import \"{}\"\nlet x = 2\n", core_uri.path());
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;

    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("`core` is a reserved module identifier")),
        "importing a file named core.chrn must be rejected, got {diagnostics:?}"
    );

    // An entry document must obey the same reserved-name rule as its imports.
    let entry_text = "let retained = 3\n";
    let entry_diagnostics = session.open(&core_uri, entry_text).await;
    assert_eq!(entry_diagnostics.len(), 1, "{entry_diagnostics:?}");
    assert_eq!(
        entry_diagnostics[0].message,
        "`core` is a reserved module identifier"
    );
    assert_eq!(
        entry_diagnostics[0].severity,
        Some(DiagnosticSeverity::ERROR)
    );
    assert_eq!(entry_diagnostics[0].source.as_deref(), Some("chrn-config"));
    assert!(
        session
            .hover(&core_uri, position_of(entry_text, "retained", 0))
            .await
            .is_some(),
        "a reserved entry name must preserve partial editor analysis"
    );

    let ordinary_uri = workspace.uri("ordinary.chrn");
    assert!(
        session.open(&ordinary_uri, entry_text).await.is_empty(),
        "ordinary entry names remain valid"
    );
}

/// An import that is rejected after its path is seen must not consume a `ModuleId`.
///
/// A reserved-but-unused id left a hole that pushed every later module's id past its
/// arena slot, and `ScriptCompiler::init` derives the synthesized core module's id
/// from `mods.len()` — so the shifted import resolved into core's namespace and its
/// own exports vanished. The CLI reports only the rejected import here.
#[tokio::test(start_paused = true)]
async fn test_session_rejected_import_does_not_shift_later_module_ids() {
    let workspace = TempWorkspace::new("rejected_import_id_shift");
    let core_uri = workspace.write("core.chrn", "export let C = 1\n");
    let good_uri = workspace.write("good.chrn", "export let GOOD = 1\n");
    // Import paths canonicalize against the process cwd, so fixtures import by
    // absolute path (see `create_pathbuf` in `module_finder`).
    let text = format!(
        "import \"{}\"\nimport \"{}\"\nlet x = good::GOOD\n",
        core_uri.path(),
        good_uri.path()
    );
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;

    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("`core` is a reserved module identifier")),
        "the rejected import is still reported, got {diagnostics:?}"
    );
    assert!(
        !diagnostics.iter().any(|d| d.message.contains("`GOOD`")),
        "the surviving import keeps its own namespace, got {diagnostics:?}"
    );
}

/// Every entry point interns a document's path through `uri_to_path`, so a path that
/// needs percent-encoding in its URI still yields one `PathId`.
///
/// `Backend::get_analyzed_state` used to intern `Url::path` directly while the async
/// analysis task interned the decoded path, so the same file carried two ids
/// depending on which one ran first — and a definition path came back escaped,
/// naming a file that does not exist.
#[test]
fn test_uri_to_path_decodes_percent_encoding() {
    let workspace = TempWorkspace::new("uri path decoding");
    let uri = workspace.write("my dir/main.chrn", "let x = 1\n");

    let path = crate::analyser::uri_to_path(&uri);
    assert!(
        path.is_file(),
        "the interned path names the real file, got {}",
        path.display()
    );
    assert_eq!(
        path,
        uri.to_file_path()
            .expect("the workspace URI is a file path"),
        "the encoded `Url::path` form is never the interned path"
    );
}

/// The main module is named after the path's file *prefix*, the way `extract_main`
/// names it, so a dotted filename still binds an identifier source can spell.
///
/// `file_stem` bound `dotted.name` for `dotted.name.chrn`, which nothing could
/// reference: the CLI resolved `dotted::x` and the editor reported an unknown
/// namespace.
#[tokio::test(start_paused = true)]
async fn test_session_main_module_binds_the_file_prefix() {
    let workspace = TempWorkspace::new("dotted_main_module_name");
    let text = "let x = 1\nlet y = dotted::x\n";
    let uri = workspace.uri("dotted.name.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;

    assert!(
        diagnostics.is_empty(),
        "`dotted` is the module's own namespace, got {diagnostics:?}"
    );
}

/// A diagnostic that belongs to an imported file is anchored on the import in *this*
/// document and labelled with the file it came from.
///
/// Its byte spans index the imported file's region, so converting them against this
/// document's line table put the error at an unrelated position in the wrong file —
/// here, inside the import path string. A transitively imported module anchors on the
/// top-level import that brought the chain in.
#[tokio::test(start_paused = true)]
async fn test_session_anchors_transitively_imported_diagnostics_on_the_import() {
    let workspace = TempWorkspace::new("foreign_diag_anchor");
    let deep_uri = workspace.write("deep.chrn", "let a = 1\nlet b = 2\nlet c = 3\nlet = 3\n");
    // Import paths canonicalize against the process cwd, so fixtures import by
    // absolute path (see `create_pathbuf` in `module_finder`).
    let mid = format!("import \"{}\"\nlet m = 1\n", deep_uri.path());
    let mid_uri = workspace.write("mid.chrn", &mid);
    let text = format!("import \"{}\"\nlet value = 2\n", mid_uri.path());
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;

    let foreign = diagnostics
        .iter()
        .find(|d| d.source.as_deref() == Some("chrn-parser"))
        .expect("a parse error in a transitively imported module is reported");

    assert!(
        foreign.message.starts_with("deep.chrn: "),
        "the message names the file the error is actually in, got {:?}",
        foreign.message
    );
    // `import "<mid>"` — the path literal starts at character 7 and the whole
    // statement sits on the first line of the importing document.
    assert_eq!(
        foreign.range.start.line, 0,
        "the anchor is the top-level import, got {:?}",
        foreign.range
    );
    assert!(
        foreign.range.end.character as usize <= text.lines().next().unwrap().chars().count(),
        "the anchor stays inside the import statement, got {:?}",
        foreign.range
    );
}

/// The published set is budgeted like the CLI's `Reporter`: diagnostics past the
/// limit are dropped and the total that were dropped is reported.
#[test]
fn test_get_lsp_diagnostics_budgets_the_published_set() {
    let cache = crate::state::DocumentCache::new(10);
    let state_arc = cache.get_or_create(
        "file:///budget.chrn",
        std::sync::Arc::new("let x = 1\n".to_string()),
        0,
        None,
        1,
    );
    let mut state = state_arc.write();

    let overage = 25;
    for _ in 0..crate::analyser::MAX_DIAGNOSTICS + overage {
        state.parse_errors.push_diag(
            SourceDiagnostic::builder(
                None,
                DiagnosticLevel::Error,
                "boom".to_string(),
                SourceId::new(0),
            )
            .build(),
        );
    }

    let diagnostics = state.get_lsp_diagnostics();

    // Each of these core diagnostics carries no annotation, note or help, so it
    // converts to exactly one LSP diagnostic; the extra entry is the notice.
    assert_eq!(
        diagnostics.len(),
        crate::analyser::MAX_DIAGNOSTICS + 1,
        "the set is capped at the budget plus the suppression notice"
    );

    let notice = diagnostics.last().expect("the notice is appended last");
    assert_eq!(notice.source.as_deref(), Some("chrn"));
    assert!(
        notice.message.contains(&overage.to_string()),
        "the notice reports how many were suppressed, got {:?}",
        notice.message
    );
}

/// Rejected virtual imports preserve dense IDs, valid siblings, and source attribution.
#[test]
fn test_virtual_import_recovery_attributes_reserved_names_and_broken_regions() {
    for previously_loaded in [false, true] {
        let first = if previously_loaded {
            "import virtual \"good\" as first\n"
        } else {
            ""
        };
        let last = if previously_loaded {
            ""
        } else {
            "import virtual \"good\" as first\n"
        };
        let main = format!(
            "{first}import virtual \"good\" as core\nimport virtual \"core\" as renamed\nimport virtual \"broken\" as bad\n{last}let retained = first::ITEM\n"
        );
        let mut prepared = resolve_memory_sources(
            "entry",
            &[
                ("broken", "@def let bad = 1"),
                ("core", "export let prohibited = 1\n"),
                ("good", "export let ITEM = 3\n"),
                ("entry", &main),
            ],
        );
        assert!(prepared.dependency_snapshots.is_empty());
        assert!(prepared.resolution.imported_uris.is_empty());
        prepared.state.ensure_analyzed(prepared.resolution);
        let state = prepared.state;
        let compiler = state.compiler.as_ref().unwrap();
        assert_eq!(
            compiler.mods.len(),
            4,
            "only entry, good, broken, and synthesized core"
        );
        let good_id = ModuleId::new(if previously_loaded { 1 } else { 2 });
        let broken_id = ModuleId::new(if previously_loaded { 2 } else { 1 });
        assert_eq!(
            state
                .interner
                .extract_utf8_str(compiler.mods[good_id].name_id),
            "good"
        );
        assert_eq!(compiler.mods[good_id].state, ModuleState::Loaded);
        assert_eq!(compiler.mods[broken_id].state, ModuleState::BrokenRegion);
        let imports = &compiler.mods[ModuleId::new(0)].imports;
        let rejected_start = usize::from(previously_loaded);
        assert!(matches!(
            imports[rejected_start].kind,
            ImportKind::ErrorSource(_)
        ));
        assert!(matches!(
            imports[rejected_start + 1].kind,
            ImportKind::ErrorSource(_)
        ));
        let good_index = if previously_loaded { 0 } else { 3 };
        assert!(matches!(imports[good_index].kind, ImportKind::Source(_, id) if id == good_id));
        assert_eq!(
            state.config_errors.diags.len(),
            3,
            "{:?}",
            state.config_errors
        );
        let entry_src = state.region_arena[SourceRegionId::new(0)].src_id;
        for (diag, expected_name) in state.config_errors.diags[..2]
            .iter()
            .zip([b"core".as_slice(), b"\"core\"".as_slice()])
        {
            assert_eq!(diag.core_msg, "`core` is a reserved module identifier");
            assert_eq!(diag.level, DiagnosticLevel::Error);
            assert_eq!(diag.src_id, entry_src);
            let annotation = &diag.annotations[0];
            assert_eq!(annotation.kind, AnnotationKind::Primary);
            assert_eq!(
                &main.as_bytes()[annotation.span.range_exclusive_usize()],
                expected_name
            );
        }
        let broken_diag = &state.config_errors.diags[2];
        assert_eq!(broken_diag.core_msg, "could not find `@end` after `@def`");
        let broken_region =
            &state.region_arena[compiler.mods[broken_id].kind.expect_user().region_id];
        assert_eq!(broken_diag.src_id, broken_region.src_id);
        assert_ne!(broken_diag.src_id, entry_src);
        for summary in [
            &state.parse_errors,
            &state.ns_errors,
            &state.member_errors,
            &state.ty_errors,
            &state.cn_errors,
        ] {
            assert!(
                summary.diags.is_empty(),
                "valid sibling remains usable: {summary:?}"
            );
        }
        let diagnostics = state.get_lsp_diagnostics();
        let broken = diagnostics
            .iter()
            .find(|diag| diag.message.contains("could not find `@end`"))
            .unwrap();
        assert!(broken.message.contains("broken"), "{:?}", broken.message);
        assert_eq!(broken.severity, Some(DiagnosticSeverity::ERROR));
        let source_start = position_of(&main, "\"broken\"", 0);
        assert_eq!(
            broken.range,
            Range::new(
                source_start,
                Position::new(source_start.line, source_start.character + 8)
            )
        );
    }

    for entry_name in ["ordinary", "core"] {
        let text = "let retained = 3\n";
        let mut prepared = resolve_memory_sources(
            entry_name,
            &[("unused", "let ignored = 1\n"), (entry_name, text)],
        );
        let entry_src = prepared.resolution.main_region.src_id;
        assert_ne!(
            entry_src,
            SourceId::new(0),
            "the main source ID is not its module ID"
        );
        prepared.state.ensure_analyzed(prepared.resolution);
        let state = prepared.state;
        let expected_errors = usize::from(entry_name == "core");
        assert_eq!(
            state.config_errors.diags.len(),
            expected_errors,
            "entry {entry_name}"
        );
        let diagnostics = state.get_lsp_diagnostics();
        assert_eq!(
            diagnostics.len(),
            expected_errors,
            "entry {entry_name}: {diagnostics:?}"
        );
        if entry_name == "core" {
            let diagnostic = &state.config_errors.diags[0];
            assert_eq!(
                diagnostic.core_msg,
                "`core` is a reserved module identifier"
            );
            assert_eq!(diagnostic.level, DiagnosticLevel::Error);
            assert_eq!(diagnostic.src_id, entry_src);
            assert_eq!(diagnostics[0].message, diagnostic.core_msg);
            assert_eq!(diagnostics[0].severity, Some(DiagnosticSeverity::ERROR));
            assert_eq!(diagnostics[0].source.as_deref(), Some("chrn-config"));
        }
        assert!(
            state.compiler.is_some(),
            "entry {entry_name} retains analysis"
        );
        assert!(
            state
                .get_entity_at_offset(text.find("retained").unwrap())
                .is_some(),
            "entry {entry_name} retains semantic navigation"
        );
    }
}

#[test]
fn test_module_limit_keeps_dense_ids_and_marks_pending_imports() {
    let max_modules = usize::from(chrn_utils::MAX_MODULES);
    let names: Vec<_> = (0..=max_modules).map(|index| format!("m{index}")).collect();
    let main: String = names[..max_modules]
        .iter()
        .map(|name| format!("import virtual \"{name}\"\n"))
        .collect();
    let pending_import = format!("import virtual \"{}\"\n", names[max_modules]);
    let mut sources: Vec<_> = names.iter().map(|name| (name.as_str(), "")).collect();
    sources[0].1 = &pending_import;
    sources.push(("entry", &main));

    let resolution = resolve_memory_sources("entry", &sources).resolution;
    assert_eq!(resolution.sub_mods.len(), max_modules - 1);
    assert_eq!(resolution.sub_regions.len(), max_modules - 1);
    let mut imports = resolution.main_mod.imports.iter();
    for (index, module) in resolution.sub_mods.iter().enumerate() {
        let id = ModuleId::new((index + 1) as u32);
        assert_eq!(module.self_id, id);
        assert!(
            matches!(imports.next().unwrap().kind, ImportKind::Source(_, target) if target == id)
        );
    }
    assert!(matches!(
        imports.next().unwrap().kind,
        ImportKind::ErrorSource(_)
    ));
    assert!(imports.next().is_none());
    assert!(matches!(
        resolution.sub_mods[0].imports[0].kind,
        ImportKind::ErrorSource(_)
    ));

    let diagnostics = &resolution.config_errors.diags;
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].src_id, resolution.main_region.src_id);
    assert_eq!(
        diagnostics[0].core_msg,
        format!("exceeded max module count of {max_modules}")
    );
}
