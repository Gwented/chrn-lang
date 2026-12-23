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

pub const INTERNED_SELF: InternedId = InternedId::new(0);
pub const INTERNED_STRUCT: InternedId = InternedId::new(1);
pub const INTERNED_ENUM: InternedId = InternedId::new(2);
pub const INTERNED_IMPORT: InternedId = InternedId::new(3);
pub const INTERNED_EXPORT: InternedId = InternedId::new(4);
pub const INTERNED_BIND: InternedId = InternedId::new(5);
pub const INTERNED_ALIAS: InternedId = InternedId::new(6);
pub const INTERNED_LET: InternedId = InternedId::new(7);
pub const INTERNED_CHANGE: InternedId = InternedId::new(8);
pub const INTERNED_AS: InternedId = InternedId::new(9);
pub const INTERNED_FRONT: InternedId = InternedId::new(10);
pub const INTERNED_NEST: InternedId = InternedId::new(11);
pub const INTERNED_COMPLEX: InternedId = InternedId::new(12);
pub const INTERNED_OVERRIDE: InternedId = InternedId::new(13);
pub const INTERNED_TRUE: InternedId = InternedId::new(14);
pub const INTERNED_FALSE: InternedId = InternedId::new(15);
pub const INTERNED_IS_EMPTY: InternedId = InternedId::new(16);
pub const INTERNED_IS_WHITESPACE: InternedId = InternedId::new(17);
pub const INTERNED_RANGE: InternedId = InternedId::new(18);
pub const INTERNED_STARTSW: InternedId = InternedId::new(19);
pub const INTERNED_ENDSW: InternedId = InternedId::new(20);
pub const INTERNED_CONTAINS: InternedId = InternedId::new(21);
pub const INTERNED_EQUALS: InternedId = InternedId::new(22);
pub const INTERNED_I8: InternedId = InternedId::new(23);
pub const INTERNED_U8: InternedId = InternedId::new(24);
pub const INTERNED_I16: InternedId = InternedId::new(25);
pub const INTERNED_U16: InternedId = InternedId::new(26);
pub const INTERNED_F16: InternedId = InternedId::new(27);
pub const INTERNED_I32: InternedId = InternedId::new(28);
pub const INTERNED_U32: InternedId = InternedId::new(29);
pub const INTERNED_F32: InternedId = InternedId::new(30);
pub const INTERNED_I64: InternedId = InternedId::new(31);
pub const INTERNED_U64: InternedId = InternedId::new(32);
pub const INTERNED_F64: InternedId = InternedId::new(33);
pub const INTERNED_I128: InternedId = InternedId::new(34);
pub const INTERNED_U128: InternedId = InternedId::new(35);
pub const INTERNED_F128: InternedId = InternedId::new(36);
pub const INTERNED_IPTR: InternedId = InternedId::new(37);
pub const INTERNED_UPTR: InternedId = InternedId::new(38);
pub const INTERNED_BOOL: InternedId = InternedId::new(39);
pub const INTERNED_NIL: InternedId = InternedId::new(40);
pub const INTERNED_CHAR: InternedId = InternedId::new(41);
pub const INTERNED_STR: InternedId = InternedId::new(42);
pub const INTERNED_BIGINT: InternedId = InternedId::new(43);
pub const INTERNED_BIGFLOAT: InternedId = InternedId::new(44);
pub const INTERNED_LIST: InternedId = InternedId::new(45);
pub const INTERNED_SET: InternedId = InternedId::new(46);
pub const INTERNED_MAP: InternedId = InternedId::new(47);
pub const INTERNED_TUPLE: InternedId = InternedId::new(48);
pub const INTERNED_RUNTIME: InternedId = InternedId::new(49);
pub const INTERNED_CORE: InternedId = InternedId::new(50);
pub const INTERNED_IN: InternedId = InternedId::new(51);
pub const INTERNED_RANGED: InternedId = InternedId::new(52);
pub const INTERNED_CHARACTER_MAPPABLE: InternedId = InternedId::new(53);
pub const INTERNED_COLLECTION: InternedId = InternedId::new(54);
pub const INTERNED_HAS_LEN: InternedId = InternedId::new(55);
pub const INTERNED_INTEGER: InternedId = InternedId::new(56);
pub const INTERNED_NUMERIC: InternedId = InternedId::new(57);
pub const INTERNED_SIGNED_INTEGER: InternedId = InternedId::new(58);
pub const INTERNED_UNSIGNED_INTEGER: InternedId = InternedId::new(59);
pub const INTERNED_FLOAT: InternedId = InternedId::new(60);
pub const INTERNED_ORDERED: InternedId = InternedId::new(61);
pub const INTERNED_COMPARABLE: InternedId = InternedId::new(62);
pub const INTERNED_JAVA_UPPER: InternedId = InternedId::new(63);
pub const INTERNED_DEFAULT_VAL: InternedId = InternedId::new(64);
pub const INTERNED_WARN: InternedId = InternedId::new(65);
pub const INTERNED_IGNORE: InternedId = InternedId::new(66);
pub const INTERNED_SCIENT: InternedId = InternedId::new(67);
pub const INTERNED_HEX: InternedId = InternedId::new(68);
pub const INTERNED_BIN: InternedId = InternedId::new(69);
pub const INTERNED_OCTAL: InternedId = InternedId::new(70);
pub const INTERNED_IDENTS: InternedId = InternedId::new(71);
pub const INTERNED_CASES: InternedId = InternedId::new(72);
pub const INTERNED_JAVA_LOWER: InternedId = InternedId::new(73);
pub const INTERNED_INT: InternedId = InternedId::new(74);
pub const INTERNED_UNICODE: InternedId = InternedId::new(75);
pub const INTERNED_UNKNOWN: InternedId = InternedId::new(76);
pub const INTERNED_TYPES_LOWER: InternedId = InternedId::new(77);
pub const INTERNED_MAX_UPPER: InternedId = InternedId::new(78);
pub const INTERNED_MIN_UPPER: InternedId = InternedId::new(79);
pub const INTERNED_FOR: InternedId = InternedId::new(80);
pub const INTERNED_LONG: InternedId = InternedId::new(81);
pub const INTERNED_SHORT: InternedId = InternedId::new(82);
pub const INTERNED_BYTE: InternedId = InternedId::new(83);
pub const INTERNED_FLOAT_LOWER: InternedId = InternedId::new(84);
pub const INTERNED_DOUBLE: InternedId = InternedId::new(85);
pub const INTERNED_BOOLEAN: InternedId = InternedId::new(86);
pub const INTERNED_STRING: InternedId = InternedId::new(87);
pub const INTERNED_USIZE: InternedId = InternedId::new(88);
pub const INTERNED_ISIZE: InternedId = InternedId::new(89);
pub const INTERNED_RUST_UPPER: InternedId = InternedId::new(90);
pub const INTERNED_RUST_LOWER: InternedId = InternedId::new(91);
pub const INTERNED_PI_UPPER: InternedId = InternedId::new(92);
pub const INTERNED_E_UPPER: InternedId = InternedId::new(93);
pub const INTERNED_TAU: InternedId = InternedId::new(94);
pub const INTERNED_FRAC_1_PI: InternedId = InternedId::new(95);
pub const INTERNED_FRAC_1_SQRT_2: InternedId = InternedId::new(96);
pub const INTERNED_FRAC_2_PI: InternedId = InternedId::new(97);
pub const INTERNED_FRAC_2_SQRT_PI: InternedId = InternedId::new(98);
pub const INTERNED_FRAC_PI_2: InternedId = InternedId::new(99);
pub const INTERNED_FRAC_PI_3: InternedId = InternedId::new(100);
pub const INTERNED_FRAC_PI_4: InternedId = InternedId::new(101);
pub const INTERNED_FRAC_PI_6: InternedId = InternedId::new(102);
pub const INTERNED_FRAC_PI_8: InternedId = InternedId::new(103);
pub const INTERNED_LN_2: InternedId = InternedId::new(104);
pub const INTERNED_LN_10: InternedId = InternedId::new(105);
pub const INTERNED_LOG2_10: InternedId = InternedId::new(106);
pub const INTERNED_LOG2_E: InternedId = InternedId::new(107);
pub const INTERNED_LOG10_2: InternedId = InternedId::new(108);
pub const INTERNED_LOG10_E: InternedId = InternedId::new(109);
pub const INTERNED_SQRT_2: InternedId = InternedId::new(110);
pub const INTERNED_GOLDEN_RATIO: InternedId = InternedId::new(111);
pub const INTERNED_EULER_GAMMA: InternedId = InternedId::new(112);
pub const INTERNED_BITS_UPPER: InternedId = InternedId::new(113);
pub const INTERNED_BYTES_UPPER: InternedId = InternedId::new(114);
pub const INTERNED_RADIX: InternedId = InternedId::new(115);
pub const INTERNED_DIGITS: InternedId = InternedId::new(116);
pub const INTERNED_MANTISSA_DIGITS: InternedId = InternedId::new(117);
pub const INTERNED_EPSILON: InternedId = InternedId::new(118);
pub const INTERNED_INF: InternedId = InternedId::new(119);
pub const INTERNED_NEG_INF: InternedId = InternedId::new(120);
pub const INTERNED_NAN: InternedId = InternedId::new(121);
pub const INTERNED_MIN_POSITIVE: InternedId = InternedId::new(122);
pub const INTERNED_SQRT_3: InternedId = InternedId::new(123);
pub const INTERNED_SIGN_BITS: InternedId = InternedId::new(124);
pub const INTERNED_EXPONENT_BITS: InternedId = InternedId::new(125);
pub const INTERNED_SIGNIFICAND_BITS: InternedId = InternedId::new(126);
pub const INTERNED_STORED_SIGNIFICAND_BITS: InternedId = InternedId::new(127);
pub const INTERNED_EXPONENT_BIAS: InternedId = InternedId::new(128);
pub const INTERNED_MIN_NORMAL_EXPONENT: InternedId = InternedId::new(129);
pub const INTERNED_MAX_NORMAL_EXPONENT: InternedId = InternedId::new(130);
pub const INTERNED_MIN_SUBNORMAL_EXPONENT: InternedId = InternedId::new(131);
pub const INTERNED_NUL: InternedId = InternedId::new(132);
pub const INTERNED_SPACE_UPPER: InternedId = InternedId::new(133);
pub const INTERNED_TAB_UPPER: InternedId = InternedId::new(134);
pub const INTERNED_NEWLINE_UPPER: InternedId = InternedId::new(135);
pub const INTERNED_CARRIAGE_RETURN_UPPER: InternedId = InternedId::new(136);
pub const INTERNED_REPLACEMENT_CHARACTER_UPPER: InternedId = InternedId::new(137);
pub const INTERNED_TAB_VALUE: InternedId = InternedId::new(138);
pub const INTERNED_NEWLINE_VALUE: InternedId = InternedId::new(139);
pub const INTERNED_CARRIAGE_RETURN_VALUE: InternedId = InternedId::new(140);
pub const INTERNED_UTF8_MAX_BYTES: InternedId = InternedId::new(141);
pub const INTERNED_UTF8_MIN_BYTES: InternedId = InternedId::new(142);
pub const INTERNED_UTF8_MAX_BITS: InternedId = InternedId::new(143);
pub const INTERNED_UTF8_MIN_BITS: InternedId = InternedId::new(144);
pub const INTERNED_UTF16_MAX_BYTES: InternedId = InternedId::new(145);
pub const INTERNED_UTF16_MIN_BYTES: InternedId = InternedId::new(146);
pub const INTERNED_UTF16_MAX_BITS: InternedId = InternedId::new(147);
pub const INTERNED_UTF16_MIN_BITS: InternedId = InternedId::new(148);
pub const INTERNED_UTF16_MAX_CODE_UNITS: InternedId = InternedId::new(149);
pub const INTERNED_UTF16_MIN_CODE_UNITS: InternedId = InternedId::new(150);
pub const INTERNED_UTF32_BYTES: InternedId = InternedId::new(151);
pub const INTERNED_UTF32_BITS: InternedId = InternedId::new(152);
pub const INTERNED_CHRN: InternedId = InternedId::new(153);
pub const INTERNED_MAX_NUMERIC_BITS: InternedId = InternedId::new(154);
pub const INTERNED_VIRTUAL: InternedId = InternedId::new(155);
pub const INTERNED_FUNCS: InternedId = InternedId::new(156);
pub const INTERNED_MATH: InternedId = InternedId::new(157);
pub const INTERNED_SERIALIZE_AS: InternedId = InternedId::new(158);
pub const INTERNED_CAMEL_CASE: InternedId = InternedId::new(159);
pub const INTERNED_UPPER_CAMEL_CASE: InternedId = InternedId::new(160);
pub const INTERNED_SNAKE_CASE: InternedId = InternedId::new(161);
pub const INTERNED_SCREAMING_SNAKE_CASE: InternedId = InternedId::new(162);
pub const INTERNED_IGNORE_IDENT: InternedId = InternedId::new(163);
pub const INTERNED_ADD: InternedId = InternedId::new(164);
pub const INTERNED_SUB: InternedId = InternedId::new(165);
pub const INTERNED_DIV: InternedId = InternedId::new(166);
pub const INTERNED_MULT: InternedId = InternedId::new(167);
pub const INTERNED_LOG: InternedId = InternedId::new(168);
pub const INTERNED_ILOG: InternedId = InternedId::new(169);
pub const INTERNED_ABS: InternedId = InternedId::new(170);
pub const INTERNED_STATIC_ASSERT: InternedId = InternedId::new(171);
pub const INTERNED_ASSERT: InternedId = InternedId::new(172);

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
pub static PRELOADED_STRINGS: [(&str, InternedId); INTERNER_PRELOAD_LEN] = [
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
    ("BigInt", INTERNED_BIGINT),
    ("BigFloat", INTERNED_BIGFLOAT),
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
    ("warn", INTERNED_WARN),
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
];

pub const INTERNER_PRELOAD_LEN: usize = (INTERNED_ASSERT.id + 1) as usize;

#[derive(Debug)]
struct InternedOffsetData {
    /// Bytes occupied in `Intern`'s flat `Vec<u8>`
    // u32?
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
    /// Creates interner that pre-loads itself with all defined interned string literals.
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
    fn register(&mut self, s: &str, id: InternedId) {
        debug_assert_eq!(self.id_map_offset_data.len() as u32, id.id);
        let interned = self.intern_str(s);
        debug_assert_eq!(interned.inner(), id);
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
