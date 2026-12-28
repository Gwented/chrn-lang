mod directive_parameterized;
mod directive_preprocess;
pub mod directive_unparameterized;
pub mod lexer_processor;

pub use directive_parameterized::*;
pub use directive_preprocess::*;
pub use directive_unparameterized::*;

use chrn_utils::{id_types::InternedIdUTF8, intern};
use lang::types::boundaries::TypeBoundaryFlags;
//Might be a little too much here

/// General directives not specific to anything
#[derive(Debug, Clone)]
pub enum Directive {
    /// Directives that have parameters
    Parameterized(DirectiveParameterizedHir),
    // Better name than comptime
    /// Directives that have no parameters
    Unparameterized(DirectiveUnparameterized),
}

impl Directive {
    /// Returns `true` if any directive has the given `InternedIdUTF8`, false otherwise.
    pub const fn is_directive(interned_id: InternedIdUTF8) -> bool {
        // if let Some(found) = DirectiveUnparameterized::is_directive(interned_id) {
        //     return Some(Directive::Comptime(found));
        // };
        // if let Some(found) = DirectivePreprocess::is_directive(interned_id) {
        //     return Some(Directive::Preprocess(found));
        // };
        todo!()
    }

    /// Attempts to get `Self` out of `InternedId`
    pub fn try_from_interned_str(interned_id: InternedIdUTF8) -> Option<Directive> {
        if let Some(found) = DirectiveUnparameterized::try_from_interned_str(interned_id) {
            return Some(Directive::Unparameterized(found));
        };
        // Not final
        // if let Some(found) = DirectivePreprocessHir::try_from_interned_str(interned_id) {
        //     return Some(Directive::Preprocess(found));
        // };
        None
    }

    //WARN: Comptime is based off of the input boundary.
    // Unparameterized directives get their boundary from the environment.
    pub const fn boundaries(&self) -> TypeBoundaryFlags {
        match self {
            Directive::Parameterized(_) => TypeBoundaryFlags::empty(),
            Directive::Unparameterized(d) => d.boundaries(),
        }
    }
}

// impl ChrnClassifiable for Directive {
//     fn to_classified(&self) -> ChrnClassified {
//         match self {
//             Directive::Preprocess(d) => d.kind.to_classified(),
//             Directive::Unparam(d) => d.to_classified(),
//         }
//     }
// }

impl From<DirectiveParameterizedHir> for Directive {
    fn from(v: DirectiveParameterizedHir) -> Self {
        Directive::Parameterized(v)
    }
}

impl From<DirectiveUnparameterized> for Directive {
    fn from(v: DirectiveUnparameterized) -> Self {
        Directive::Unparameterized(v)
    }
}

// impl From<TypeDirective> for Directive {
//     fn from(val: TypeDirective) -> Self {
//         Directive::Unparam(DirectiveUnparameterized::Type(val))
//     }
// }

/// The class of directive
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveClass {
    /// Has no special properties to process
    Standard,
    /// Has preprocess properties
    Preprocess,
}

impl DirectiveClass {
    /// Attempts to get `Self` out of `InternedId`
    pub const fn try_from_interned_id(interned_id: InternedIdUTF8) -> Option<Self> {
        // "warn_on_err", "ignore", "max_numeric_bits", "ignore_ident"
        match interned_id {
            intern::INTERNED_IGNORE
            | intern::INTERNED_IGNORE_IDENT
            | intern::INTERNED_ERR_ON_WARN
            | intern::INTERNED_WARN_ON_ERR => Some(DirectiveClass::Standard),
            intern::INTERNED_MAX_NUMERIC_BITS => Some(DirectiveClass::Preprocess),
            _ => None,
        }
    }
}
