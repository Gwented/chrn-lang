// Should maybe not be specifically inside source_utils
use std::ops::{Range, RangeInclusive};
//WARN: CHANGED FOR EXCLUSIVE END

use crate::{
    id_types::SourceRegionId,
    utils::containers::{SpannedContainer, SpannedContainerRef},
};

// Could this be u32?
/// Span structure used for source mapping
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
// Should this type enforce exclusive by using RangeExclusive<u32>?
pub struct SourceSpan {
    pub region_id: SourceRegionId,
    pub start: u32,
    pub end: u32,
}

impl SourceSpan {
    pub const fn empty(region_id: SourceRegionId) -> Self {
        Self::new(region_id, 0, 0)
    }

    pub const fn new(region_id: SourceRegionId, start: u32, end: u32) -> Self {
        Self {
            region_id,
            start,
            end,
        }
    }

    // Maybe?
    // pub fn curate(&self, other: SourceSpan) -> SourceSpan {}

    /// Creates an (inclusive, exclusive) ranged span
    pub const fn range_exclusive_usize(&self) -> Range<usize> {
        (self.start as usize)..(self.end as usize)
    }

    /// Creates an (inclusive, inclusive) ranged span
    pub const fn range_inclusive_usize(&self) -> RangeInclusive<usize> {
        (self.start as usize)..=(self.end as usize)
    }

    /// Creates an (inclusive, exclusive) ranged span
    pub const fn range_exclusive_u32(&self) -> Range<u32> {
        (self.start)..(self.end)
    }

    /// Creates an (inclusive, inclusive) ranged span
    pub const fn range_inclusive_u32(&self) -> RangeInclusive<u32> {
        (self.start)..=(self.end)
    }

    /// Creates span that contains the min start and max end of two spans
    pub const fn merge(&self, other: &Self) -> Self {
        // Not sure about this entirely, but if this is used wrongly then it should probably be a
        // hard error since it means something internally went wrong, which would be good to know
        //
        // But should this really be everywhere?
        // if self.path_id == other.path_id {
        //     panic!("`self` path_id == `other` path_id in call to `SourceSpan::merge`");
        // }

        let start = if self.start > other.start {
            other.start
        } else {
            self.start
        };

        let end = if self.end > other.end {
            self.end
        } else {
            other.end
        };

        SourceSpan::new(other.region_id, start, end)
    }

    /// Checks if `self` is either a superset or equal to `other`
    pub const fn contains(&self, other: SourceSpan) -> bool {
        self.start <= other.start && self.end > other.end
    }

    /// Checks if `self` contains `other`
    pub fn contains_part(&self, other: u32) -> bool {
        self.start <= other && self.end > other
    }
}

// Uh
// impl Ord for SourceSpan {
//     fn cmp(&self, other: &Self) -> std::cmp::Ordering {
//         if self.start < other.start && self.end > other.end {
//             std::cmp::Ordering::Greater
//         } else if self.start > other.start && self.end < other.end {
//             std::cmp::Ordering::Less
//         } else {
//             std::cmp::Ordering::Equal
//         }
//     }
// }
//
// impl PartialOrd for SourceSpan {
//     fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
//         match self.start.partial_cmp(&other.start) {
//             Some(core::cmp::Ordering::Equal) => {}
//             ord => return ord,
//         }
//         self.end.partial_cmp(&other.end)
//     }
// }

pub fn merge_spans_gen() {}

// Maybe option maybe not
/// Takes in an array of spans and merges all of them together. Expects that there is at least 1 span
/// present.
#[inline]
pub fn merge_spans<H: HasSpan>(items: &[H]) -> Option<SourceSpan> {
    let first = items.get(0)?.span();
    items
        .iter()
        .map(|h| h.span())
        .fold(first, |acc, s| acc.merge(&s))
        .into()
}

pub trait HasSpan {
    fn span(&self) -> SourceSpan;
}
