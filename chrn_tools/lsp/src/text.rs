//! # text
//!
//! UTF-8 ↔ LSP UTF-16 position conversion utilities and incremental text-change application.
//!
//! ## UTF-16 encoding requirement
//!
//! The LSP specification requires that line/character positions use **UTF-16 code
//! units** as the character unit.  Chern source files are stored internally as UTF-8,
//! so all functions in this module perform the necessary conversion.
//!
//! Most ASCII `.chrn` files will not contain multi-byte characters, so the conversion
//! overhead is negligible.  Files containing emoji or CJK characters (e.g., in string
//! literals or comments) will diverge from a naïve byte-count approach.
//!
//! ## Word boundary definition
//!
//! The functions [`extract_word_at`] and [`find_word_bounds`] use an extended
//! definition of "word character" that includes `_`, `#`, `@`, `<`, `>`, and `-`
//! in addition to alphanumeric characters.  This matches how the Chern lexer
//! tokenises identifiers and directives such as `@def`, `#warn`, and `front->`.

use chrn_utils::source_utils::source_span::SourceSpan;
use tower_lsp::lsp_types::Position;
use tower_lsp::lsp_types::Range;
use tower_lsp::lsp_types::TextDocumentContentChangeEvent;

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '#' || c == '@' || c == '<' || c == '>' || c == '-'
}

/// Split LSP lines while retaining complete LF, CRLF, or CR terminators.
pub(crate) fn split_lines(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let end = text.find(['\r', '\n']).map_or(text.len(), |index| {
            index
                + if text.as_bytes()[index..].starts_with(b"\r\n") {
                    2
                } else {
                    1
                }
        });
        let (line, remaining) = text.split_at(end);
        text = remaining;
        Some(line)
    })
}

/// Extracts the word that contains position `idx` from `line`.
///
/// Uses the extended word-character set (alphanumeric plus `_#@<>-`).
/// `idx` is a byte index, limited to `line.len()` and rounded down to a UTF-8 boundary.
pub fn extract_word_at(line: &str, idx: usize) -> String {
    let (start, end) = find_word_bounds(line, idx);
    line[start..end].to_string()
}

/// Applies one incremental or full replacement to a document.
pub fn apply_text_change(
    existing: &str,
    change: &TextDocumentContentChangeEvent,
) -> Result<String, String> {
    let Some(range) = change.range else {
        return Ok(change.text.clone());
    };
    let range = edit_byte_range(existing, range)?;
    let mut out = String::with_capacity(existing.len() - range.len() + change.text.len());
    out.push_str(&existing[..range.start]);
    out.push_str(&change.text);
    out.push_str(&existing[range.end..]);
    Ok(out)
}

pub(crate) fn edit_byte_range(text: &str, range: Range) -> Result<std::ops::Range<usize>, String> {
    let start = (range.start.line, range.start.character);
    let end = (range.end.line, range.end.character);
    if start <= end
        && let Some(start) = resolve_position(text, range.start, false)
        && let Some(end) = resolve_position(text, range.end, false)
    {
        return Ok(start..end);
    }
    Err(format!("invalid edit range {range:?}"))
}

/// Converts an LSP position to a byte offset, rounding up within a UTF-16
/// surrogate pair and mapping positions beyond the last line to EOF.
pub fn position_to_offset(text: &str, pos: Position) -> usize {
    resolve_position(text, pos, true).unwrap_or(text.len())
}

fn resolve_position(text: &str, pos: Position, round_surrogate: bool) -> Option<usize> {
    let mut offset = 0;
    for (line, raw) in split_lines(text).enumerate() {
        if line == pos.line as usize {
            let content = line_content(raw);
            let mut column = 0;
            for (byte, c) in content.char_indices() {
                if column == pos.character {
                    return Some(offset + byte);
                }
                column += c.len_utf16() as u32;
                if column > pos.character {
                    return round_surrogate.then_some(offset + byte + c.len_utf8());
                }
            }
            // LSP treats overlong columns as the end of their line.
            return Some(offset + content.len());
        }
        offset += raw.len();
        if line + 1 == pos.line as usize && raw.ends_with(['\r', '\n']) && offset == text.len() {
            return Some(offset);
        }
    }
    (text.is_empty() && pos.line == 0).then_some(0)
}

pub(crate) fn line_content(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// Find the byte bounds (start, end) of the word containing the given byte offset.
/// Offsets past EOF or inside a character are rounded down to a valid boundary.
pub fn find_word_bounds(text: &str, offset: usize) -> (usize, usize) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let mut start = offset;
    while let Some(c) = text[..start].chars().next_back() {
        if !is_word_char(c) {
            break;
        }
        start -= c.len_utf8();
    }
    let mut end = offset;
    for c in text[offset..].chars() {
        if !is_word_char(c) {
            break;
        }
        end += c.len_utf8();
    }
    (start, end)
}

/// Converts a UTF-8 byte offset to an LSP [`Position`] (line, UTF-16 character).
///
/// If `offset` is beyond `text.len()`, it is clamped to the last valid position.
///
/// Used whenever a byte span from the compiler needs to be sent to the editor.
pub fn offset_to_position(text: &str, offset: usize) -> Position {
    PositionCursor::new(text).position_at(offset)
}

/// Converts a run of non-decreasing byte offsets to LSP [`Position`]s in a single
/// pass over the text.
///
/// [`offset_to_position`] restarts from byte 0 on every call, so converting one
/// offset per token — what the semantic-tokens pass does — costs O(n²) in the
/// document length. Callers that visit offsets in non-decreasing order keep a
/// cursor instead and walk the document once.
///
/// Offsets inside a character round up to the end of that character. A backwards
/// query uses a fresh scan without rewinding the cursor.
pub struct PositionCursor<'a> {
    text: &'a str,
    offset: usize,
    line: u32,
    character: u32,
}

impl<'a> PositionCursor<'a> {
    pub fn new(text: &'a str) -> Self {
        PositionCursor {
            text,
            offset: 0,
            line: 0,
            character: 0,
        }
    }

    /// Advances the cursor to `offset` and returns the position there.
    pub fn position_at(&mut self, offset: usize) -> Position {
        let target = self.text.ceil_char_boundary(offset.min(self.text.len()));
        if target < self.offset {
            return Self::new(self.text).position_at(target);
        }

        for (relative_offset, c) in self.text[self.offset..target].char_indices() {
            let absolute_offset = self.offset + relative_offset;
            if c == '\r' && self.text.as_bytes().get(absolute_offset + 1) == Some(&b'\n') {
                continue;
            }
            if c == '\n' || c == '\r' {
                self.line += 1;
                self.character = 0;
            } else {
                self.character += c.len_utf16() as u32;
            }
        }
        self.offset = target;

        Position {
            line: self.line,
            character: self.character,
        }
    }
}

/// Returns the indices of non-redundant ranges from a slice, discarding those that
/// are strictly contained within (or identical to an earlier) range.
///
/// Used by [`references`](crate::references) and [`rename`](crate::rename) to
/// deduplicate symbol occurrences when the same identifier appears in multiple
/// overlapping spans in the `symbol_map`.
///
/// # Definition of redundancy
/// Range `r1` is redundant if there exists another range `r2` such that `r2` is
/// strictly contained within `r1` (or is identical and has a smaller index).
///
/// # Returns
/// A `Vec<usize>` of the indices from `ranges` that are **not** redundant, preserving
/// the original order.
///
/// # Complexity
/// `O(n log n)`. Visiting greater starts and smaller ends first lets the
/// running minimum end detect strict containment. Equal ranges are adjacent.
pub fn deduplicate_range_indices(ranges: &[Range]) -> Vec<usize> {
    let key = |p: Position| (p.line, p.character);
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_unstable_by_key(|&i| {
        let range = ranges[i];
        (std::cmp::Reverse(key(range.start)), key(range.end), i)
    });

    let mut min_end = None;
    order.retain(|&i| {
        let end = key(ranges[i].end);
        if min_end.is_some_and(|previous| previous <= end) {
            return false;
        }
        min_end = Some(end);
        true
    });
    order.sort_unstable();
    order
}

/// Byte-offset → [`Position`] conversion backed by a precomputed line table.
///
/// [`offset_to_position`] rescans the document from byte 0 on every call, so a
/// caller converting many offsets over the same text — diagnostics, references,
/// rename edits — costs `O(offsets × document)`.  Building the table once makes
/// each conversion `O(log lines + line length)` and, unlike [`PositionCursor`],
/// imposes no ordering requirement on the offsets.
pub struct LineIndex<'a> {
    text: &'a str,
    /// Byte offset of the start of each line; always begins with `0`.
    line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(i, b)| {
                    b == b'\n' || (b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n'))
                })
                .map(|(i, _)| i + 1),
        );
        LineIndex { text, line_starts }
    }

    /// Converts an absolute byte offset to an LSP position, clamping past-the-end
    /// offsets and rounding offsets inside a character up to its end — the same
    /// behaviour as [`offset_to_position`].
    pub fn position(&self, offset: usize) -> Position {
        let target = self.text.ceil_char_boundary(offset.min(self.text.len()));

        let line = self.line_starts.partition_point(|&start| start <= target) - 1;
        // A target between CR and LF still denotes the preceding line's end.
        let content = &self.text[self.line_starts[line]..target];
        let character = content
            .strip_suffix('\r')
            .unwrap_or(content)
            .chars()
            .map(|c| c.len_utf16() as u32)
            .sum();

        Position {
            line: line as u32,
            character,
        }
    }
}

/// Converts absolute byte offset pairs into non-redundant ranges in input order.
pub(crate) fn ranges_from_offsets(
    text: &str,
    offsets: impl IntoIterator<Item = (usize, usize)>,
) -> Vec<Range> {
    let lines = LineIndex::new(text);
    let ranges: Vec<_> = offsets
        .into_iter()
        .map(|(start, end)| Range::new(lines.position(start), lines.position(end)))
        .collect();
    deduplicate_range_indices(&ranges)
        .into_iter()
        .map(|i| ranges[i])
        .collect()
}

/// Converts a relative byte offset (within a region's `src_bytes`) to the
/// absolute byte offset in the whole file by adding `script_start`.
///
/// `script_start` is the absolute file byte position where the region's
/// `src_bytes` begins. When the region covers the whole file (no `@def`),
/// `script_start` is 0 and the relative and absolute offsets are equal.
///
/// # Parameters
/// * `rel_offset`  — The byte offset within the region's `src_bytes`.
/// * `script_start` — The absolute file byte offset of the region's start.
///
/// # Returns
/// The absolute byte offset in the whole file.
pub fn rel_to_abs_offset(rel_offset: u32, script_start: usize) -> u32 {
    rel_offset.saturating_add(script_start as u32)
}

/// Converts an absolute byte offset in the whole file to a relative byte
/// offset within the region's `src_bytes` by subtracting `script_start`.
///
/// The result is saturated to 0 when the input is below `script_start` so
/// callers do not need to bounds-check before calling.
///
/// # Parameters
/// * `abs_offset`   — The byte offset in the whole file.
/// * `script_start` — The absolute file byte offset of the region's start.
///
/// # Returns
/// The relative byte offset within the region's `src_bytes`.
pub fn abs_to_rel_offset(abs_offset: u32, script_start: usize) -> u32 {
    abs_offset.saturating_sub(script_start as u32)
}

/// Shifts a [`SourceSpan`] from relative coordinates (within a region's
/// `src_bytes`) to absolute file coordinates by adding `script_start` to both
/// endpoints. The `region_id` is preserved.
///
/// Used everywhere the LSP needs to surface a span that was produced by the
/// compiler/parser/lexer — those are always relative — as an LSP `Position`.
pub fn rel_to_abs_span(span: SourceSpan, script_start: usize) -> SourceSpan {
    SourceSpan::new(
        span.region_id,
        rel_to_abs_offset(span.start, script_start),
        rel_to_abs_offset(span.end, script_start),
    )
}

/// Shifts a [`SourceSpan`] from absolute file coordinates to relative
/// coordinates (within a region's `src_bytes`) by subtracting `script_start`
/// from both endpoints. The `region_id` is preserved.
///
/// Used when the LSP receives a cursor position and needs to look up an
/// entity or token by its byte offset; the byte offset the LSP derives from
/// an LSP `Position` is always absolute in the file.
pub fn abs_to_rel_span(span: SourceSpan, script_start: usize) -> SourceSpan {
    SourceSpan::new(
        span.region_id,
        abs_to_rel_offset(span.start, script_start),
        abs_to_rel_offset(span.end, script_start),
    )
}
