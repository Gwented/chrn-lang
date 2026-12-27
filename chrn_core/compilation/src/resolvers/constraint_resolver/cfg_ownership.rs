use std::collections::HashSet;

use chrn_utils::{
    PROVEN_INVARIANT,
    id_types::{SymbolId, TypeId},
    utils::containers::SpannedContainer,
};

// Doesn't use `DuplicateTracker` because the idea of `finish()` would need to be used so
// we can report `found_dups` which would be preferably avoided.
pub(super) struct ConfigOwnershipTracker {
    /// Configs that have been seen
    pub(super) seen_type_ids: HashSet<SpannedContainer<ConfigOwnershipElement>>,
}

impl ConfigOwnershipTracker {
    pub(super) fn new() -> Self {
        Self {
            seen_type_ids: HashSet::new(),
        }
    }
    // ITCHING TO REVERSE THIS BOOLEAN BUT THAT WOULD BE 9000 CYCLES
    /// Returns `true` if inserted value was new, `false` otherwise
    pub(super) fn insert_ty_id(
        &mut self,
        sp_ty_id: SpannedContainer<TypeId>,
    ) -> Result<(), ConfigOwnershipErrorType> {
        let sp_elem =
            SpannedContainer::new(ConfigOwnershipElement::Type(sp_ty_id.inner), sp_ty_id.span);
        // if !new
        if !self.seen_type_ids.insert(sp_elem.clone()) {
            let original_elem = self.seen_type_ids.get(&sp_elem).expect(PROVEN_INVARIANT);
            let ty_id = original_elem.inner.expect_ty();
            let sp_ty_id = SpannedContainer::new(ty_id, original_elem.span);
            let err = ConfigOwnershipErrorType::new(sp_ty_id);
            Err(err)
        } else {
            Ok(())
        }
    }

    /// Returns `true` if inserted value was new, `false` otherwise
    pub(super) fn insert_sym_id(
        &mut self,
        sp_sym_id: SpannedContainer<SymbolId>,
    ) -> Result<(), ConfigOwnershipErrorSymbol> {
        let sp_elem = SpannedContainer::new(
            ConfigOwnershipElement::Symbol(sp_sym_id.inner),
            sp_sym_id.span,
        );
        if !self.seen_type_ids.insert(sp_elem.clone()) {
            let original_elem = self.seen_type_ids.get(&sp_elem).expect(PROVEN_INVARIANT);
            let sym_id = original_elem.inner.expect_sym();
            let sp_original = SpannedContainer::new(sym_id, original_elem.span);
            let err = ConfigOwnershipErrorSymbol::new(sp_original);
            Err(err)
        } else {
            Ok(())
        }
    }
}

/// Element of `ConfigOwnershipTracker`'s `HashSet`
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub(super) enum ConfigOwnershipElement {
    Symbol(SymbolId),
    Type(TypeId),
}

impl ConfigOwnershipElement {
    pub const fn expect_sym(self) -> SymbolId {
        match self {
            ConfigOwnershipElement::Symbol(sym_id) => sym_id,
            ConfigOwnershipElement::Type(_) => panic!("Expected `SymbolId` found `TypeId`"),
        }
    }
    pub const fn expect_ty(self) -> TypeId {
        match self {
            ConfigOwnershipElement::Type(ty_id) => ty_id,
            ConfigOwnershipElement::Symbol(_) => panic!("Expected `TypeId` found `SymbolId`"),
        }
    }
}

/// Error after `insert_ty_id` insertion containing the original `TypeId` and it's span
pub(super) struct ConfigOwnershipErrorType {
    pub(super) original: SpannedContainer<TypeId>,
}

impl ConfigOwnershipErrorType {
    const fn new(original: SpannedContainer<TypeId>) -> Self {
        Self { original }
    }
}

/// Error after `insert_sym_id` insertion containing the original `SymbolId` and it's span
pub(super) struct ConfigOwnershipErrorSymbol {
    pub(super) original: SpannedContainer<SymbolId>,
}

impl ConfigOwnershipErrorSymbol {
    const fn new(original: SpannedContainer<SymbolId>) -> Self {
        Self { original }
    }
}
