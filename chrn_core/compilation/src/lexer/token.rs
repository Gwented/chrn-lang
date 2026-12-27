use chrn_utils::{
    id_types::{InternedId, InternedIdUTF8, id_tags::TaggedId},
    intern::MaybeUTF8Tag,
};
// TRIVIA IS NOT A LANGUAGE CONCEPT
use std::{fmt::Display, ops::Range};

use chrn_utils::source_utils::source_span::SourceSpan;
use lang::keywords::Keyword;

use crate::{
    lexer::notations::{FloatNotation, IntegerNotation},
    parser::ast::ast_concepts::BinaryOp,
};

// Why did this just not have a constructor?
#[derive(Debug, Clone)]
pub struct TokenInfo {
    pub tok: Token,
    // Is this ok to be `SpannedContainer<Token>`?
    pub span: SourceSpan,
    /// A span that correlates to the trivia vector created by the lexer
    /// This corresponds to owned indices of the token, not the source file's bytes.
    pub leading_trivia_indices: Range<u32>,
}

impl TokenInfo {
    pub fn new(tok: Token, span: SourceSpan, leading_trivia_indices: Range<u32>) -> Self {
        Self {
            tok,
            span,
            leading_trivia_indices,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenIdent {
    pub name_id: InternedIdUTF8,
    pub flags: TokenIdentFlags,
}

impl TokenIdent {
    pub const fn new(name_id: InternedIdUTF8, flags: TokenIdentFlags) -> Self {
        Self { name_id, flags }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenIdentFlags {
    pub(crate) flags: u32,
}

impl TokenIdentFlags {
    /// Default flag set
    pub const FLAG_DEFAULT: TokenIdentFlags = Self::new(1 << 1);
    /// Identifier was created using `e#` prefix
    pub const FLAG_IS_ESCAPED: TokenIdentFlags = Self::new(1 << 2);

    pub const fn new(flags: u32) -> Self {
        Self { flags }
    }

    pub const fn insert(&mut self, other: Self) {
        self.flags |= other.flags;
    }

    pub const fn contains(&mut self, other: Self) -> bool {
        (self.flags & other.flags) != 0
    }

    pub const fn is_escaped(self) -> bool {
        (self.flags & Self::FLAG_IS_ESCAPED.flags) != 0
    }
}

//TEST: Just so the directives can be processed. Not sure if this should actually be used in the
//token enum or kept at all
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenInt {
    pub interned_id: InternedIdUTF8,
    pub notation: IntegerNotation,
}

impl TokenInt {
    pub const fn new(interned_id: InternedIdUTF8, notation: IntegerNotation) -> Self {
        Self {
            interned_id,
            notation,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenFloat {
    pub interned_id: InternedIdUTF8,
    pub notation: FloatNotation,
}

impl TokenFloat {
    pub const fn new(interned_id: InternedIdUTF8, notation: FloatNotation) -> Self {
        Self {
            interned_id,
            notation,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TokenStringKind {
    UTF8(InternedIdUTF8),
    MaybeUTF8(TaggedId<InternedId, MaybeUTF8Tag>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenString {
    pub interned_id: InternedIdUTF8,
    pub form: StringForm,
}

impl TokenString {
    pub const fn new(interned_id: InternedIdUTF8, form: StringForm) -> Self {
        Self { interned_id, form }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringForm {
    /// Uses standard string behavior
    /// Declaration: "I am default"
    Default,
    /// May or may not contain invalid UTF-8. Still considered valid.
    /// Declaration: p"(Imagine a replacement character being here) I am still valid"
    ///
    /// 'p' stands for permissive or path.
    MaybeUTF8,
}

/// All possible tokens
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token {
    // To help with error messages
    /// @def
    Def,
    /// @end
    End,
    Keyword(Keyword),
    BoolLiteral(bool),
    Id(TokenIdent),
    //TODO: Either TokenStringKind or Str and PStr. Should have a .bytes(), just because.
    // May need two enums in the enum since a utf8 string cannot be a maybe form, but may have other
    // forms representable. But maybe forms have opposite issue. Something!
    Str(TokenString),
    Integer(TokenInt),
    Float(TokenFloat),
    /// Lossily converted
    /// Should this be String?
    Invalid(InternedIdUTF8),
    Char(char),
    OParen,
    CParen,
    OBracket,
    CBracket,
    /// ::
    StaticAccess,
    OCurlyBracket,
    CCurlyBracket,
    OAngleBracket,
    CAngleBracket,
    QuestionMark,
    /// =
    Assign,
    EqualTo,
    Semicolon,
    Colon,
    /// :=
    ColonEq,
    Comma,
    SlimArrow,
    // Ignore this name
    NotSlimArrow,
    //TODO: Remove this?
    DotRangeInclusive,
    Slash,
    HashSymbol,
    Percent,
    Plus,
    Asterisk,
    Hyphen,
    GreaterOrEq,
    LessOrEq,
    NotEq,
    Ampersand,
    And,
    Or,
    At,
    Caret,
    ExclamationPoint,
    Tilde,
    VerticalBar,
    Dot,
    Poison,
    EOF,
}

impl Token {
    pub fn kind(self) -> TokenKind {
        match self {
            Token::Id(_) => TokenKind::Id,
            Token::Str(_) => TokenKind::Str,
            Token::Integer(_) => TokenKind::Integer,
            Token::Float(_) => TokenKind::Float,
            Token::Char(_) => TokenKind::Char,
            Token::OBracket => TokenKind::OBracket,
            Token::CBracket => TokenKind::CBracket,
            Token::OCurlyBracket => TokenKind::OCurlyBracket,
            Token::CCurlyBracket => TokenKind::CCurlyBracket,
            Token::QuestionMark => TokenKind::QuestionMark,
            Token::Assign => TokenKind::Assign,
            Token::EqualTo => TokenKind::EqualTo,
            Token::Poison => TokenKind::Poison,
            Token::ColonEq => TokenKind::ColonEq,
            Token::OAngleBracket => TokenKind::OAngleBracket,
            Token::CAngleBracket => TokenKind::CAngleBracket,
            Token::Comma => TokenKind::Comma,
            Token::SlimArrow => TokenKind::SlimArrow,
            Token::NotSlimArrow => TokenKind::NotSlimArrow,
            Token::DotRangeInclusive => TokenKind::DotRangeInclusive,
            Token::Slash => TokenKind::Slash,
            Token::HashSymbol => TokenKind::HashSymbol,
            Token::Percent => TokenKind::Percent,
            Token::GreaterOrEq => TokenKind::GreaterOrEq,
            Token::LessOrEq => TokenKind::LessOrEq,
            Token::Semicolon => TokenKind::Semicolon,
            Token::NotEq => TokenKind::NotEq,
            Token::At => TokenKind::At,
            Token::And => TokenKind::And,
            Token::Or => TokenKind::Or,
            Token::Colon => TokenKind::Colon,
            Token::OParen => TokenKind::OParen,
            Token::CParen => TokenKind::CParen,
            Token::Plus => TokenKind::Plus,
            Token::Ampersand => TokenKind::Ampersand,
            Token::Hyphen => TokenKind::Hyphen,
            Token::ExclamationPoint => TokenKind::ExclamationPoint,
            Token::Asterisk => TokenKind::Asterisk,
            Token::Caret => TokenKind::Caret,
            Token::Tilde => TokenKind::Tilde,
            Token::Dot => TokenKind::Dot,
            Token::VerticalBar => TokenKind::VerticalBar,
            Token::Invalid(_) => TokenKind::Invalid,
            Token::Keyword(_) => TokenKind::Keyword,
            Token::BoolLiteral(_) => TokenKind::BoolLiteral,
            Token::Def => TokenKind::Def,
            Token::End => TokenKind::End,
            Token::EOF => TokenKind::EOF,
            Token::StaticAccess => TokenKind::StaticAccess,
        }
    }

    // Um
    pub(crate) fn precedence(self) -> Option<(BinaryOp, u8)> {
        match self {
            Token::Plus => Some((BinaryOp::Add, 1)),
            Token::Hyphen => Some((BinaryOp::Sub, 1)),
            Token::Asterisk => Some((BinaryOp::Mult, 2)),
            Token::Slash => Some((BinaryOp::Div, 2)),
            Token::Percent => Some((BinaryOp::Mod, 2)),
            Token::OAngleBracket => Some((BinaryOp::Less, 3)),
            Token::CAngleBracket => Some((BinaryOp::Greater, 3)),
            Token::GreaterOrEq => Some((BinaryOp::GreaterOrEq, 3)),
            Token::LessOrEq => Some((BinaryOp::LessOrEq, 3)),
            Token::EqualTo => Some((BinaryOp::EqTo, 4)),
            Token::NotEq => Some((BinaryOp::NotEq, 4)),
            Token::And => Some((BinaryOp::And, 5)),
            Token::Or => Some((BinaryOp::Or, 6)),
            Token::Ampersand => Some((BinaryOp::BitAnd, 0)),
            Token::VerticalBar => Some((BinaryOp::BitOr, 0)),
            Token::Caret => Some((BinaryOp::BitXor, 0)),
            _ => None,
        }
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum TokenKind {
    Keyword,
    Id,
    Str,
    Integer,
    Float,
    Char,
    OBracket,
    CBracket,
    OCurlyBracket,
    CCurlyBracket,
    QuestionMark,
    Assign,
    EqualTo,
    GreaterOrEq,
    LessOrEq,
    ColonEq,
    OAngleBracket,
    CAngleBracket,
    Comma,
    SlimArrow,
    NotSlimArrow,
    StaticAccess,
    Slash,
    Semicolon,
    HashSymbol,
    DotRangeInclusive,
    Percent,
    Colon,
    NotEq,
    OParen,
    CParen,
    Plus,
    Hyphen,
    Ampersand,
    At,
    And,
    Or,
    Caret,
    ExclamationPoint,
    Asterisk,
    Tilde,
    Dot,
    VerticalBar,
    BoolLiteral,
    Invalid,
    Poison,
    Def,
    End,
    EOF,
}

impl TokenKind {
    /// Wrapper for checking for `@end` and EOF since they are both valid end tokens
    pub fn is_terminator(self) -> bool {
        match self {
            TokenKind::End | TokenKind::EOF => true,
            _ => false,
        }
    }
}

//FIX: REMOVE FOR FORMATTABLE
impl Display for TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenKind::Id => write!(f, "identifier"),
            TokenKind::Str => write!(f, "string literal"),
            TokenKind::Integer => write!(f, "integer"),
            TokenKind::Float => write!(f, "float"),
            TokenKind::Char => write!(f, "char"),
            TokenKind::OBracket => write!(f, "["),
            TokenKind::CBracket => write!(f, "]"),
            TokenKind::OCurlyBracket => write!(f, "{{"),
            TokenKind::CCurlyBracket => write!(f, "}}"),
            TokenKind::QuestionMark => write!(f, "?"),
            TokenKind::Assign => write!(f, "="),
            TokenKind::EqualTo => write!(f, "=="),
            TokenKind::OAngleBracket => write!(f, "<"),
            TokenKind::CAngleBracket => write!(f, ">"),
            TokenKind::Comma => write!(f, ","),
            TokenKind::SlimArrow => write!(f, "->"),
            TokenKind::DotRangeInclusive => write!(f, "(range)"),
            TokenKind::Slash => write!(f, "/"),
            TokenKind::HashSymbol => write!(f, "#"),
            TokenKind::Percent => write!(f, "%"),
            TokenKind::Colon => write!(f, ":"),
            TokenKind::OParen => write!(f, "("),
            TokenKind::CParen => write!(f, ")"),
            TokenKind::Plus => write!(f, "+"),
            TokenKind::NotEq => write!(f, "!="),
            TokenKind::GreaterOrEq => write!(f, ">="),
            TokenKind::LessOrEq => write!(f, "<="),
            TokenKind::Hyphen => write!(f, "-"),
            TokenKind::At => write!(f, "@"),
            TokenKind::Or => write!(f, "||"),
            TokenKind::And => write!(f, "&&"),
            TokenKind::Ampersand => write!(f, "&"),
            TokenKind::ExclamationPoint => write!(f, "!"),
            TokenKind::Asterisk => write!(f, "*"),
            TokenKind::ColonEq => write!(f, ":="),
            TokenKind::Tilde => write!(f, "~"),
            TokenKind::Semicolon => write!(f, ";"),
            TokenKind::Dot => write!(f, "."),
            TokenKind::VerticalBar => write!(f, "|"),
            TokenKind::Invalid => write!(f, "invalid"),
            TokenKind::EOF => write!(f, "<eof>"),
            TokenKind::Poison => write!(f, "<poisoned>"),
            TokenKind::Caret => write!(f, "^"),
            TokenKind::BoolLiteral => write!(f, "bool"),
            TokenKind::StaticAccess => write!(f, "::"),
            TokenKind::Keyword => write!(f, "keyword"),
            TokenKind::Def => write!(f, "@def"),
            TokenKind::End => write!(f, "@end"),
            TokenKind::NotSlimArrow => write!(f, "=>"),
        }
    }
}

// Please assert this
// We don't need assertions.
// Please.
pub(crate) const ID: u64 = 1 << 0;
pub(crate) const LITERAL: u64 = 1 << 1;
pub(crate) const INTEGER: u64 = 1 << 2;
pub(crate) const FLOAT: u64 = 1 << 3;
pub(crate) const CHAR: u64 = 1 << 4;
pub(crate) const O_BRACKET: u64 = 1 << 5;
pub(crate) const C_BRACKET: u64 = 1 << 6;
pub(crate) const O_CURLY_BRACKET: u64 = 1 << 7;
pub(crate) const C_CURLY_BRACKET: u64 = 1 << 8;
pub(crate) const QUESTION_MARK: u64 = 1 << 9;
pub(crate) const ASSIGN: u64 = 1 << 10;
pub(crate) const EQUAL_TO: u64 = 1 << 11;
pub(crate) const COLON_EQ: u64 = 1 << 12;
pub(crate) const O_ANGLE_BRACKET: u64 = 1 << 13;
pub(crate) const C_ANGLE_BRACKET: u64 = 1 << 14;
pub(crate) const COMMA: u64 = 1 << 15;
pub(crate) const SLIM_ARROW: u64 = 1 << 16;
pub(crate) const SLASH: u64 = 1 << 17;
pub(crate) const HASH_SYMBOL: u64 = 1 << 18;
pub(crate) const DOT_RANGE: u64 = 1 << 19;
pub(crate) const PERCENT: u64 = 1 << 20;
pub(crate) const COLON: u64 = 1 << 21;
pub(crate) const O_PAREN: u64 = 1 << 22;
pub(crate) const C_PAREN: u64 = 1 << 23;
pub(crate) const PLUS: u64 = 1 << 24;
pub(crate) const HYPHEN: u64 = 1 << 25;
pub(crate) const ASTERISK: u64 = 1 << 26;
pub(crate) const AT: u64 = 1 << 27;
pub(crate) const NOT_EQ: u64 = 1 << 28;
pub(crate) const GREATER_OR_EQ: u64 = 1 << 29;
pub(crate) const LESS_OR_EQ: u64 = 1 << 30;
pub(crate) const EXCLAMATION_POINT: u64 = 1 << 31;
pub(crate) const TILDE: u64 = 1 << 32;
pub(crate) const DOT: u64 = 1 << 33;
pub(crate) const VERTICAL_BAR: u64 = 1 << 34;
pub(crate) const INVALID: u64 = 1 << 35;
pub(crate) const OR: u64 = 1 << 36;
pub(crate) const AND: u64 = 1 << 37;
pub(crate) const AMPERSAND: u64 = 1 << 38;
pub(crate) const CARET: u64 = 1 << 39;
pub(crate) const POISON: u64 = 1 << 40;
pub(crate) const KEYWORD: u64 = 1 << 41;
pub(crate) const BOOL: u64 = 1 << 42;
pub(crate) const STATIC_ACCESS: u64 = 1 << 43;
pub(crate) const NOT_SLIM_ARROW: u64 = 1 << 44;
pub(crate) const SEMICOLON: u64 = 1 << 45;
pub(crate) const DEF: u64 = 1 << 46;
pub(crate) const END: u64 = 1 << 47;
pub(crate) const EOF: u64 = 1 << 48;

//FIX: PLEASE ASSERT THIS THING
impl TokenKind {
    pub(crate) fn to_u64(self) -> u64 {
        // Ignore this...
        match self {
            TokenKind::Id => ID,
            TokenKind::Str => LITERAL,
            TokenKind::Integer => INTEGER,
            TokenKind::Float => FLOAT,
            TokenKind::Char => CHAR,
            TokenKind::OBracket => O_BRACKET,
            TokenKind::CBracket => C_BRACKET,
            TokenKind::OCurlyBracket => O_CURLY_BRACKET,
            TokenKind::CCurlyBracket => C_CURLY_BRACKET,
            TokenKind::QuestionMark => QUESTION_MARK,
            TokenKind::Assign => ASSIGN,
            TokenKind::EqualTo => EQUAL_TO,
            TokenKind::ColonEq => COLON_EQ,
            TokenKind::OAngleBracket => O_ANGLE_BRACKET,
            TokenKind::CAngleBracket => C_ANGLE_BRACKET,
            TokenKind::Comma => COMMA,
            TokenKind::SlimArrow => SLIM_ARROW,
            TokenKind::Slash => SLASH,
            TokenKind::HashSymbol => HASH_SYMBOL,
            TokenKind::DotRangeInclusive => DOT_RANGE,
            TokenKind::Percent => PERCENT,
            TokenKind::Colon => COLON,
            TokenKind::OParen => O_PAREN,
            TokenKind::Semicolon => SEMICOLON,
            TokenKind::CParen => C_PAREN,
            TokenKind::Plus => PLUS,
            TokenKind::Hyphen => HYPHEN,
            TokenKind::ExclamationPoint => EXCLAMATION_POINT,
            TokenKind::Asterisk => ASTERISK,
            TokenKind::Tilde => TILDE,
            TokenKind::Dot => DOT,
            TokenKind::VerticalBar => VERTICAL_BAR,
            TokenKind::Invalid => INVALID,
            TokenKind::Poison => POISON,
            TokenKind::At => AT,
            TokenKind::GreaterOrEq => GREATER_OR_EQ,
            TokenKind::LessOrEq => LESS_OR_EQ,
            TokenKind::Or => OR,
            TokenKind::And => AND,
            TokenKind::NotEq => NOT_EQ,
            TokenKind::Caret => CARET,
            TokenKind::Ampersand => AMPERSAND,
            TokenKind::Keyword => KEYWORD,
            TokenKind::BoolLiteral => BOOL,
            TokenKind::StaticAccess => STATIC_ACCESS,
            TokenKind::NotSlimArrow => NOT_SLIM_ARROW,
            TokenKind::Def => DEF,
            TokenKind::End => END,
            TokenKind::EOF => EOF,
        }
    }
}
