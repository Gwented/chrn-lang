//! Produces workspace edits for renames across analyzed documents.

use crate::references::find_occurrence_ranges;
use crate::state::DocumentCache;
use chrn_utils::{
    id_types::{SourceId, SourceRegionId},
    intern::Intern,
};
use compilation::{
    ESCAPE_PREFIX,
    chrn_config::ChrnConfig,
    lexer::{Lexer, token::Token},
};
use std::collections::HashMap;
use tower_lsp::lsp_types::{Position, TextEdit, Url, WorkspaceEdit};

/// Computes the workspace edits required to rename the symbol at `position`.
/// Module renames are unsupported because they imply a filesystem rename.
pub fn compute_rename(
    uri: &Url,
    position: Position,
    new_name: String,
    doc_cache: &DocumentCache,
) -> Option<WorkspaceEdit> {
    if !is_identifier(&new_name) {
        return None;
    }

    let changes: HashMap<_, _> = find_occurrence_ranges(uri, position, doc_cache, true)?
        .into_iter()
        .filter_map(|(uri, ranges)| {
            let edits: Vec<_> = ranges
                .into_iter()
                .map(|range| TextEdit::new(range, new_name.clone()))
                .collect();
            (!edits.is_empty()).then_some((uri, edits))
        })
        .collect();

    (!changes.is_empty()).then_some(WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    })
}

fn is_identifier(name: &str) -> bool {
    let unescaped = name.strip_prefix(ESCAPE_PREFIX);
    let body = unescaped.unwrap_or(name);
    // Keep arbitrary replacement text out of lexer paths for literals and
    // punctuation. The lexer still decides whether the spelling is an identifier.
    if body.is_empty()
        || !body.chars().all(|c| c.is_alphanumeric() || c == '_')
        || (unescaped.is_none() && body.as_bytes()[0].is_ascii_digit())
    {
        return false;
    }

    let mut config = ChrnConfig::default();
    let mut interner = Intern::init();
    let tokens = Lexer::new(
        SourceRegionId::new(0),
        SourceId::new(0),
        name.as_bytes(),
        0,
        &mut config,
    )
    .tokenize(&mut interner)
    .toks;
    matches!(&tokens[..], [ident, eof]
        if matches!(ident.tok, Token::Id(_))
            && ident.span.start == 0
            && ident.span.end as usize == name.len()
            && eof.tok == Token::EOF)
}
