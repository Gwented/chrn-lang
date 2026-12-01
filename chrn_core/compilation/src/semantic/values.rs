// The value system of script would be simple but the serial does need this too so maybe re-use
// it?

use chrn_utils::id_types::{ExprId, InternedIdUTF8, SymbolId, TypeId, ValueId, ValueInfoId};
use lang::{
    chrn_classifier::{ChrnClassifiable, ChrnClassified},
    types::boundaries::TypeBoundaryFlags,
};

use crate::{
    script_compiler::ScriptCompiler,
    semantic::arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
};

// This is supposed to represent something like, let x = 4, where 4 may or may not have a constant
// value, 4 is the expression, and it's type is whatever is inferred
/// Metadata over `Value`
#[derive(Debug, Clone)]
pub struct ValueInfo {
    pub type_id: TypeId,
    pub expr_id: ExprId,
    pub const_val_id: Option<ValueId>,
}

impl ValueInfo {
    pub fn new(type_id: TypeId, expr_id: ExprId, const_val_id: Option<ValueId>) -> ValueInfo {
        ValueInfo {
            type_id,
            expr_id,
            const_val_id,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Value {
    // For > i128
    ArbitraryInt(ArbitraryIntKind),
    ArbitraryFloat(ArbitraryFloatKind),
    Bool(bool),
    Char(char),
    Func(SymbolId),
    Tuple(Vec<ValueInfoId>),
    List(Vec<ValueInfoId>),
    InternedStr(InternedIdUTF8),
    RuntimeStr(String),
    Unknown,
}

impl Value {
    //TEST:
    pub fn boundaries(&self) -> Option<TypeBoundaryFlags> {
        match self {
            Value::ArbitraryInt(_)
            | Value::ArbitraryFloat(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::Func(_)
            | Value::Tuple(_)
            | Value::List(_)
            | Value::InternedStr(_)
            | Value::RuntimeStr(_)
            | Value::Unknown => self.kind().boundaries(),
        }
    }

    pub fn kind(&self) -> ValueKind {
        match self {
            Value::ArbitraryInt(_) => ValueKind::I64,
            Value::ArbitraryFloat(_) => ValueKind::F64,
            Value::Bool(_) => ValueKind::Bool,
            Value::Char(_) => ValueKind::Char,
            Value::Tuple(_) => ValueKind::Tuple,
            Value::InternedStr(_) => ValueKind::InternedStr,
            Value::RuntimeStr(_) => ValueKind::RuntimeStr,
            Value::Func(_) => ValueKind::Func,
            Value::Unknown => ValueKind::Unknown,
            Value::List(_) => ValueKind::List,
        }
    }

    pub fn is_data_structure(&self, compiler: &ScriptCompiler) -> bool {
        match self {
            Value::List(_) |
            Value::Tuple(_) => true,
            Value::ArbitraryInt(_)
            | Value::ArbitraryFloat(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::InternedStr(_)
            // Should this be `None` or just `false`?
            | Value::Unknown
            | Value::RuntimeStr(_) => false,
            // This would depend
            Value::Func(sym_id) => todo!("Should not be used yet"),
        }
    }

    pub fn is_bool(&self) -> bool {
        match self {
            Value::Bool(_) => true,
            _ => false,
        }
    }
    // No
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ValueKind {
    BigInt,
    BigFloat,
    I64,
    U64,
    F64,
    Char,
    Func,
    Bool,
    Tuple,
    InternedStr,
    RuntimeStr,
    List,
    Unknown,
}

impl ValueKind {
    /// Returns valid boundary on `Some`
    /// On `None`, it means that the value has no actual boundary associated with it.
    ///
    /// NOTE: Since language concepts like tuples and arrays themselves actually have boundaries,
    /// those will be given, no recursive resolution related to the value is done so that should be
    /// handled accordingly externally.
    pub fn boundaries(self) -> Option<TypeBoundaryFlags> {
        match self {
            //WARN: They ARE both integers but not sure how to go about this abstraction
            // Please stop hallucinating type system semantics
            // No.
            ValueKind::U64 => Some(TypeBoundaryFlags::UNSIGNED_INTEGER),
            ValueKind::I64 | ValueKind::BigInt => Some(TypeBoundaryFlags::SIGNED_INTEGER),
            ValueKind::F64 | ValueKind::BigFloat => Some(TypeBoundaryFlags::FLOAT),
            ValueKind::Char => Some(TypeBoundaryFlags::CHAR),
            // Not sure if values themselves are a good interface for getting the boundary of a flag
            // Maybe this should stay an Option
            ValueKind::Bool => Some(TypeBoundaryFlags::BOOL),
            ValueKind::InternedStr | ValueKind::RuntimeStr => Some(TypeBoundaryFlags::STR),
            ValueKind::List | ValueKind::Tuple => Some(TypeBoundaryFlags::COLLECTION),
            // Should an `Unknown` boundary exist? That seems like it would complicate things
            ValueKind::Func | ValueKind::Unknown => None,
        }
    }
}

impl ChrnClassifiable for ValueKind {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            ValueKind::BigInt => ChrnClassified::BigInt,
            ValueKind::BigFloat => ChrnClassified::BigFloat,
            ValueKind::U64 => ChrnClassified::U64,
            ValueKind::I64 => ChrnClassified::I64,
            ValueKind::F64 => ChrnClassified::F64,
            ValueKind::Char => ChrnClassified::Char,
            ValueKind::Tuple => ChrnClassified::Tuple,
            ValueKind::Bool => ChrnClassified::Bool,
            ValueKind::InternedStr | ValueKind::RuntimeStr => ChrnClassified::Str,
            ValueKind::Unknown => ChrnClassified::Unknown,
            ValueKind::List => ChrnClassified::List,
            ValueKind::Func => ChrnClassified::Func,
        }
    }
}
