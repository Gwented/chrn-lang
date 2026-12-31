use chrn_utils::id_types::{DirectiveId, TypeId};
use lang::types::builtins::BuiltinTypeKind;

use crate::semantic::hir::hir_directives::DirectiveUnparameterized;

// -- CORE TYPE CONSTANTS --
//NOTE: I think these can be removed. Maybe. I don't know actually.
//No they can't. But we should put this elsewhere. core_constants
pub const CORE_I8: TypeId = TypeId::new(0);
pub const CORE_U8: TypeId = TypeId::new(1);
pub const CORE_I16: TypeId = TypeId::new(2);
pub const CORE_U16: TypeId = TypeId::new(3);
pub const CORE_F16: TypeId = TypeId::new(4);
pub const CORE_I32: TypeId = TypeId::new(5);
pub const CORE_U32: TypeId = TypeId::new(6);
pub const CORE_F32: TypeId = TypeId::new(7);
pub const CORE_I64: TypeId = TypeId::new(8);
pub const CORE_U64: TypeId = TypeId::new(9);
pub const CORE_F64: TypeId = TypeId::new(10);
pub const CORE_I128: TypeId = TypeId::new(11);
pub const CORE_U128: TypeId = TypeId::new(12);
pub const CORE_F128: TypeId = TypeId::new(13);
pub const CORE_IPTR: TypeId = TypeId::new(14);
pub const CORE_UPTR: TypeId = TypeId::new(15);
pub const CORE_STR: TypeId = TypeId::new(16);
pub const CORE_CHAR: TypeId = TypeId::new(17);
pub const CORE_NIL: TypeId = TypeId::new(18);
pub const CORE_BOOL: TypeId = TypeId::new(19);
pub const CORE_BIGINT: TypeId = TypeId::new(20);
pub const CORE_BIGFLOAT: TypeId = TypeId::new(21);
//NOTE: DATASTRUCTS ADDED
// pub const CORE_LIST: TypeId = TypeId::new(22);
// pub const CORE_SET: TypeId = TypeId::new(23);
// pub const CORE_MAP: TypeId = TypeId::new(24);
// pub const CORE_TUPLE: TypeId = TypeId::new(25);
//NOTE: DATASTRUCTS ADDED
pub const CORE_RUNTIME: TypeId = TypeId::new(22);
pub const CORE_UBIGINT: TypeId = TypeId::new(23);
// This particular type has no identifier because it's not a real type beyond being a signifier.
pub const CORE_UNKNOWN: TypeId = TypeId::new(24);
// pub const CORE_CHARACTER_MAPPABLE: TypeId = TypeId::new(25);

/// Returns the compile-time `TypeId` for a built-in type
pub const fn builtin_ty_to_id(ty: BuiltinTypeKind) -> TypeId {
    match ty {
        BuiltinTypeKind::I8 => CORE_I8,
        BuiltinTypeKind::U8 => CORE_U8,
        BuiltinTypeKind::I16 => CORE_I16,
        BuiltinTypeKind::U16 => CORE_U16,
        BuiltinTypeKind::F16 => CORE_F16,
        BuiltinTypeKind::I32 => CORE_I32,
        BuiltinTypeKind::U32 => CORE_U32,
        BuiltinTypeKind::F32 => CORE_F32,
        BuiltinTypeKind::I64 => CORE_I64,
        BuiltinTypeKind::U64 => CORE_U64,
        BuiltinTypeKind::F64 => CORE_F64,
        BuiltinTypeKind::I128 => CORE_I128,
        BuiltinTypeKind::U128 => CORE_U128,
        BuiltinTypeKind::F128 => CORE_F128,
        BuiltinTypeKind::IPtr => CORE_IPTR,
        BuiltinTypeKind::UPtr => CORE_UPTR,
        BuiltinTypeKind::Bool => CORE_BOOL,
        BuiltinTypeKind::Nil => CORE_NIL,
        BuiltinTypeKind::Char => CORE_CHAR,
        BuiltinTypeKind::Str => CORE_STR,
        BuiltinTypeKind::BigInt => CORE_BIGINT,
        BuiltinTypeKind::BigFloat => CORE_BIGFLOAT,
        BuiltinTypeKind::Runtime => CORE_RUNTIME,
        BuiltinTypeKind::UBigInt => CORE_UBIGINT,
        BuiltinTypeKind::List
        | BuiltinTypeKind::Set
        | BuiltinTypeKind::Map
        | BuiltinTypeKind::Tuple => panic!("`builtin_ty_to_id` misusage"),
        // BuiltinTypeKind::List => CORE_LIST,
        // BuiltinTypeKind::Set => CORE_SET,
        // BuiltinTypeKind::Map => CORE_MAP,
        // BuiltinTypeKind::Tuple => CORE_TUPLE,
    }
}

// --  DIRECTIVE CONSTANTS --

pub const DIRECTIVE_WARN_ON_ERR: DirectiveId = DirectiveId::new(0);
pub const DIRECTIVE_IGNORE: DirectiveId = DirectiveId::new(1);
pub const DIRECTIVE_IGNORE_IDENT: DirectiveId = DirectiveId::new(2);
pub const DIRECTIVE_ERR_ON_WARN: DirectiveId = DirectiveId::new(3);

pub const DIRECTIVE_PRELOAD_LEN: usize = (DIRECTIVE_ERR_ON_WARN.id + 1) as usize;

// May be able to pout this in reigsitertry
/// Maps given directive to it's built-in `DirectiveId`
pub const fn directive_to_id_const(directive: &DirectiveUnparameterized) -> DirectiveId {
    match directive {
        DirectiveUnparameterized::WarnOnErr => DIRECTIVE_WARN_ON_ERR,
        DirectiveUnparameterized::Ignore => DIRECTIVE_IGNORE,
        DirectiveUnparameterized::IgnoreIdent => DIRECTIVE_IGNORE_IDENT,
        DirectiveUnparameterized::ErrOnWarn => DIRECTIVE_ERR_ON_WARN,
        // DirectiveUnparameterized::Type(type_directive) => {
        //     unimplemented!()
        // }
    }
}

// ---- DIRECTIVE CONSTANTS END ---
