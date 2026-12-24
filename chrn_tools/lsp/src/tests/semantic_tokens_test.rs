use crate::backend::SemanticTokenType;
use crate::tests::session::{Session, TempWorkspace};
use tokio::runtime::Builder;
use std::collections::HashSet;
use tower_lsp::lsp_types::SemanticTokensResult;

#[test]
fn test_semantic_token_type_indices_match_legend() {
    assert_eq!(SemanticTokenType::Keyword.as_u32(), 0, "Keyword");
    assert_eq!(SemanticTokenType::String.as_u32(), 1, "String");
    assert_eq!(SemanticTokenType::Number.as_u32(), 2, "Number");
    assert_eq!(SemanticTokenType::Type.as_u32(), 3, "Type");
    assert_eq!(SemanticTokenType::Function.as_u32(), 4, "Function");
    assert_eq!(SemanticTokenType::Macro.as_u32(), 5, "Macro");
    assert_eq!(SemanticTokenType::Operator.as_u32(), 6, "Operator");
    assert_eq!(SemanticTokenType::Variable.as_u32(), 7, "Variable");
    assert_eq!(SemanticTokenType::Property.as_u32(), 8, "Property");
    assert_eq!(SemanticTokenType::Class.as_u32(), 9, "Class");
    assert_eq!(SemanticTokenType::EnumMember.as_u32(), 10, "EnumMember");
    assert_eq!(SemanticTokenType::Regexp.as_u32(), 11, "Regexp");
    assert_eq!(SemanticTokenType::Comment.as_u32(), 12, "Comment");
}

#[test]
fn test_semantic_token_type_indices_are_unique() {
    let variants = [
        SemanticTokenType::Keyword,
        SemanticTokenType::String,
        SemanticTokenType::Number,
        SemanticTokenType::Type,
        SemanticTokenType::Function,
        SemanticTokenType::Macro,
        SemanticTokenType::Operator,
        SemanticTokenType::Variable,
        SemanticTokenType::Property,
        SemanticTokenType::Class,
        SemanticTokenType::EnumMember,
        SemanticTokenType::Regexp,
        SemanticTokenType::Comment,
    ];
    let indices: HashSet<u32> = variants.iter().map(|v| v.as_u32()).collect();
    assert_eq!(
        indices.len(),
        variants.len(),
        "duplicate SemanticTokenType index detected"
    );
}

#[test]
fn self_uses_the_same_semantic_token_type_as_booleans() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("self_semantic_tokens");
            let text = "front->\n    flag: bool [self == true]\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let diagnostics = session.open(&uri, text).await;
            assert!(diagnostics.is_empty(), "{diagnostics:?}");

            let Some(SemanticTokensResult::Tokens(tokens)) = session.semantic_tokens(&uri).await
            else {
                panic!("the document produces full semantic tokens");
            };
            let lines: Vec<_> = text.lines().collect();
            let mut line = 0;
            let mut start = 0;
            let mut classified = Vec::new();
            for token in tokens.data {
                if token.delta_line == 0 {
                    start += token.delta_start;
                } else {
                    line += token.delta_line;
                    start = token.delta_start;
                }
                let name = &lines[line as usize][start as usize..(start + token.length) as usize];
                if matches!(name, "front" | "self" | "true") {
                    classified.push((name, token.token_type));
                }
            }
            assert_eq!(
                classified,
                [
                    ("front", SemanticTokenType::Keyword.as_u32()),
                    ("self", SemanticTokenType::String.as_u32()),
                    ("true", SemanticTokenType::String.as_u32()),
                ]
            );
        });
}

/// Semantic tokens are delta-encoded from the start of the *file*, not the start of the
/// script region, so the first token of an embedded document carries the `@def` line.
///
/// A missing `script_start` addition would collapse every token onto the data header.
#[tokio::test(start_paused = true)]
async fn test_semantic_tokens_are_emitted_in_absolute_positions() {
    let workspace = TempWorkspace::new("absolute_semantic_tokens");
    let text = "// data header\n@def\nlet value = 3\n@end\ntrailing: data\n";
    let uri = workspace.uri("embedded.chrn");

    let mut session = Session::new().await;
    session.open(&uri, text).await;

    let result = session
        .semantic_tokens(&uri)
        .await
        .expect("the document produces semantic tokens");
    let SemanticTokensResult::Tokens(tokens) = result else {
        panic!("the server advertises full-document tokens only");
    };

    let [directive, keyword, ..] = tokens.data.as_slice() else {
        panic!(
            "the fixture produces at least two tokens, got {:?}",
            tokens.data
        );
    };

    assert_eq!(
        (
            directive.delta_line,
            directive.delta_start,
            directive.length
        ),
        (1, 0, 4),
        "the first token is `@def` on the second line of the file"
    );
    assert_eq!(
        directive.token_type,
        SemanticTokenType::Macro.as_u32(),
        "`@def` is a macro token"
    );
    assert_eq!(
        (keyword.delta_line, keyword.delta_start, keyword.length),
        (1, 0, 3),
        "`let` follows one line below, at the start of the line"
    );
    assert_eq!(
        keyword.token_type,
        SemanticTokenType::Keyword.as_u32(),
        "`let` is a keyword token"
    );
}

/// Namespace-only symbols share module highlighting; types with associated
/// namespaces and terminal extern types retain type highlighting.
#[test]
fn namespace_symbols_use_module_semantic_tokens() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("namespace_semantic_tokens");
            let text = "let value = core::types::i32::MAX\ncomplex->\noverride JAVA {\n    types { change i32 = java::int }\n}\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            session.open(&uri, text).await;
            let Some(SemanticTokensResult::Tokens(tokens)) = session.semantic_tokens(&uri).await else {
                panic!("the document produces full semantic tokens");
            };
            let mut line = 0;
            let mut start = 0;
            let mut classified = Vec::new();
            let lines: Vec<_> = text.lines().collect();
            for token in tokens.data {
                if token.delta_line == 0 {
                    start += token.delta_start;
                } else {
                    line += token.delta_line;
                    start = token.delta_start;
                }
                let name = &lines[line as usize][start as usize..(start + token.length) as usize];
                if (line == 0 && matches!(name, "core" | "types" | "i32"))
                    || matches!(name, "JAVA" | "java" | "int")
                    || (line == 3 && matches!(name, "i32" | "types"))
                {
                    classified.push((name, token.token_type));
                }
            }
            assert_eq!(classified, vec![
                ("core", SemanticTokenType::Keyword.as_u32()),
                ("types", SemanticTokenType::Keyword.as_u32()),
                ("i32", SemanticTokenType::Type.as_u32()),
                ("JAVA", SemanticTokenType::Keyword.as_u32()),
                ("types", SemanticTokenType::Keyword.as_u32()),
                ("i32", SemanticTokenType::Type.as_u32()),
                ("java", SemanticTokenType::Keyword.as_u32()),
                ("int", SemanticTokenType::Type.as_u32()),
            ]);
        });
}

#[test]
fn semantic_token_lengths_use_utf16_units() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("unicode_semantic_lengths");
            let text = "let value = \"é😀\"\n// é😀\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            assert!(session.open(&uri, text).await.is_empty());
            let Some(SemanticTokensResult::Tokens(tokens)) = session.semantic_tokens(&uri).await
            else {
                panic!("the document produces semantic tokens");
            };
            let mut line = 0;
            let mut character = 0;
            let mut actual = Vec::new();
            for token in tokens.data {
                if token.delta_line == 0 {
                    character += token.delta_start;
                } else {
                    line += token.delta_line;
                    character = token.delta_start;
                }
                if token.token_type == SemanticTokenType::String.as_u32()
                    || token.token_type == SemanticTokenType::Comment.as_u32()
                {
                    actual.push((line, character, token.length, token.token_type));
                }
            }
            assert_eq!(
                actual,
                vec![
                    (0, 12, 5, SemanticTokenType::String.as_u32()),
                    (1, 0, 6, SemanticTokenType::Comment.as_u32()),
                ]
            );
        });
}

#[test]
fn multiline_comment_tokens_are_split_for_clients_without_multiline_support() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("multiline_semantic_tokens");
            let text = "/* first\n\nlast */\nlet value = 1\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            assert!(session.open(&uri, text).await.is_empty());
            let Some(SemanticTokensResult::Tokens(tokens)) = session.semantic_tokens(&uri).await
            else {
                panic!("the document produces semantic tokens");
            };
            let mut line = 0;
            let mut character = 0;
            let mut actual = Vec::new();
            for token in tokens.data {
                if token.delta_line == 0 {
                    character += token.delta_start;
                } else {
                    line += token.delta_line;
                    character = token.delta_start;
                }
                if token.token_type == SemanticTokenType::Comment.as_u32() {
                    actual.push((line, character, token.length));
                }
            }
            assert_eq!(
                actual,
                vec![(0, 0, 8), (2, 0, 7)],
                "a client without multilineTokenSupport receives one token per nonempty line"
            );
        });
}

#[test]
fn semantic_tokens_split_mixed_line_endings_and_count_utf16() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("mixed_ending_tokens");
            let text = "/* é\r😀\r\nlast */\nlet value = 1\n";
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            assert!(session.open(&uri, text).await.is_empty());
            let Some(SemanticTokensResult::Tokens(tokens)) = session.semantic_tokens(&uri).await
            else {
                panic!("the document produces semantic tokens");
            };
            let mut line = 0;
            let mut character = 0;
            let mut actual = Vec::new();
            for token in tokens.data {
                if token.delta_line == 0 {
                    character += token.delta_start;
                } else {
                    line += token.delta_line;
                    character = token.delta_start;
                }
                if token.token_type == SemanticTokenType::Comment.as_u32()
                    || token.token_type == SemanticTokenType::Keyword.as_u32()
                {
                    actual.push((line, character, token.length, token.token_type));
                }
            }
            assert_eq!(
                actual,
                vec![
                    (0, 0, 4, SemanticTokenType::Comment.as_u32()),
                    (1, 0, 2, SemanticTokenType::Comment.as_u32()),
                    (2, 0, 7, SemanticTokenType::Comment.as_u32()),
                    (3, 0, 3, SemanticTokenType::Keyword.as_u32()),
                ]
            );
        });
}
