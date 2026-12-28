use crate::backend::{ConfigCompletionCandidate, config_completion_items};
use crate::state::{DocumentState, SemanticEntity};
use crate::tests::session::{Session, TempWorkspace, position_of};
use chrn_utils::id_types::SourceRegionId;
use chrn_utils::intern::{Intern, UTF8Tag};
use chrn_utils::source_utils::source_span::SourceSpan;
use compilation::chrn_compiler::ChrnCompiler;
use std::sync::Arc;
use tokio::runtime::Builder;
use tower_lsp::lsp_types::{
    CompletionItemKind, CompletionResponse, CompletionTextEdit, Documentation, InsertTextFormat,
    MarkupKind, Range,
};

#[test]
fn nested_config_without_a_member_type_still_offers_member_options() {
    let state = DocumentState::new(
        Arc::new(String::new()),
        Vec::new(),
        Vec::new(),
        Intern::init(),
        chrn_utils::source_utils::source_manager::SourceManager::new(),
        0,
        None,
        0,
    );
    let compiler = ChrnCompiler::init(chrn_utils::arena::Arena::new());
    let candidate = ConfigCompletionCandidate {
        open: 0,
        name_start: 0,
        ty_id: None,
        scope_id: None,
        is_root: false,
        configured_options: vec![chrn_utils::intern::INTERNED_IDENTS],
        configured_members: Vec::new(),
    };

    let labels: Vec<String> = config_completion_items(&state, &compiler, candidate, "", true)
        .into_iter()
        .map(|item| item.label)
        .collect();

    assert!(labels.iter().any(|label| label == "cases ="));
    assert!(labels.iter().any(|label| label == "default_val ="));
    assert!(!labels.iter().any(|label| label == "idents ="));
}

/// An invoked completion inside the script section offers the language keywords and
/// section markers. Completion is refused in serialized data, so this also confirms the
/// request is being classified as script.
#[tokio::test(start_paused = true)]
async fn completion_in_the_script_section_offers_keywords() {
    let workspace = TempWorkspace::new("script_completion");
    let text = "let flag = 3\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let response = session
        .completion(&uri, position_of(text, "let flag", 0), None)
        .await
        .expect("the script section completes");
    let CompletionResponse::Array(items) = response else {
        panic!("the server answers completion with a plain item array");
    };

    let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    assert!(
        labels.contains(&"let"),
        "keywords are offered, got {labels:?}"
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.label == "let")
            .unwrap()
            .insert_text,
        None,
        "non-module completions keep their default insertion"
    );
    assert!(
        labels.contains(&"front->"),
        "section markers are offered, got {labels:?}"
    );
    for (name, kind) in [
        ("i8", CompletionItemKind::STRUCT),
        ("Numeric", CompletionItemKind::VARIABLE),
    ] {
        let matching: Vec<_> = items.iter().filter(|item| item.label == name).collect();
        assert_eq!(matching.len(), 1, "implicit {name} appears once: {items:?}");
        assert_eq!(matching[0].kind, Some(kind));
    }
    for name in ["types", "types::", "funcs", "funcs::"] {
        assert!(
            !labels.contains(&name),
            "core namespace {name} is not implicit: {labels:?}"
        );
    }
}

/// A completion request at the end of a line comment is still in the comment.
/// A `//` inside a string must not suppress completion in later code.
#[tokio::test(start_paused = true)]
async fn completion_at_line_comment_end_is_suppressed() {
    let workspace = TempWorkspace::new("line_comment_completion");
    let text = "let url = \"https://x\" + value // note\nlet after = 1\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut comment_end = position_of(text, "note", 0);
    comment_end.character += "note".len() as u32;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, comment_end, None).await
    else {
        panic!("comment completion returns an item array");
    };
    assert!(
        items.is_empty(),
        "line comment offered completions: {items:?}"
    );

    for needle in ["value", "after"] {
        let position = position_of(text, needle, 0);
        let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
        else {
            panic!("completion after the string or comment returns an item array");
        };
        assert!(
            items.iter().any(|item| item.label == "let"),
            "expected normal completion at {needle}, got {items:?}"
        );
    }
}

#[test]
fn completion_is_suppressed_inside_quoted_literals() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("literal_completion");
            let uri = workspace.uri("main.chrn");
            let text = "let phrase = \"tr\"\nlet letter = 't'\n";
            let mut session = Session::new().await;
            session.open(&uri, text).await;

            for literal in ["\"tr\"", "'t'"] {
                let start = position_of(text, literal, 0);
                let mut before_closing_quote = start;
                before_closing_quote.character += literal.len() as u32 - 1;
                let mut after_closing_quote = before_closing_quote;
                after_closing_quote.character += 1;

                for (position, inside) in [
                    (start, false),
                    (before_closing_quote, true),
                    (after_closing_quote, false),
                ] {
                    let Some(CompletionResponse::Array(items)) =
                        session.completion(&uri, position, None).await
                    else {
                        panic!("expected a completion array for {literal} at {position:?}");
                    };
                    if inside {
                        assert!(items.is_empty(), "{literal} at {position:?}: {items:?}");
                    } else {
                        assert!(
                            items.iter().any(|item| item.label == "true"),
                            "expected keyword completion outside {literal} at {position:?}"
                        );
                    }
                }
            }
        });
}

#[test]
fn max_numeric_bits_completion_preserves_the_marker_and_respects_client_snippet_support() {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("create the paused LSP test runtime");
    runtime.block_on(async {
    let workspace = TempWorkspace::new("numeric_bits_directive_completion");
    let text = "// header 😀\n@def\n#\n#max_\n#max_numeric_bits\n#max_no\n// #max_\n/* #max_ */\nlet text = \"#max_\"\n@end\nserialized: #max_\n";
    let uri = workspace.uri("main.chrn");
    for (supports_snippets, expected_text) in [
        (false, "max_numeric_bits(256)"),
        (true, "max_numeric_bits(${1:256})$0"),
    ] {
        let mut session = Session::new_with_snippet_support(supports_snippets).await;
        session.open(&uri, text).await;
        {
            let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
            let state = state.read();
            assert!(
                state.script_start > 0,
                "the fixture exercises embedded offsets"
            );
            assert_eq!(state.text.as_str(), text);
        }

        for (typed, trigger) in [
            ("#", Some("#")),
            ("#max_", None),
            ("#max_numeric_bits", None),
        ] {
            let marker = position_of(text, typed, 0);
            let mut start = marker;
            start.character += 1;
            let mut position = marker;
            position.character += typed.len() as u32;
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, position, trigger).await
            else {
                panic!("{typed}: directive completion returns an item array");
            };
            let matching: Vec<_> = items
                .iter()
                .filter(|item| item.label == "max_numeric_bits(..)")
                .collect();
            let [item] = matching.as_slice() else {
                panic!("{typed}: expected one numeric bit limit completion, got {items:?}");
            };
            if typed == "#" {
                let mut labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
                labels.sort_unstable();
                assert_eq!(
                    labels,
                    [
                        "err_on_warn",
                        "ignore",
                        "ignore_ident",
                        "max_numeric_bits(..)",
                        "warn_on_err"
                    ]
                );
            } else {
                assert_eq!(items.len(), 1, "{typed}: filter by the directive name");
            }
            assert_eq!(item.kind, Some(CompletionItemKind::FUNCTION));
            assert_eq!(item.detail.as_deref(), Some("#max_numeric_bits(bits: u32)"));
            assert_eq!(item.filter_text.as_deref(), Some("max_numeric_bits"));
            assert_eq!(item.insert_text.as_deref(), Some(expected_text));
            assert_eq!(
                item.insert_text_format,
                supports_snippets.then_some(InsertTextFormat::SNIPPET)
            );
            let expected_range = Range::new(start, position);
            match item
                .text_edit
                .as_ref()
                .expect("replace only the directive name")
            {
                CompletionTextEdit::Edit(edit) => {
                    assert_eq!(edit.range, expected_range, "{typed}: preserve #");
                    assert_eq!(edit.new_text, expected_text);
                }
                CompletionTextEdit::InsertAndReplace(edit) => {
                    assert_eq!(edit.insert, expected_range, "{typed}: preserve #");
                    assert_eq!(edit.replace, expected_range, "{typed}: preserve #");
                    assert_eq!(edit.new_text, expected_text);
                }
            }
            let Some(Documentation::MarkupContent(documentation)) = &item.documentation else {
                panic!("{typed}: include Markdown directive documentation");
            };
            assert_eq!(documentation.kind, MarkupKind::Markdown);
            assert_eq!(
                documentation.value.lines().next(),
                Some("Sets the compiler's numeric bit limit")
            );
            assert!(!documentation.value.contains("#max_numeric_bits(bits: u32)"));
        }

        for (needle, nth) in [
            ("#max_no", 0),
            ("// #max_", 0),
            ("/* #max_", 0),
            ("\"#max_", 0),
            ("serialized: #max_", 0),
        ] {
            let mut position = position_of(text, needle, nth);
            position.character += needle.len() as u32;
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, position, None).await
            else {
                panic!("{needle} occurrence {nth}: completion returns an item array");
            };
            assert!(
                items.is_empty(),
                "{needle} occurrence {nth}: exclude unmatched prefixes, comments, strings, and serialized data: {items:?}"
            );
        }
    }
    });
}

#[test]
fn unparameterized_directive_completion_replaces_only_the_name() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("unparameterized_directive_completion");
            let text = "front->\n    numbers: List<u8>#wa\n    title: str #igno\n    count: u8 # /* note */ wa\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new_with_snippet_support(true).await;
            session.open(&uri, text).await;

            for (typed, name_prefix, expected_names) in [
                ("#wa", "wa", &["warn_on_err"][..]),
                ("#igno", "igno", &["ignore", "ignore_ident"][..]),
                ("# /* note */ wa", "wa", &["warn_on_err"][..]),
            ] {
                let mut end = position_of(text, typed, 0);
                end.character += typed.len() as u32;
                let mut start = end;
                start.character -= name_prefix.len() as u32;
                let Some(CompletionResponse::Array(mut items)) =
                    session.completion(&uri, end, None).await
                else {
                    panic!("{typed}: directive completion returns an item array");
                };
                items.sort_unstable_by(|left, right| left.label.cmp(&right.label));
                let labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
                assert_eq!(labels, expected_names, "{typed}");
                for item in items {
                    assert_eq!(item.insert_text_format, None, "{}", item.label);
                    let Some(CompletionTextEdit::Edit(edit)) = item.text_edit else {
                        panic!("{}: expected an edit for the directive name", item.label);
                    };
                    assert_eq!(edit.range, Range::new(start, end), "{}", item.label);
                    assert_eq!(edit.new_text, item.label);
                }
            }
        });
}

#[test]
fn max_numeric_bits_completion_works_at_eof_and_preserves_existing_arguments() {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("create the paused LSP test runtime");
    runtime.block_on(async {
        let workspace = TempWorkspace::new("numeric_bits_directive_completion_edits");
        let mut session = Session::new_with_snippet_support(true).await;

        for (name, marked, replaced_name, expected_text, expected_format) in [
            (
                "hash_eof",
                "#~",
                "",
                "max_numeric_bits(${1:256})$0",
                Some(InsertTextFormat::SNIPPET),
            ),
            (
                "prefix_eof",
                "#max_~",
                "max_",
                "max_numeric_bits(${1:256})$0",
                Some(InsertTextFormat::SNIPPET),
            ),
            (
                "existing_arguments",
                "#max_numeric_bits~(8)",
                "max_numeric_bits",
                "max_numeric_bits",
                None,
            ),
            (
                "prefix_with_arguments",
                "#max_~(8)",
                "max_",
                "max_numeric_bits",
                None,
            ),
            (
                "arguments_after_whitespace",
                "#max_numeric_bits~ (8)",
                "max_numeric_bits",
                "max_numeric_bits",
                None,
            ),
            (
                "arguments_after_comment",
                "#max_numeric_bits~ /* note */ (8)",
                "max_numeric_bits",
                "max_numeric_bits",
                None,
            ),
            (
                "midpoint_with_arguments",
                "#max_~numeric_bits(8)",
                "max_numeric_bits",
                "max_numeric_bits",
                None,
            ),
            (
                "midpoint_without_arguments",
                "#max_~numeric_bits",
                "max_numeric_bits",
                "max_numeric_bits(${1:256})$0",
                Some(InsertTextFormat::SNIPPET),
            ),
        ] {
            let position = position_of(marked, "~", 0);
            let text = marked.replace('~', "");
            let uri = workspace.uri(&format!("{name}.chrn"));
            session.open(&uri, &text).await;
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, position, None).await
            else {
                panic!("{name}: directive completion returns an item array");
            };
            let item = items
                .iter()
                .find(|item| item.label == "max_numeric_bits(..)")
                .unwrap_or_else(|| panic!("{name}: the bit limit directive is offered: {items:?}"));
            assert_eq!(item.insert_text.as_deref(), Some(expected_text), "{name}");
            assert_eq!(item.insert_text_format, expected_format, "{name}");
            let mut start = position_of(&text, "#", 0);
            start.character += 1;
            let mut end = start;
            end.character += replaced_name.len() as u32;
            let expected_range = Range::new(start, end);
            match item
                .text_edit
                .as_ref()
                .expect("replace the typed directive name")
            {
                CompletionTextEdit::Edit(edit) => {
                    assert_eq!(edit.range, expected_range, "{name}");
                    assert_eq!(edit.new_text, expected_text, "{name}");
                }
                CompletionTextEdit::InsertAndReplace(edit) => {
                    assert_eq!(edit.insert, expected_range, "{name}");
                    assert_eq!(edit.replace, expected_range, "{name}");
                    assert_eq!(edit.new_text, expected_text, "{name}");
                }
            }
        }
    });
}

/// Static access on a built-in type offers its namespace members (`MAX`, `MIN`),
/// which live in builtin-type namespace scopes rather than any module.
#[tokio::test(start_paused = true)]
async fn static_access_on_a_builtin_type_offers_its_namespace_members() {
    let workspace = TempWorkspace::new("builtin_static_completion");
    let text = "let flag = 3\ni32::M\ncore::types::i32::M\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    for occurrence in [0, 1] {
        // Cursor directly after the typed prefix so the `::` trigger applies.
        let mut pos = position_of(text, "M", occurrence);
        pos.character += 1;

        let response = session
            .completion(&uri, pos, None)
            .await
            .expect("the script section completes");
        let CompletionResponse::Array(items) = response else {
            panic!("the server answers completion with a plain item array");
        };

        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        assert!(
            labels.contains(&"MAX"),
            "`i32::` completes MAX, got {labels:?}"
        );
        assert!(
            labels.contains(&"MIN"),
            "`i32::` completes MIN, got {labels:?}"
        );
    }
}

#[test]
fn escaped_identifier_completion_replaces_the_full_token() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("escaped_identifier_completion");
            let text = "let e#export = 3\nlet result = e#excess-tail\ni32::e#M\ne#i32.e#M\ne#\nlet after = 0";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&uri, text).await;

            for (token, typed_len, label, occurrence) in [
                ("e#excess", 4, "export", 0),
                ("e#M", 3, "MAX", 0),
                ("e#M", 3, "MAX", 1),
                ("e#", 2, "export", 5),
            ] {
                let start = position_of(text, token, occurrence);
                let mut cursor = start;
                cursor.character += typed_len;
                let mut end = start;
                end.character += token.len() as u32;

                let response = session
                    .completion(&uri, cursor, (token == "e#").then_some("#"))
                    .await
                    .expect("an escaped name completes");
                let CompletionResponse::Array(items) = response else {
                    panic!("expected an item array for {token}");
                };
                let matches: Vec<_> = items.iter().filter(|item| item.label == label).collect();
                assert_eq!(matches.len(), 1, "{token}: {items:?}");
                assert_ne!(matches[0].kind, Some(CompletionItemKind::KEYWORD));
                let Some(CompletionTextEdit::Edit(edit)) = &matches[0].text_edit else {
                    panic!("missing replacement for {token}");
                };
                assert_eq!(edit.range, Range::new(start, end), "{token}");
                assert_eq!(edit.new_text, format!("e#{label}"), "{token}");
                assert_eq!(
                    matches[0].filter_text.as_deref(),
                    Some(edit.new_text.as_str())
                );
            }
        });
}

/// Completing through the current module's namespace exposes symbols owned by that
/// module, but not built-in types injected from core. Keeping a same-prefix user type
/// in the fixture proves the prefix itself is not being rejected.
#[tokio::test(start_paused = true)]
async fn current_module_completion_keeps_local_types_and_hides_injected_core_types() {
    let workspace = TempWorkspace::new("module_scope_completion");
    let text = "nest->\nstruct item { value: i32 }\nmain::i\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    // Cursor directly after the typed prefix so the `::` trigger applies.
    let mut pos = position_of(text, "main::i", 0);
    pos.character += "main::i".len() as u32;

    let response = session
        .completion(&uri, pos, None)
        .await
        .expect("the script section completes");
    let CompletionResponse::Array(items) = response else {
        panic!("the server answers completion with a plain item array");
    };

    let item = items
        .iter()
        .find(|completion| completion.label == "item")
        .unwrap_or_else(|| panic!("`main::i` retains the local type, got {items:?}"));
    assert_eq!(
        item.kind,
        Some(tower_lsp::lsp_types::CompletionItemKind::STRUCT),
        "the local declaration remains a struct completion"
    );
    assert!(
        items.iter().all(|completion| completion.label != "i8"),
        "the core-injected `i8` type is not owned by `main`, got {items:?}"
    );
}

/// An import alias is the module binding visible in the importing document.
/// General completion must use that binding, including its module classification,
/// rather than advertising the dependency's file-derived module name.
#[tokio::test(start_paused = true)]
async fn general_completion_exposes_only_the_import_alias_as_a_module() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("aliased_import_general_completion");
    let dependency_uri = workspace.write("dependency.chrn", "export let ITEM = 1\n");
    let dependency_path = dependency_uri
        .to_file_path()
        .expect("the workspace URI is a file path");
    let text = format!(
        "import \"{}\" as public_api\nlet value = \n",
        dependency_path.display()
    );
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, &text).await;

    let mut position = position_of(&text, "let value = ", 0);
    position.character += "let value = ".len() as u32;
    let response = session
        .completion(&uri, position, None)
        .await
        .expect("general completion returns candidates");
    let CompletionResponse::Array(items) = response else {
        panic!("completion must return an item array");
    };

    let alias = items
        .iter()
        .find(|item| item.label == "public_api::")
        .unwrap_or_else(|| panic!("the visible import alias is completed, got {items:?}"));
    assert_eq!(alias.kind, Some(CompletionItemKind::MODULE));
    assert_eq!(alias.insert_text.as_deref(), Some("public_api::"));
    assert!(
        items.iter().all(|item| item.label != "dependency"),
        "an aliased import must not expose its original module name, got {items:?}"
    );
}

/// The editor already has a separator after the cursor; accepting the module
/// must not add a second one.
#[tokio::test(start_paused = true)]
async fn module_completion_before_existing_separator_does_not_duplicate_it() {
    let workspace = TempWorkspace::new("module_existing_separator");
    let dependency_uri = workspace.write("dependency.chrn", "export let ITEM = 1\n");
    let dependency_path = dependency_uri.to_file_path().unwrap();
    let text = format!(
        "import \"{}\" as public_api\npublic_api::ITEM\n",
        dependency_path.display()
    );
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, &text).await;

    let mut position = position_of(&text, "public_api::ITEM", 0);
    position.character += "public_api".len() as u32;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("general completion returns an item array");
    };
    let item = items
        .iter()
        .find(|item| item.label == "public_api::")
        .unwrap();
    assert_eq!(item.kind, Some(CompletionItemKind::MODULE));
    assert_eq!(
        item.insert_text.as_deref(),
        Some("public_api"),
        "the existing `::` supplies the separator"
    );
}

/// A module can contain a visible module binding with the same name. The
/// completion edit must start at the cursor after `::`, not replace the earlier
/// `evil` segment selected by a client's word matching.
#[tokio::test(start_paused = true)]
async fn same_name_module_completion_appends_after_static_access() {
    let workspace = TempWorkspace::new("same_name_module_completion");
    let text = "let value = (evil::)\n";
    let uri = workspace.uri("evil.chrn");
    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut position = position_of(text, "evil::", 0);
    position.character += "evil::".len() as u32;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("static access completion returns an item array");
    };
    let item = items
        .iter()
        .find(|item| item.label == "evil::")
        .unwrap_or_else(|| panic!("the current module is offered: {items:?}"));
    assert_eq!(item.kind, Some(CompletionItemKind::MODULE));
    assert_eq!(
        item.text_edit,
        Some(CompletionTextEdit::Edit(tower_lsp::lsp_types::TextEdit {
            range: Range::new(position, position),
            new_text: "evil::".into(),
        })),
        "accepting the completion must append `evil::` at the cursor"
    );
    let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
        unreachable!("the completion edit was checked above");
    };
    let offset = crate::text::position_to_offset(text, edit.range.start);
    let mut accepted = text.to_string();
    accepted.insert_str(offset, &edit.new_text);
    assert_eq!(accepted, "let value = (evil::evil::)\n");
}

#[test]
fn config_option_completion_inserts_assignment_syntax() {
    let state = DocumentState::new(
        Arc::new(String::new()),
        Vec::new(),
        Vec::new(),
        Intern::init(),
        chrn_utils::source_utils::source_manager::SourceManager::new(),
        0,
        None,
        0,
    );
    let compiler = ChrnCompiler::init(chrn_utils::arena::Arena::new());
    let candidate = ConfigCompletionCandidate {
        open: 0,
        name_start: 0,
        ty_id: None,
        scope_id: None,
        is_root: false,
        configured_options: Vec::new(),
        configured_members: Vec::new(),
    };
    let items = config_completion_items(&state, &compiler, candidate, "iden", true);
    let [item] = items.as_slice() else {
        panic!("the option prefix resolves to one item: {items:?}");
    };
    assert_eq!(item.label, "idents =");
    assert_eq!(item.kind, Some(CompletionItemKind::PROPERTY));
    assert_eq!(item.insert_text.as_deref(), Some("idents = "));
}

/// A function is completed as a call in a condition. Snippet
/// syntax must never be sent to clients that do not advertise snippet support.
#[tokio::test(start_paused = true)]
async fn condition_function_completion_respects_client_snippet_support() {
    let workspace = TempWorkspace::new("condition_call_completion");
    let text = "nest->\nstruct Record { value: i32 [core::funcs::ran] }\n";
    let uri = workspace.uri("main.chrn");
    let mut position = position_of(text, "ran", 0);
    position.character += 3;

    for (supports_snippets, expected_text, expected_format) in [
        (false, "range()", None),
        (true, "range($0)", Some(InsertTextFormat::SNIPPET)),
    ] {
        let mut session = Session::new_with_snippet_support(supports_snippets).await;
        session.open(&uri, text).await;
        let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
        else {
            panic!("condition completion returns an item array");
        };
        let item = items
            .iter()
            .find(|item| item.label == "range(..)")
            .unwrap_or_else(|| panic!("range is offered in a condition: {items:?}"));
        assert_eq!(item.kind, Some(CompletionItemKind::FUNCTION));
        assert_eq!(item.insert_text.as_deref(), Some(expected_text));
        assert_eq!(item.insert_text_format, expected_format);
    }
}

#[test]
fn condition_function_completion_preserves_existing_arguments_after_trivia() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("condition_completion_existing_arguments");
            let mut session = Session::new_with_snippet_support(true).await;

            for (name, call, replaced) in [
                ("space", "ran (1, 5)", "ran"),
                ("comment", "rang /* bounds */ (1, 5)", "rang"),
            ] {
                let text = format!("nest->\nstruct Record {{ value: i32 [core::funcs::{call}] }}\n");
                let uri = workspace.uri(&format!("{name}.chrn"));
                session.open(&uri, &text).await;
                let start = position_of(&text, replaced, 0);
                let mut position = start;
                position.character += "ran".len() as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{call}: completion returns an item array");
                };
                let item = items
                    .iter()
                    .find(|item| item.label == "range(..)")
                    .unwrap_or_else(|| panic!("{call}: range is offered: {items:?}"));
                assert_eq!(item.insert_text_format, None, "{call}");
                let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                    panic!("{call}: expected an edit for the function name");
                };
                let mut end = start;
                end.character += replaced.len() as u32;
                assert_eq!(edit.range, Range::new(start, end), "{call}");
                assert_eq!(edit.new_text, "range", "{call}");
            }
        });
}

#[test]
fn keyword_completion_offers_all_keywords_in_each_section() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("section_keywords");
            let mut session = Session::new().await;
            let all_keywords = &["alias", "as", "bind", "change", "complex->", "enum", "export", "for", "front->", "import", "in", "let", "nest->", "override", "struct", "virtual"][..];
            for (name, marked, expected) in [
                ("neutral", "~\n", all_keywords),
                ("front", "front->\n~\n", all_keywords),
                ("nest", "nest->\n~\n", all_keywords),
                ("complex", "complex->\n~\n", all_keywords),
                ("later_sections", "~\nfront->\nnest->\ncomplex->\n", all_keywords),
                ("reordered", "complex->\nfront->\n~\nnest->\n", all_keywords),
                ("embedded", "header: data\n@def\nlet text = \"complex->\"\n// nest->\nfront->\n~\n@end\nserialized: data\n", all_keywords),
                ("current_marker", "ne~st->\n", &["nest->"][..]),
                ("partial_declaration", "nest->\nst~", &["struct"][..]),
            ] {
                let position = position_of(marked, "~", 0);
                let text = marked.replace('~', "");
                let uri = workspace.uri(&format!("{name}.chrn"));
                session.open(&uri, &text).await;
                assert_eq!(session.backend().docs.read().get(uri.as_str()).unwrap().as_str(), text);
                let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await else {
                    panic!("{name}: expected completion array");
                };
                let mut keywords: Vec<_> = items.iter().filter(|item| item.kind == Some(CompletionItemKind::KEYWORD)).map(|item| item.label.as_str()).collect();
                keywords.sort_unstable();
                assert_eq!(keywords, expected, "{name}: keyword suggestions depend only on the prefix");
                if !matches!(name, "current_marker" | "partial_declaration") {
                    for name in ["i32", "true"] {
                        assert!(items.iter().any(|item| item.label == name), "{name}: completion preserves non-keyword suggestions");
                    }
                }
            }
        });
}

#[test]
fn keyword_completion_separates_words_without_changing_markers_or_snippets() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("keyword_spaces");
            for supports_snippets in [false, true] {
                let mut session = Session::new_with_snippet_support(supports_snippets).await;
                let uri = workspace.uri("main.chrn");
                let text = "let value = 1\n";
                session.open(&uri, text).await;
                let mut position = position_of(text, "let value", 0);
                position.line += 1;
                position.character = 0;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("keywords complete at EOF");
                };
                let eof_as = items.iter().find(|item| item.label == "as").unwrap();
                assert_eq!(eof_as.insert_text.as_deref(), Some("as "));
                let Some(CompletionTextEdit::Edit(edit)) = &eof_as.text_edit else {
                    panic!("EOF completion replaces the empty word");
                };
                assert_eq!(edit.range, Range::new(position, position));
                assert_eq!(edit.new_text, "as ");
                for (section, names) in [
                    (
                        "",
                        &["as", "export", "virtual", "bind", "import", "alias", "let"][..],
                    ),
                    ("nest->\n", &["export", "struct", "enum"][..]),
                    ("complex->\n", &["override", "for"][..]),
                ] {
                    let text = format!("{section}\n");
                    session.change_full(&uri, &text).await;
                    let position = position_of(
                        &text,
                        "\n",
                        section.bytes().filter(|byte| *byte == b'\n').count(),
                    );
                    let Some(CompletionResponse::Array(items)) =
                        session.completion(&uri, position, None).await
                    else {
                        panic!("{section:?}: keywords complete at the line end");
                    };
                    for name in names {
                        // Existing declaration tests cover snippet text and tab stops.
                        if supports_snippets && !["as", "export", "virtual"].contains(name) {
                            continue;
                        }
                        let item = items.iter().find(|item| item.label == *name).unwrap();
                        assert_eq!(item.kind, Some(CompletionItemKind::KEYWORD), "{name}");
                        assert_eq!(
                            item.insert_text.as_deref(),
                            Some(format!("{name} ").as_str()),
                            "{name}"
                        );
                        assert_eq!(item.insert_text_format, None, "{name}");
                        let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                            panic!("{name}: explicit keyword replacement required");
                        };
                        assert_eq!(edit.range, Range::new(position, position), "{name}");
                        assert_eq!(edit.new_text, format!("{name} "), "{name}");
                    }
                }
                session.change_full(&uri, "\n").await;
                let position = position_of("\n", "\n", 0);
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("neutral completion returns the ordinary symbols and markers");
                };
                for name in ["front->", "nest->", "complex->", "true", "false", "i32"] {
                    let item = items.iter().find(|item| item.label == name).unwrap();
                    assert_eq!(item.insert_text, None, "{name}: retain default insertion");
                    assert_eq!(item.text_edit, None, "{name}: do not add a space");
                }
                for (marked, expected) in [
                    ("a~", Some("as ")),
                    ("a~s\n", Some("as ")),
                    ("as~ ", None),
                    ("as~\tname", None),
                ] {
                    let position = position_of(marked, "~", 0);
                    let text = marked.replace('~', "");
                    session.change_full(&uri, &text).await;
                    assert_eq!(
                        session
                            .backend()
                            .docs
                            .read()
                            .get(uri.as_str())
                            .unwrap()
                            .as_str(),
                        text
                    );
                    let Some(CompletionResponse::Array(items)) =
                        session.completion(&uri, position, None).await
                    else {
                        panic!("{marked:?}: keyword prefix completes");
                    };
                    let item = items.iter().find(|item| item.label == "as").unwrap();
                    assert_eq!(item.insert_text.as_deref(), expected, "{marked:?}");
                    assert_eq!(item.insert_text_format, None, "{marked:?}");
                    if let Some(expected) = expected {
                        let start = position_of(&text, "a", 0);
                        let mut end = start;
                        end.character += text.trim_end().len() as u32;
                        let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                            panic!("{marked:?}: replace the complete word");
                        };
                        assert_eq!(edit.range, Range::new(start, end), "{marked:?}");
                        assert_eq!(edit.new_text, expected, "{marked:?}");
                    } else {
                        assert_eq!(
                            item.text_edit, None,
                            "{marked:?}: preserve existing whitespace"
                        );
                    }
                }
            }
        });
}

#[test]
fn declaration_completion_inserts_tab_stops_only_for_snippet_clients() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("declaration_snippets");
            for supports_snippets in [false, true] {
                let mut session = Session::new_with_snippet_support(supports_snippets).await;
                for (section, name, prefix, snippet) in [
                    ("complex->\n", "for", "fo", "for $1 {\n\t$0\n}"),
                    ("nest->\n", "struct", "str", "struct $1 {\n\t$0\n}"),
                    ("nest->\n", "enum", "en", "enum $1 {\n\t$0\n}"),
                    ("complex->\n", "override", "over", "override $1 {\n\t$0\n}"),
                    ("", "let", "le", "let $1 = $0"),
                    ("", "alias", "ali", "alias $1($2) = [$0]"),
                    ("", "import", "imp", "import \"$0\""),
                    ("", "bind", "bi", "bind \"$0\""),
                ] {
                    for (typed, cursor) in [
                        (prefix, prefix.len()),
                        (name, name.len()),
                        (name, prefix.len()),
                    ] {
                        let text = format!("{section}{typed} \t\r\n");
                        let uri = workspace.uri(&format!("main_{typed}_{cursor}.chrn"));
                        session.open(&uri, &text).await;
                        assert_eq!(
                            session.backend().docs.read().get(uri.as_str()).unwrap().as_str(),
                            text
                        );
                        let start = position_of(&text, typed, 0);
                        let mut position = start;
                        position.character += cursor as u32;
                        let Some(CompletionResponse::Array(items)) =
                            session.completion(&uri, position, None).await
                        else {
                            panic!("{typed}: expected completion array");
                        };
                        let matching: Vec<_> = items.iter().filter(|item| item.label == name).collect();
                        let [item] = matching.as_slice() else {
                            panic!("{typed}: expected one {name} completion, got {items:?}");
                        };
                        assert_eq!(item.kind, Some(CompletionItemKind::KEYWORD), "{typed}");
                        assert_eq!(
                            item.insert_text.as_deref(),
                            supports_snippets.then_some(snippet),
                            "{typed}: snippet support = {supports_snippets}"
                        );
                        assert_eq!(
                            item.insert_text_format,
                            supports_snippets.then_some(InsertTextFormat::SNIPPET),
                            "{typed}: snippet support = {supports_snippets}"
                        );
                        if supports_snippets {
                            let mut end = start;
                            end.character += typed.len() as u32;
                            let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                                panic!("{typed}: replace the complete keyword, including text after the cursor");
                            };
                            assert_eq!(edit.range, Range::new(start, end), "{typed}: cursor {cursor}");
                            assert_eq!(edit.new_text, snippet, "{typed}: cursor {cursor}");
                        }
                    }
                }
            }
        });
}

#[test]
fn declaration_completion_preserves_existing_contents_after_the_keyword() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("existing_declaration_completion");
            let mut session = Session::new_with_snippet_support(true).await;
            for (section, name, contents) in [
                ("complex->\n", "for", " Person {}"),
                ("nest->\n", "struct", " Person {}"),
                ("nest->\n", "enum", " Status {}"),
                ("complex->\n", "override", " JAVA {}"),
                ("", "let", " value = 3"),
                ("", "alias", " // existing declaration comment"),
                ("", "import", " virtual \"definitions\""),
                ("", "bind", " virtual \"payload\""),
            ] {
                let text = format!("{section}{name}{contents}\n");
                let uri = workspace.uri(&format!("main_{name}.chrn"));
                session.open(&uri, &text).await;
                let mut position = position_of(&text, name, 0);
                position.character += name.len() as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{name}: expected completion array");
                };
                let item = items
                    .iter()
                    .find(|item| item.label == name)
                    .unwrap_or_else(|| panic!("{name}: keyword remains available: {items:?}"));
                assert_eq!(item.insert_text, None, "{name}: preserve {contents:?}");
                assert_eq!(
                    item.insert_text_format, None,
                    "{name}: preserve {contents:?}"
                );
            }
        });
}

/// Container completions expose their type arguments and insert empty slots.
/// Map has separate key and value tab stops; plain clients receive no snippet syntax.
#[tokio::test(start_paused = true)]
async fn container_completion_inserts_type_arguments_for_prefixes_and_exact_names() {
    let workspace = TempWorkspace::new("container_type_completion");
    for supports_snippets in [false, true] {
        let mut session = Session::new_with_snippet_support(supports_snippets).await;
        for (name, prefix, label, snippet, plain) in [
            ("List", "Lis", "List<..>", "List<$0>", "List<>"),
            ("Set", "Se", "Set<..>", "Set<$0>", "Set<>"),
            ("Tuple", "Tup", "Tuple<..>", "Tuple<$0>", "Tuple<>"),
            ("Map", "Ma", "Map<.., ..>", "Map<$1, $2>$0", "Map<, >"),
        ] {
            for typed in [prefix, name] {
                let text = format!("nest->\nstruct Record {{ value: {typed} }}\n");
                let uri = workspace.uri(&format!("main_{typed}.chrn"));
                session.open(&uri, &text).await;
                assert_eq!(
                    session
                        .backend()
                        .docs
                        .read()
                        .get(uri.as_str())
                        .unwrap()
                        .as_str(),
                    text
                );
                let start = position_of(&text, typed, 0);
                let mut position = start;
                position.character += typed.len() as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{typed}: type completion returns an item array");
                };
                let matching: Vec<_> = items
                    .iter()
                    .filter(|item| item.label.starts_with(name))
                    .collect();
                let [item] = matching.as_slice() else {
                    panic!("{typed}: expected one {name} completion, got {items:?}");
                };
                let expected_text = if supports_snippets { snippet } else { plain };
                assert_eq!(
                    item.label, label,
                    "{typed}: display the type argument shape"
                );
                assert_eq!(item.kind, Some(CompletionItemKind::STRUCT));
                assert_eq!(item.filter_text.as_deref(), Some(name));
                assert_eq!(item.insert_text.as_deref(), Some(expected_text));
                assert_eq!(
                    item.insert_text_format,
                    supports_snippets.then_some(InsertTextFormat::SNIPPET)
                );
                if let Some(edit) = &item.text_edit {
                    let expected_range = Range::new(start, position);
                    match edit {
                        CompletionTextEdit::Edit(edit) => {
                            assert_eq!(edit.range, expected_range);
                            assert_eq!(edit.new_text, expected_text);
                        }
                        CompletionTextEdit::InsertAndReplace(edit) => {
                            assert_eq!(edit.insert, expected_range);
                            assert_eq!(edit.replace, expected_range);
                            assert_eq!(edit.new_text, expected_text);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn callable_completion_reports_parameter_names_and_return_types() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("callable_completion_details");
            let text = "let magnitude = core::math::ab\n\
                        let logarithm = core::math::il\n\
                        let chosen = core::funcs::ran\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new_with_snippet_support(true).await;
            session.open(&uri, text).await;

            for (typed, label, detail, description, insertion) in [
                (
                    "::ab",
                    "abs(..)",
                    "abs(x: Numeric) -> Numeric",
                    "Returns the absolute value of a number",
                    Some("abs"),
                ),
                (
                    "::il",
                    "ilog(..)",
                    "ilog(base: Integer, x: Integer) -> Integer",
                    "Planned intrinsic for integer logarithms",
                    Some("ilog"),
                ),
                (
                    "::ran",
                    "range(..)",
                    "range(start: Numeric + type of self, end: Numeric + type of self) -> bool",
                    "Planned predicate for checking a value or length against a range; not implemented",
                    Some("range"),
                ),
            ] {
                let mut position = position_of(text, typed, 0);
                position.character += typed.len() as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{typed}: completion returns an item array");
                };
                let item = items
                    .iter()
                    .find(|item| item.label == label)
                    .unwrap_or_else(|| panic!("{typed}: {label} is available: {items:?}"));
                assert_eq!(item.kind, Some(CompletionItemKind::FUNCTION), "{label}");
                assert_eq!(item.detail.as_deref(), Some(detail), "{label}");
                let Some(Documentation::MarkupContent(doc)) = &item.documentation else {
                    panic!("{label}: expected Markdown documentation");
                };
                assert_eq!(doc.value.lines().next(), Some(description), "{label}");
                assert!(!doc.value.contains(detail), "{label}: duplicate signature");
                assert_eq!(item.insert_text.as_deref(), insertion, "{label}");
                assert_eq!(item.insert_text_format, None, "{label}");
            }
        });
}

#[tokio::test(start_paused = true)]
async fn general_completion_uses_visible_symbols_without_raw_token_duplicates() {
    let workspace = TempWorkspace::new("general_visible_symbols");
    let text = "let visible = missing_name\nlet answer = vis\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut position = position_of(text, "vis", 1);
    position.character += 3;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("general completion returns an item array");
    };
    let visible: Vec<_> = items
        .iter()
        .filter(|item| item.label == "visible")
        .collect();
    assert_eq!(
        visible.len(),
        1,
        "the in-scope declaration appears once: {items:?}"
    );
    assert_eq!(visible[0].kind, Some(CompletionItemKind::VARIABLE));

    let mut position = position_of(text, "missing_name", 0);
    position.line += 1;
    position.character = "let answer = ".len() as u32;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("general completion returns an item array");
    };
    assert!(
        items.iter().all(|item| item.label != "missing_name"),
        "an unresolved source token is not a visible symbol: {items:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn neutral_completion_excludes_declared_front_section_symbols() {
    let workspace = TempWorkspace::new("general_scope_filter");
    let text = "let visible = 1\nlet answer = vis\nfront->\nvisible_var: i32\nnest->\nvis\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut position = position_of(text, "vis", 1);
    position.character += 3;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("neutral completion returns an item array");
    };
    let visible: Vec<_> = items
        .iter()
        .filter(|item| item.label == "visible")
        .collect();
    assert_eq!(
        visible.len(),
        1,
        "visible neutral symbol is offered once: {items:?}"
    );
    assert_eq!(visible[0].kind, Some(CompletionItemKind::VARIABLE));
    assert!(
        items.iter().all(|item| item.label != "visible_var"),
        "a front-section declaration is not visible in the neutral section: {items:?}"
    );

    let mut position = position_of(text, "vis", 3);
    position.character += 3;
    let Some(CompletionResponse::Array(items)) = session.completion(&uri, position, None).await
    else {
        panic!("nest completion returns an item array");
    };
    assert!(
        items.iter().any(|item| item.label == "visible_var"),
        "the front-section declaration is registered and visible from nest: {items:?}"
    );
}

/// Override paths use compiler-provided namespace scopes rather than module
/// exports. Completing a partially typed `java::int` must still expose the
/// terminal extern type.
#[tokio::test(start_paused = true)]
async fn static_access_on_an_intrinsic_namespace_offers_extern_types() {
    let workspace = TempWorkspace::new("intrinsic_static_completion");
    let text = "complex->\n    override JAVA {\n        types {\n            change i8 = java::i\n        }\n    }\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut pos = position_of(text, "java::i", 0);
    pos.character += "java::i".len() as u32;

    let response = session
        .completion(&uri, pos, None)
        .await
        .expect("the override path completes");
    let CompletionResponse::Array(items) = response else {
        panic!("the server answers completion with a plain item array");
    };

    let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    let int = items
        .iter()
        .find(|item| item.label == "int")
        .unwrap_or_else(|| panic!("`java::i` completes the extern type `int`, got {labels:?}"));
    assert_eq!(
        int.kind,
        Some(tower_lsp::lsp_types::CompletionItemKind::CLASS)
    );
    assert_eq!(
        int.insert_text, None,
        "extern types remain terminal symbols"
    );
    let Some(CompletionTextEdit::Edit(edit)) = &int.text_edit else {
        panic!("qualified completion replaces the type prefix");
    };
    assert_eq!(edit.new_text, "int");
}

/// A repeated intrinsic segment name such as `types` must be resolved through
/// the preceding root namespace. Looking it up globally can select the sibling
/// platform's `types` scope and return the wrong language namespace.
#[tokio::test(start_paused = true)]
async fn multi_segment_intrinsic_completion_stays_under_its_root_namespace() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("qualified_intrinsic_static_completion");
    let mut session = Session::new().await;

    for (root, expected) in [("JAVA", "java"), ("RUST", "rust")] {
        let qualified = format!("{root}::types::");
        let text = format!(
            "complex->\n    override {root} {{\n        types {{\n            change i8 = {qualified}\n        }}\n    }}\n"
        );
        let uri = workspace.uri(&format!("{}.chrn", root.to_lowercase()));
        session.open(&uri, &text).await;

        let mut pos = position_of(&text, &qualified, 0);
        pos.character += qualified.len() as u32;
        let response = session
            .completion(&uri, pos, None)
            .await
            .unwrap_or_else(|| panic!("`{qualified}` completes"));
        let CompletionResponse::Array(items) = response else {
            panic!("completion must return an item array");
        };

        for item in &items {
            assert_eq!(item.insert_text.as_deref(), Some(expected), "{qualified}");
            let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                panic!("{qualified}: explicit namespace insertion required");
            };
            assert_eq!(edit.range, Range::new(pos, pos), "{qualified}");
            assert_eq!(edit.new_text, expected, "{qualified}");
        }
        let mut actual: Vec<_> = items
            .into_iter()
            .map(|item| (item.label, item.kind))
            .collect();
        actual.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            actual,
            vec![(format!("{expected}::"), Some(CompletionItemKind::MODULE))],
            "`{qualified}` completes only its own language namespace"
        );
    }
}

/// An embedded override introduces its own intrinsic namespace. Completion
/// immediately after its shorthand arrow must offer that namespace's children
/// even when the incomplete document contains an invalid shorthand child after
/// the cursor. Losing the override HIR must not fall back to the enclosing config.
#[tokio::test(start_paused = true)]
async fn embedded_override_arrow_completes_the_intrinsic_namespace() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("embedded_override_arrow_completion");
    let text = "nest->\nstruct Structure { field1: i32, field2: u32 }\ncomplex->\nfor Structure {\n    field1 {\n        override JAVA=>idents { change i32 = rust::char }\n    }\n}\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut position = position_of(text, "override JAVA=>", 0);
    position.character += "override JAVA=>".len() as u32;
    let response = session
        .completion(&uri, position, Some(">"))
        .await
        .expect("the embedded override completes");
    let CompletionResponse::Array(items) = response else {
        panic!("completion must return an item array");
    };
    let mut actual: Vec<_> = items
        .iter()
        .map(|item| (item.label.as_str(), item.kind))
        .collect();
    actual.sort_by_key(|(label, _)| *label);
    assert_eq!(
        actual,
        vec![("types::", Some(CompletionItemKind::MODULE))],
        "`JAVA=>` exposes only its namespace child despite invalid shorthand content"
    );
    {
        let state = session.backend().doc_cache.get(uri.as_str()).unwrap();
        let state = state.read();
        let java_start = text.find("JAVA").unwrap() - state.script_start;
        let java_span = SourceSpan::new(
            SourceRegionId::new(0),
            java_start as u32,
            (java_start + "JAVA".len()) as u32,
        );
        let exact_entities: Vec<_> = state
            .symbol_map
            .iter()
            .filter_map(|(span, entity)| (span == &java_span).then_some(entity))
            .collect();
        assert_eq!(
            exact_entities.len(),
            1,
            "the shorthand override name has one semantic identity, got {exact_entities:?}"
        );
        let entity = exact_entities[0];
        let SemanticEntity::Symbol(sym_id) = entity else {
            panic!("the shorthand override namespace is a symbol, not a config member: {entity:?}");
        };
        assert!(
            matches!(
                state.compiler.as_ref().unwrap().syms[*sym_id].kind,
                compilation::semantic::hir::hir_symbols::SymbolKind::Namespace
            ),
            "the duplicate-span lookup selects the intrinsic namespace symbol"
        );
    }
}

/// Every shorthand arrow follows the namespace selected by the full preceding
/// override path. The second transition must resolve the repeated `types` name
/// under its platform root, not globally or through ordinary config completion.
#[tokio::test(start_paused = true)]
async fn chained_override_arrow_completes_the_next_namespace_segment() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("chained_override_arrow_completion");
    let mut session = Session::new().await;

    for (root, prefix, expected) in [("JAVA", "j", "java"), ("RUST", "r", "rust")] {
        let target = format!("{root}=>types=>{prefix}");
        let text = format!(
            "nest->\nstruct Structure {{ field1: i32 }}\ncomplex->\nfor Structure {{\n    field1 {{\n        override {target}idents {{ change i32 = rust::char }}\n    }}\n}}\n"
        );
        let uri = workspace.uri(&format!("{}.chrn", root.to_lowercase()));
        session.open(&uri, &text).await;

        let mut position = position_of(&text, &target, 0);
        position.character += target.len() as u32;
        let response = session
            .completion(&uri, position, None)
            .await
            .unwrap_or_else(|| panic!("the `{target}` override path completes"));
        let CompletionResponse::Array(items) = response else {
            panic!("completion must return an item array");
        };
        let actual: Vec<_> = items
            .into_iter()
            .map(|item| (item.label, item.kind))
            .collect();
        assert_eq!(
            actual,
            vec![(format!("{expected}::"), Some(CompletionItemKind::MODULE))],
            "`{target}` completes only its platform's child namespace despite invalid remaining shorthand content"
        );
    }
}

/// A braced override is a namespace-backed config root. Prefix completion in
/// its body must expose the same intrinsic child as `override JAVA=>`.
#[tokio::test(start_paused = true)]
async fn braced_override_body_completes_namespace_children() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("braced_override_namespace_completion");
    let text = "nest->\nstruct Structure { field1: i32 }\ncomplex->\nfor Structure {\n    field1 {\n        override JAVA {\n            t\n        }\n    }\n}\n";
    let uri = workspace.uri("main.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let mut position = position_of(text, "            t", 0);
    position.character += "            t".len() as u32;
    let response = session
        .completion(&uri, position, None)
        .await
        .expect("the braced override body completes");
    let CompletionResponse::Array(items) = response else {
        panic!("completion must return an item array");
    };
    for item in &items {
        assert_eq!(item.insert_text.as_deref(), Some("types"));
        let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
            panic!("the intrinsic config child has an explicit prefix replacement");
        };
        let mut start = position;
        start.character -= 1;
        assert_eq!(edit.range, Range::new(start, position));
        assert_eq!(edit.new_text, "types");
    }
    let actual: Vec<_> = items
        .into_iter()
        .map(|item| (item.label, item.kind))
        .collect();
    assert_eq!(
        actual,
        vec![("types::".into(), Some(CompletionItemKind::MODULE))],
        "the `t` prefix selects only JAVA's `types` namespace child"
    );
}

/// `override` selects an intrinsic configuration root rather than an ordinary
/// type-based config target. Completion at that grammar position must expose
/// exactly the compiler's available platform namespaces.
#[tokio::test(start_paused = true)]
async fn override_root_completion_offers_intrinsic_namespaces() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("override_root_completion");
    let mut session = Session::new().await;

    for (name, prefix, expected) in [
        ("empty", "", &["JAVA", "RUST"][..]),
        ("java_prefix", "J", &["JAVA"][..]),
        ("rust_prefix", "RU", &["RUST"][..]),
    ] {
        let target = format!("override {prefix}");
        let text = format!("complex->\n{target}\n");
        let uri = workspace.uri(&format!("{name}.chrn"));
        session.open(&uri, &text).await;

        let mut position = position_of(&text, &target, 0);
        position.character += target.len() as u32;
        let response = session
            .completion(&uri, position, None)
            .await
            .unwrap_or_else(|| panic!("the `{target}` target completes"));
        let CompletionResponse::Array(items) = response else {
            panic!("completion must return an item array");
        };

        for item in &items {
            let name = item.label.strip_suffix("::").unwrap();
            assert_eq!(item.insert_text.as_deref(), Some(name), "{target}");
            let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                panic!("{target}: explicit override target replacement required");
            };
            let mut start = position;
            start.character -= prefix.len() as u32;
            assert_eq!(edit.range, Range::new(start, position), "{target}");
            assert_eq!(edit.new_text, name, "{target}");
        }
        let mut actual: Vec<_> = items
            .into_iter()
            .map(|item| (item.label, item.kind))
            .collect();
        actual.sort_by(|a, b| a.0.cmp(&b.0));
        let expected: Vec<_> = expected
            .iter()
            .map(|label| (format!("{label}::"), Some(CompletionItemKind::MODULE)))
            .collect();
        assert_eq!(
            actual, expected,
            "`{target}` offers only matching intrinsic platform namespaces"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn arrow_config_completion_matches_braces_for_struct_members() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("arrow_config_completion");
    let mut session = Session::new().await;
    let declarations = "nest->\nstruct Inner { available: i32 }\nstruct Outer { inner: Inner, unrelated: i32 }\ncomplex->\n";

    for (name, config, trigger) in [
        ("braces", "for Outer { inner {~\n} }\n", None),
        ("arrow", "for Outer { inner =>~\n} \n", Some(">")),
        (
            "arrow_whitespace",
            "for Outer { inner =>\n    ~\n} \n",
            None,
        ),
    ] {
        let marked = format!("{declarations}{config}");
        let position = position_of(&marked, "~", 0);
        let text = marked.replace('~', "");
        let uri = workspace.uri(&format!("{name}.chrn"));
        let diagnostics = session.open(&uri, &text).await;
        assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
        assert_eq!(
            session
                .backend()
                .docs
                .read()
                .get(uri.as_str())
                .unwrap()
                .as_str(),
            text
        );

        let response = session.completion(&uri, position, trigger).await.unwrap();
        let CompletionResponse::Array(items) = response else {
            panic!("{name}: completion must return an item array");
        };
        let mut actual: Vec<_> = items
            .into_iter()
            .map(|item| (item.label, item.kind))
            .collect();
        actual.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            actual,
            vec![
                ("available".into(), Some(CompletionItemKind::FIELD)),
                ("cases =".into(), Some(CompletionItemKind::PROPERTY)),
                ("default_val =".into(), Some(CompletionItemKind::PROPERTY)),
                ("idents =".into(), Some(CompletionItemKind::PROPERTY)),
                ("serialize_as =".into(), Some(CompletionItemKind::PROPERTY)),
            ],
            "{name}: complete the inner member using its type and the member option schema"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn scalar_arrow_completion_uses_member_options_and_stops_at_parent_close() {
    use tower_lsp::lsp_types::CompletionItemKind;

    let workspace = TempWorkspace::new("scalar_arrow_completion");
    let text =
        "nest->\nstruct Outer { value: i32, sibling: i32 }\ncomplex->\nfor Outer { value =>\n}\n\n";
    let uri = workspace.uri("main.chrn");
    let mut session = Session::new().await;
    let diagnostics = session.open(&uri, text).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        session
            .backend()
            .docs
            .read()
            .get(uri.as_str())
            .unwrap()
            .as_str(),
        text
    );

    let mut position = position_of(text, "value =>", 0);
    position.character += "value =>".len() as u32;
    let response = session.completion(&uri, position, Some(">")).await.unwrap();
    let CompletionResponse::Array(items) = response else {
        panic!("completion must return an item array");
    };
    let mut actual: Vec<_> = items
        .into_iter()
        .map(|item| (item.label, item.kind))
        .collect();
    actual.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        actual,
        vec![
            ("cases =".into(), Some(CompletionItemKind::PROPERTY)),
            ("default_val =".into(), Some(CompletionItemKind::PROPERTY)),
            ("idents =".into(), Some(CompletionItemKind::PROPERTY)),
            ("serialize_as =".into(), Some(CompletionItemKind::PROPERTY)),
        ]
    );

    let mut after_close = position_of(text, "}\n\n", 0);
    after_close.line += 1;
    after_close.character = 0;
    let response = session.completion(&uri, after_close, None).await.unwrap();
    let CompletionResponse::Array(items) = response else {
        panic!("completion must return an item array");
    };
    assert!(items.iter().any(|item| item.label == "for"));
    assert!(items.iter().any(|item| item.label == "let"));
}

#[test]
fn qualified_core_and_user_module_completions_follow_namespace_ownership() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("implicit_namespace_completion");
            let dep_uri = workspace.write("dep.chrn", "nest->\nexport struct item {}\n");
            let text = format!(
                "import \"{}\" as deps\nlet a = core::\nlet b = core::types::\nlet c = deps::i\n",
                dep_uri.to_file_path().unwrap().display()
            );
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&uri, &text).await;
            for (path, required, forbidden) in [
                ("core::", vec!["types::", "funcs::"], vec!["i8", "Numeric"]),
                (
                    "core::types::",
                    vec!["i8", "Numeric"],
                    vec!["types", "funcs"],
                ),
                ("deps::i", vec!["item"], vec!["i8", "i32"]),
            ] {
                let mut position = position_of(&text, path, 0);
                position.character += path.len() as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{path}: expected completion array");
                };
                let labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
                for name in required {
                    assert!(labels.contains(&name), "{path} offers {name}: {items:?}");
                }
                for name in forbidden {
                    assert!(
                        !labels.contains(&name),
                        "{path} must not offer {name}: {items:?}"
                    );
                }
            }
        });
}

#[test]
fn intrinsic_namespace_completion_preserves_existing_separators_without_inserting_them() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("namespace_separators");
            let text = "let a = core::t\nlet b = core::types::i32::MAX\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&uri, text).await;
            for (path, cursor, label, insertion, kind, replaced) in [
                (
                    "core::t",
                    "core::t".len(),
                    "types::",
                    "types",
                    CompletionItemKind::MODULE,
                    "t",
                ),
                (
                    "core::types::i32",
                    "core::types".len(),
                    "types::",
                    "types",
                    CompletionItemKind::MODULE,
                    "types",
                ),
                (
                    "core::types::i32",
                    "core::t".len(),
                    "types::",
                    "types",
                    CompletionItemKind::MODULE,
                    "types",
                ),
                (
                    "core::types::i32",
                    "core::types::i32".len(),
                    "i32",
                    "i32",
                    CompletionItemKind::STRUCT,
                    "i32",
                ),
            ] {
                let path_start = position_of(text, path, 0);
                let mut position = path_start;
                position.character += cursor as u32;
                let Some(CompletionResponse::Array(items)) =
                    session.completion(&uri, position, None).await
                else {
                    panic!("{path} at {cursor}: expected completion array");
                };
                let item = items
                    .iter()
                    .find(|item| item.label == label)
                    .unwrap_or_else(|| panic!("{path} at {cursor}: missing {label}: {items:?}"));
                assert_eq!(item.kind, Some(kind), "{path} at {cursor}");
                let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                    panic!("{path} at {cursor}: explicit prefix replacement required");
                };
                let prefix_len = path.rfind(replaced).unwrap();
                let mut start = path_start;
                start.character += prefix_len as u32;
                let mut end = start;
                end.character += replaced.len() as u32;
                assert_eq!(edit.range, Range::new(start, end), "{path} at {cursor}");
                assert_eq!(edit.new_text, insertion, "{path} at {cursor}");
                assert_eq!(item.insert_text_format, None);
            }
        });
}

#[test]
fn completion_before_unicode_in_a_comment_is_safely_suppressed() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("unicode_comment_completion");
            let text = "// é\nlet value = 1\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            assert!(session.open(&uri, text).await.is_empty());
            let result = session
                .completion(&uri, position_of(text, "é", 0), None)
                .await;
            assert_eq!(result, Some(CompletionResponse::Array(Vec::new())));
        });
}

#[test]
fn declaration_snippets_stop_at_a_carriage_return() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("carriage_return_snippet");
            let text = "le\rlet other = 1\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new_with_snippet_support(true).await;
            session.open(&uri, text).await;
            let position = tower_lsp::lsp_types::Position::new(0, 2);
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, position, None).await
            else {
                panic!("the declaration prefix completes");
            };
            let item = items.iter().find(|item| item.label == "let").unwrap();
            assert_eq!(item.insert_text_format, Some(InsertTextFormat::SNIPPET));
            let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
                panic!("the snippet replaces the declaration prefix");
            };
            assert_eq!(
                edit.range,
                Range::new(tower_lsp::lsp_types::Position::new(0, 0), position)
            );
            assert_eq!(edit.new_text, "let $1 = $0");
        });
}

#[test]
fn completion_uses_the_open_config_at_eof() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("config_completion_at_eof");
            let mut session = Session::new().await;
            let text = "nest->\nstruct Record { field: i32 }\ncomplex->\nfor Record { fie";
            let uri = workspace.uri("main.chrn");
            session.open(&uri, text).await;
            let cursor = crate::text::offset_to_position(text, text.len());
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, cursor, None).await
            else {
                panic!("expected completion items at the open config block");
            };
            assert_eq!(items.len(), 1, "{items:?}");
            assert_eq!(items[0].label, "field");
            assert_eq!(items[0].kind, Some(CompletionItemKind::FIELD));
        });
}

#[test]
fn static_access_completion_uses_the_qualifier_across_trivia() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("static_completion_trivia");
            let mut session = Session::new().await;
            let text = "let value = i32:: /* qualifier */ MA";
            let uri = workspace.uri("main.chrn");
            session.open(&uri, text).await;
            let cursor = crate::text::offset_to_position(text, text.len());
            let Some(CompletionResponse::Array(items)) =
                session.completion(&uri, cursor, None).await
            else {
                panic!("expected qualified completion items");
            };
            assert_eq!(items.len(), 1, "{items:?}");
            assert_eq!(items[0].label, "MAX");
        });
}
