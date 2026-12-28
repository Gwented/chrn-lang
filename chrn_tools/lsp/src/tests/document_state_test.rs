use crate::state::{DocumentCache, DocumentState, SemanticEntity};
use crate::tests::helpers::resolve_memory_sources;
use crate::tests::session::{Session, TempWorkspace, hover_text, position_of};
use chrn_utils::id_types::{ModuleId, SourceRegionId, SymbolId};
use chrn_utils::source_utils::source_span::SourceSpan;
use compilation::{
    lookup::scopes::{
        find_sym_id,
        scopes_concepts::{
            AssociatedScopeKind, ScopeLookupPattern, ScopeLookupPreferenceFlags, ScopeType,
        },
    },
    module::module_concepts::{ImportKind, ModuleState},
    semantic::{arbitraries::ArbitraryIntKind, hir::hir_symbols::VariableState, values::Value},
};
use std::sync::Arc;
use tower_lsp::lsp_types::{
    DocumentHighlight, DocumentHighlightKind, GotoDefinitionResponse, Location, OneOf, Position,
    Range, ReferenceContext, ReferenceParams, TextDocumentIdentifier, TextDocumentPositionParams,
    TextEdit, Url,
};

use tower_lsp::LanguageServer;

fn expected_highlights(text: &str, name: &str, occurrences: &[usize]) -> Vec<DocumentHighlight> {
    occurrences
        .iter()
        .map(|&occurrence| {
            let start = position_of(text, name, occurrence);
            DocumentHighlight {
                range: Range::new(
                    start,
                    Position::new(
                        start.line,
                        start.character + name.encode_utf16().count() as u32,
                    ),
                ),
                kind: Some(DocumentHighlightKind::TEXT),
            }
        })
        .collect()
}

#[test]
fn test_hover_on_self_describes_the_implicit_input() {
    let text = "front->\n    count: i32 [self > 0]\n";
    let prepared = resolve_memory_sources("entry", &[("entry", text)]);

    let uri = Url::parse("file:///entry.chrn").unwrap();
    let start = position_of(text, "self", 0);
    let hover =
        crate::hover::compute_hover(&uri, start, &prepared.state).expect("self has keyword hover");
    assert_eq!(
        hover.range,
        Some(Range::new(
            start,
            Position::new(start.line, start.character + 4)
        ))
    );
    let contents = hover_text(&hover);
    assert!(contents.contains("implicit input"), "{contents}");
    assert!(!contents.contains("self:"), "{contents}");
    assert!(!contents.contains(" = "), "{contents}");
}

#[test]
fn test_hover_reports_the_resolved_type_of_each_self_expression() {
    let text =
        "front->\n    count: i32 [self > 0]\nnest->\nstruct Item { weight: u8 [self > 0] }\n";
    let mut prepared = resolve_memory_sources("entry", &[("entry", text)]);
    prepared.state.ensure_analyzed(prepared.resolution);
    assert!(prepared.state.parse_errors.diags.is_empty());
    assert!(prepared.state.ty_errors.diags.is_empty());

    let uri = Url::parse("file:///entry.chrn").unwrap();
    for (occurrence, ty) in ["i32", "u8"].into_iter().enumerate() {
        let start = position_of(text, "self", occurrence);
        let hover = crate::hover::compute_hover(&uri, start, &prepared.state).unwrap();
        let contents = hover_text(&hover);
        assert!(
            contents.starts_with(&format!("**self**: {ty}\n\n")),
            "{contents}"
        );
        assert!(contents.contains("implicit input"), "{contents}");
        assert!(!contents.contains(" = "), "{contents}");
    }
}

#[tokio::test(start_paused = true)]
async fn test_preprocess_directive_hover_uses_context_and_absolute_utf16_range() {
    let workspace = TempWorkspace::new("preprocess_hover");
    let text = "// header 😀\n@def\n/* 😀 */ # /* max_numeric_bits */ max_numeric_bits(8)\nlet max_numeric_bits = 7\nlet value = max_numeric_bits\n@end\nmax_numeric_bits: serialized data\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let hover = session
        .hover(&uri, position_of(text, "max_numeric_bits", 1))
        .await
        .expect("the registered preprocess directive has documentation");
    let start = position_of(text, "max_numeric_bits", 1);
    assert_eq!(
        hover.range,
        Some(Range::new(
            start,
            Position::new(start.line, start.character + 16)
        )),
    );
    assert!(hover_text(&hover).contains("Sets the compiler's numeric bit limit"));
    for occurrence in [2, 3] {
        let hover = session
            .hover(&uri, position_of(text, "max_numeric_bits", occurrence))
            .await
            .expect("the ordinary binding still has semantic hover");
        assert!(hover_text(&hover).contains("ArbitraryInt"));
        assert!(!hover_text(&hover).contains("Sets the compiler's numeric bit limit"));
    }
    for occurrence in [0, 4] {
        assert_eq!(
            session
                .hover(&uri, position_of(text, "max_numeric_bits", occurrence))
                .await,
            None,
            "comments and serialized data have no directive hover",
        );
    }
}

#[tokio::test(start_paused = true)]
async fn test_entry_preprocess_directive_controls_imports_and_resets_after_edits() {
    let workspace = TempWorkspace::new("preprocess_application");
    let dependency = "#max_numeric_bits(64)\nexport let OVERFLOW = 16 * 16\n";
    let dependency_uri = workspace.write("dep.chrn", dependency);
    let body = format!(
        "import \"{}\" as dep\nlet overflow = 16 * 16\nlet boundary = 15 * 17\n",
        dependency_uri.to_file_path().unwrap().display(),
    );
    let text = format!("#max_numeric_bits(8)\n{body}");
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, &text).await;

    {
        let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
        let state = state.read();
        assert!(
            state.parse_errors.diags.is_empty(),
            "{:?}",
            state.parse_errors
        );
        assert_eq!(state.ty_errors.diags.len(), 2, "{:?}", state.ty_errors);
        for diagnostic in &state.ty_errors.diags {
            assert_eq!(
                diagnostic.core_msg,
                "numeric value exceeds the configured 8-bit limit"
            );
            assert_eq!(diagnostic.annotations.len(), 2);
            for annotation in &diagnostic.annotations {
                let region = &state.region_arena[annotation.span.region_id];
                assert_eq!(
                    &region.src_bytes[annotation.span.range_exclusive_usize()],
                    b"16"
                );
            }
        }
        assert_ne!(
            state.ty_errors.diags[0].src_id,
            state.ty_errors.diags[1].src_id
        );
    }
    assert!(session.diagnostics(&uri).iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("numeric value exceeds the configured 8-bit limit")
    }));

    session.change_full(&uri, &body).await;
    assert!(
        session.diagnostics(&uri).is_empty(),
        "{:?}",
        session.diagnostics(&uri)
    );
    let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
    assert!(state.read().ty_errors.diags.is_empty());

    let malformed = format!("{body}#max_numeric_bits");
    session.change_full(&uri, &malformed).await;
    {
        let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
        let state = state.read();
        assert_eq!(
            state.parse_errors.diags.len(),
            1,
            "{:?}",
            state.parse_errors
        );
        assert_eq!(
            state.parse_errors.diags[0].core_msg,
            "expected opening '(', found `<eof>`",
        );
        assert!(state.ty_errors.diags.is_empty(), "{:?}", state.ty_errors);
    }
    let hover = session
        .hover(&uri, position_of(&malformed, "boundary", 0))
        .await
        .expect("malformed directive syntax preserves analysis of valid declarations");
    assert!(hover_text(&hover).contains("ArbitraryInt"));
}

#[tokio::test(start_paused = true)]
async fn test_document_highlight_tracks_semantic_occurrences_in_embedded_text() {
    let workspace = TempWorkspace::new("highlight_embedded");
    let text = "header: 😀\n@def\nlet x = 3\nlet first = x + x\nlet second = /* 😀 */ x + 1\nlet label = \"x\" // x\n@end\nx: serialized data\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    assert_eq!(
        session
            .initialize_result()
            .capabilities
            .document_highlight_provider,
        Some(OneOf::Left(true)),
    );
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let expected = expected_highlights(text, "x", &[0, 1, 2, 3]);
    assert_eq!(expected[3].range.start, Position::new(4, 22));
    for occurrence in [0, 2, 3] {
        assert_eq!(
            session
                .document_highlight(&uri, position_of(text, "x", occurrence))
                .await,
            Some(expected.clone()),
        );
    }
    for occurrence in [4, 5, 6] {
        assert_eq!(
            session
                .document_highlight(&uri, position_of(text, "x", occurrence))
                .await,
            None,
            "strings, comments, and serialized data have no symbol highlights",
        );
    }
    assert_eq!(
        session.document_highlight(&uri, Position::new(2, 3)).await,
        None
    );

    let updated = text.replace("let first = x + x", "let first = 4 + 5");
    session.change_full(&uri, &updated).await;
    assert_eq!(
        session
            .document_highlight(&uri, position_of(&updated, "x", 0))
            .await,
        Some(expected_highlights(&updated, "x", &[0, 1])),
        "highlights follow the current document after an edit",
    );
}

#[tokio::test(start_paused = true)]
async fn test_document_highlight_distinguishes_field_owners_and_config_members() {
    let workspace = TempWorkspace::new("highlight_field_owners");
    let text = "front->\nModel: First\nnest->\nstruct First { field: i32 }\nstruct Second { field: i32 }\ncomplex->\nfor Model { field {} }\nfor Second { field {} }\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    for (occurrence, matches) in [(0, [0, 2]), (2, [0, 2]), (1, [1, 3]), (3, [1, 3])] {
        assert_eq!(
            session
                .document_highlight(&uri, position_of(text, "field", occurrence))
                .await,
            Some(expected_highlights(text, "field", &matches)),
            "a field and its config member share identity only within their owner",
        );
    }
}

#[tokio::test(start_paused = true)]
async fn test_document_highlight_keeps_imported_symbol_ranges_in_current_file() {
    let workspace = TempWorkspace::new("highlight_imported");
    let dependency = "export let READ = 1\nlet local = READ\n";
    let dependency_uri = workspace.write("dep.chrn", dependency);
    let text = format!(
        "import \"{}\" as deps\nlet first = deps::READ\nlet second = deps:: /* READ */ READ\n",
        dependency_uri.to_file_path().unwrap().display(),
    );
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    let diagnostics = session.open(&dependency_uri, dependency).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let diagnostics = session.open(&uri, &text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        session
            .document_highlight(&uri, position_of(&text, "READ", 2))
            .await,
        Some(expected_highlights(&text, "READ", &[0, 2])),
        "cached foreign declarations and references are excluded",
    );
    assert_eq!(
        session
            .document_highlight(&uri, position_of(&text, "READ", 1))
            .await,
        None,
    );
    assert_eq!(
        session
            .document_highlight(&dependency_uri, position_of(dependency, "READ", 1))
            .await,
        Some(expected_highlights(dependency, "READ", &[0, 1])),
    );
}

#[tokio::test(start_paused = true)]
async fn test_import_resolution_uses_unsaved_open_dependency_text_during_debounce() {
    let workspace = TempWorkspace::new("open_dependency_overlay");
    let old_dependency = "export let ITEM = \"old\"\n";
    let new_dependency = "// unsaved header\nexport let ITEM = 3\n";
    let dependency_uri = workspace.write("dep.chrn", old_dependency);
    let main_text = format!(
        "import \"{}\" as dep\nlet value = dep::ITEM\n",
        dependency_uri.to_file_path().unwrap().display()
    );
    let main_uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&dependency_uri, old_dependency).await;
    session
        .change_full_without_settle(&dependency_uri, new_dependency)
        .await;
    session.open(&main_uri, &main_text).await;

    let hover = session
        .hover(&main_uri, position_of(&main_text, "ITEM", 0))
        .await
        .expect("the imported symbol hovers");
    assert!(
        hover_text(&hover).contains("ArbitraryInt"),
        "import analysis must use the unsaved open text, got `{}`",
        hover_text(&hover)
    );

    let use_position = position_of(&main_text, "ITEM", 0);
    let start = position_of(new_dependency, "ITEM", 0);
    let declaration = Range::new(start, Position::new(start.line, start.character + 4));
    let Some(GotoDefinitionResponse::Link(links)) =
        session.definition(&main_uri, use_position).await
    else {
        panic!("the imported symbol has a definition link");
    };
    assert_eq!(links[0].target_uri, dependency_uri);
    assert_eq!(links[0].target_selection_range, declaration);

    assert!(
        session.backend().doc_cache.get(dependency_uri.as_str()).is_none(),
        "the dependency should still need explicit analysis before its debounce runs"
    );
    let references = session
        .references(&main_uri, use_position)
        .await
        .expect("the imported symbol has references");
    assert!(
        references.contains(&Location::new(dependency_uri, declaration)),
        "expected the live declaration among the references, got {references:?}"
    );
}

/// `get_entity_at_offset` must return the *smallest* span containing the offset,
/// regardless of the order entries were collected in. The lookup binary-searches a
/// sorted map, so this also guards the sort/`max_span_len` invariant maintained by
/// `set_symbol_map`.
#[test]
fn test_get_entity_at_offset_picks_smallest_containing_span() {
    let cache = DocumentCache::new(10);
    let state_arc = cache.get_or_create(
        "file:///nested.chrn",
        Arc::new("let outer = 1".to_string()),
        0,
        None,
        1,
    );
    let mut state = state_arc.write();

    let span = |start, end| SourceSpan::new(SourceRegionId::new(0), start, end);
    let sym = |n| SemanticEntity::Symbol(SymbolId::new(n));

    // Deliberately unsorted, and with the widest span pushed between the others.
    state.set_symbol_map(vec![
        (span(4, 9), sym(1)),   // inner
        (span(0, 13), sym(2)),  // outermost, spans the whole line
        (span(12, 13), sym(3)), // later, disjoint
        (span(0, 3), sym(4)),   // earlier, disjoint
    ]);

    assert_eq!(state.get_entity_at_offset(5), Some(&sym(1)), "inner wins");
    assert_eq!(state.get_entity_at_offset(1), Some(&sym(4)), "earlier wins");
    assert_eq!(state.get_entity_at_offset(12), Some(&sym(3)), "later wins");
    assert_eq!(
        state.get_entity_at_offset(10),
        Some(&sym(2)),
        "only the outermost span covers offset 10"
    );
    assert_eq!(
        state.get_entity_at_offset(13),
        None,
        "spans are end-exclusive"
    );
}

#[test]
fn test_get_entity_at_offset_rejects_offsets_before_script_start() {
    let cache = DocumentCache::new(10);
    let header = "// header\n@def\n";
    let script_start = header.len();
    let state_arc = cache.get_or_create(
        "file:///embedding.chrn",
        Arc::new(format!("{header}value := 1")),
        script_start,
        None,
        1,
    );
    let mut state = state_arc.write();
    let symbol = SemanticEntity::Symbol(SymbolId::new(0));
    let span = SourceSpan::new(SourceRegionId::new(0), 0, 5);
    state.set_symbol_map(vec![(span, symbol)]);

    assert_eq!(state.get_entity_at_offset(script_start), Some(&symbol));
    assert_eq!(state.get_entity_at_offset(script_start - 1), None);
}

#[test]
fn test_get_token_at_offset() {
    let cache = DocumentCache::new(10);
    let uri = "file:///test_tokens.chrn";
    let text = Arc::new("let foo = 123;".to_string());
    let state = cache.get_or_create(uri, text, 0, None, 1);
    let read_state = state.read();

    let token = read_state
        .get_token_at_offset(5)
        .expect("Should find 'foo'");
    assert_eq!(token.span.start, 4);
    assert_eq!(token.span.end, 7);

    let token2 = read_state
        .get_token_at_offset(10)
        .expect("Should find '123'");
    assert_eq!(token2.span.start, 10);
    assert_eq!(token2.span.end, 13);

    assert!(
        read_state.get_token_at_offset(3).is_none(),
        "Space should return None"
    );
}

#[test]
fn test_offset_in_comment_single_line() {
    let cache = DocumentCache::new(10);
    let uri = "file:///comment_test.chrn";
    let text = Arc::new("let x = 1 // comment here".to_string());
    let text_len = text.len();
    let state_arc = cache.get_or_create(uri, text, 0, None, 1);
    let state = state_arc.read();

    assert!(
        !state.offset_in_comment(0),
        "start of code should not be in comment"
    );
    assert!(
        state.offset_in_comment(11),
        "offset at // should be in comment"
    );
    assert!(
        state.offset_in_comment(18),
        "offset inside comment text should be in comment"
    );
    assert!(
        state.offset_in_comment(text_len),
        "offset at the end of an EOF line comment should be in comment"
    );
}

#[test]
fn test_offset_in_comment_only_applies_to_own_line() {
    let cache = DocumentCache::new(10);
    let uri = "file:///comment_multiline.chrn";
    let text = Arc::new("// first line\nlet y = 2".to_string());
    let state_arc = cache.get_or_create(uri, text, 0, None, 1);
    let state = state_arc.read();

    assert!(
        !state.offset_in_comment(14),
        "start of second line should not be treated as inside first-line comment"
    );
}

#[test]
fn test_get_token_at_offset_with_script_start() {
    let cache = DocumentCache::new(10);
    let uri = "file:///def_test.chrn";
    let text = Arc::new("@def\nlet foo = 123;".to_string());
    let state = cache.get_or_create(uri, text, 5, None, 1);
    let read_state = state.read();

    let first_token = read_state
        .get_token_at_offset(5)
        .expect("the first token starts at the script boundary");
    assert_eq!(first_token.span.start, 0);
    assert_eq!(first_token.span.end, 3);
    assert!(
        read_state.get_token_at_offset(4).is_none(),
        "a position before the script must not resolve to its first token"
    );

    let token = read_state
        .get_token_at_offset(10)
        .expect("Should find 'foo' via absolute offset");
    assert_eq!(token.span.start, 4);
    assert_eq!(token.span.end, 7);

    let token2 = read_state
        .get_token_at_offset(15)
        .expect("Should find '123' via absolute offset");
    assert_eq!(token2.span.start, 10);
    assert_eq!(token2.span.end, 13);

    let let_token = read_state
        .get_token_at_offset(9)
        .expect("Should find 'let' via absolute offset");
    assert_eq!(let_token.span.start, 4);
    assert_eq!(let_token.span.end, 7);

    assert!(
        read_state.get_token_at_offset(8).is_none(),
        "space should not be a token"
    );
}

#[test]
fn test_offset_in_comment_with_script_start_relative_trivia() {
    let cache = DocumentCache::new(10);
    let uri = "file:///def_comment_test.chrn";
    let text = Arc::new("@def\nlet x // inside script\n".to_string());
    let state_arc = cache.get_or_create(uri, text, 5, None, 1);
    let state = state_arc.read();

    assert!(
        state.offset_in_comment(13),
        "absolute offset 13 ('//' start) must be detected as comment"
    );
    assert!(
        state.offset_in_comment(21),
        "absolute offset 21 (inside comment) must be detected as comment"
    );
    assert!(
        !state.offset_in_comment(9),
        "absolute offset 9 (start of 'let') must not be a comment"
    );
}

#[test]
fn test_find_matching_entities_propagates_script_start() {
    let cache = Arc::new(DocumentCache::new(10));

    let uri_a = "file:///a.chrn";
    let text_a = Arc::new("@def\nlet a = 1".to_string());
    let state_a = cache.get_or_create(uri_a, text_a, 5, None, 1);

    let uri_b = "file:///b.chrn";
    let text_b = Arc::new("let b = 1".to_string());
    let state_b = cache.get_or_create(uri_b, text_b, 0, None, 1);

    assert_eq!(state_a.read().script_start, 5);
    assert_eq!(state_b.read().script_start, 0);

    let results = DocumentState::find_matching_entities(
        &cache,
        std::path::Path::new("<no-match>"),
        chrn_utils::source_utils::source_span::SourceSpan::new(
            chrn_utils::id_types::SourceRegionId::new(0),
            0,
            1,
        ),
        None,
    );
    assert!(
        results.is_empty(),
        "no compiler -> no matches; empty result is the expected outcome"
    );
}

/// Hover over a use of a binding resolves through the semantic map to the declaration
/// and reports the inferred type.
#[tokio::test(start_paused = true)]
async fn test_hover_reports_the_inferred_type_of_a_binding() {
    let workspace = TempWorkspace::new("hover_binding");
    let text = "// data header\n@def\nlet value = 3\nlet other = value + 1\n@end\ntrailing: data\n";
    let uri = workspace.uri("embedded.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let hover = session
        .hover(&uri, position_of(text, "value", 1))
        .await
        .expect("hovering a known binding returns contents");

    assert!(
        hover_text(&hover).contains("value: ArbitraryInt"),
        "hover reports the binding and its inferred type, got `{}`",
        hover_text(&hover)
    );
}

#[tokio::test(start_paused = true)]
async fn test_hover_reports_array_type_and_limits_displayed_elements() {
    let workspace = TempWorkspace::new("hover_array_binding");
    let text = "let short = [2, 3, 4, 7,]\nlet five = [1, 2, 3, 4, 5]\nlet long = [1, 2, 3, 4, 5, 6]\nlet empty = []\nlet scalar = 9\nlet use_short = short\nlet use_five = five\nlet use_long = long\nlet use_empty = empty\nlet use_scalar = scalar\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    for (name, expected) in [
        ("short", "short: List<ArbitraryInt> = \\[2, 3, 4, 7\\]"),
        ("five", "five: List<ArbitraryInt> = \\[1, 2, 3, 4, 5\\]"),
        ("long", "long: List<ArbitraryInt> = \\[1, 2, 3, 4, 5, ..\\]"),
        ("empty", "empty: Unknown = \\[\\]"),
        ("scalar", "scalar: ArbitraryInt = 9"),
    ] {
        let hover = session
            .hover(&uri, position_of(text, name, 2))
            .await
            .unwrap_or_else(|| panic!("hovering `{name}` returns contents"));
        assert_eq!(
            hover_text(&hover).lines().next(),
            Some(expected),
            "hover for `{name}`"
        );
    }
}

#[test]
fn test_hover_bounds_shared_array_expansion_and_nested_depth() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("hover_shared_arrays");
            let mut text = String::from("let branch0 = [7]\nlet deep0 = [9]\n");
            for depth in 1..=8 {
                let previous = depth - 1;
                text.push_str(&format!(
                    "let branch{depth} = [branch{previous}, branch{previous}, branch{previous}, branch{previous}, branch{previous}]\n"
                ));
            }
            for depth in 1..=80 {
                let previous = depth - 1;
                text.push_str(&format!("let deep{depth} = [deep{previous}]\n"));
            }
            text.push_str("let use_branch = branch8\nlet use_deep = deep80\n");
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let diagnostics = session.open(&uri, &text).await;
            assert!(diagnostics.is_empty(), "{diagnostics:?}");

            for name in ["branch8", "deep80"] {
                let hover = session
                    .hover(&uri, position_of(&text, name, 1))
                    .await
                    .unwrap_or_else(|| panic!("hovering `{name}` returns contents"));
                let contents = hover_text(&hover);
                let declaration = contents.lines().next().unwrap();
                let (binding, value) = declaration.split_once(" = ").unwrap();
                assert!(binding.starts_with(&format!("{name}: List<")), "{binding}");
                assert!(value.starts_with("\\["), "{name}: {value}");
                assert!(value.ends_with("\\]"), "{name}: {value}");
                assert!(value.contains(".."), "{name} should truncate its value");
                assert!(value.len() < 1024, "{name} expanded to {} bytes", value.len());
                if name == "branch8" {
                    assert!(value.contains('7'), "shared array preview lost its leaf value");
                }
            }

            let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
            let state = state.read();
            assert!(state.get_lsp_diagnostics().is_empty());
        });
}

/// A `//` inside a string is not a comment; the real line comment still is.
#[tokio::test(start_paused = true)]
async fn test_hover_after_comment_marker_in_string_on_same_line() {
    let workspace = TempWorkspace::new("hover_after_string_slashes");
    let text = "let suffix = \"there\"\nlet value = \"https://x\" + suffix // suffix\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let hover = session
        .hover(&uri, position_of(text, "suffix", 1))
        .await
        .expect("the use after the string remains hoverable");
    assert!(
        hover_text(&hover).contains("suffix: str = \"there\""),
        "hover resolves the binding after the string, got `{}`",
        hover_text(&hover)
    );
    assert!(
        session
            .hover(&uri, position_of(text, "suffix", 2))
            .await
            .is_none(),
        "the same identifier in the real line comment has no hover"
    );
}

/// Hover over a built-in namespace member written in real code (`i32::MAX`) resolves
/// through the semantic map to the instantiation variable and reports its value.
#[tokio::test(start_paused = true)]
async fn test_hover_resolves_builtin_namespace_members() {
    let workspace = TempWorkspace::new("hover_builtin_member");
    let text = "@def\nlet limit = i32::MAX\nlet qualified = core::types::i8::MAX\n@end\n";
    let uri = workspace.uri("builtin_member.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let hover = session
        .hover(&uri, position_of(text, "MAX", 0))
        .await
        .expect("hovering `i32::MAX` returns contents");

    assert!(
        hover_text(&hover).contains("MAX"),
        "hover names the member, got `{}`",
        hover_text(&hover)
    );
    let qualified_hover = session
        .hover(&uri, position_of(text, "MAX", 1))
        .await
        .expect("qualified builtin constant hovers");
    let contents = hover_text(&qualified_hover);
    assert!(
        contents.contains("MAX") && contents.contains("127"),
        "qualified i8 bound: {contents}"
    );
}

/// Override roots and their compiler-provided namespace members are semantic
/// symbols even though they have no user declaration AST. Hover should expose
/// each namespace and describe the value representation of external types from
/// both supported platforms.
#[tokio::test(start_paused = true)]
async fn test_hover_resolves_intrinsic_namespaces_and_extern_type_metadata() {
    let workspace = TempWorkspace::new("hover_override_symbols");
    let text = "complex->\n    override JAVA {\n        types {\n            change i8 = java::int\n            change i16 = java::double\n            change i32 = java::boolean\n            change i64 = java::char\n            change i128 = java::String\n        }\n    }\n    override RUST {\n        types {\n            change u8 = rust::u8\n            change u16 = rust::usize\n            change u32 = rust::char\n            change u64 = rust::str\n        }\n    }\n";
    let uri = workspace.uri("override_symbols.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let namespace_hover = session
        .hover(&uri, position_of(text, "JAVA", 0))
        .await
        .expect("hovering an intrinsic namespace returns contents");
    assert!(
        hover_text(&namespace_hover).contains("Namespace (Intrinsic)"),
        "namespace hover identifies intrinsic scope, got `{}`",
        hover_text(&namespace_hover)
    );
    let nested_namespace_hover = session
        .hover(&uri, position_of(text, "java", 0))
        .await
        .expect("hovering a nested intrinsic namespace returns contents");
    assert!(
        hover_text(&nested_namespace_hover).contains("Namespace (Intrinsic)"),
        "nested namespace hover identifies intrinsic scope, got `{}`",
        hover_text(&nested_namespace_hover)
    );

    let cases = [
        (
            "int",
            "extern type **int**\n\n**Platform:** java\n\n**Representation:** 32-bit signed integer",
        ),
        (
            "rust::u8",
            "extern type **u8**\n\n**Platform:** rust\n\n**Representation:** 8-bit unsigned integer",
        ),
        (
            "usize",
            "extern type **usize**\n\n**Platform:** rust\n\n**Representation:** pointer-width unsigned integer",
        ),
        (
            "double",
            "extern type **double**\n\n**Platform:** java\n\n**Representation:** 64-bit floating-point number",
        ),
        (
            "boolean",
            "extern type **boolean**\n\n**Platform:** java\n\n**Representation:** boolean",
        ),
        (
            "java::char",
            "extern type **char**\n\n**Platform:** java\n\n**Representation:** 16-bit character (UTF-16)",
        ),
        (
            "rust::char",
            "extern type **char**\n\n**Platform:** rust\n\n**Representation:** 32-bit character (Unicode scalar value)",
        ),
        (
            "str",
            "extern type **str**\n\n**Platform:** rust\n\n**Representation:** string (UTF-8)",
        ),
        (
            "String",
            "extern type **String**\n\n**Platform:** java\n\n**Representation:** string (UTF-16)",
        ),
    ];
    let compiler_symbol_footer = "\n\n------------------------------------------------------------\n\nprivate | **Scope:** compiler";

    for (needle, expected) in cases {
        let mut position = position_of(text, needle, 0);
        if let Some((namespace, _)) = needle.split_once("::") {
            position.character += namespace.encode_utf16().count() as u32 + 2;
        }
        let hover = session
            .hover(&uri, position)
            .await
            .unwrap_or_else(|| panic!("hovering external type `{needle}` returns contents"));
        assert_eq!(
            hover_text(&hover),
            format!("{expected}{compiler_symbol_footer}"),
            "external type `{needle}` reports its exact metadata"
        );
    }
}

/// Go-to-definition inside an embedded `@def` region must return the declaration in
/// absolute file coordinates, using the target region's `script_start`.
#[tokio::test(start_paused = true)]
async fn test_definition_resolves_to_the_declaration_in_absolute_positions() {
    let workspace = TempWorkspace::new("definition_absolute");
    let text = "// data header\n@def\nlet value = 3\nlet other = value + 1\n@end\ntrailing: data\n";
    let uri = workspace.uri("embedded.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let response = session
        .definition(&uri, position_of(text, "value", 1))
        .await
        .expect("the use of `value` has a definition");

    let GotoDefinitionResponse::Link(links) = response else {
        panic!("the server answers definition requests with location links");
    };
    let [link] = links.as_slice() else {
        panic!("a single binding has a single definition, got {links:?}");
    };

    assert_eq!(link.target_uri, uri, "the declaration is in the same file");
    assert_eq!(
        link.target_range,
        Range {
            start: Position {
                line: 2,
                character: 4
            },
            end: Position {
                line: 2,
                character: 9
            },
        },
        "`value` is declared on the third line of the file"
    );
}

/// Cross-module definition, references, and rename all key off the identity tuple
/// `(definition_path, definition_span, owning_symbol_id)` and must reach a file that was
/// never opened by the client — the exporting module is loaded from disk.
#[tokio::test(start_paused = true)]
async fn test_cross_module_lookups_reach_an_unopened_exporting_file() {
    let workspace = TempWorkspace::new("cross_module_lookups");
    let dependency = "export let READ = 0b0\nexport let WRITE = 0b1\n";
    let dependency_uri = workspace.write("dep.chrn", dependency);

    // Import paths are opened as written, relative to the process working directory,
    // so a test fixture has to import by absolute path.
    let dependency_path = dependency_uri
        .to_file_path()
        .expect("the workspace URI is a file path");
    let text = format!(
        "import \"{}\" as deps\n\nlet flag = deps::READ\n",
        dependency_path.display()
    );
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, &text).await;
    assert!(
        diagnostics.is_empty(),
        "the fixture resolves cleanly, got {diagnostics:?}"
    );

    let use_site = position_of(&text, "READ", 0);
    let declaration = Range {
        start: Position {
            line: 0,
            character: 11,
        },
        end: Position {
            line: 0,
            character: 15,
        },
    };

    let response = session
        .definition(&uri, use_site)
        .await
        .expect("an imported symbol has a definition");
    let GotoDefinitionResponse::Link(links) = response else {
        panic!("the server answers definition requests with location links");
    };
    assert_eq!(
        links[0].target_uri, dependency_uri,
        "definition crosses into the exporting file"
    );
    assert_eq!(
        links[0].target_range, declaration,
        "`READ` is declared on the first line of the exporting file"
    );

    let references = session
        .references(&uri, use_site)
        .await
        .expect("an imported symbol has references");
    assert!(
        references
            .iter()
            .any(|location| location.uri == dependency_uri && location.range == declaration),
        "the declaration in the unopened file is found, got {references:?}"
    );
    assert!(
        references.iter().any(|location| location.uri == uri),
        "the use site in the importing file is found, got {references:?}"
    );

    let edit = session
        .rename(&uri, use_site, "READ_ONLY")
        .await
        .expect("an imported symbol is renameable");
    let changes = edit.changes.expect("rename produces per-file text edits");
    assert!(
        changes.contains_key(&dependency_uri) && changes.contains_key(&uri),
        "a cross-module rename edits both files, got {:?}",
        changes.keys().collect::<Vec<_>>()
    );
}

#[test]
fn test_rename_requires_a_single_identifier() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("rename_identifier");
            let uri = workspace.uri("main.chrn");
            let text = "let item = 1\nlet value = item\n";
            let mut session = Session::new().await;
            session.open(&uri, text).await;
            let declaration = position_of(text, "item", 0);
            let usage = position_of(text, "item", 1);

            for name in ["", "new name", "let", "true", "name /* comment */"] {
                assert!(
                    session.rename(&uri, usage, name).await.is_none(),
                    "rename should reject {name:?}"
                );
            }

            for name in ["renamed", "café", "e#let"] {
                let changes = session
                    .rename(&uri, usage, name)
                    .await
                    .unwrap_or_else(|| panic!("rename should accept {name:?}"))
                    .changes
                    .expect("rename produces per-file edits");
                let expected: Vec<_> = [declaration, usage]
                    .into_iter()
                    .map(|start| {
                        let end = Position::new(start.line, start.character + 4);
                        TextEdit::new(Range::new(start, end), name.to_string())
                    })
                    .collect();
                assert_eq!(changes.len(), 1, "{name:?}");
                assert_eq!(changes.get(&uri), Some(&expected), "{name:?}");
            }
        });
}

#[test]
fn test_module_definition_uses_the_imported_embedding_start() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("embedded_module_definition");
            let dependency = "// dependency header\n@def\nexport let ITEM = 1\n@end\n";
            let dep_uri = workspace.write("dep.chrn", dependency);
            let main_text = format!(
                "import \"{}\" as dep\nlet value = dep::ITEM\n",
                dep_uri.to_file_path().unwrap().display()
            );
            let main_uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&main_uri, &main_text).await;

            let use_position = position_of(&main_text, "dep::", 0);
            let Some(GotoDefinitionResponse::Link(links)) =
                session.definition(&main_uri, use_position).await
            else {
                panic!("the module qualifier has a definition link");
            };
            let target = position_of(dependency, "@def", 0);
            assert_eq!(links[0].target_uri, dep_uri);
            assert_eq!(links[0].target_selection_range, Range::new(target, target));
        });
}

#[tokio::test(start_paused = true)]
async fn test_static_access_uses_identifier_span_after_comment() {
    let workspace = TempWorkspace::new("member_comment_span");
    let dep_uri = workspace.write("dep.chrn", "export let READ = 1\n");
    let text = format!(
        "// header\n@def\nimport \"{}\" as deps\nlet flag = deps:: /* READ */ READ\n@end\n",
        dep_uri.to_file_path().unwrap().display()
    );
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, &text).await;
    let start = position_of(&text, "READ", 1);
    let range = Range::new(start, Position::new(start.line, start.character + 4));

    let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
    {
        let state = state.read();
        let spans: Vec<_> = state
            .symbol_map
            .iter()
            .filter(|(_, entity)| matches!(entity, SemanticEntity::Symbol(_)))
            .map(|(span, _)| {
                &text[span.start as usize + state.script_start
                    ..span.end as usize + state.script_start]
            })
            .collect();
        assert_eq!(spans.iter().filter(|&&name| name == "READ").count(), 1);
        assert!(
            state
                .get_entity_at_offset(text.find("/* READ").unwrap() + 3)
                .is_none()
        );
    }
    let response = session.definition(&uri, start).await.unwrap();
    let GotoDefinitionResponse::Link(links) = response else {
        panic!("expected definition links")
    };
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target_uri, dep_uri);
    assert_eq!(
        links[0].target_selection_range,
        Range::new(Position::new(0, 11), Position::new(0, 15))
    );
    let references = session.references(&uri, start).await.unwrap();
    let local_ranges: Vec<_> = references
        .iter()
        .filter(|location| location.uri == uri)
        .map(|location| location.range)
        .collect();
    assert_eq!(local_ranges, vec![range]);
    let changes = session
        .rename(&uri, start, "READ_ONLY")
        .await
        .unwrap()
        .changes
        .unwrap();
    assert_eq!(
        changes[&uri],
        vec![tower_lsp::lsp_types::TextEdit::new(
            range,
            "READ_ONLY".into()
        )]
    );
}

#[tokio::test(start_paused = true)]
async fn test_aliased_import_does_not_expose_file_name_as_module() {
    let workspace = TempWorkspace::new("alias_scope");
    let dep_uri = workspace.write("dep.chrn", "export let READ = 1\n");
    let text = format!(
        "import \"{}\" as deps\nlet valid = deps::READ\nlet invalid = dep::READ\n",
        dep_uri.to_file_path().unwrap().display()
    );
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, &text).await;
    assert!(
        session
            .definition(&uri, position_of(&text, "READ", 0))
            .await
            .is_some()
    );
    assert!(
        session
            .definition(&uri, position_of(&text, "READ", 1))
            .await
            .is_none()
    );
    for (occurrence, expected) in [(0, vec!["READ".to_string()]), (1, vec![])] {
        let response = session
            .completion(&uri, position_of(&text, "READ", occurrence), Some(":"))
            .await
            .unwrap();
        let tower_lsp::lsp_types::CompletionResponse::Array(items) = response else {
            panic!("expected completion items");
        };
        assert_eq!(
            items.into_iter().map(|item| item.label).collect::<Vec<_>>(),
            expected
        );
    }
}

/// Core member lookup walks through a typedef before selecting the concrete
/// struct field. The LSP's semantic identity for the same supported config path
/// must do the same so definition, references, and rename agree with core.
#[tokio::test(start_paused = true)]
async fn test_config_member_semantics_follow_a_typedef() {
    let workspace = TempWorkspace::new("typedef_config_member_semantics");
    let text = "front->\nModel: Record\nnest->\nstruct Record { field: i32 }\ncomplex->\nfor Model { field {} }\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let declaration_start = position_of(text, "field", 0);
    let declaration = Range::new(
        declaration_start,
        Position::new(
            declaration_start.line,
            declaration_start.character + "field".len() as u32,
        ),
    );
    let use_site = position_of(text, "field", 1);
    let use_range = Range::new(
        use_site,
        Position::new(use_site.line, use_site.character + "field".len() as u32),
    );

    let response = session
        .definition(&uri, use_site)
        .await
        .expect("the typedef-backed config member has a definition");
    let GotoDefinitionResponse::Link(links) = response else {
        panic!("the server answers definition requests with location links");
    };
    assert_eq!(links.len(), 1, "one field declaration owns the member");
    assert_eq!(links[0].target_uri, uri);
    assert_eq!(links[0].target_selection_range, declaration);

    let mut references = session
        .references(&uri, use_site)
        .await
        .expect("the typedef-backed config member has references");
    references.sort_by_key(|location| location.range.start);
    assert_eq!(
        references
            .into_iter()
            .map(|location| (location.uri, location.range))
            .collect::<Vec<_>>(),
        vec![(uri.clone(), declaration), (uri.clone(), use_range)]
    );

    let edit = session
        .rename(&uri, use_site, "renamed_field")
        .await
        .expect("the typedef-backed config member is renameable");
    let changes = edit.changes.expect("rename produces per-file text edits");
    assert_eq!(
        changes[&uri],
        vec![
            tower_lsp::lsp_types::TextEdit::new(declaration, "renamed_field".into()),
            tower_lsp::lsp_types::TextEdit::new(use_range, "renamed_field".into()),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn test_hover_expands_declarations_but_keeps_nested_types_compact() {
    let workspace = TempWorkspace::new("nested_hover");
    let text = "nest->\nstruct Inner { value: i32 }\nstruct Outer { items: List<Inner> }\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let hover = session
        .hover(&uri, position_of(text, "Outer", 0))
        .await
        .unwrap();
    let body = hover_text(&hover);
    assert!(
        body.contains("struct Outer {\n\titems: List<Inner>\n}"),
        "{body}"
    );
    let hover = session
        .hover(&uri, position_of(text, "items", 0))
        .await
        .unwrap();
    assert_eq!(hover_text(&hover), "items: List<Inner>");
}

/// Virtual sources retain names and source IDs across aliases, cycles, and a diamond.
#[test]
fn test_registered_virtual_graph_resolves_values_without_files() {
    let main = "import virtual \"left\" as shared\nimport virtual \"right\"\nimport virtual \"shared\" as leaf\nlet total = shared::LEFT + right::RIGHT + leaf::VALUE\n";
    let mut prepared = resolve_memory_sources(
        "entry",
        &[
            (
                "shared",
                "import virtual \"entry\" as root\nexport let VALUE = 7\n",
            ),
            (
                "right",
                "import virtual \"shared\" as x\nexport let RIGHT = x::VALUE + 1\n",
            ),
            ("entry", main),
            (
                "left",
                "import virtual \"shared\"\nexport let LEFT = shared::VALUE + 1\n",
            ),
        ],
    );
    assert!(prepared.dependency_snapshots.is_empty());
    assert!(prepared.resolution.imported_uris.is_empty());
    assert_eq!(
        prepared.state.ensure_analyzed(prepared.resolution),
        Some(Vec::new())
    );
    let state = prepared.state;
    for summary in [
        &state.config_errors,
        &state.parse_errors,
        &state.ns_errors,
        &state.member_errors,
        &state.ty_errors,
        &state.cn_errors,
    ] {
        assert!(
            summary.diags.is_empty(),
            "unexpected diagnostics: {summary:?}"
        );
    }
    let compiler = state.compiler.as_ref().unwrap();
    assert_eq!(compiler.mods.len(), 5);
    for (index, name) in ["entry", "left", "right", "shared", "core"]
        .into_iter()
        .enumerate()
    {
        let module = &compiler.mods[ModuleId::new(index as u32)];
        assert_eq!(module.self_id, ModuleId::new(index as u32));
        assert_eq!(state.interner.extract_utf8_str(module.name_id), name);
        assert_eq!(module.state, ModuleState::Loaded);
        if index < 4 {
            let region = &state.region_arena[module.kind.expect_user().region_id];
            assert_eq!(
                state
                    .src_manager
                    .get_source_id_from_interned_id(module.name_id),
                Some(region.src_id)
            );
        }
    }
    for (owner, import_index, target) in [
        (0, 0, 1),
        (0, 1, 2),
        (0, 2, 3),
        (1, 0, 3),
        (2, 0, 3),
        (3, 0, 0),
    ] {
        assert!(
            matches!(compiler.mods[ModuleId::new(owner)].imports[import_index].kind,
            ImportKind::Source(_, id) if id == ModuleId::new(target)),
            "wrong edge from module {owner}, import {import_index}"
        );
    }
    let total_name = state.interner.get_interned_id_from_str("total").unwrap();
    let total = compiler
        .vars
        .iter()
        .find(|var| var.name_id == total_name)
        .unwrap();
    let VariableState::ValueInfo(val_info_id) = total.state else {
        panic!("total must have value metadata");
    };
    assert!(matches!(
        compiler.val_infos[val_info_id]
            .const_val_id
            .map(|id| &compiler.vals[id]),
        Some(Value::ArbitraryInt(ArbitraryIntKind::I64(23)))
    ));
    let total_offset = main.rfind("total").unwrap();
    assert!(matches!(
        state.get_entity_at_offset(total_offset),
        Some(SemanticEntity::Symbol(_))
    ));
    assert!(state.get_lsp_diagnostics().is_empty());
}

#[test]
fn qualified_core_paths_map_each_segment_to_its_namespace_symbol() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("qualified_core_semantics");
            let text = "@def\nlet limit = core::types::i8::MAX\nlet callable = core::funcs::range\nnest->\nstruct Record { value: core::types::i8 }\n@end\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let diagnostics = session.open(&uri, text).await;
            assert!(diagnostics.is_empty(), "qualified paths analyze: {diagnostics:?}");
            let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
            {
                let state = state.read();
                let compiler = state.compiler.as_ref().unwrap();
                let core_mod_id = compiler.intrinsic_registry.core_mod_id;
                let core_scope_id = compiler.extract_scope_id(ScopeType::Core, core_mod_id);
                let name_id = |name: &str| state.interner.get_interned_id_from_str(name).unwrap();
                let find_in_scope = |scope_id, name| {
                    find_sym_id(
                        compiler,
                        AssociatedScopeKind::Scope(scope_id),
                        name_id(name),
                        ScopeType::Core,
                        ScopeLookupPattern::NamespaceOnly,
                        ScopeLookupPreferenceFlags::none(),
                    )
                    .unwrap()
                    .found_sym_id
                };
                let types_sym_id = find_in_scope(core_scope_id, "types");
                let funcs_sym_id = find_in_scope(core_scope_id, "funcs");
                let i8_sym_id = compiler.intrinsic_registry.glob_implicit_idents[&name_id("i8")];
                let Some(AssociatedScopeKind::Scope(i8_scope_id)) =
                    compiler.syms[i8_sym_id].associated_scope
                else {
                    panic!("i8 namespace");
                };
                let max_sym_id = find_in_scope(i8_scope_id, "MAX");
                let Some(AssociatedScopeKind::Scope(funcs_scope_id)) =
                    compiler.syms[funcs_sym_id].associated_scope
                else {
                    panic!("funcs namespace");
                };
                let range_sym_id = find_in_scope(funcs_scope_id, "range");
                let core_entity = SemanticEntity::Module(core_mod_id);
                let types_entity = SemanticEntity::Symbol(types_sym_id);
                let i8_entity = SemanticEntity::Symbol(i8_sym_id);
                for (path, segments) in [
                    (
                        "core::types::i8::MAX",
                        vec![
                            ("core", core_entity),
                            ("types", types_entity),
                            ("i8", i8_entity),
                            ("MAX", SemanticEntity::Symbol(max_sym_id)),
                        ],
                    ),
                    (
                        "core::funcs::range",
                        vec![
                            ("core", core_entity),
                            ("funcs", SemanticEntity::Symbol(funcs_sym_id)),
                            ("range", SemanticEntity::Symbol(range_sym_id)),
                        ],
                    ),
                    (
                        "core::types::i8 }",
                        vec![("core", core_entity), ("types", types_entity), ("i8", i8_entity)],
                    ),
                ] {
                    let start = text.find(path).unwrap();
                    for (name, expected) in segments {
                        let offset = start + path.find(name).unwrap();
                        assert_eq!(
                            state.get_entity_at_offset(offset),
                            Some(&expected),
                            "{path}: {name}"
                        );
                        assert!(
                            state.symbol_map.iter().any(|(span, entity)| {
                                *entity == expected
                                    && span.start as usize + state.script_start == offset
                                    && span.end as usize + state.script_start == offset + name.len()
                            }),
                            "{path}: exact {name} span"
                        );
                    }
                }
            }
            let hover = session
                .hover(&uri, position_of(text, "range", 0))
                .await
                .expect("qualified function reference hovers");
            assert!(hover_text(&hover).contains("range"), "{}", hover_text(&hover));
        });
}

#[test]
fn references_respect_excluding_the_declaration() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("references_without_declaration");
            let text = "let value = 1\nlet first = value\nlet second = value\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            assert!(session.open(&uri, text).await.is_empty());
            let mut refs = session
                .backend()
                .references(ReferenceParams {
                    text_document_position: TextDocumentPositionParams {
                        text_document: TextDocumentIdentifier::new(uri.clone()),
                        position: position_of(text, "value", 1),
                    },
                    context: ReferenceContext {
                        include_declaration: false,
                    },
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap()
                .unwrap();
            refs.sort_by_key(|location| location.range.start);
            let expected: Vec<_> = [1, 2]
                .into_iter()
                .map(|occurrence| {
                    let start = position_of(text, "value", occurrence);
                    Location::new(
                        uri.clone(),
                        Range::new(start, Position::new(start.line, start.character + 5)),
                    )
                })
                .collect();
            assert_eq!(refs, expected, "includeDeclaration=false returns only uses");
        });
}

#[test]
fn imported_variant_references_include_the_unopened_declaration() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("imported_variant_references");
            let dependency = "nest->\nexport enum Color { Red, Blue }\n";
            let dependency_uri = workspace.write("dep.chrn", dependency);
            let text = format!(
                "import \"{}\" as deps\nlet padding = 0\nfront->\nvalue: deps::Color\ncomplex->\nfor value {{ Red {{}} }}\n",
                dependency_uri.to_file_path().unwrap().display()
            );
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let diagnostics = session.open(&uri, &text).await;
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            {
                let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
                let state = state.read();
                assert!(matches!(
                    state.get_entity_at_offset(text.find("Red").unwrap()),
                    Some(SemanticEntity::Variant { .. })
                ));
            }
            let mut refs = session
                .references(&uri, position_of(&text, "Red", 0))
                .await
                .unwrap();
            refs.sort_by_key(|location| location.uri.to_string());
            let mut expected: Vec<_> = [(&dependency_uri, dependency), (&uri, text.as_str())]
                .into_iter()
                .map(|(uri, text)| {
                    let start = position_of(text, "Red", 0);
                    Location::new(
                        uri.clone(),
                        Range::new(start, Position::new(start.line, start.character + 3)),
                    )
                })
                .collect();
            expected.sort_by_key(|location| location.uri.to_string());
            assert_eq!(refs, expected, "variant identity survives independent compiler graphs");
        });
}

#[test]
fn test_qualified_module_references_in_nested_expressions() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("nested_module_refs");
            let dependency = workspace.write(
                "dep.chrn",
                "export let VALUES = [1, 2]\nexport let IDX = 0\n",
            );
            let path = dependency.to_file_path().unwrap();
            let text = format!(
                "import \"{}\" as dep\nlet indexed = dep::VALUES[dep::IDX]\nlet array = [dep::IDX]\nlet tuple = (dep::IDX, 1)\n",
                path.display()
            );
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let diagnostics = session.open(&uri, &text).await;
            assert!(diagnostics.is_empty(), "{diagnostics:?}");

            for (line, before) in [
                ("let indexed = ", "dep::VALUES"),
                ("let indexed = dep::VALUES[", "dep::IDX"),
                ("let array = [", "dep::IDX"),
                ("let tuple = (", "dep::IDX"),
            ] {
                let needle = format!("{line}{before}");
                let mut use_site = position_of(&text, &needle, 0);
                use_site.character += line.encode_utf16().count() as u32;
                let target = session
                    .definition(&uri, use_site)
                    .await
                    .unwrap_or_else(|| panic!("missing module definition for {needle}"));
                let GotoDefinitionResponse::Link(links) = target else {
                    panic!("expected a location link for {needle}");
                };
                assert_eq!(links.len(), 1, "{needle}");
                assert_eq!(links[0].target_uri, dependency, "{needle}");
                assert_eq!(links[0].target_range, Range::default(), "{needle}");
            }
        });
}

#[test]
fn definition_uses_a_location_for_clients_without_link_support() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("definition_without_link_support");
            let text = "let value = 1\nlet result = value\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::with_capabilities(false, false).await;
            session.open(&uri, text).await;
            let start = position_of(text, "value", 0);
            let end = Position::new(start.line, start.character + 5);
            assert_eq!(
                session
                    .definition(&uri, position_of(text, "value", 1))
                    .await,
                Some(GotoDefinitionResponse::Scalar(Location::new(
                    uri,
                    Range::new(start, end)
                )))
            );
        });
}

#[test]
fn hover_distinguishes_an_unparameterized_directive_from_a_binding() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("unparameterized_directive_hover");
            let text = "let warn_on_err = 1\nfront->\nname: str #warn_on_err\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&uri, text).await;
            let hover = session
                .hover(&uri, position_of(text, "warn_on_err", 1))
                .await
                .unwrap();
            assert!(hover_text(&hover).contains("Selects a warning instead of an error"));
            let hover = session
                .hover(&uri, position_of(text, "warn_on_err", 0))
                .await
                .unwrap();
            assert!(hover_text(&hover).contains("ArbitraryInt"));
        });
}
