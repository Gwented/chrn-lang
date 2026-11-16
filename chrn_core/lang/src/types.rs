pub mod boundaries;
pub mod builtins;
pub mod externs;

#[derive(Debug)]
pub enum BuiltinTypeMetadataKind {
    Integer(IntegerMetadata),
    Float(FloatMetadata),
    // May do more with these
    Str,
    Char,
    Bool,
    Nil,
    List,
    Set,
    Map,
    Tuple,
    Runtime,
    //TODO: Maybe I don't know yet
    // Func(SymbolId),
    // Tuple(Vec<ValueInfoId>),
    // List(Vec<ValueInfoId>),
    // Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegerMetadataValue {
    I64(i64),
    U64(u64),
    I128(i128),
    U128(u128),
    Inf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloatMetadataValue {
    F64(f64),
    /// Exact value `significand * 2^exponent`.
    Binary {
        significand: i128,
        exponent: u32,
    },
    Inf,
}

//NOTE: May re-use `IntegerRangeKind`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntegerMetadata {
    pub min: IntegerMetadataValue,
    pub max: IntegerMetadataValue,
}

impl IntegerMetadata {
    pub const fn new(min: IntegerMetadataValue, max: IntegerMetadataValue) -> Self {
        Self { min, max }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatMetadata {
    pub min: FloatMetadataValue,
    pub max: FloatMetadataValue,
}

impl FloatMetadata {
    pub const fn new(min: FloatMetadataValue, max: FloatMetadataValue) -> Self {
        Self { min, max }
    }
}

impl From<IntegerMetadata> for BuiltinTypeMetadataKind {
    fn from(v: IntegerMetadata) -> Self {
        BuiltinTypeMetadataKind::Integer(v)
    }
}

impl From<FloatMetadata> for BuiltinTypeMetadataKind {
    fn from(v: FloatMetadata) -> Self {
        BuiltinTypeMetadataKind::Float(v)
    }
}
