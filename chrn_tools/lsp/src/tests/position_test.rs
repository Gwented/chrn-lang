use crate::text::{LineIndex, PositionCursor, offset_to_position, position_to_offset};
use tower_lsp::lsp_types::Position;

#[test]
fn test_position_to_offset() {
    let text = "abc\ndef\nghi";
    // "abc\n" -> 4 bytes
    // "def\n" -> 4 bytes
    // "ghi"   -> 3 bytes

    assert_eq!(position_to_offset(text, Position::new(0, 0)), 0);
    assert_eq!(position_to_offset(text, Position::new(0, 3)), 3);
    assert_eq!(position_to_offset(text, Position::new(0, 4)), 3); // before \n
    assert_eq!(position_to_offset(text, Position::new(1, 0)), 4);
    assert_eq!(position_to_offset(text, Position::new(2, 2)), 10);
    assert_eq!(position_to_offset(text, Position::new(3, 0)), 11); // past end
}

#[test]
fn test_offset_to_position() {
    let text = "abc\ndef\nghi";

    assert_eq!(offset_to_position(text, 0), Position::new(0, 0));
    assert_eq!(offset_to_position(text, 3), Position::new(0, 3));
    assert_eq!(offset_to_position(text, 4), Position::new(1, 0));
    assert_eq!(offset_to_position(text, 10), Position::new(2, 2));
    assert_eq!(offset_to_position(text, 11), Position::new(2, 3));
}

#[test]
fn test_position_conversion_roundtrip() {
    let text = "hello\nworld\nthis is a test";
    for i in 0..text.len() {
        let pos = offset_to_position(text, i);
        let offset = position_to_offset(text, pos);
        assert_eq!(i, offset, "Roundtrip failed at byte offset {}", i);
    }
}

#[test]
fn test_utf16_positions() {
    // Emoji 🦀 is 4 bytes in UTF-8, but 2 code units in UTF-16 (surrogate pair)
    let text = "🦀abc";
    assert_eq!(text.len(), 7); // 4 (🦀) + 3 (abc)

    // Offset 0 is start
    assert_eq!(offset_to_position(text, 0), Position::new(0, 0));
    // Offset 4 (after 🦀) should be character 2 in UTF-16
    assert_eq!(offset_to_position(text, 4), Position::new(0, 2));

    // Roundtrip for UTF-16
    let pos = Position::new(0, 2);
    assert_eq!(position_to_offset(text, pos), 4);
}

#[test]
fn test_position_to_offset_line_past_end() {
    let text = "abc";
    assert_eq!(
        position_to_offset(text, Position::new(99, 0)),
        text.len(),
        "line past end must return text.len()"
    );
}

#[test]
fn test_position_to_offset_char_past_line_end() {
    let text = "abc\ndef";
    // Line 0 contains "abc". An oversized column stops before the newline.
    assert_eq!(
        position_to_offset(text, Position::new(0, 100)),
        3,
        "character past end of line should clamp to end of line"
    );
}

#[test]
fn position_conversions_recognize_all_lsp_line_endings() {
    let text = "é\r😀\r\nx\ny\r";
    let lines = LineIndex::new(text);
    let mut cursor = PositionCursor::new(text);
    // Interior UTF-8 offsets round forward; the interior of CRLF stays at line end.
    for (offset, expected) in [
        (0, Position::new(0, 0)),
        (1, Position::new(0, 1)),
        (2, Position::new(0, 1)),
        (3, Position::new(1, 0)),
        (4, Position::new(1, 2)),
        (7, Position::new(1, 2)),
        (8, Position::new(1, 2)),
        (9, Position::new(2, 0)),
        (10, Position::new(2, 1)),
        (11, Position::new(3, 0)),
        (12, Position::new(3, 1)),
        (13, Position::new(4, 0)),
        (99, Position::new(4, 0)),
    ] {
        assert_eq!(
            offset_to_position(text, offset),
            expected,
            "scan at {offset}"
        );
        assert_eq!(lines.position(offset), expected, "index at {offset}");
        assert_eq!(cursor.position_at(offset), expected, "cursor at {offset}");
    }
    for (position, expected) in [
        (Position::new(0, u32::MAX), 2),
        (Position::new(1, 0), 3),
        (Position::new(1, 1), 7),
        (Position::new(1, u32::MAX), 7),
        (Position::new(2, 1), 10),
        (Position::new(3, 0), 11),
        (Position::new(4, 0), 13),
    ] {
        assert_eq!(position_to_offset(text, position), expected, "{position:?}");
    }
    assert_eq!(cursor.position_at(8), Position::new(1, 2));
    assert_eq!(cursor.position_at(3), Position::new(1, 0));
}
