use std::fmt::Display;

use chrn_utils::intern;

use crate::types::boundaries::TypeBoundaryFlags;

/// A trait meant to unify the way in which parts of the program are printed
pub trait ChrnClassifiable {
    fn to_classified(&self) -> ChrnClassified;
    // fn to_general(fmtted: Formatted) -> Formatted {
    //     match fmtted {}
    // }
}

/// Enum that depicts any language needed identifiers in a unified form
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChrnClassified {
    I8,
    U8,
    I16,
    U16,
    F16,
    I32,
    U32,
    F32,
    I64,
    U64,
    F64,
    I128,
    U128,
    Chrn,
    F128,
    Boundaries(TypeBoundaryFlags),
    Integer,
    SignedInteger,
    UnsignedInteger,
    Float,
    IPtr,
    UPtr,
    Char,
    Str,
    Bool,
    Nil,
    Runtime,
    BigInt,
    UBigInt,
    BigFloat,
    List,
    Map,
    Set,
    Tuple,
    KW,
    Type,
    Stmt,
    UnknownType,
    Struct,
    Enum,
    TypeDef,
    Array,
    Import,
    Export,
    Variable,
    Module,
    ExternType,
    Namespace,
    Config,
    Bind,
    Alias,
    Let,
    Change,
    AbstractSection,
    SectNeutral,
    SectFront,
    SectNest,
    Self_,
    For,
    SectComplex,
    Override,
    Directive,
    DirectiveIgnore,
    DirectiveIgnoreIdent,
    DirectiveErrOnWarn,
    DirectiveWarnOnErr,
    Scient,
    Hex,
    Bin,
    Octal,
    Unicode,
    DirectiveMaxNumericBits,
    As,
    In,
    Plus,
    Hyphen,
    Asterisk,
    Slash,
    FuncLog,
    FuncILog,
    FuncAbs,
    FuncStaticAssert,
    FuncAssert,
    FuncLen,
    CAngleBracket,
    OAngleBracket,
    GreaterOrEq,
    LessOrEq,
    Percent,
    DoubleAmpersand,
    DoubleVerticalBar,
    DoubleEquals,
    ExclamationPointEq,
    VerticalBar,
    Ampersand,
    Tilde,
    DoubleCAngleBracket,
    DoubleOAngleBracket,
    Caret,
    True,
    False,
    Member,
    Field,
    Variant,
    Parameter,
    ConfigRoot,
    ConfigMember,
    ConfigOption,
    IsEmpty,
    IsWhitespace,
    Func,
    FuncRange,
    FuncStartsW,
    FuncEndsW,
    FuncContains,
    FuncEquals,
    Ranged,
    Ordered,
    Comparable,
    Add,
    Sub,
    Mult,
    Div,
    TypeBoundaryMultiple,
    CharacterMappable,
    HasLen,
    Numeric,
    Collection,
    ExclamationPoint,
    Cond,
    Unknown,
    Virtual,
}

// The casing with these names are a bit random
impl Display for ChrnClassified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let out = match self {
            ChrnClassified::Integer => intern::index_interner_typed(intern::INTERNED_INTEGER),
            ChrnClassified::Float => intern::index_interner_typed(intern::INTERNED_FLOAT),
            ChrnClassified::I8 => intern::index_interner_typed(intern::INTERNED_I8),
            ChrnClassified::U8 => intern::index_interner_typed(intern::INTERNED_U8),
            ChrnClassified::I16 => intern::index_interner_typed(intern::INTERNED_I16),
            ChrnClassified::U16 => intern::index_interner_typed(intern::INTERNED_U16),
            ChrnClassified::I32 => intern::index_interner_typed(intern::INTERNED_I32),
            ChrnClassified::U32 => intern::index_interner_typed(intern::INTERNED_U32),
            ChrnClassified::I64 => intern::index_interner_typed(intern::INTERNED_I64),
            ChrnClassified::U64 => intern::index_interner_typed(intern::INTERNED_U64),
            ChrnClassified::IPtr => intern::index_interner_typed(intern::INTERNED_IPTR),
            ChrnClassified::UPtr => intern::index_interner_typed(intern::INTERNED_UPTR),
            ChrnClassified::BigInt => intern::index_interner_typed(intern::INTERNED_BIGINT),
            ChrnClassified::BigFloat => intern::index_interner_typed(intern::INTERNED_BIGFLOAT),
            ChrnClassified::U128 => intern::index_interner_typed(intern::INTERNED_U128),
            ChrnClassified::I128 => intern::index_interner_typed(intern::INTERNED_I128),
            ChrnClassified::F16 => intern::index_interner_typed(intern::INTERNED_F16),
            ChrnClassified::F32 => intern::index_interner_typed(intern::INTERNED_F32),
            ChrnClassified::F64 => intern::index_interner_typed(intern::INTERNED_F64),
            ChrnClassified::F128 => intern::index_interner_typed(intern::INTERNED_F128),
            ChrnClassified::Char => intern::index_interner_typed(intern::INTERNED_CHAR),
            ChrnClassified::Str => intern::index_interner_typed(intern::INTERNED_STR),
            ChrnClassified::Bool => intern::index_interner_typed(intern::INTERNED_BOOL),
            ChrnClassified::Nil => intern::index_interner_typed(intern::INTERNED_NIL),
            ChrnClassified::Runtime => intern::index_interner_typed(intern::INTERNED_RUNTIME),
            ChrnClassified::List => intern::index_interner_typed(intern::INTERNED_LIST),
            ChrnClassified::Map => intern::index_interner_typed(intern::INTERNED_MAP),
            ChrnClassified::Set => intern::index_interner_typed(intern::INTERNED_SET),
            ChrnClassified::Struct => intern::index_interner_typed(intern::INTERNED_STRUCT),
            ChrnClassified::Enum => intern::index_interner_typed(intern::INTERNED_ENUM),
            ChrnClassified::Import => intern::index_interner_typed(intern::INTERNED_IMPORT),
            ChrnClassified::Export => intern::index_interner_typed(intern::INTERNED_EXPORT),
            ChrnClassified::Bind => intern::index_interner_typed(intern::INTERNED_BIND),
            ChrnClassified::Alias => intern::index_interner_typed(intern::INTERNED_ALIAS),
            ChrnClassified::Let => intern::index_interner_typed(intern::INTERNED_LET),
            ChrnClassified::Change => intern::index_interner_typed(intern::INTERNED_CHANGE),
            ChrnClassified::SectNeutral => "neutral",
            ChrnClassified::SectFront => intern::index_interner_typed(intern::INTERNED_FRONT),
            ChrnClassified::SectNest => intern::index_interner_typed(intern::INTERNED_NEST),
            ChrnClassified::SectComplex => intern::index_interner_typed(intern::INTERNED_COMPLEX),
            ChrnClassified::Override => intern::index_interner_typed(intern::INTERNED_OVERRIDE),
            ChrnClassified::IsEmpty => intern::index_interner_typed(intern::INTERNED_IS_EMPTY),
            ChrnClassified::IsWhitespace => {
                intern::index_interner_typed(intern::INTERNED_IS_WHITESPACE)
            }
            ChrnClassified::FuncRange => intern::index_interner_typed(intern::INTERNED_RANGE),
            ChrnClassified::FuncStartsW => intern::index_interner_typed(intern::INTERNED_STARTSW),
            ChrnClassified::FuncEndsW => intern::index_interner_typed(intern::INTERNED_ENDSW),
            ChrnClassified::FuncContains => intern::index_interner_typed(intern::INTERNED_CONTAINS),
            ChrnClassified::FuncEquals => intern::index_interner_typed(intern::INTERNED_EQUALS),
            ChrnClassified::Cond => "condition",
            ChrnClassified::Unknown => intern::index_interner_typed(intern::INTERNED_UNKNOWN),
            ChrnClassified::Tuple => intern::index_interner_typed(intern::INTERNED_TUPLE),
            ChrnClassified::Self_ => intern::index_interner_typed(intern::INTERNED_SELF),
            ChrnClassified::UnknownType => "unknown type",
            ChrnClassified::As => intern::index_interner_typed(intern::INTERNED_AS),
            ChrnClassified::DirectiveMaxNumericBits => {
                intern::index_interner_typed(intern::INTERNED_MAX_NUMERIC_BITS)
            }
            ChrnClassified::True => intern::index_interner_typed(intern::INTERNED_TRUE),
            ChrnClassified::False => intern::index_interner_typed(intern::INTERNED_FALSE),
            ChrnClassified::Module => "module",
            ChrnClassified::Plus => "+",
            ChrnClassified::Hyphen => "-",
            ChrnClassified::Asterisk => "*",
            ChrnClassified::Slash => "/",
            ChrnClassified::CAngleBracket => ">",
            ChrnClassified::OAngleBracket => "<",
            ChrnClassified::GreaterOrEq => ">=",
            ChrnClassified::LessOrEq => "<=",
            ChrnClassified::Percent => "%",
            ChrnClassified::DoubleAmpersand => "&&",
            ChrnClassified::DoubleVerticalBar => "||",
            ChrnClassified::DoubleEquals => "==",
            ChrnClassified::ExclamationPointEq => "!=",
            ChrnClassified::VerticalBar => "|",
            ChrnClassified::Ampersand => "&",
            ChrnClassified::Tilde => "~",
            ChrnClassified::DoubleCAngleBracket => ">>",
            ChrnClassified::DoubleOAngleBracket => "<<",
            ChrnClassified::Caret => "^",
            ChrnClassified::ExclamationPoint => "!",
            ChrnClassified::Func => "function",
            ChrnClassified::Array => "Array",
            ChrnClassified::Namespace => "namespace",
            ChrnClassified::In => intern::index_interner_typed(intern::INTERNED_IN),
            ChrnClassified::Chrn => intern::index_interner_typed(intern::INTERNED_CHRN),
            ChrnClassified::TypeDef => "typedef",
            ChrnClassified::TypeBoundaryMultiple => "MultipleBoundaries",
            ChrnClassified::CharacterMappable => {
                intern::index_interner_typed(intern::INTERNED_CHARACTER_MAPPABLE)
            }
            ChrnClassified::HasLen => intern::index_interner_typed(intern::INTERNED_HAS_LEN),
            ChrnClassified::Numeric => intern::index_interner_typed(intern::INTERNED_NUMERIC),
            ChrnClassified::Collection => intern::index_interner_typed(intern::INTERNED_COLLECTION),
            ChrnClassified::ExternType => "extern type",
            ChrnClassified::SignedInteger => {
                intern::index_interner_typed(intern::INTERNED_SIGNED_INTEGER)
            }
            ChrnClassified::UnsignedInteger => {
                intern::index_interner_typed(intern::INTERNED_UNSIGNED_INTEGER)
            }
            ChrnClassified::Ranged => intern::index_interner_typed(intern::INTERNED_RANGED),
            ChrnClassified::Comparable => intern::index_interner_typed(intern::INTERNED_COMPARABLE),
            ChrnClassified::Ordered => intern::index_interner_typed(intern::INTERNED_ORDERED),
            ChrnClassified::Add => "Add",
            ChrnClassified::Sub => "Sub",
            ChrnClassified::Mult => "Mult",
            ChrnClassified::Div => "Div",
            ChrnClassified::Config => "config",
            ChrnClassified::Variable => "variable",
            ChrnClassified::DirectiveIgnore => {
                intern::index_interner_typed(intern::INTERNED_IGNORE)
            }
            ChrnClassified::Scient => intern::index_interner_typed(intern::INTERNED_SCIENT),
            ChrnClassified::Hex => intern::index_interner_typed(intern::INTERNED_HEX),
            ChrnClassified::Bin => intern::index_interner_typed(intern::INTERNED_BIN),
            ChrnClassified::Octal => intern::index_interner_typed(intern::INTERNED_OCTAL),
            ChrnClassified::Unicode => intern::index_interner_typed(intern::INTERNED_UNICODE),
            ChrnClassified::Directive => "directive",
            ChrnClassified::KW => "keyword",
            ChrnClassified::Type => "type",
            ChrnClassified::AbstractSection => "section",
            ChrnClassified::FuncStaticAssert => {
                intern::index_interner_typed(intern::INTERNED_STATIC_ASSERT)
            }
            ChrnClassified::FuncAssert => intern::index_interner_typed(intern::INTERNED_ASSERT),
            ChrnClassified::Stmt => "statement",
            ChrnClassified::Boundaries(flags) => {
                let parts: Vec<String> = flags
                    .to_fmt_vec()
                    .iter()
                    .map(|classified| classified.to_string())
                    .collect();

                return write!(f, "{}", parts.join(" + "));
            }
            ChrnClassified::Member => "member",
            ChrnClassified::Field => "field",
            ChrnClassified::Variant => "variant",
            ChrnClassified::ConfigRoot => "config root",
            ChrnClassified::ConfigMember => "config member",
            ChrnClassified::Parameter => "parameter",
            ChrnClassified::ConfigOption => "option",
            ChrnClassified::For => intern::index_interner_typed(intern::INTERNED_FOR),
            ChrnClassified::DirectiveIgnoreIdent => {
                intern::index_interner_typed(intern::INTERNED_IGNORE_IDENT)
            }
            ChrnClassified::Virtual => intern::index_interner_typed(intern::INTERNED_VIRTUAL),
            ChrnClassified::FuncLog => intern::index_interner_typed(intern::INTERNED_LOG),
            ChrnClassified::FuncILog => intern::index_interner_typed(intern::INTERNED_ILOG),
            ChrnClassified::FuncAbs => intern::index_interner_typed(intern::INTERNED_ABS),
            ChrnClassified::DirectiveErrOnWarn => {
                intern::index_interner_typed(intern::INTERNED_ERR_ON_WARN)
            }
            ChrnClassified::DirectiveWarnOnErr => {
                intern::index_interner_typed(intern::INTERNED_WARN_ON_ERR)
            }
            ChrnClassified::FuncLen => intern::index_interner_typed(intern::INTERNED_LEN),
            ChrnClassified::UBigInt => intern::index_interner_typed(intern::INTERNED_UBIGINT),
        };
        write!(f, "{out}")
    }
}
