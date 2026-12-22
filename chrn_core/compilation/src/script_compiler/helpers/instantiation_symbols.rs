//! Instantiations in this context represent compile-time constructable types that are based off of
//! the `Symbol` type.
//!
//! These mainly exist to allow for `script_compiler.rs` to procedurally instantiate types.
use chrn_utils::id_types::{AstId, InternedIdUTF8, SymbolId, id_tags::TaggedId};
use dashu_float::DBig;
use dashu_int::IBig;
use lang::types::{
    boundaries::TypeBoundaryFlags, builtins::BuiltinType, externs::ExternPlatformType,
};

use crate::{
    id_tag_decls::FuncDefTag,
    lookup::scopes::scopes_concepts::{AssociatedScopeKind, ScopeType},
    semantic::{
        arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
        hir::{
            hir_impls::FuncSpecificType,
            hir_symbols::{
                BuiltinFuncKind, FuncDef, FuncDefKind, Symbol, SymbolKind, SymbolOrigin,
                hir_funcs::{
                    FuncArg, FuncArgLayout, FuncArgTypeConstraint, FuncArgValConstraint,
                    HigherFuncArgConstraint,
                },
            },
        },
        values::Value,
    },
};

/// Compile-time schema for `SymbolOrigin`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstantiationSymbolOrigin {
    /// Has no ID associated
    Compiler,
    // I used the word land unprompted. Welcome back Clause.
    /// Should be set to what `ModuleId` `core` lands on
    Core,
}

// Holds only const applicable data so that procedural generation can be done
/// Compile-time schema for `Symbol`
#[derive(Debug)]
pub struct InstantiationSymbolBase {
    pub name_id: InternedIdUTF8,
    pub sym_origin: InstantiationSymbolOrigin,
    /// Namespace symbols require a scope. Types with empty or absent namespaces have no scope.
    pub ns: Option<InstantiationNamespace>,
    pub scope_origin: ScopeType,
    pub is_priv: bool,
    pub kind: InstantiationSymbolKind,
}

impl InstantiationSymbolBase {
    pub const fn new(
        name_id: InternedIdUTF8,
        sym_origin: InstantiationSymbolOrigin,
        scope_origin: ScopeType,
        ns: Option<InstantiationNamespace>,
        is_priv: bool,
        kind: InstantiationSymbolKind,
    ) -> Self {
        Self {
            name_id,
            sym_origin,
            ns,
            scope_origin,
            is_priv,
            kind,
        }
    }

    /// Converts to `Symbol` using the already present metadata
    ///
    /// This still expects `SymbolOrigin` to be given even though `InstantiationSymbolOrigin`
    /// is present due to the instantiation variants sometimes expecting external actions be taken
    /// on the instantion version to GET `SymbolOrigin`.
    pub fn to_sym(
        &self,
        sym_id: SymbolId,
        ast_id: Option<AstId>,
        associated_scope: Option<AssociatedScopeKind>,
        // Still expects `SymbolOrigin` to be given even though
        sym_origin: SymbolOrigin,
        kind: SymbolKind,
    ) -> Symbol {
        Symbol::new(
            self.name_id,
            sym_id,
            ast_id,
            sym_origin,
            self.is_priv,
            associated_scope,
            self.scope_origin,
            kind,
        )
    }
}

/// Compile-time schema for `SymbolKind`
#[derive(Debug)]
pub enum InstantiationSymbolKind {
    Namespace,
    Variable(InstantiationVar),
    Type(InstantiationType),
    ExternType(ExternPlatformType),
}

// Exists with only one field just so that there is an explicit type. Is still just used as a
// static array.
/// Compile-time contents of a symbol's associated scope
#[derive(Debug)]
pub struct InstantiationNamespace {
    pub ns: &'static [InstantiationSymbolBase],
}

impl InstantiationNamespace {
    pub const fn new(ns: &'static [InstantiationSymbolBase]) -> Self {
        Self { ns }
    }
}

/// Compile-time schema for `VarDef`
#[derive(Debug)]
pub struct InstantiationVar {
    // It needs a symbol to exist so this is ok since the symbol would have the
    // identifier already
    // Would need a symbol to exist to use `InstantiationVariable` so we can expect
    // pub name_id: InternedIdUTF8,
    pub ty: InstantiationTypeKind,
    pub val: InstantiationValueKind,
}

impl InstantiationVar {
    pub const fn new(ty: InstantiationTypeKind, val: InstantiationValueKind) -> Self {
        Self { ty, val }
    }
}

/// Compile-time schema for `Type`
#[derive(Debug, Clone)]
pub struct InstantiationType {
    pub kind: InstantiationTypeKind,
}

impl InstantiationType {
    pub const fn new(kind: InstantiationTypeKind) -> Self {
        Self { kind }
    }
}

/// Compile-time schema for `Type`
#[derive(Debug, Clone)]
pub enum InstantiationTypeKind {
    BuiltinType(BuiltinType),
    Func(InstantiationFunc),
    Boundary(TypeBoundaryFlags),
}

/// Compile-time schema for `FuncDef`
#[derive(Debug, Clone)]
pub struct InstantiationFunc {
    pub kind: BuiltinFuncKind,
    pub type_constraints: TypeBoundaryFlags,
    pub affects_type_constraint: bool,
    pub arg_layout: InstantiationFuncArgLayout,
}

impl InstantiationFunc {
    pub const fn new(
        kind: BuiltinFuncKind,
        type_constraints: TypeBoundaryFlags,
        affects_type_constraint: bool,
        arg_layout: InstantiationFuncArgLayout,
    ) -> Self {
        Self {
            kind,
            type_constraints,
            affects_type_constraint,
            arg_layout,
        }
    }

    pub fn to_func_def(
        &self,
        sym_id: TaggedId<SymbolId, FuncDefTag>,
        name_id: InternedIdUTF8,
    ) -> FuncDef {
        FuncDef::new(
            sym_id,
            name_id,
            self.kind,
            self.type_constraints,
            self.arg_layout.to_arg_layout(),
            self.affects_type_constraint,
            Vec::new(),
        )
    }
}

/// Compile-time schema for `FuncDefKind`
#[derive(Debug, Clone)]
pub enum InstantiationFuncDefKind {
    Instances,
}

/// Compile-time schema for `FuncArgLayout`
#[derive(Debug, Clone)]
pub struct InstantiationFuncArgLayout {
    pub args: &'static [InstantiationFuncArg],
    pub higher_arg_constraints: &'static [HigherFuncArgConstraint],
}

impl InstantiationFuncArgLayout {
    pub const fn new(
        args: &'static [InstantiationFuncArg],
        higher_arg_constraints: &'static [HigherFuncArgConstraint],
    ) -> Self {
        Self {
            args,
            higher_arg_constraints,
        }
    }

    fn to_arg_layout(&self) -> FuncArgLayout {
        let args = self
            .args
            .iter()
            .map(|arg| FuncArg::new(arg.ty_constraints.to_vec(), arg.val_constraints.to_vec()))
            .collect();
        FuncArgLayout::new(args, self.higher_arg_constraints.to_vec())
    }
}

/// Compile-time schema for `FuncArg`
#[derive(Debug)]
pub struct InstantiationFuncArg {
    pub ty_constraints: &'static [FuncArgTypeConstraint],
    pub val_constraints: &'static [FuncArgValConstraint],
}

impl InstantiationFuncArg {
    pub const fn new(
        ty_constraints: &'static [FuncArgTypeConstraint],
        val_constraints: &'static [FuncArgValConstraint],
    ) -> Self {
        Self {
            ty_constraints,
            val_constraints,
        }
    }
}

/// Compile-time schema for `Value`
#[derive(Debug, Clone)]
pub enum InstantiationValueKind {
    BigInt(IBig),
    BigFloat(DBig),
    I64(i64),
    U64(u64),
    F64(f64),
    Bool(bool),
    Char(char),
    // Function!
    // Func(SymbolId),
    // Tuple(Vec<InstantiationValueKind>),
    // Array(Vec<InstantiationValueKind>),
    Str(InternedIdUTF8),
}

impl InstantiationValueKind {
    /// Converts `Self` to a `Value` type
    pub fn to_val(&self) -> Value {
        match self {
            InstantiationValueKind::BigInt(val) => {
                Value::ArbitraryInt(ArbitraryIntKind::BigInt(val.clone()))
            }
            //NOTE: Not. Not. BitNot. <- What did this mean? Oh the copy. Oh. Oh no.
            InstantiationValueKind::BigFloat(val) => {
                Value::ArbitraryFloat(ArbitraryFloatKind::BigFloat(val.clone()))
            }
            InstantiationValueKind::I64(val) => Value::ArbitraryInt(ArbitraryIntKind::I64(*val)),
            InstantiationValueKind::U64(val) => Value::ArbitraryInt(ArbitraryIntKind::U64(*val)),
            InstantiationValueKind::F64(val) => {
                Value::ArbitraryFloat(ArbitraryFloatKind::F64(*val))
            }
            InstantiationValueKind::Bool(b) => Value::Bool(*b),
            InstantiationValueKind::Char(c) => Value::Char(*c),
            InstantiationValueKind::Str(id) => Value::InternedStr(*id),
        }
    }
}
