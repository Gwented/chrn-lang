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

/// Options for `Value`'s `reduce_to` method
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueReduceToOptions {
    /// Reduce `Self` the amount of times given
    Depth(u32),
    /// Reduce `Self` to the most simplified form possible
    Fully,
}

impl ValueReduceToOptions {
    /// Returns `true` if `Self` expects no depth to be traversed
    pub fn has_zero_depth(self) -> bool {
        match self {
            ValueReduceToOptions::Depth(d) => d == 0,
            ValueReduceToOptions::Fully => false,
        }
    }
}

#[derive(Debug)]
pub enum ValueReduceToOutput<'a> {
    Val(&'a Value),
    /// All `Value` types are `List`
    Lists(Vec<&'a Value>),
    /// All `Value` types are `Tuple`
    Tuples(Vec<&'a Value>),
}

#[derive(Debug, Clone, Copy)]
enum Choice {
    List,
    Tuple,
}

// pub enum ValueReduceToOutput {
//     FullyReduced,
//     NotFullyReduced,
// }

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

    pub fn is_composite(&self, compiler: &ScriptCompiler) -> bool {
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

    // Want to return a reference to the most granular orientation of a value
    // pub fn reduce_to(
    //     compiler: &ScriptCompiler,
    //     mut current_val_id: ValueId,
    //     opt: ValueReduceToOptions,
    // ) -> (ValueId, ValueReduceToOutput) {
    //     let mut depth: u32 = 0;
    //
    //     loop {
    //         match &compiler.vals[current_val_id] {
    //             Value::ArbitraryInt(_)
    //             | Value::ArbitraryFloat(_)
    //             | Value::Bool(_)
    //             | Value::Char(_)
    //             | Value::InternedStr(_)
    //             | Value::Unknown
    //             | Value::RuntimeStr(_) => return current_val_id,
    //             Value::Func(symbol_id) => todo!("Please dont use functions yet :("),
    //             Value::Tuple(value_info_ids) => todo!(),
    //             Value::List(value_info_ids) => todo!(),
    //         }
    //
    //         if let ValueReduceToOptions::Depth(required_depth) = opt {
    //             if depth == required_depth {
    //                 break;
    //             }
    //         }
    //     }
    //
    //     (current_val_id, ValueReduceToOutput::FullyReduced)
    // }

    // TODO:
    // A property where a type such as List<List<List<i32>>> can be lowered to it's identity,
    // List<List<i32>> and List<i32>.
    // Let C = Composite.
    // A scalar as input or a depth of 0 in any context is an identity.
    // C<T> is an identity. (Will probably return Vec<C<T>> anyways even though only one list)
    // C<C<T>> with a depth > 0 can only return Vec<C<T>>.
    // C<C<C<T>>> at depth = 1 returns Vec<C<C<T>>, depth = 2 returns Vec<C<T>> and so on.
    // For composites that warrant a Vec return,

    //reduce_with_depth(...)?
    //
    // May consider returning a tuple where (Self, bool) has a bool representing if the depth was
    // fully met
    /// Returns a reduced `Self` depending on the given options.
    pub fn reduce(
        &self,
        compiler: &ScriptCompiler,
        opt: ValueReduceToOptions,
        depth: u32,
    ) -> ValueReduceToOutput<'_> {
        if opt.has_zero_depth() {
            return ValueReduceToOutput::Val(self);
        }

        let mut depth = 0;

        match self {
            Value::ArbitraryInt(_)
            | Value::ArbitraryFloat(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::InternedStr(_)
            | Value::Unknown
            | Value::RuntimeStr(_) => return ValueReduceToOutput::Val(self),
            Value::List(val_info_ids) | Value::Tuple(val_info_ids) => {
                //TODO: Not used yet (May never be used) IGNORE THIS
                todo!();
                let choice = if let Value::List(_) = self {
                    Choice::List
                } else {
                    Choice::Tuple
                };
                // If we should begin collecting outputs.
                let mut at_end = match opt {
                    ValueReduceToOptions::Depth(max) => depth + 1 == max,
                    ValueReduceToOptions::Fully => false,
                };

                //WARN: This is not possible since empty lists are hard errors currently
                //
                if val_info_ids.is_empty() {
                    todo!();
                    return ValueReduceToOutput::Val(self);
                }

                if at_end {
                } else {
                }

                let mut importants: Vec<&[ValueInfoId]> = Vec::new();

                for val_info_id in val_info_ids.iter().copied() {
                    //TODO: Is list checks to know if we should start collecting. We ONLY start
                    //doing so if the next !list or we're at the last depth.
                    let current_val_info = &compiler.val_infos[val_info_id];

                    let Some(const_val_id) = current_val_info.const_val_id else {
                        todo!();
                        return ValueReduceToOutput::Val(self);
                    };

                    let current_val = &compiler.vals[const_val_id];

                    match current_val {
                        //scalars
                        Value::ArbitraryInt(_)
                        | Value::ArbitraryFloat(_)
                        | Value::Bool(_)
                        | Value::Char(_)
                        | Value::RuntimeStr(_)
                        | Value::InternedStr(_) => {
                            todo!();
                            return ValueReduceToOutput::Val(self);
                        }
                        // I don't think functions are supposed to be values at all. Like at all.
                        // Like Like Like
                        Value::Func(symbol_id) => todo!(),
                        Value::List(val_info_ids) => {
                            if at_end {
                                importants.push(val_info_ids);
                            } else {
                                todo!()
                            }
                        }
                        Value::Tuple(val_info_ids) => {
                            if at_end {
                                importants.push(val_info_ids);
                            } else {
                                todo!()
                            }
                        }
                        // Proven to be const above
                        Value::Unknown => unreachable!(),
                    }
                }
                todo!()
            }
            Value::Func(symbol_id) => todo!(),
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
