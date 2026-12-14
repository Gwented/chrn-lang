use std::fmt::Display;

#[cfg(test)]
mod tests;

// Should the trail stop at the limit? WHO CARES JUST PATCH IT. Ok :(
/// Formats items into a dynamic list for instances like "a, b, c, d" or "a + b + c, ..."
///
/// `dot_trail_limit` is the limit before "..." is used to end the listing. If it's not met then no
/// trailing will be done. When set to `None` it keeps going until it reaches the length of `items`.
/// Using `1` corresponds to only showing 1 element, meaning stopping at index 0 as "a, ..."
/// If `dot_trail_limit` is greater than the length it will just stop at the length.
///
/// NOTE: A single space is the default separator
pub fn fmt_list<T: Display>(
    items: &[T],
    sep: Option<&str>,
    // Should this even be `Option`? The item's length HAS to be the limit no matter what so
    dot_trail_limit: Option<usize>,
) -> String {
    let sep = sep.unwrap_or(" ");
    let limit = dot_trail_limit.unwrap_or(items.len());
    let loop_limit = limit.min(items.len());

    let sep_cap = sep.len() * loop_limit;
    let mut s = String::with_capacity(sep_cap);

    for i in 0..loop_limit {
        let item = &items[i];
        if i + 1 == loop_limit {
            s.push_str(&item.to_string());
            break;
        }

        s.push_str(&item.to_string());
        s.push_str(sep);
    }

    if items.len() > limit {
        if limit > 0 {
            s.push_str(sep);
        }
        s.push_str("...");
    }
    s
}
