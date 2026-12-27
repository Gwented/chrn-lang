//NOTE: Name may conflict when the distinction between resolvers and checkers are better reflected
//inside `resolvers/`

use std::{collections::HashSet, hash::Hash};

use chrn_utils::{id_types::InternedIdUTF8, utils::containers::SpannedContainer};

//TODO: Should be in utils actually. Maybe

const DUPLICATE_ORIGINAL_EXPECTED: &str = "Duplicate should have an original entry";

// ???? <- ????
//
/// Hashes and tracks types
///
/// Intended use is storing a bunch of data that could contain duplicates.
/// When done storing, iterate through `found_dups` and report duplicates.
#[derive(Debug)]
pub(crate) struct DuplicateTracker<T: Clone + Hash + Eq> {
    pub(crate) seen: HashSet<T>,
    pub(crate) found_dups: Vec<DuplicateFound<T>>,
}

impl<T: Clone + Hash + Eq> DuplicateTracker<T> {
    pub(crate) fn new() -> Self {
        Self {
            seen: HashSet::new(),
            found_dups: Vec::new(),
        }
    }

    pub(crate) fn with_capacities(seen_cap: usize, found_dups_cap: usize) -> Self {
        Self {
            seen: HashSet::with_capacity(seen_cap),
            found_dups: Vec::with_capacity(found_dups_cap),
        }
    }

    // ???
    /// If the given element didn't exist, it's inserted. Returns `true`.
    /// If the given element already exists, it is stored inside `found_dups`. Returns `false`.
    pub(crate) fn insert_or_store(&mut self, given: T) -> bool {
        if self.contains(&given) {
            let original = self.seen.get(&given).expect(DUPLICATE_ORIGINAL_EXPECTED);
            let duplicate = DuplicateFound::new(original.clone(), given);
            self.found_dups.push(duplicate);
            return false;
        }
        self.seen.insert(given);
        true
    }

    // The boolean seems kinda useless here
    /// If the given element already exists, the predicate is ran. If the predicate is `true`,
    /// nothing is stored. If `false`, it is stored inside `found_dups`.
    pub(crate) fn insert_or_store_unless<F>(&mut self, given: T, p: F)
    where
        F: Fn() -> bool,
    {
        if self.contains(&given) {
            if p() {
                return;
            }

            let original = self.seen.get(&given).expect(DUPLICATE_ORIGINAL_EXPECTED);
            let duplicate = DuplicateFound::new(original.clone(), given);
            self.found_dups.push(duplicate);
            return;
        }
        self.seen.insert(given);
    }

    /// Checks if `self.seen` contains `given`
    pub(crate) fn contains(&self, given: &T) -> bool {
        self.seen.contains(given)
    }

    /// Clears all inners for another round of tracking
    pub(crate) fn clear(&mut self) {
        self.seen.clear();
        self.found_dups.clear();
    }
}

/// ?
#[derive(Debug)]
pub(crate) struct DuplicateFound<T> {
    /// Identifier that had the identifier first
    pub(crate) original: T,
    /// Identifier that copied the original identifier
    pub(crate) dup: T,
}

impl<T: Hash> DuplicateFound<T> {
    pub(crate) fn new(original: T, dup: T) -> Self {
        Self { original, dup }
    }
}

//NOTE: This was here before the above structures and may be removed
//
pub(crate) enum DuplicateIdentResult {
    NoDuplicate,
    Duplicate {
        sp_original: SpannedContainer<InternedIdUTF8>,
        sp_dup: SpannedContainer<InternedIdUTF8>,
    },
}

// Ok but what if this was const?
/// O(n) check of if any of the same identifiers are inside `idents`.
pub(crate) fn check_duplicate_ident(
    idents: &[SpannedContainer<InternedIdUTF8>],
) -> DuplicateIdentResult {
    for (i, current_ident) in idents.iter().enumerate() {
        if let Some((_, original)) = idents
            .iter()
            .enumerate()
            // If the other index was declared after the current index and they have the same identifier
            //
            // Since this iteration specifically checks if the current was declared after the
            // last and the iteration terminates upon the first match, this correctly points at
            // the original field for all duplicates.
            .find(|(other_i, f)| *other_i < i && current_ident.inner == f.inner)
        {
            return DuplicateIdentResult::Duplicate {
                sp_original: original.clone(),
                sp_dup: current_ident.clone(),
            };
        }
    }
    DuplicateIdentResult::NoDuplicate
}
