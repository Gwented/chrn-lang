use chrn_utils::{
    id_types::{InternedIdUTF8, MemberId, SymbolId, TypeId, id_tags},
    intern, loop_abort,
};
use lang::types::builtins::{BuiltinType, BuiltinTypeKind};

use crate::{
    chrn_compiler::ChrnCompiler,
    semantic::hir::{hir_concepts::Type, hir_symbols::SymbolKind},
};

#[derive(Debug)]
pub enum MemberLookupPattern {
    /// outer.inner OR outer.inner()
    DotMember,
    /// outer::inner
    StaticMember,
    /// Lookup with no care as to if `::` or `.` would be the expected way of accessing the type's
    /// members.
    NoRestrictions,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum MemberAccessKind {
    Static,
    Dot,
}

/// Result type for member lookups. This exists due to the fact that there is no `Ok` or `Err`
/// inherit concept behind whether or not something was found.
#[derive(Debug)]
pub enum MemberLookupResult {
    /// `MemberId` found with no issues
    Found(MemberId),
    /// The type given doesn't have member access capabilities
    ImpossibleTypeMemberAccess,
    /// The type given has the capability of holding members but does not have the identifier
    /// requested.
    MemberNotFoundInType,
    /// The given type to search for members is `Unknown`
    Unknown,
    /// Was expecting `::` or `.` but got the other type of access, i.e., `i32.MAX` instead of
    /// `i32::MAX`
    InvalidAccess { expected: MemberAccessKind },
}

/// Collects all members if possible from a given type id
///
/// Return type is empty if the given type cannot carry members
pub fn collect_members(compiler: &ChrnCompiler, mut current_ty_id: TypeId) -> Vec<MemberId> {
    for _ in 0..chrn_utils::MAX_LOOPS {
        match &compiler.types[current_ty_id].ty {
            Type::Struct(struct_def) => return id_tags::clone_vec_untagged(&struct_def.fields),
            Type::Enum(enum_def) => return id_tags::clone_vec_untagged(&enum_def.variants),
            // Count members as params or maybe attach a variant?
            // Should this?
            Type::TypeDef(type_def) => current_ty_id = type_def.ty_id,
            Type::Deferred(inner) => current_ty_id = *inner,
            Type::Func(_)
            | Type::Alias(_)
            | Type::BuiltinTypeInfo(_)
            | Type::Boundaries(_)
            | Type::Unknown => {
                return Vec::new();
            }
        }
    }
    loop_abort!()
}

//TODO:

// Naming has a little collision since member runtime lookup has the same name as this,
// realistically, const lookup.
//
// Not sure about the distinction here yet since member lookup could also mean enum lookup but we'll
// see
// TODO: Lookup patterns
/// Look for the identifier given as a member for the given `TypeId`
/// Cannot return `MemberLookupResult::InvalidAccess` if `MemberLookupPattern::NoRestrictions` is
/// used.
pub fn lookup_member(
    compiler: &ChrnCompiler,
    current_ty_id: TypeId,
    target_name_id: InternedIdUTF8,
    lookup_pat: MemberLookupPattern,
) -> MemberLookupResult {
    let current_ty_id = Type::grind_type(&compiler.types, current_ty_id);
    match &compiler.types[current_ty_id].ty {
        Type::BuiltinTypeInfo(info) => lookup_member_builtin(&info.ty, target_name_id, lookup_pat),
        // Maybe boundaries. Maybe.
        Type::Boundaries(_) | Type::Alias(_) | Type::Func(_) => {
            return MemberLookupResult::ImpossibleTypeMemberAccess;
        }
        Type::Struct(struct_def) => {
            if matches!(lookup_pat, MemberLookupPattern::StaticMember) {
                return MemberLookupResult::InvalidAccess {
                    expected: MemberAccessKind::Dot,
                };
            }

            for memb_id in &struct_def.fields {
                let field = compiler.get_field(*memb_id);
                if field.name_id == target_name_id {
                    return MemberLookupResult::Found(field.self_id.inner());
                }
            }

            return MemberLookupResult::MemberNotFoundInType;
        }
        Type::Enum(enum_def) => {
            // Maybe consider making enums use dot?
            if matches!(lookup_pat, MemberLookupPattern::DotMember) {
                return MemberLookupResult::InvalidAccess {
                    expected: MemberAccessKind::Static,
                };
            }

            for memb_id in &enum_def.variants {
                let variant = compiler.get_variant(*memb_id);
                if variant.name_id == target_name_id {
                    return MemberLookupResult::Found(variant.self_id.inner());
                }
            }

            return MemberLookupResult::MemberNotFoundInType;
        }
        // Since typedefs themselves are just fields, we need to treat this as an entry-point to
        // get to the inner type. Given x: State, when the `x` is seen seen it ignores it and
        // skips to the internal ty_id field, just like defer does but this is guaranteed to
        // be one layer.
        // WARN: DANGEROUS
        Type::Unknown => return MemberLookupResult::Unknown,
        Type::TypeDef(_) | Type::Deferred(_) => unreachable!(),
    }
}

//TODO: Go with: member property returns a FUNCTION definition where like string.len would be
//len(self). Or maybe we can REQUEST properties so that we can avoid calls being made that are only
//used internally? Should probably not do that for properties. What's the point of these methods :(
//`string.len()` would be len(self: string) or len(self: HasLen) <-
//
//- Properties and methods for builtins desugar to the same calls because `str` does not naturally
//contain field/variants as user-defined ones do, so we can't really naturally return `MemberId`
//without unnecessary additives.
// Always returns call(self, ..)
pub fn lookup_member_builtin(
    kind: &BuiltinType,
    target_name_id: InternedIdUTF8,
    lookup_pat: MemberLookupPattern,
) -> MemberLookupResult {
    if matches!(lookup_pat, MemberLookupPattern::StaticMember) {
        return MemberLookupResult::InvalidAccess {
            expected: MemberAccessKind::Dot,
        };
    }
    match kind {
        BuiltinType::I8 => todo!(),
        BuiltinType::I16 => todo!(),
        BuiltinType::I32 => todo!(),
        BuiltinType::I64 => todo!(),
        BuiltinType::I128 => todo!(),
        BuiltinType::IPtr => todo!(),
        // UbigInt?
        BuiltinType::BigInt => todo!(),
        BuiltinType::U8 => todo!(),
        BuiltinType::U16 => todo!(),
        BuiltinType::F16 => todo!(),
        BuiltinType::U32 => todo!(),
        BuiltinType::F32 => todo!(),
        BuiltinType::U64 => todo!(),
        BuiltinType::F64 => todo!(),
        BuiltinType::U128 => todo!(),
        BuiltinType::F128 => todo!(),
        BuiltinType::UPtr => todo!(),
        BuiltinType::Str => match target_name_id {
            intern::INTERNED_LEN => todo!(),
            _ => todo!(),
        },
        BuiltinType::Char => todo!(),
        BuiltinType::Bool => todo!(),
        BuiltinType::BigFloat => todo!(),
        // I don't think I like emethods.
        BuiltinType::List(_) => todo!(),
        BuiltinType::Set(_) => todo!(),
        BuiltinType::Map(_, _) => todo!(),
        // DOes that eman we parrse heree? OR are they literally geneerated names after nrumbers. I
        // think nnnnnnnnumebr naaames ok
        // Generate tuple internally as `Type::Tuple` so we get actual fieeelds where it's just `struct`
        // iwth no ident but it's NOT builtin? Or not primitive specifically.
        // Giving `BuiltinType`'s elems more than just
        BuiltinType::Tuple(elems) => todo!("Tuppy tuppppieee"),
        BuiltinType::Runtime | BuiltinType::Nil => MemberLookupResult::ImpossibleTypeMemberAccess,
    }
}
