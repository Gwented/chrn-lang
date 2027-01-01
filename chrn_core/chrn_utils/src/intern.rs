use std::{collections::HashMap, ops::Range};

use crate::{
    id_types::{
        InternedId, InternedIdUTF8,
        id_tags::{ArenaIndexTag, TaggedId},
    },
    tag_decl,
};

// Needs to be moved but fine here for now
tag_decl!(UTF8Tag, MaybeUTF8Tag,);

// I don't think this should be `InternedIdUTF8` by default. We KNOW each of these ARE utf8 tagged
// anyways so are we gaining that much from then forcing another tag?
pub const INTERNED_SELF: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(0));
pub const INTERNED_STRUCT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(1));
pub const INTERNED_ENUM: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(2));
pub const INTERNED_IMPORT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(3));
pub const INTERNED_EXPORT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(4));
pub const INTERNED_BIND: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(5));
pub const INTERNED_ALIAS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(6));
pub const INTERNED_LET: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(7));
pub const INTERNED_CHANGE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(8));
pub const INTERNED_AS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(9));
pub const INTERNED_FRONT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(10));
pub const INTERNED_NEST: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(11));
pub const INTERNED_COMPLEX: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(12));
pub const INTERNED_OVERRIDE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(13));
pub const INTERNED_TRUE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(14));
pub const INTERNED_FALSE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(15));
pub const INTERNED_IS_EMPTY: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(16));
pub const INTERNED_IS_WHITESPACE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(17));
pub const INTERNED_RANGE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(18));
pub const INTERNED_STARTSW: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(19));
pub const INTERNED_ENDSW: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(20));
pub const INTERNED_CONTAINS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(21));
pub const INTERNED_EQUALS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(22));
pub const INTERNED_I8: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(23));
pub const INTERNED_U8: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(24));
pub const INTERNED_I16: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(25));
pub const INTERNED_U16: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(26));
pub const INTERNED_F16: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(27));
pub const INTERNED_I32: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(28));
pub const INTERNED_U32: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(29));
pub const INTERNED_F32: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(30));
pub const INTERNED_I64: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(31));
pub const INTERNED_U64: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(32));
pub const INTERNED_F64: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(33));
pub const INTERNED_I128: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(34));
pub const INTERNED_U128: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(35));
pub const INTERNED_F128: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(36));
pub const INTERNED_IPTR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(37));
pub const INTERNED_UPTR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(38));
pub const INTERNED_BOOL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(39));
pub const INTERNED_NIL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(40));
pub const INTERNED_CHAR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(41));
pub const INTERNED_STR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(42));
pub const INTERNED_BIGINT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(43));
pub const INTERNED_BIGFLOAT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(44));
pub const INTERNED_LIST: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(45));
pub const INTERNED_SET: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(46));
pub const INTERNED_MAP: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(47));
pub const INTERNED_TUPLE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(48));
pub const INTERNED_RUNTIME: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(49));
pub const INTERNED_CORE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(50));
pub const INTERNED_IN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(51));
pub const INTERNED_RANGED: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(52));
pub const INTERNED_CHARACTER_MAPPABLE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(53));
pub const INTERNED_COLLECTION: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(54));
pub const INTERNED_HAS_LEN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(55));
pub const INTERNED_INTEGER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(56));
pub const INTERNED_NUMERIC: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(57));
pub const INTERNED_SIGNED_INTEGER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(58));
pub const INTERNED_UNSIGNED_INTEGER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(59));
pub const INTERNED_FLOAT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(60));
pub const INTERNED_ORDERED: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(61));
pub const INTERNED_COMPARABLE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(62));
pub const INTERNED_JAVA_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(63));
pub const INTERNED_DEFAULT_VAL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(64));
pub const INTERNED_WARN_ON_ERR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(65));
pub const INTERNED_IGNORE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(66));
pub const INTERNED_SCIENT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(67));
pub const INTERNED_HEX: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(68));
pub const INTERNED_BIN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(69));
pub const INTERNED_OCTAL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(70));
pub const INTERNED_IDENTS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(71));
pub const INTERNED_CASES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(72));
pub const INTERNED_JAVA_LOWER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(73));
pub const INTERNED_INT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(74));
pub const INTERNED_UNICODE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(75));
pub const INTERNED_UNKNOWN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(76));
pub const INTERNED_TYPES_LOWER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(77));
pub const INTERNED_MAX_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(78));
pub const INTERNED_MIN_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(79));
pub const INTERNED_FOR: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(80));
pub const INTERNED_LONG: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(81));
pub const INTERNED_SHORT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(82));
pub const INTERNED_BYTE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(83));
pub const INTERNED_FLOAT_LOWER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(84));
pub const INTERNED_DOUBLE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(85));
pub const INTERNED_BOOLEAN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(86));
pub const INTERNED_STRING: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(87));
pub const INTERNED_USIZE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(88));
pub const INTERNED_ISIZE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(89));
pub const INTERNED_RUST_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(90));
pub const INTERNED_RUST_LOWER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(91));
pub const INTERNED_PI_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(92));
pub const INTERNED_E_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(93));
pub const INTERNED_TAU: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(94));
pub const INTERNED_FRAC_1_PI: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(95));
pub const INTERNED_FRAC_1_SQRT_2: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(96));
pub const INTERNED_FRAC_2_PI: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(97));
pub const INTERNED_FRAC_2_SQRT_PI: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(98));
pub const INTERNED_FRAC_PI_2: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(99));
pub const INTERNED_FRAC_PI_3: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(100));
pub const INTERNED_FRAC_PI_4: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(101));
pub const INTERNED_FRAC_PI_6: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(102));
pub const INTERNED_FRAC_PI_8: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(103));
pub const INTERNED_LN_2: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(104));
pub const INTERNED_LN_10: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(105));
pub const INTERNED_LOG2_10: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(106));
pub const INTERNED_LOG2_E: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(107));
pub const INTERNED_LOG10_2: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(108));
pub const INTERNED_LOG10_E: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(109));
pub const INTERNED_SQRT_2: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(110));
pub const INTERNED_GOLDEN_RATIO: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(111));
pub const INTERNED_EULER_GAMMA: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(112));
pub const INTERNED_BITS_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(113));
pub const INTERNED_BYTES_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(114));
pub const INTERNED_RADIX: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(115));
pub const INTERNED_DIGITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(116));
pub const INTERNED_MANTISSA_DIGITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(117));
pub const INTERNED_EPSILON: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(118));
pub const INTERNED_INF: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(119));
pub const INTERNED_NEG_INF: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(120));
pub const INTERNED_NAN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(121));
pub const INTERNED_MIN_POSITIVE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(122));
pub const INTERNED_SQRT_3: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(123));
pub const INTERNED_SIGN_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(124));
pub const INTERNED_EXPONENT_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(125));
pub const INTERNED_SIGNIFICAND_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(126));
pub const INTERNED_STORED_SIGNIFICAND_BITS: InternedIdUTF8 =
    InternedIdUTF8::new(InternedId::new(127));
pub const INTERNED_EXPONENT_BIAS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(128));
pub const INTERNED_MIN_NORMAL_EXPONENT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(129));
pub const INTERNED_MAX_NORMAL_EXPONENT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(130));
pub const INTERNED_MIN_SUBNORMAL_EXPONENT: InternedIdUTF8 =
    InternedIdUTF8::new(InternedId::new(131));
pub const INTERNED_NUL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(132));
pub const INTERNED_SPACE_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(133));
pub const INTERNED_TAB_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(134));
pub const INTERNED_NEWLINE_UPPER: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(135));
pub const INTERNED_CARRIAGE_RETURN_UPPER: InternedIdUTF8 =
    InternedIdUTF8::new(InternedId::new(136));
pub const INTERNED_REPLACEMENT_CHARACTER_UPPER: InternedIdUTF8 =
    InternedIdUTF8::new(InternedId::new(137));
pub const INTERNED_TAB_VALUE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(138));
pub const INTERNED_NEWLINE_VALUE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(139));
pub const INTERNED_CARRIAGE_RETURN_VALUE: InternedIdUTF8 =
    InternedIdUTF8::new(InternedId::new(140));
pub const INTERNED_UTF8_MAX_BYTES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(141));
pub const INTERNED_UTF8_MIN_BYTES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(142));
pub const INTERNED_UTF8_MAX_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(143));
pub const INTERNED_UTF8_MIN_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(144));
pub const INTERNED_UTF16_MAX_BYTES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(145));
pub const INTERNED_UTF16_MIN_BYTES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(146));
pub const INTERNED_UTF16_MAX_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(147));
pub const INTERNED_UTF16_MIN_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(148));
pub const INTERNED_UTF16_MAX_CODE_UNITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(149));
pub const INTERNED_UTF16_MIN_CODE_UNITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(150));
pub const INTERNED_UTF32_BYTES: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(151));
pub const INTERNED_UTF32_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(152));
pub const INTERNED_CHRN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(153));
pub const INTERNED_MAX_NUMERIC_BITS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(154));
pub const INTERNED_VIRTUAL: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(155));
pub const INTERNED_FUNCS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(156));
pub const INTERNED_MATH: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(157));
pub const INTERNED_SERIALIZE_AS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(158));
pub const INTERNED_CAMEL_CASE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(159));
pub const INTERNED_UPPER_CAMEL_CASE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(160));
pub const INTERNED_SNAKE_CASE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(161));
pub const INTERNED_SCREAMING_SNAKE_CASE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(162));
pub const INTERNED_IGNORE_IDENT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(163));
pub const INTERNED_ADD: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(164));
pub const INTERNED_SUB: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(165));
pub const INTERNED_DIV: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(166));
pub const INTERNED_MULT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(167));
pub const INTERNED_LOG: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(168));
pub const INTERNED_ILOG: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(169));
pub const INTERNED_ABS: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(170));
pub const INTERNED_STATIC_ASSERT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(171));
pub const INTERNED_ASSERT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(172));
// Named for consistency with the other case names.
// May add other niche like `__*`, `_*`, `dot.case`, `flatcase`, `UPPERFLATCASE`, `train-case`,
// `SCREAMING-TRAIN-CASE`
pub const INTERNED_UPPER_SNAKE_CASE: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(173));
pub const INTERNED_ERR_ON_WARN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(174));
pub const INTERNED_LEN: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(175));
pub const INTERNED_UBIGINT: InternedIdUTF8 = InternedIdUTF8::new(InternedId::new(176));

// Collection,
// CharacterMappable,
// HasLen,
// Ranged,
// Ordered,
// Comparable,
// Numeric,
// Integer,
// Float,
// Bool,
// Str,
// Char,
// Nil,
// MAKE THE MACRO PLEASE
// What macro. What is a macro? What is hygiene?

/// Every compiler known interned string, paired with its id. Order must match the ids.
pub static PRELOADED_STRINGS: [(&str, InternedIdUTF8); INTERNER_PRELOAD_LEN] = [
    ("self", INTERNED_SELF),
    ("struct", INTERNED_STRUCT),
    ("enum", INTERNED_ENUM),
    ("import", INTERNED_IMPORT),
    ("export", INTERNED_EXPORT),
    ("bind", INTERNED_BIND),
    ("alias", INTERNED_ALIAS),
    ("let", INTERNED_LET),
    ("change", INTERNED_CHANGE),
    ("as", INTERNED_AS),
    ("front", INTERNED_FRONT),
    ("nest", INTERNED_NEST),
    ("complex", INTERNED_COMPLEX),
    ("override", INTERNED_OVERRIDE),
    ("true", INTERNED_TRUE),
    ("false", INTERNED_FALSE),
    ("is_empty", INTERNED_IS_EMPTY),
    ("is_whitespace", INTERNED_IS_WHITESPACE),
    ("range", INTERNED_RANGE),
    ("starts_w", INTERNED_STARTSW),
    ("ends_w", INTERNED_ENDSW),
    ("contains", INTERNED_CONTAINS),
    ("equals", INTERNED_EQUALS),
    ("i8", INTERNED_I8),
    ("u8", INTERNED_U8),
    ("i16", INTERNED_I16),
    ("u16", INTERNED_U16),
    ("f16", INTERNED_F16),
    ("i32", INTERNED_I32),
    ("u32", INTERNED_U32),
    ("f32", INTERNED_F32),
    ("i64", INTERNED_I64),
    ("u64", INTERNED_U64),
    ("f64", INTERNED_F64),
    ("i128", INTERNED_I128),
    ("u128", INTERNED_U128),
    ("f128", INTERNED_F128),
    ("iptr", INTERNED_IPTR),
    ("uptr", INTERNED_UPTR),
    ("bool", INTERNED_BOOL),
    ("nil", INTERNED_NIL),
    ("char", INTERNED_CHAR),
    ("str", INTERNED_STR),
    ("bigint", INTERNED_BIGINT),
    ("bigfloat", INTERNED_BIGFLOAT),
    ("List", INTERNED_LIST),
    ("Set", INTERNED_SET),
    ("Map", INTERNED_MAP),
    ("Tuple", INTERNED_TUPLE),
    ("Runtime", INTERNED_RUNTIME),
    ("core", INTERNED_CORE),
    ("in", INTERNED_IN),
    ("Ranged", INTERNED_RANGED),
    ("CharacterMappable", INTERNED_CHARACTER_MAPPABLE),
    ("Collection", INTERNED_COLLECTION),
    ("HasLen", INTERNED_HAS_LEN),
    ("Integer", INTERNED_INTEGER),
    ("Numeric", INTERNED_NUMERIC),
    ("SignedInteger", INTERNED_SIGNED_INTEGER),
    ("UnsignedInteger", INTERNED_UNSIGNED_INTEGER),
    ("Float", INTERNED_FLOAT),
    ("Ordered", INTERNED_ORDERED),
    ("Comparable", INTERNED_COMPARABLE),
    ("JAVA", INTERNED_JAVA_UPPER),
    ("default_val", INTERNED_DEFAULT_VAL),
    ("warn_on_err", INTERNED_WARN_ON_ERR),
    ("ignore", INTERNED_IGNORE),
    ("scient", INTERNED_SCIENT),
    ("hex", INTERNED_HEX),
    ("bin", INTERNED_BIN),
    ("octal", INTERNED_OCTAL),
    ("idents", INTERNED_IDENTS),
    ("cases", INTERNED_CASES),
    ("java", INTERNED_JAVA_LOWER),
    ("int", INTERNED_INT),
    ("unicode", INTERNED_UNICODE),
    ("Unknown", INTERNED_UNKNOWN),
    ("types", INTERNED_TYPES_LOWER),
    ("MAX", INTERNED_MAX_UPPER),
    ("MIN", INTERNED_MIN_UPPER),
    ("for", INTERNED_FOR),
    ("long", INTERNED_LONG),
    ("short", INTERNED_SHORT),
    ("byte", INTERNED_BYTE),
    ("float", INTERNED_FLOAT_LOWER),
    ("double", INTERNED_DOUBLE),
    ("boolean", INTERNED_BOOLEAN),
    ("String", INTERNED_STRING),
    ("usize", INTERNED_USIZE),
    ("isize", INTERNED_ISIZE),
    ("RUST", INTERNED_RUST_UPPER),
    ("rust", INTERNED_RUST_LOWER),
    ("PI", INTERNED_PI_UPPER),
    ("E", INTERNED_E_UPPER),
    ("TAU", INTERNED_TAU),
    ("FRAC_1_PI", INTERNED_FRAC_1_PI),
    ("FRAC_1_SQRT_2", INTERNED_FRAC_1_SQRT_2),
    ("FRAC_2_PI", INTERNED_FRAC_2_PI),
    ("FRAC_2_SQRT_PI", INTERNED_FRAC_2_SQRT_PI),
    ("FRAC_PI_2", INTERNED_FRAC_PI_2),
    ("FRAC_PI_3", INTERNED_FRAC_PI_3),
    ("FRAC_PI_4", INTERNED_FRAC_PI_4),
    ("FRAC_PI_6", INTERNED_FRAC_PI_6),
    ("FRAC_PI_8", INTERNED_FRAC_PI_8),
    ("LN_2", INTERNED_LN_2),
    ("LN_10", INTERNED_LN_10),
    ("LOG2_10", INTERNED_LOG2_10),
    ("LOG2_E", INTERNED_LOG2_E),
    ("LOG10_2", INTERNED_LOG10_2),
    ("LOG10_E", INTERNED_LOG10_E),
    ("SQRT_2", INTERNED_SQRT_2),
    ("GOLDEN_RATIO", INTERNED_GOLDEN_RATIO),
    ("EULER_GAMMA", INTERNED_EULER_GAMMA),
    ("BITS", INTERNED_BITS_UPPER),
    ("BYTES", INTERNED_BYTES_UPPER),
    ("RADIX", INTERNED_RADIX),
    ("DIGITS", INTERNED_DIGITS),
    ("MANTISSA_DIGITS", INTERNED_MANTISSA_DIGITS),
    ("EPSILON", INTERNED_EPSILON),
    ("INF", INTERNED_INF),
    ("NEG_INF", INTERNED_NEG_INF),
    ("NAN", INTERNED_NAN),
    ("MIN_POSITIVE", INTERNED_MIN_POSITIVE),
    ("SQRT_3", INTERNED_SQRT_3),
    ("SIGN_BITS", INTERNED_SIGN_BITS),
    ("EXPONENT_BITS", INTERNED_EXPONENT_BITS),
    ("SIGNIFICAND_BITS", INTERNED_SIGNIFICAND_BITS),
    ("STORED_SIGNIFICAND_BITS", INTERNED_STORED_SIGNIFICAND_BITS),
    ("EXPONENT_BIAS", INTERNED_EXPONENT_BIAS),
    ("MIN_NORMAL_EXPONENT", INTERNED_MIN_NORMAL_EXPONENT),
    ("MAX_NORMAL_EXPONENT", INTERNED_MAX_NORMAL_EXPONENT),
    ("MIN_SUBNORMAL_EXPONENT", INTERNED_MIN_SUBNORMAL_EXPONENT),
    ("NUL", INTERNED_NUL),
    ("SPACE", INTERNED_SPACE_UPPER),
    ("TAB", INTERNED_TAB_UPPER),
    ("NEWLINE", INTERNED_NEWLINE_UPPER),
    ("CARRIAGE_RETURN", INTERNED_CARRIAGE_RETURN_UPPER),
    (
        "REPLACEMENT_CHARACTER",
        INTERNED_REPLACEMENT_CHARACTER_UPPER,
    ),
    ("\t", INTERNED_TAB_VALUE),
    ("\n", INTERNED_NEWLINE_VALUE),
    ("\r", INTERNED_CARRIAGE_RETURN_VALUE),
    ("UTF8_MAX_BYTES", INTERNED_UTF8_MAX_BYTES),
    ("UTF8_MIN_BYTES", INTERNED_UTF8_MIN_BYTES),
    ("UTF8_MAX_BITS", INTERNED_UTF8_MAX_BITS),
    ("UTF8_MIN_BITS", INTERNED_UTF8_MIN_BITS),
    ("UTF16_MAX_BYTES", INTERNED_UTF16_MAX_BYTES),
    ("UTF16_MIN_BYTES", INTERNED_UTF16_MIN_BYTES),
    ("UTF16_MAX_BITS", INTERNED_UTF16_MAX_BITS),
    ("UTF16_MIN_BITS", INTERNED_UTF16_MIN_BITS),
    ("UTF16_MAX_CODE_UNITS", INTERNED_UTF16_MAX_CODE_UNITS),
    ("UTF16_MIN_CODE_UNITS", INTERNED_UTF16_MIN_CODE_UNITS),
    ("UTF32_BYTES", INTERNED_UTF32_BYTES),
    ("UTF32_BITS", INTERNED_UTF32_BITS),
    ("chrn", INTERNED_CHRN),
    ("max_numeric_bits", INTERNED_MAX_NUMERIC_BITS),
    ("virtual", INTERNED_VIRTUAL),
    ("funcs", INTERNED_FUNCS),
    ("math", INTERNED_MATH),
    ("serialize_as", INTERNED_SERIALIZE_AS),
    ("camelCase", INTERNED_CAMEL_CASE),
    ("UpperCamelCase", INTERNED_UPPER_CAMEL_CASE),
    ("snake_case", INTERNED_SNAKE_CASE),
    ("SCREAMING_SNAKE_CASE", INTERNED_SCREAMING_SNAKE_CASE),
    ("ignore_ident", INTERNED_IGNORE_IDENT),
    ("add", INTERNED_ADD),
    ("sub", INTERNED_SUB),
    ("div", INTERNED_DIV),
    ("mult", INTERNED_MULT),
    ("log", INTERNED_LOG),
    ("ilog", INTERNED_ILOG),
    ("abs", INTERNED_ABS),
    ("static_assert", INTERNED_STATIC_ASSERT),
    ("assert", INTERNED_ASSERT),
    ("Upper_Snake_Case", INTERNED_UPPER_SNAKE_CASE),
    ("err_on_warn", INTERNED_ERR_ON_WARN),
    ("len", INTERNED_LEN),
    ("ubigint", INTERNED_UBIGINT),
];

pub const INTERNER_PRELOAD_LEN: usize = (INTERNED_UBIGINT.inner().id + 1) as usize;

const _: () = {
    let mut i = 0;
    while i < PRELOADED_STRINGS.len() {
        assert!(PRELOADED_STRINGS[i].1.inner().id as usize == i);
        i += 1;
    }
};

#[derive(Debug)]
struct InternedOffsetData {
    /// Bytes occupied in `Intern`'s flat `Vec<u8>`
    range: Range<usize>,
    /// Whether or not `Self` is UTF-8
    is_utf8: bool,
}

//WARN: Growing contiguous byte storage can reallocate the entire buffer.
//
// (This rhymes)
/// Append-only interner for `chrn`
#[derive(Debug)]
pub struct Intern {
    id_map: HashMap<Vec<u8>, TaggedId<InternedId, MaybeUTF8Tag>>,
    id_map_offset_data: Vec<InternedOffsetData>,
    stored_bytes: Vec<u8>,
    // There has to be a better way.
}

pub const fn index_interner_typed(interned_id: InternedIdUTF8) -> &'static str {
    PRELOADED_STRINGS[interned_id.inner().id as usize].0
}
pub const fn index_interner(idx: usize) -> &'static str {
    PRELOADED_STRINGS[idx].0
}

const fn preloaded_strings_total_bytes() -> usize {
    let mut i = 0;
    let mut bytes = 0;
    while i < PRELOADED_STRINGS.len() {
        bytes += PRELOADED_STRINGS[i].0.len();
        i += 1;
    }
    bytes
}

impl Intern {
    /// Initializes with predefined strings
    pub fn init() -> Intern {
        let mut interner = Intern {
            id_map: HashMap::with_capacity(INTERNER_PRELOAD_LEN),
            stored_bytes: Vec::with_capacity(preloaded_strings_total_bytes()),
            id_map_offset_data: Vec::with_capacity(INTERNER_PRELOAD_LEN),
        };

        // Pre-loading every language required string literal
        for (s, id) in PRELOADED_STRINGS {
            interner.register(s, id);
        }

        interner
    }

    /// For registering compiler known interned strings
    fn register(&mut self, s: &str, id: InternedIdUTF8) {
        debug_assert_eq!(self.id_map_offset_data.len() as u32, id.inner().id);
        let interned = self.intern_str(s);
        debug_assert_eq!(interned, id);
    }

    /// Interns as UTF-8
    pub fn intern_str(&mut self, s: &str) -> InternedIdUTF8 {
        let id = self.intern_bytes_with_utf8(s.as_bytes(), true).inner();
        id.into_tagged::<UTF8Tag>()
    }

    /// Interns arbitrary bytes without asserting UTF-8 validity.
    pub fn intern_bytes(&mut self, bytes: &[u8]) -> TaggedId<InternedId, MaybeUTF8Tag> {
        self.intern_bytes_with_utf8(bytes, false)
    }

    /// Generates and interns a UTF-8 name not already stored
    pub fn intern_str_generated(&mut self) -> InternedIdUTF8 {
        let name = self.generate_string();
        self.intern_str(&name)
    }

    /// Generates a name not already stored in this interner and interns its bytes.
    pub fn intern_bytes_generated(&mut self) -> TaggedId<InternedId, MaybeUTF8Tag> {
        let name = self.generate_string();
        self.intern_bytes(name.as_bytes())
    }

    // NOTE: Insert mixer if necessary
    /// Locally generates random string not present in `Self`
    fn generate_string(&mut self) -> String {
        // stored_bytes varies the most so it's entrusted with this being random
        let choice = self.stored_bytes.len() % 3;
        let mut k = match choice {
            0 => self.stored_bytes.len(),
            1 => self.id_map_offset_data.len(),
            // 2
            _ => self.id_map.len(),
        };

        loop {
            let name = format!("__chrngen{k:X}");
            if !self.id_map.contains_key(name.as_bytes()) {
                return name;
            }
            k = k.wrapping_add(3);
        }
    }

    // Maybe should be pub so that intern_str isn't the only way to intern a utf8 validated str
    // Would be more dangerous though
    fn intern_bytes_with_utf8(
        &mut self,
        bytes: &[u8],
        known_utf8: bool,
    ) -> TaggedId<InternedId, MaybeUTF8Tag> {
        if let Some(id) = self.id_map.get(bytes) {
            self.id_map_offset_data[id.inner().id as usize].is_utf8 |= known_utf8;
            return *id;
        }
        debug_assert!(!known_utf8 || str::from_utf8(bytes).is_ok());

        let id =
            InternedId::new(self.id_map_offset_data.len() as u32).into_tagged::<MaybeUTF8Tag>();
        let start = self.stored_bytes.len();
        self.stored_bytes.extend_from_slice(bytes);
        self.id_map_offset_data.push(InternedOffsetData {
            range: start..self.stored_bytes.len(),
            is_utf8: known_utf8,
        });
        self.id_map.insert(bytes.to_vec(), id);
        id
    }

    /// Returns bytes if the tagged ID exists
    pub fn get_bytes<T: ArenaIndexTag>(&self, id: TaggedId<InternedId, T>) -> Option<&[u8]> {
        let data = self.id_map_offset_data.get(id.inner().id as usize)?;
        Some(&self.stored_bytes[data.range.clone()])
    }

    /// Returns bytes assuming the id exists
    pub fn extract_bytes<T: ArenaIndexTag>(&self, tagged: TaggedId<InternedId, T>) -> &[u8] {
        let data = &self.id_map_offset_data[tagged.inner().id as usize];
        &self.stored_bytes[data.range.clone()]
    }

    /// Returns `&str` if the id exists, trusting the UTF-8 guarantee.
    pub fn get_utf8_str(&self, id: InternedIdUTF8) -> Option<&str> {
        let bytes = self.get_bytes(id)?;
        Some(Self::assume_utf8(bytes, id))
    }

    /// Returns `&str`, assuming the `InternedIdUTF8` is valid.
    pub fn extract_utf8_str(&self, id: InternedIdUTF8) -> &str {
        let bytes = self.extract_bytes(id);
        Self::assume_utf8(bytes, id)
    }

    /// Appends `self` intern all of `other`'s stored strings
    pub fn append(&mut self, other: &Intern) {
        for i in INTERNER_PRELOAD_LEN..other.id_map_offset_data.len() {
            let bytes = &other.stored_bytes[other.id_map_offset_data[i].range.clone()];
            if other.id_map_offset_data[i].is_utf8 {
                // SAFETY: The other interner stored this entry as valid UTF-8.
                self.intern_str(unsafe { str::from_utf8_unchecked(bytes) });
            } else {
                self.intern_bytes(bytes);
            }
        }
    }

    /// Returns `InternedIdUTF8` if the given `&str` is found and is UTF-8 in metadata.
    pub fn get_interned_id_from_str(&self, s: &str) -> Option<InternedIdUTF8> {
        let id = self.id_map.get(s.as_bytes())?;
        self.id_map_offset_data[id.inner().id as usize]
            .is_utf8
            .then(|| id.inner().into_tagged::<UTF8Tag>())
    }

    // Not sure if this is actually the best way to do it.
    // Rust book mentions wrapping unsafe with safe, given a proper invariant so this is here.
    fn assume_utf8(bytes: &[u8], _: InternedIdUTF8) -> &str {
        // SAFETY: the UTF-8 tag denotes validity
        unsafe { str::from_utf8_unchecked(bytes) }
    }
}
