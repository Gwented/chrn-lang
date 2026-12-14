//! Preprocessed directives are to be processed independently from what a stage like the lexer or
//! parser may do with the information. A failed preprocessed directive should only show it's
//! failure from compilation stages, never from the actual system applying directives.

use chrn_utils::{
    id_types::{ExprId, InternedIdUTF8},
    utils::containers::SpannedContainer,
};

use crate::semantic::hir::hir_directives::DirectiveClass;
//// General directives not specific to anything
// #[derive(Debug, Clone)]
// pub struct DirectivePreprocess {
//     /// Spanned identifier of `self`
//     pub kind: DirectivePreprocessKind,
//     pub fields: SpannedContainer<SpannedContainer<DirectivePreprocess>>,
// }

// May just do `DirectiveForm` instead of the separation now that the design is clearer
//
// Although storing the schema upon success would make the directive being valid clearer, the
// padding is unneccessary so it should just be extracted.
/// Parameterized directives, which are only at compile-time
#[derive(Debug, Clone)]
pub struct DirectiveParameterizedHir {
    /// Spanned identifier of `Self`
    pub sp_name_id: SpannedContainer<InternedIdUTF8>,
    // Is spanned so that it at least captures the "()" if there are no args for err reporting
    /// Arguments in this directive
    pub sp_args: SpannedContainer<Vec<ExprId>>,
    /// Is `Option` to denote being resolved as an actual directive or just an invalid identifier.
    pub class: Option<DirectiveClass>,
}

impl DirectiveParameterizedHir {
    pub fn new(
        sp_name_id: SpannedContainer<InternedIdUTF8>,
        sp_args: SpannedContainer<Vec<ExprId>>,
        class: Option<DirectiveClass>,
    ) -> Self {
        Self {
            sp_name_id,
            sp_args,
            class,
        }
    }

    pub const fn try_from_interned_str(interned_id: InternedIdUTF8) -> Option<Self> {
        // None right now
        match interned_id {
            _ => None,
        }
    }
}
