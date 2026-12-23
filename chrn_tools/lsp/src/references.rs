//! # references
//!
//! Computes "find all references" results for a symbol under the cursor.
//!
//! The single public entry point is [`compute_references`], called from
//! [`crate::backend::Backend::references`].
//!
//! ## Search strategy
//!
//! * **Local bindings** (alias type parameters etc.) are searched only within the
//!   current file, keying on the declaration span and owning symbol ID.
//! * **All other symbols** (types, variables, module members) are searched across
//!   every document currently held in the [`DocumentCache`](crate::state::DocumentCache),
//!   matching by `(definition_path, definition_span)`.
//!
//! After collecting all candidate [`Location`] values, overlapping/redundant ranges
//! within each file are removed with [`crate::text::deduplicate_range_indices`].

use crate::state::STATE_LOCK_TIMEOUT;
use crate::state::{DocumentCache, DocumentState, SemanticEntity};
use crate::text::{position_to_offset, ranges_from_offsets, rel_to_abs_offset};
use chrn_utils::id_types::SymbolId;
use chrn_utils::source_utils::source_span::SourceSpan;
use tower_lsp::lsp_types::{
    DocumentHighlight, DocumentHighlightKind, Location, Position, Range, Url,
};

/// Highlight occurrences of the selected semantic entity in this document only.
pub(crate) fn compute_document_highlights(
    position: Position,
    state: &DocumentState,
) -> Option<Vec<DocumentHighlight>> {
    let offset = position_to_offset(&state.text, position);
    if offset < state.script_start || state.offset_in_comment(offset) {
        return None;
    }
    let entity = state.get_entity_at_offset(offset)?;
    let definition = state.definition_site(entity);
    let offsets = state
        .symbol_map
        .iter()
        .filter(|(_, candidate)| {
            candidate == entity
                || definition.is_some_and(|site| state.definition_site(candidate) == Some(site))
        })
        .map(|(span, _)| {
            (
                rel_to_abs_offset(span.start, state.script_start) as usize,
                rel_to_abs_offset(span.end, state.script_start) as usize,
            )
        });
    let highlights: Vec<_> = ranges_from_offsets(&state.text, offsets)
        .into_iter()
        .map(|range| DocumentHighlight {
            range,
            kind: Some(DocumentHighlightKind::TEXT),
        })
        .collect();
    (!highlights.is_empty()).then_some(highlights)
}

/// Finds occurrences of a local binding within its declaring document.
fn collect_local_occurrences(
    state: &DocumentState,
    def_span: SourceSpan,
    def_owner_sym_id: Option<SymbolId>,
    include_declaration: bool,
) -> Vec<Range> {
    let offsets = state
        .symbol_map
        .iter()
        .filter(|(span, entity)| {
            matches!(
                entity,
                SemanticEntity::Local { decl_span, owner_sym_id, .. }
                    if *decl_span == def_span && *owner_sym_id == def_owner_sym_id
            ) && (include_declaration || *span != def_span)
        })
        .map(|(span, _)| {
            (
                rel_to_abs_offset(span.start, state.script_start) as usize,
                rel_to_abs_offset(span.end, state.script_start) as usize,
            )
        });
    ranges_from_offsets(&state.text, offsets)
}

/// Resolve local or cross-document occurrences once for references and rename.
/// Release the current state guard before the cross-document search, which
/// acquires it again.
pub(crate) fn find_occurrence_ranges(
    uri: &Url,
    position: Position,
    doc_cache: &DocumentCache,
    include_declaration: bool,
) -> Option<Vec<(Url, Vec<Range>)>> {
    let uri_str = uri.to_string();
    let state_arc = doc_cache.get(&uri_str)?;

    // The local search reads `state`; the cross-module search re-reads every
    // cached document, *including this one*.  `parking_lot`'s `RwLock` is not
    // reentrant, so holding this guard across `find_matching_entities` deadlocks
    // as soon as a writer (an analysis task) is queued between the two reads.
    // Resolve the definition key under the guard, then drop it before searching.
    let (def_path, def_span, def_owner_sym_id) = {
        let state = state_arc.try_read_for(STATE_LOCK_TIMEOUT)?;

        let byte_offset = position_to_offset(&state.text, position);
        if state.offset_in_comment(byte_offset) {
            return None;
        }

        let entity = state.get_entity_at_offset(byte_offset)?;

        // Module entities are not handled by these searches.
        if matches!(entity, SemanticEntity::Module(_)) {
            return None;
        }

        let (def_path, def_span, def_owner_sym_id) = state.definition_site(entity)?;
        if matches!(entity, SemanticEntity::Local { .. }) {
            let ranges =
                collect_local_occurrences(&state, def_span, def_owner_sym_id, include_declaration);
            return Some(vec![(uri.clone(), ranges)]);
        }
        (def_path.to_path_buf(), def_span, def_owner_sym_id)
    };

    let definition_uri = Url::from_file_path(&def_path).ok();
    let ranges =
        DocumentState::find_matching_entities(doc_cache, &def_path, def_span, def_owner_sym_id)
            .into_iter()
            .filter_map(|file| {
                let uri = Url::parse(&file.uri).ok()?;
                let omit_declaration =
                    !include_declaration && definition_uri.as_ref() == Some(&uri);
                let offsets = file.spans.iter().filter_map(|span| {
                    if omit_declaration && span.start == def_span.start && span.end == def_span.end
                    {
                        return None;
                    }
                    Some((
                        rel_to_abs_offset(span.start, file.script_start) as usize,
                        rel_to_abs_offset(span.end, file.script_start) as usize,
                    ))
                });
                let ranges = ranges_from_offsets(&file.text, offsets);
                (!ranges.is_empty()).then_some((uri, ranges))
            })
            .collect();

    Some(ranges)
}

/// Computes the list of locations where the symbol at `position` is referenced.
pub fn compute_references(
    uri: &Url,
    position: Position,
    doc_cache: &DocumentCache,
    include_declaration: bool,
) -> Option<Vec<Location>> {
    let locations: Vec<_> = find_occurrence_ranges(uri, position, doc_cache, include_declaration)?
        .into_iter()
        .flat_map(|(uri, ranges)| {
            ranges.into_iter().map(move |range| Location {
                uri: uri.clone(),
                range,
            })
        })
        .collect();
    (!locations.is_empty()).then_some(locations)
}
