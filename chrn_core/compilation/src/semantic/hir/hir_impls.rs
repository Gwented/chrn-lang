use chrn_utils::{
    arena::Arena,
    id_types::{
        AstId, ConfigRootId, DirectiveId, ExprId, ImplId, ImplMemberId, InternedIdUTF8, MemberId,
        SymbolId, TypeId, id_tags::TaggedId,
    },
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};
use lang::types::builtins::{BuiltinType, BuiltinTypeKind};

use crate::{
    id_tag_decls::{
        ConfigMemberTag, ConfigRootTag, ExternTypeTag, FuncDefTag, MultiTypeAssignmentTag,
        OptionAssignmentMemberTag, OptionAssignmentRootTag,
    },
    lookup::scopes::scopes_concepts::{ScopeLookupPattern, ScopeType},
    semantic::hir::{
        hir_concepts::{Type, TypeInfo},
        hir_symbols::BuiltinFuncKind,
    },
    walk_type_id_deferred,
};

use super::hir_symbols::RetTypeBehavior;

// I HATE deterministic software I want bugs EVERYwhere
/// Keyed metadata to avoid duplicating `FuncInstance` instances
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct FuncInstanceKey {
    pub parent_id: TaggedId<SymbolId, FuncDefTag>,
    //
    pub param_types: Vec<FuncSpecificType>,
}

impl FuncInstanceKey {
    pub fn new(
        parent_id: TaggedId<SymbolId, FuncDefTag>,
        param_types: Vec<FuncSpecificType>,
    ) -> Self {
        Self {
            parent_id,
            param_types,
        }
    }
}

// Needed since `TypeId` aligning doesn't matter, we only care about if they can be combined
// Name should more so reflect a function specific type.
// Type only for functions?
/// Type system functions must use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FuncSpecificType {
    Integer,
    Float,
    Char,
    Str,
    Bool,
}

impl FuncSpecificType {
    pub fn from_builtin_func_kind(kind: BuiltinFuncKind, param_types: &[Self]) -> Self {
        match kind.ret_ty_behavior() {
            RetTypeBehavior::ArgIdx(idx) => param_types[idx as usize],
            RetTypeBehavior::Only(only) => only,
        }
    }

    pub fn from_type_id(types: &Arena<TypeInfo, TypeId>, mut type_id: TypeId) -> Option<Self> {
        let checked = walk_type_id_deferred!(types, type_id);
        match &types[checked.inner].ty {
            Type::BuiltinTypeInfo(info) => Self::from_builtin_ty(types, &info.ty),
            Type::Unknown | Type::TypeDef(_) | Type::Enum(_) | Type::Alias(_) | Type::Struct(_) => {
                None
            }
            Type::Func(func_def) => todo!(),
            Type::Boundaries(boundaries) => todo!(),
            Type::Deferred(_) => unreachable!(),
        }
    }

    pub const fn from_builtin_ty(
        types: &Arena<TypeInfo, TypeId>,
        ty: &BuiltinType,
    ) -> Option<Self> {
        let kind = ty.kind();
        let ty = match ty {
            _ if kind.is_integer() => FuncSpecificType::Integer,
            _ if kind.is_float() => FuncSpecificType::Float,
            BuiltinType::Str => FuncSpecificType::Str,
            BuiltinType::Char => FuncSpecificType::Char,
            BuiltinType::Bool => FuncSpecificType::Bool,
            _ => return None,
        };
        Some(ty)
    }
}

// NOTE: Using `add` as an example, a call has `add(3, 5)`. 3 and 5 are params integer and integer
// for `FuncInstanceType`. If we then see `add(2,9)` we create the key from the function, see that
// there already exists a `FuncInstance` in the map then doesn't create another.
//
// The call supplies the argument data, the instance metadat supplies what should be expected and
// how it should be consumed.

// Definitions are FuncParent, FuncInstance are more like FuncChild
/// A child instance of `FuncDef` with required metadata to call
#[derive(Debug)]
pub struct FuncInstance {
    pub parent_id: TaggedId<SymbolId, FuncDefTag>,
    pub param_types: Vec<FuncSpecificType>,
    // Maybe return instanec type too since we really don't know what the output type id will be,
    // only the class of type
    pub ret_ty: FuncSpecificType,
}

impl FuncInstance {
    pub fn new(
        parent_id: TaggedId<SymbolId, FuncDefTag>,
        param_types: Vec<FuncSpecificType>,
        ret_ty: FuncSpecificType,
    ) -> Self {
        Self {
            parent_id,
            param_types,
            ret_ty,
        }
    }
}

/// Represents conceptual idea of applying changes to the set of data it's designated to alter,
/// i.e., a `Symbol`
#[derive(Debug)]
pub struct ImplHir {
    /// `ImplId` of `self`
    pub self_id: ImplId,
    pub kind: ImplHirKind,
    /// Scope declared in
    pub scope_origin: ScopeType,
    pub ast_id: Option<AstId>,
}

impl ImplHir {
    pub fn new(
        self_id: ImplId,
        kind: ImplHirKind,
        scope_origin: ScopeType,
        ast_id: Option<AstId>,
    ) -> Self {
        Self {
            self_id,
            kind,
            scope_origin,
            ast_id,
        }
    }
}

#[derive(Debug)]
pub enum ImplHirKind {
    Config(ConfigRootId),
    Directive(DirectiveId),
    FuncInstance(FuncInstance),
}

// Would like to say subset of. SINGLE QUOTES SINGLE QUOTES
/// Member of an `ImplHir`
#[derive(Debug)]
pub enum ImplMemberKind {
    /// `ConfigMember`
    ConfigMember(ConfigMember),
    /// Root specific option assignment
    OptAssignmentRoot(OptionAssignmentRoot),
    /// Member specific option assignment
    OptAssignmentMember(OptionAssignmentMember),
    /// Takes lhs types, and assigns to a single rhs `SymbolKind::ExternType`
    MultiTypeAssignment(MultiTypeAssignment),
    /// Member that has reserved a slot but not yet defined
    Unknown {
        sp_name_id: SpannedContainer<InternedIdUTF8>,
        reserved_memb_id: ImplMemberId,
    },
}

impl ImplMemberKind {
    pub fn is_unknown(&self) -> bool {
        match self {
            ImplMemberKind::Unknown { .. } => true,
            _ => false,
        }
    }
}

/// Shared `ConfigRoot` metadata
#[derive(Debug)]
pub struct ConfigRootCommon {
    /// `ImplId` of `self`
    pub impl_id: TaggedId<ImplId, ConfigRootTag>,
    /// `ConfigRootId` of `self`
    pub self_id: ConfigRootId,
    /// Lookup pattern that needs to be used to properly discern if
    /// `ScopeLookupPattern::Namespace/OnlyFront` should be used to search for the symbol associated with
    /// thie config
    pub lookup_pat: ScopeLookupPattern,
    /// `ConfigMembers` held
    pub cfg_membs: Vec<TaggedId<ImplMemberId, ConfigMemberTag>>,
}

impl ConfigRootCommon {
    pub fn new(
        impl_id: TaggedId<ImplId, ConfigRootTag>,
        self_id: ConfigRootId,
        lookup_pat: ScopeLookupPattern,
        cfg_membs: Vec<TaggedId<ImplMemberId, ConfigMemberTag>>,
    ) -> Self {
        Self {
            impl_id,
            self_id,
            lookup_pat,
            cfg_membs,
        }
    }
}

// TODO: Readiness for skipping during resolution
/// Intended to represent a config block environment that consumes options for a field.
/// Specifically tied to `overrid` section semantics
#[derive(Debug)]
pub struct ConfigRoot {
    pub common: ConfigRootCommon,
    /// During name resolution, we can't actually lookup the symbol since it may or may not be
    /// registered, so it's Option since it actually is `None` at some point, and could remain
    /// `None` if in a later stage it doesn't have it's target symbol found.
    ///
    /// Must be `Namespace` or `Type`
    // Wrap in `Checked`?
    pub linked_sym_id: Option<SymbolId>,
    // Not enforcing this because it might change and that would be annoying to change.
    /// Expects: Option assignments. No other statements can be made at root.
    pub stmts: Vec<ImplMemberId>,
    pub kind: ConfigRootKind,
}

impl ConfigRoot {
    pub fn new(
        common: ConfigRootCommon,
        linked_sym_id: Option<SymbolId>,
        stmts: Vec<ImplMemberId>,
        kind: ConfigRootKind,
    ) -> ConfigRoot {
        ConfigRoot {
            common,
            linked_sym_id,
            stmts,
            kind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigRootKind {
    Override,
    Complex,
}

#[derive(Debug)]
pub struct ConfigMemberCommon {
    /// `ImplMemberId` of `self`
    pub self_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    /// Identifier of `self`
    pub name_id: InternedIdUTF8,
    /// Span of identifier
    pub name_span: SourceSpan,
}

impl ConfigMemberCommon {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        self_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    ) -> Self {
        Self {
            name_id,
            name_span,
            self_id,
        }
    }
}

/// The member inside of a `ConfigDef` or `ConfigMember` which is the same structure,
/// but with ties to an `ImplMemberKind` instead of a `ImplHir`
#[derive(Debug)]
pub struct ConfigMember {
    pub common: ConfigMemberCommon,
    /// complex expects: Option assignments
    /// override expects: MultiTypeAssignment
    pub stmts: Vec<ImplMemberId>,
    // These configs are supposed to be usable by override too so maybe this becomes an enum where
    // it exposes metadata depending on override or not.
    pub meta: ConfigMemberMetadataKind,
    //NOTE: Members use `ScopeLookupPattern::NamespaceOnly` only but this is kept here for now
    //because it may be used in the future (was used in the past)
    //
    /// Lookup pattern that needs to be used to properly discern if
    /// `ScopeLookupPattern::Namespace/OnlyFront` should be used to search for the member associacted with
    /// this config member
    pub lookup_pat: ScopeLookupPattern,
    /// `ConfigMember`s held
    pub cfg_members: Vec<TaggedId<ImplMemberId, ConfigMemberTag>>,
}

impl ConfigMember {
    pub fn new(
        common: ConfigMemberCommon,
        meta: ConfigMemberMetadataKind,
        lookup_pat: ScopeLookupPattern,
        stmts: Vec<ImplMemberId>,
        cfg_members: Vec<TaggedId<ImplMemberId, ConfigMemberTag>>,
    ) -> ConfigMember {
        ConfigMember {
            common,
            meta,
            stmts,
            lookup_pat,
            cfg_members,
        }
    }
}

// Maybe embed this into lookup instead?
#[derive(Debug, Copy, Clone)]
pub enum ConfigRootMetadataKind {
    Complex,
    Override,
}

#[derive(Debug)]
pub enum ConfigMemberMetadataKind {
    Complex(ConfigMemberComplexMetadata),
    Override(ConfigMemberOverrideMetadata),
}

#[derive(Debug)]
pub struct ConfigMemberComplexMetadata {
    /// `MemberId` of the member symbol this is attached to
    pub linked_memb_id: MemberId,
    // This is mostly here because the padding is going to make it 80 bytes anyways so why not store
    // the type to avoid extra lookups
    /// `TypeId` of the member symbol this is attached to
    /// This is `Option` because a type like a variant doesn't have a type, so this is not
    /// guaranteed
    pub linked_memb_type_id: Option<TypeId>,
}

impl ConfigMemberComplexMetadata {
    pub fn new(linked_memb_id: MemberId, linked_memb_type_id: Option<TypeId>) -> Self {
        Self {
            linked_memb_id,
            linked_memb_type_id,
        }
    }
}

#[derive(Debug)]
pub struct ConfigMemberOverrideMetadata {
    pub linked: LinkedConfigOverrideMemberKind,
}

impl ConfigMemberOverrideMetadata {
    pub const fn new(linked: LinkedConfigOverrideMemberKind) -> Self {
        Self { linked }
    }
}

// This is getting. A bit. Just a little, concerning.
// May or may not make this actually used by impl members
/// All valid states for `override` links
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedConfigOverrideMemberKind {
    /// if it's a global override usage like "override C {}" not being linked
    /// would just be another state
    Global,
    /// A `complex` type at the root being given an override means that it's overrides need to
    /// account for a `SymbolId`
    Root(SymbolId),
    /// A `complex` type member being given an override means it needs to restrict itself to
    /// targetting a `MemberSymbolKind`
    Member(MemberId),
}

// Would be:
// Person {
//      identifiers = "person" <--- This is a root opt
//      name {
//          default_val = 3 <--- This is a member opt
//      }
// }
/// Represents option in a config root
#[derive(Debug)]
pub struct OptionAssignmentRoot {
    /// `ImplId` of the `ConfigRoot` this is applied to
    pub parent_impl_id: TaggedId<ImplId, ConfigRootTag>,
    /// `ImplMemberId` of `self`
    pub self_id: TaggedId<ImplMemberId, OptionAssignmentRootTag>,
    /// Identifier of option
    pub name_id: InternedIdUTF8,
    /// Span of identifier
    pub name_span: SourceSpan,
    /// Expr this opt is assigned to
    pub expr_id: ExprId,
}

impl OptionAssignmentRoot {
    pub const fn new(
        parent_impl_id: TaggedId<ImplId, ConfigRootTag>,
        self_id: TaggedId<ImplMemberId, OptionAssignmentRootTag>,
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        expr_id: ExprId,
    ) -> OptionAssignmentRoot {
        OptionAssignmentRoot {
            parent_impl_id,
            self_id,
            name_id,
            name_span,
            expr_id,
        }
    }
}

//TODO: Maybe make this OptionAssignment<SymbolId/MemberId> where parent member id is that
// Would be:
// Person {
//      .identifiers = "person" <--- This is a root opt
//      name {
//          .default_val = 3 <--- This is a member opt
//      }
// }
/// Represents option in a config member
#[derive(Debug)]
pub struct OptionAssignmentMember {
    //TODO: Later
    //// `ImplMemberId` of the `ConfigMember` this is attached to
    // pub parent_impl_memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    // Could remove this. Just here to avoid going into the parent
    /// `MemberId` this is attached to
    pub linked_memb_id: MemberId,
    /// `ImplMemberId` of `self`
    pub self_id: TaggedId<ImplMemberId, OptionAssignmentMemberTag>,
    /// Identifier of option
    pub name_id: InternedIdUTF8,
    /// Span of identifier
    pub name_span: SourceSpan,
    /// Expr this opt is assigned to
    pub expr_id: ExprId,
}

impl OptionAssignmentMember {
    pub const fn new(
        // parent_impl_memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
        linked_memb_id: MemberId,
        self_id: TaggedId<ImplMemberId, OptionAssignmentMemberTag>,
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        expr_id: ExprId,
    ) -> OptionAssignmentMember {
        OptionAssignmentMember {
            // parent_impl_memb_id,
            linked_memb_id,
            self_id,
            name_id,
            name_span,
            expr_id,
        }
    }
}

//TODO: We really need some sort of generic type enfrocement where, yes it is still just a symbol id
//but SymbolId<ExternType> is fully trust-worthy.
#[derive(Debug)]
pub struct MultiTypeAssignment {
    //TODO: Needs to point to config member
    /// `ImplMemberId` of `self`
    pub self_id: TaggedId<ImplMemberId, MultiTypeAssignmentTag>,
    /// Types to assign to `assign_to`
    pub to_assign: Vec<TypeId>,
    /// `ExternType` to assign `to_assign` to
    pub assign_to: TaggedId<SymbolId, ExternTypeTag>,
}

impl MultiTypeAssignment {
    pub fn new(
        self_id: TaggedId<ImplMemberId, MultiTypeAssignmentTag>,
        to_assign: Vec<TypeId>,
        assign_to: TaggedId<SymbolId, ExternTypeTag>,
    ) -> Self {
        Self {
            self_id,
            to_assign,
            assign_to,
        }
    }
}
