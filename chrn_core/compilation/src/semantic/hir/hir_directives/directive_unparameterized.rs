use chrn_utils::{id_types::InternedIdUTF8, intern};
use lang::{
    chrn_classified::{ChrnClassifiable, ChrnClassified},
    types::{boundaries::TypeBoundaryFlags, builtins::BuiltinType},
};

/// Directives that don't have parameters
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveUnparameterized {
    /// Do not terminate on any issues regarding ser/deser, only warn
    WarnOnErr,
    /// Do not terminate on any issues regarding ser/deser. Ignore everything.
    Ignore,
    /// Ignore chrn identifier
    IgnoreIdent,
    ErrOnWarn,
    // Type(TypeDirective),
    // #exclude_ident
    // ExcludeIdent,
}

// impl From<TypeDirective> for DirectiveUnparameterized {
//     fn from(val: TypeDirective) -> Self {
//         DirectiveUnparameterized::Type(val)
//     }
// }

impl DirectiveUnparameterized {
    // Duplicating pathing
    pub const fn is_directive(interned_id: InternedIdUTF8) -> bool {
        todo!()
    }

    /// If `self` has any form of restrictions, returns `true`
    /// Otherwise `false`
    pub fn has_restrictions(self) -> bool {
        match self {
            DirectiveUnparameterized::WarnOnErr
            | DirectiveUnparameterized::Ignore
            | DirectiveUnparameterized::ErrOnWarn
            | DirectiveUnparameterized::IgnoreIdent => false,
            // DirectiveUnparameterized::Type(d) => d.has_restrictions(),
        }
    }
    pub fn supports_builtin_type(self, builtin_type: &BuiltinType) -> bool {
        match self {
            DirectiveUnparameterized::WarnOnErr
            | DirectiveUnparameterized::Ignore
            | DirectiveUnparameterized::ErrOnWarn
            | DirectiveUnparameterized::IgnoreIdent => true,
            // DirectiveUnparameterized::Type(d) => d.supports_builtin_type(builtin_type),
        }
    }

    pub const fn boundaries(self) -> TypeBoundaryFlags {
        match self {
            DirectiveUnparameterized::WarnOnErr
            | DirectiveUnparameterized::ErrOnWarn
            | DirectiveUnparameterized::Ignore
            | DirectiveUnparameterized::IgnoreIdent => TypeBoundaryFlags::all(), // DirectiveUnparameterized::Type(d) => d.boundaries(),
        }
    }

    pub const fn try_from_interned_str(
        interned_id: InternedIdUTF8,
    ) -> Option<DirectiveUnparameterized> {
        match interned_id {
            intern::INTERNED_WARN_ON_ERR => Some(DirectiveUnparameterized::WarnOnErr),
            intern::INTERNED_IGNORE => Some(DirectiveUnparameterized::Ignore),
            intern::INTERNED_IGNORE_IDENT => Some(DirectiveUnparameterized::IgnoreIdent),
            intern::INTERNED_ERR_ON_WARN => Some(DirectiveUnparameterized::ErrOnWarn),
            // Ok this looks confusing
            _ => {
                None
                // let Some(ty_direct) = TypeDirective::try_from_interned_str(interned_id) else {
                //     return None;
                // };
                // Some(DirectiveUnparameterized::Type(ty_direct))
            }
        }
    }
}

impl ChrnClassifiable for DirectiveUnparameterized {
    fn to_classified(&self) -> lang::chrn_classified::ChrnClassified {
        match self {
            DirectiveUnparameterized::WarnOnErr => ChrnClassified::DirectiveWarnOnErr,
            DirectiveUnparameterized::Ignore => ChrnClassified::DirectiveIgnore,
            DirectiveUnparameterized::IgnoreIdent => ChrnClassified::DirectiveIgnoreIdent,
            DirectiveUnparameterized::ErrOnWarn => ChrnClassified::DirectiveErrOnWarn,
            // DirectiveUnparameterized::Type(type_directive) => type_directive.to_classified(),
        }
    }
}

// To be used another time
/// Directives specific to types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeDirective {}

impl TypeDirective {
    // has_restrictions?
    /// Returns true if the given argument is applicable to every type, such as `#warn`, otherwise
    /// returns false
    pub fn has_restrictions(self) -> bool {
        todo!()
    }

    /// This MUST be used after ensuring the type is a primitive, not a data structure.
    // Maybe this is a good time to use kind
    pub fn supports_builtin_type(self, builtin_type: &BuiltinType) -> bool {
        todo!()
    }

    pub const fn boundaries(self) -> TypeBoundaryFlags {
        todo!()
    }

    pub const fn try_from_interned_str(interned_id: InternedIdUTF8) -> Option<TypeDirective> {
        match interned_id.inner() {
            _ => None,
        }
    }
}

impl ChrnClassifiable for TypeDirective {
    fn to_classified(&self) -> ChrnClassified {
        todo!()
    }
}
