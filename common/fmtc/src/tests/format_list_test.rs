use crate::fmt_list;

#[test]
fn formats_items_and_marks_omissions() {
    let items = [1, 2, 3];
    for (items, separator, limit, expected) in [
        (&items[..], None, None, "1 2 3"),
        (&items[..], Some(", "), None, "1, 2, 3"),
        (&items[..], Some(" + "), Some(2), "1 + 2 + ..."),
        (&items[..], None, Some(2), "1 2 ..."),
        (&items[..], Some(""), Some(3), "123"),
        (&items[..], None, Some(4), "1 2 3"),
        (&items[..], None, Some(0), "..."),
        (&items[..0], None, Some(0), ""),
    ] {
        let actual = fmt_list(items, separator, limit);
        assert_eq!(actual, expected, "{items:?}, {separator:?}, {limit:?}");
    }
}
