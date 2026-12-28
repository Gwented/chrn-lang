use chrn_utils::intern::UTF8Tag;
use std::ops::RangeInclusive;

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::chrn_classified::{ChrnClassifiable, ChrnClassified};

// Embedding clause?
/// Size in bytes for `@def` and `@end`
pub const EMBEDDING_CLAUSE_SIZE: usize = DEF_CLAUSE_STR.len();

// EMBEDDING_DEF_STR?
pub const DEF_CLAUSE_STR: &str = "@def";
pub const END_CLAUSE_STR: &str = "@end";
const _: () = assert!(DEF_CLAUSE_STR.len() == END_CLAUSE_STR.len());

// To add a keyword, it must be added as a Keyword enum. The interner must intern it's identifier.
/// All keywords for `chrn`
pub static KEYWORDS_ARRAY: [&str; 17] = [
    intern::index_interner_typed(intern::INTERNED_STRUCT),
    intern::index_interner_typed(intern::INTERNED_ENUM),
    intern::index_interner_typed(intern::INTERNED_IMPORT),
    intern::index_interner_typed(intern::INTERNED_EXPORT),
    intern::index_interner_typed(intern::INTERNED_BIND),
    intern::index_interner_typed(intern::INTERNED_ALIAS),
    intern::index_interner_typed(intern::INTERNED_LET),
    intern::index_interner_typed(intern::INTERNED_CHANGE),
    intern::index_interner_typed(intern::INTERNED_AS),
    intern::index_interner_typed(intern::INTERNED_IN),
    intern::index_interner_typed(intern::INTERNED_FRONT),
    intern::index_interner_typed(intern::INTERNED_NEST),
    intern::index_interner_typed(intern::INTERNED_COMPLEX),
    intern::index_interner_typed(intern::INTERNED_OVERRIDE),
    intern::index_interner_typed(intern::INTERNED_FOR),
    intern::index_interner_typed(intern::INTERNED_VIRTUAL),
    intern::index_interner_typed(intern::INTERNED_SELF),
];
const _: () = assert!(KEYWORDS_ARRAY.len() == Keyword::Self_ as usize + 1);

/// `chrn` keywords
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Keyword {
    Struct = 0,
    Enum = 1,
    Import = 2,
    Export = 3,
    Bind = 4,
    Alias = 5,
    Let = 6,
    Change = 7,
    As = 8,
    Front = 9,
    Nest = 10,
    Complex = 11,
    Override = 12,
    In = 13,
    For = 14,
    Virtual = 15,
    Self_,
}

impl Keyword {
    /// Returns the `InternedIdUTF8` associated with `Self`
    pub const fn name_id(self) -> InternedIdUTF8 {
        match self {
            Keyword::Struct => intern::INTERNED_STRUCT,
            Keyword::Enum => intern::INTERNED_ENUM,
            Keyword::Import => intern::INTERNED_IMPORT,
            Keyword::Export => intern::INTERNED_EXPORT,
            Keyword::Bind => intern::INTERNED_BIND,
            Keyword::Alias => intern::INTERNED_ALIAS,
            Keyword::Let => intern::INTERNED_LET,
            Keyword::Change => intern::INTERNED_CHANGE,
            Keyword::As => intern::INTERNED_AS,
            Keyword::Front => intern::INTERNED_FRONT,
            Keyword::Nest => intern::INTERNED_NEST,
            Keyword::Complex => intern::INTERNED_COMPLEX,
            Keyword::Override => intern::INTERNED_OVERRIDE,
            Keyword::In => intern::INTERNED_IN,
            Keyword::For => intern::INTERNED_FOR,
            Keyword::Virtual => intern::INTERNED_VIRTUAL,
            Keyword::Self_ => intern::INTERNED_SELF,
        }
    }

    /// `name_id()` returned as `&'static str`
    pub const fn name_str(self) -> &'static str {
        intern::index_interner_typed(self.name_id())
    }

    pub fn is_sect(self) -> bool {
        match self {
            Keyword::Front | Keyword::Nest | Keyword::Complex => true,
            _ => false,
        }
    }

    /// Returns Some keyword that matches the given id or None
    pub fn try_from_interned_id(interned_id: InternedIdUTF8) -> Option<Keyword> {
        match interned_id {
            // Using literal because scared of if
            intern::INTERNED_STRUCT => Some(Keyword::Struct),
            intern::INTERNED_ENUM => Some(Keyword::Enum),
            intern::INTERNED_IMPORT => Some(Keyword::Import),
            intern::INTERNED_EXPORT => Some(Keyword::Export),
            intern::INTERNED_BIND => Some(Keyword::Bind),
            intern::INTERNED_ALIAS => Some(Keyword::Alias),
            intern::INTERNED_LET => Some(Keyword::Let),
            intern::INTERNED_CHANGE => Some(Keyword::Change),
            intern::INTERNED_AS => Some(Keyword::As),
            intern::INTERNED_FRONT => Some(Keyword::Front),
            intern::INTERNED_NEST => Some(Keyword::Nest),
            intern::INTERNED_COMPLEX => Some(Keyword::Complex),
            intern::INTERNED_OVERRIDE => Some(Keyword::Override),
            intern::INTERNED_IN => Some(Keyword::In),
            intern::INTERNED_FOR => Some(Keyword::For),
            intern::INTERNED_VIRTUAL => Some(Keyword::Virtual),
            intern::INTERNED_SELF => Some(Keyword::Self_),
            _ => None,
        }
    }

    /// Returns Some keyword that is considered a statement or None
    pub fn try_as_stmt(interned_id: InternedIdUTF8) -> Option<Keyword> {
        if !stmt_range().contains(&(interned_id.inner().id as usize)) {
            return None;
        }
        Keyword::try_from_interned_id(interned_id)
    }
}

impl ChrnClassifiable for Keyword {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            Keyword::Struct => ChrnClassified::Struct,
            Keyword::Enum => ChrnClassified::Enum,
            Keyword::Import => ChrnClassified::Import,
            Keyword::Export => ChrnClassified::Export,
            Keyword::Bind => ChrnClassified::Bind,
            Keyword::Alias => ChrnClassified::Alias,
            Keyword::Let => ChrnClassified::Let,
            Keyword::Change => ChrnClassified::Change,
            Keyword::Front => ChrnClassified::SectFront,
            Keyword::Nest => ChrnClassified::SectNest,
            Keyword::Complex => ChrnClassified::SectComplex,
            Keyword::Override => ChrnClassified::Override,
            Keyword::As => ChrnClassified::As,
            Keyword::In => ChrnClassified::In,
            Keyword::For => ChrnClassified::For,
            Keyword::Virtual => ChrnClassified::Virtual,
            Keyword::Self_ => ChrnClassified::Self_,
        }
    }
}

//WARN: Not sure about the amount of casting everywhere

const STMT_START: u32 = 3;
const STMT_END: u32 = 9;

//TODO:
pub const SECT_START: u32 = 9;
pub const SECT_END: u32 = 12;

pub fn is_sect(id: u32) -> bool {
    (SECT_START..=SECT_END).contains(&id)
}

pub fn stmt_range() -> RangeInclusive<usize> {
    (STMT_START as usize)..=(STMT_END as usize)
}

pub fn sect_range() -> RangeInclusive<usize> {
    (SECT_START as usize)..=(SECT_END as usize)
}
