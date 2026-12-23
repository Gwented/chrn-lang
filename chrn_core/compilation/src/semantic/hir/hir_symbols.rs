use chrn_utils::{
    id_types::{
        AstId, DirectiveId, ExprId, ImplMemberId, InternedIdUTF8, MemberId, ModuleId, ScopeId,
        SymbolId, TypeId, ValueInfoId, VariableId, id_tags::TaggedId,
    },
    intern::{self, UTF8Tag},
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};
use lang::{
    chrn_classified::{ChrnClassifiable, ChrnClassified},
    types::{boundaries::TypeBoundaryFlags, externs::ExternPlatformType},
};

use crate::{
    id_tag_decls::{
        AliasTag, EnumTag, FieldTag, FuncDefTag, FuncInstanceTag, StructTag, TypeDefTag, VarTag,
        VariantTag,
    },
    lookup::scopes::scopes_concepts::{AssociatedScopeKind, ScopeType},
    chrn_compiler::ChrnCompiler,
    semantic::hir::{
        hir_concepts::Type,
        hir_exprs::Param,
        hir_impls::{FuncInstance, FuncSpecificType},
        hir_symbols::hir_funcs::FuncArgLayout,
    },
};

pub mod hir_funcs;

/// Declaration origin of `Symbol`
#[derive(Debug, Clone, Copy)]
pub enum SymbolOrigin {
    Module(ModuleId),
    Compiler,
}

/// Named symbol
#[derive(Debug)]
pub struct Symbol {
    pub name_id: InternedIdUTF8,
    // pub name_span: Option<SourceSpan>,
    /// `SymbolId` of `self`
    pub self_id: SymbolId,
    //err span purposes
    /// `AstId` of `self`
    pub ast_id: Option<AstId>,
    pub kind: SymbolKind,
    pub sym_origin: SymbolOrigin,
    pub scope_origin: ScopeType,
    // For something such as member access
    pub associated_scope: Option<AssociatedScopeKind>,
    pub is_priv: bool,
}

impl Symbol {
    pub const fn new(
        // May couple dbg info but fine for now
        name_id: InternedIdUTF8,
        // name_span: Option<SourceSpan>,
        self_id: SymbolId,
        // Maybe we can have an id enum instead with it possibility allowing for field types?
        ast_id: Option<AstId>,
        sym_origin: SymbolOrigin,
        is_priv: bool,
        associated_scope: Option<AssociatedScopeKind>,
        scope_origin: ScopeType,
        kind: SymbolKind,
    ) -> Symbol {
        Symbol {
            name_id,
            // name_span,
            self_id,
            ast_id,
            kind,
            scope_origin,
            associated_scope,
            sym_origin,
            is_priv,
        }
    }
}

/// Named symbol kind
#[derive(Debug, Clone, Copy)]
pub enum SymbolKind {
    /// Represents a type symbol
    Type(TypeId),
    /// Represents a variable symbol
    Variable(VariableId),
    // /// Represents a reserved type id which allows for symbols such as unresolved variables to have
    // /// a stable type id associated with it even if it isn't resolved yet. This is mainly intended
    // /// to isolate this type of state inside of a kind of symbol, rather than polluting type-space.
    // ReservedTypeSlot(TypeId),
    /// Represents a namespace of any kind. Can currently be either a module symbol or plain
    /// namespace. This guarantees that the `Symbol` has an assigned `AssociatedScopeKind`
    Namespace,
    // WARN: Maybe remove the symbol kind
    /// Is a symbol instead of `Type` since they have no usage overlap.
    ExternType(ExternPlatformType),
}

impl SymbolKind {
    // This is getting obscure now...
    pub fn to_classified(compiler: &ChrnCompiler, sym_id: SymbolId) -> ChrnClassified {
        let sym = &compiler.syms[sym_id];
        match &sym.kind {
            SymbolKind::Type(type_id) => Type::to_classified(&compiler.types, *type_id),
            SymbolKind::Variable(_) => ChrnClassified::Variable,
            SymbolKind::Namespace => match sym.associated_scope.expect("Is kind namespace") {
                AssociatedScopeKind::Module(_) => ChrnClassified::Module,
                AssociatedScopeKind::Scope(_) => ChrnClassified::Namespace,
            },
            SymbolKind::ExternType(_) => ChrnClassified::ExternType,
        }
    }
    pub fn to_flat(&self) -> SymbolKindFlat {
        match self {
            SymbolKind::Type(_) => SymbolKindFlat::Type,
            SymbolKind::Variable(_) => SymbolKindFlat::Variable,
            SymbolKind::Namespace => SymbolKindFlat::Namespace,
            SymbolKind::ExternType(_) => SymbolKindFlat::ExternType,
        }
    }
}

/// Flat representation of `SymbolKind`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKindFlat {
    Type,
    Variable,
    Namespace,
    Directive,
    ExternType,
}

impl SymbolKindFlat {
    pub const TYPE_BITS: u16 = 1 << 1;
    pub const VARIABLE_BITS: u16 = 1 << 2;
    pub const NAMESPACE_BITS: u16 = 1 << 3;
    pub const DIRECTIVE_BITS: u16 = 1 << 4;
    pub const EXTERN_TYPE_BITS: u16 = 1 << 5;

    pub fn to_bits(self) -> u16 {
        match self {
            SymbolKindFlat::Type => Self::TYPE_BITS,
            SymbolKindFlat::Variable => Self::VARIABLE_BITS,
            SymbolKindFlat::Namespace => Self::NAMESPACE_BITS,
            SymbolKindFlat::Directive => Self::DIRECTIVE_BITS,
            SymbolKindFlat::ExternType => Self::EXTERN_TYPE_BITS,
        }
    }
}

impl ChrnClassifiable for SymbolKindFlat {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            SymbolKindFlat::Type => ChrnClassified::Type,
            SymbolKindFlat::Variable => ChrnClassified::Variable,
            SymbolKindFlat::Namespace => ChrnClassified::Namespace,
            SymbolKindFlat::Directive => ChrnClassified::Directive,
            SymbolKindFlat::ExternType => ChrnClassified::ExternType,
        }
    }
}

/// HIR variable
#[derive(Debug)]
pub struct VarDef {
    /// `SymbolId` of `self`
    pub self_id: TaggedId<SymbolId, VarTag>,
    /// Identifier of `self`
    pub name_id: InternedIdUTF8,
    /// Kind of variable
    pub meta: VariableMetadata,
    // Same job as SymbolKind::ReservedTypeSlot
    /// State of variable
    pub state: VariableState,
}

impl VarDef {
    pub fn new(
        self_id: TaggedId<SymbolId, VarTag>,
        name_id: InternedIdUTF8,
        meta: VariableMetadata,
        state: VariableState,
    ) -> VarDef {
        VarDef {
            self_id,
            name_id,
            meta,
            state,
        }
    }
}

#[derive(Debug)]
pub enum VariableMetadata {
    User(SourceSpan),
    Generated,
}

impl VariableMetadata {
    pub fn expect_user(&self) -> SourceSpan {
        match self {
            VariableMetadata::User(span) => *span,
            VariableMetadata::Generated => {
                panic!("Expected `VariableMetadata::User`, found `{self:?}`")
            }
        }
    }
}

/// This enum is used inside of variables to create the separation between a variable that has only
/// been registered, and a variable that has actually been seen in some form (not resolved)
///
/// This abstraction was chosen to avoid having to directly update `VarDef` everytime a `ValueInfo` or
/// `ResolvedExpr` needed an update. If this enum were not used, that would mean every resolution
/// incremental buildup would need the tree to start at the original variable symbol, which makes
/// propagation much more complex, in comparison to the current route where it removes that concern
/// entirely from the `VarDef` itself.
#[derive(Debug, Clone, Copy)]
pub enum VariableState {
    /// Must be `Unknown`
    ReservedTypeSlot(TypeId),
    /// Does not imply that it is not `Unknown`, only that there exists value metadata
    ValueInfo(ValueInfoId),
}

/// An enum that represents any sort of inner member that could exist within a given parent symbol.
#[derive(Debug)]
pub enum MemberSymbolKind {
    /// Represents `struct` fields
    Field(FieldRepre),
    /// Represents `enum` fields
    Variant(VariantRepre),
    //// Member that has reserved a slot but not yet defined
    // Unknown {
    //     sp_name_id: SpannedContainer<InternedIdUTF8>,
    //     reserved_memb_id: MemberId,
    // },
}

impl MemberSymbolKind {
    /// Attempts to get boundaries out of member.
    ///
    /// Only field and variant members are considered to have underlying types.
    // Should that be the case though?
    pub fn boundaries(compiler: &ChrnCompiler, memb_id: MemberId) -> Option<TypeBoundaryFlags> {
        let type_id_opt = match &compiler.sym_membs[memb_id] {
            MemberSymbolKind::Field(field_repre) => Some(field_repre.type_id),
            MemberSymbolKind::Variant(variant_repre) => variant_repre.type_id,
        };

        if let Some(type_id) = type_id_opt {
            Type::boundaries(compiler, type_id)
        } else {
            None
        }
    }

    /// Returns `None` if the type is unknown
    pub fn name_id(&self) -> InternedIdUTF8 {
        match self {
            MemberSymbolKind::Field(field_repre) => field_repre.name_id,
            MemberSymbolKind::Variant(variant_repre) => variant_repre.name_id,
        }
    }

    /// Returns `None` if the type is unknown
    pub fn name_span(&self) -> SourceSpan {
        match self {
            MemberSymbolKind::Field(field_repre) => field_repre.name_span,
            MemberSymbolKind::Variant(variant_repre) => variant_repre.name_span,
        }
    }

    pub fn memb_id(&self) -> MemberId {
        match self {
            MemberSymbolKind::Field(field_repre) => field_repre.self_id.inner(),
            MemberSymbolKind::Variant(variant_repre) => variant_repre.self_id.inner(),
        }
    }

    // TODO:
    /// A local parent is the parent this member symbol was declared in, rather than it's actual
    /// parent symbol. For example, if we have "Person { state: State }" The local parent of `state`
    /// is `Person`, but the actual parent would be considered the declaration of `State` itself.
    pub fn local_parent_sym_id(&self) -> SymbolId {
        match self {
            MemberSymbolKind::Field(field_repre) => field_repre.local_parent_sym_id.inner(),
            MemberSymbolKind::Variant(variant_repre) => variant_repre.local_parent_sym_id.inner(),
        }
    }
}

/// HIR `struct` type
#[derive(Debug)]
pub struct StructDef {
    pub self_id: TaggedId<SymbolId, StructTag>,
    pub name_span: SourceSpan,
    pub fields: Vec<TaggedId<MemberId, FieldTag>>,
    pub glob_conds: Vec<ExprId>,
    pub glob_directives: Vec<SpannedContainer<DirectiveId>>,
}

impl StructDef {
    pub fn new(
        self_id: TaggedId<SymbolId, StructTag>,
        name_span: SourceSpan,
        fields: Vec<TaggedId<MemberId, FieldTag>>,
    ) -> StructDef {
        StructDef {
            self_id,
            name_span,
            fields,
            glob_conds: Vec::new(),
            glob_directives: Vec::new(),
        }
    }
}

impl ChrnClassifiable for StructDef {
    fn to_classified(&self) -> ChrnClassified {
        ChrnClassified::Struct
    }
}

/// HIR `enum` type
#[derive(Debug)]
pub struct EnumDef {
    pub self_id: TaggedId<SymbolId, EnumTag>,
    // Is not present because the symbol also holds the name id which would be duplicated an id. May
    // change to where it includes it anyways.
    // pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub variants: Vec<TaggedId<MemberId, VariantTag>>,
    pub glob_directives: Vec<SpannedContainer<DirectiveId>>,
    pub glob_conds: Vec<ExprId>,
}

impl EnumDef {
    pub fn new(
        self_id: TaggedId<SymbolId, EnumTag>,
        // name_id: InternedIdUTF8,
        name_span: SourceSpan,
        variants: Vec<TaggedId<MemberId, VariantTag>>,
    ) -> EnumDef {
        EnumDef {
            self_id,
            // name_id,
            name_span,
            variants,
            glob_conds: Vec::new(),
            glob_directives: Vec::new(),
        }
    }
}

impl ChrnClassifiable for EnumDef {
    fn to_classified(&self) -> ChrnClassified {
        ChrnClassified::Enum
    }
}

/// HIR enum variant
#[derive(Debug)]
pub struct VariantRepre {
    // TODO: Need to maybe bundle this with the Option TypeId since they both mean the same thing in
    // that there is some other type declared, but at the same time it could be a built in type,
    // which doesn't have a declaration location but does have a type id so these are still
    // disconnected. Most importantly, would it be bad to leave this as NOT an option where the
    // caller can choose to care if the local parent is the actual parent?
    // Maybe this shouldn't
    // exist at all and the caller should have to explicitly look for the origin with the same
    // compiler method.
    /// SymbolId of the type in which this variant was locally declared in, not the symbol
    /// id of the original declaration location of the type associated with this variant.
    /// So if struct `Person` had a field of `State`, `State` would consider `Person` it's local
    /// parent, but the actual declaration location of `State` as a struct/enum itself would be in
    /// an entirely different place
    pub local_parent_sym_id: TaggedId<SymbolId, EnumTag>,
    /// MemberId of `self`
    pub self_id: TaggedId<MemberId, VariantTag>,
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    // Because enum types are nullable
    pub type_id: Option<TypeId>,
    // pub spanned_ty: Option<SpannedContainer<TypeId>>,
    // Points to variant within original Ast enum
    // Also, more so a "FieldId"
    pub ast_id: AstId,
    pub directives: Vec<SpannedContainer<DirectiveId>>,
    pub conds: Vec<ExprId>,
}

impl VariantRepre {
    pub fn new(
        local_parent_sym_id: TaggedId<SymbolId, EnumTag>,
        self_id: TaggedId<MemberId, VariantTag>,
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        // spanned_ty: Option<SpannedContainer<TypeId>>,
        type_id: Option<TypeId>,
        ast_id: AstId,
    ) -> VariantRepre {
        VariantRepre {
            local_parent_sym_id,
            self_id,
            name_id,
            name_span,
            type_id,
            // spanned_ty,
            ast_id,
            conds: Vec::new(),
            directives: Vec::new(),
        }
    }
}

/// HIR `TypeDef`
/// Could represent a field or front-defined type
#[derive(Debug)]
pub struct TypeDef {
    pub self_id: TaggedId<SymbolId, TypeDefTag>,
    // The padding fills this to 72 bytes anyways so this does nothing but give convenience and
    // reduce lookup
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    /// Represents the str in "front-> name: str"
    pub type_id: TypeId,
    pub conds: Vec<ExprId>,
    pub directives: Vec<SpannedContainer<DirectiveId>>,
}

impl TypeDef {
    pub fn new(
        self_id: TaggedId<SymbolId, TypeDefTag>,
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        type_id: TypeId,
    ) -> TypeDef {
        TypeDef {
            self_id,
            name_id,
            name_span,
            type_id,
            conds: Vec::new(),
            directives: Vec::new(),
        }
    }
}

impl ChrnClassifiable for TypeDef {
    fn to_classified(&self) -> ChrnClassified {
        ChrnClassified::TypeDef
    }
}

/// HIR function definition
#[derive(Debug)]
pub struct FuncDef {
    pub self_id: TaggedId<SymbolId, FuncDefTag>,
    //TODO: Remove this it's padding and shuold be accessed by symbol.
    pub name_id: InternedIdUTF8,
    pub builtin_kind: BuiltinFuncKind,
    //TODO: The issue is predicates don't have parameters, they just expect the current user to
    //fulfill the constraint then implicitly applies itself to it. Maybe just keep this as all for
    //call syntax functions?
    //TODO: Should probably be an enum instead so we know if log(self) to perform something more
    //specific like constrianing furtehr
    pub type_constraints: TypeBoundaryFlags,
    pub flags: FuncDefFlags,
    pub arg_layout: FuncArgLayout,
    pub instances: Vec<TaggedId<ImplMemberId, FuncInstanceTag>>,
}

impl FuncDef {
    pub fn new(
        self_id: TaggedId<SymbolId, FuncDefTag>,
        name_id: InternedIdUTF8,
        builtin_kind: BuiltinFuncKind,
        type_constraints: TypeBoundaryFlags,
        arg_layout: FuncArgLayout,
        flags: FuncDefFlags,
        instances: Vec<TaggedId<ImplMemberId, FuncInstanceTag>>,
    ) -> FuncDef {
        FuncDef {
            self_id,
            name_id,
            builtin_kind,
            type_constraints,
            flags,
            arg_layout,
            instances,
        }
    }
}

impl ChrnClassifiable for FuncDef {
    fn to_classified(&self) -> ChrnClassified {
        ChrnClassified::Func
    }
}

/// Metadata for `FuncDef`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuncDefFlags {
    flags: u32,
}

impl FuncDefFlags {
    pub const NONE: Self = Self::new(0);
    //TODO: After alias find out if this should be removed. VERY close to removal.
    /// Given: `x: i32 [is_empty]`
    /// is_empty's usage in this example directly depends on the type of self.
    /// But given "log(x)", it would not be dependent on self, meaning it should be ignored
    pub const FLAG_AFFECTS_TYPE_CONSTRAINT: Self = Self::new(1 << 0);
    /// Calls to this function require constant evaluation.
    pub const FLAG_NEEDS_CONST_EVAL: Self = Self::new(1 << 1);

    pub const fn new(flags: u32) -> Self {
        Self { flags }
    }

    pub const fn affects_type_constraint(self) -> bool {
        (self.flags & Self::FLAG_AFFECTS_TYPE_CONSTRAINT.flags) != 0
    }

    pub const fn needs_const_eval(self) -> bool {
        (self.flags & Self::FLAG_NEEDS_CONST_EVAL.flags) != 0
    }
}

/// HIR field type
#[derive(Debug)]
pub struct FieldRepre {
    /// SymbolId of the type in which this field was locally declared in, not the symbol
    /// id of the original declaration location of the type associated with this field.
    /// So if struct `Person` had a field of `State`, `State` would consider `Person` it's local
    /// parent, but the actual declaration location of `State` as a struct/enum itself would be in
    /// an entirely different place
    pub local_parent_sym_id: TaggedId<SymbolId, StructTag>,
    /// MemberId of `self`
    pub self_id: TaggedId<MemberId, FieldTag>,
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    // To TypeDef
    pub type_id: TypeId,
    // Ast contained field id, maybe this should just be AstId
    // pub ast_id: AstId,
    pub conds: Vec<ExprId>,
    pub directives: Vec<SpannedContainer<DirectiveId>>,
}

impl FieldRepre {
    pub fn new(
        local_parent_sym_id: TaggedId<SymbolId, StructTag>,
        self_id: TaggedId<MemberId, FieldTag>,
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        type_id: TypeId,
    ) -> FieldRepre {
        FieldRepre {
            local_parent_sym_id,
            self_id,
            name_id,
            name_span,
            type_id,
            conds: Vec::new(),
            directives: Vec::new(),
        }
    }
}

/// HIR `alias` type
#[derive(Debug)]
pub struct AliasDef {
    pub self_id: TaggedId<SymbolId, AliasTag>,
    pub name_span: SourceSpan,
    pub params: Vec<Param>,
    pub ty_constraints: TypeBoundaryFlags,
    pub local_scope_id: ScopeId,
    pub directives: Vec<SpannedContainer<DirectiveId>>,
    pub conds: Vec<ExprId>,
}

impl AliasDef {
    pub fn new(
        self_id: TaggedId<SymbolId, AliasTag>,
        name_span: SourceSpan,
        params: Vec<Param>,
        local_scope_id: ScopeId,
    ) -> AliasDef {
        AliasDef {
            self_id,
            name_span,
            params,
            ty_constraints: TypeBoundaryFlags::runtime(),
            local_scope_id,
            conds: Vec::new(),
            directives: Vec::new(),
        }
    }
    // Replacing `arg_constraints` which was here prior. Only used `ArgCount(param_count)`
    // beforehand, which is why this replaced it.
    pub fn arg_count(&self) -> u32 {
        self.params.len() as u32
    }
}

impl ChrnClassifiable for AliasDef {
    fn to_classified(&self) -> ChrnClassified {
        ChrnClassified::Alias
    }
}

/// Built-in functions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFuncKind {
    IsEmpty,
    IsWhitespace,
    Contains,
    Range,
    StartsW,
    EndsW,
    Equals,
    Add,
    Sub,
    Mult,
    Div,
    Log,
    ILog,
    Abs,
    StaticAssert,
    Assert,
    // ILog,
    // Ln
}

/// All functions are generic. Holds info of which generic type should be interpreted as the return
/// type.
pub enum RetTypeBehavior {
    ArgIdx(u32),
    Only(FuncSpecificType),
}

pub enum FuncForm {
    Call,
    Predicate,
}

impl BuiltinFuncKind {
    /// Returns the `InternedIdUTF8` associated with `Self`
    pub const fn name_id(self) -> InternedIdUTF8 {
        let id = match self {
            BuiltinFuncKind::IsEmpty => intern::INTERNED_IS_EMPTY,
            BuiltinFuncKind::IsWhitespace => intern::INTERNED_IS_WHITESPACE,
            BuiltinFuncKind::Contains => intern::INTERNED_CONTAINS,
            BuiltinFuncKind::Range => intern::INTERNED_RANGE,
            BuiltinFuncKind::StartsW => intern::INTERNED_STARTSW,
            BuiltinFuncKind::EndsW => intern::INTERNED_ENDSW,
            BuiltinFuncKind::Equals => intern::INTERNED_EQUALS,
            BuiltinFuncKind::Add => intern::INTERNED_ADD,
            BuiltinFuncKind::Sub => intern::INTERNED_SUB,
            BuiltinFuncKind::Mult => intern::INTERNED_MULT,
            BuiltinFuncKind::Div => intern::INTERNED_DIV,
            BuiltinFuncKind::Log => intern::INTERNED_LOG,
            BuiltinFuncKind::ILog => intern::INTERNED_ILOG,
            BuiltinFuncKind::Abs => intern::INTERNED_ABS,
            BuiltinFuncKind::StaticAssert => intern::INTERNED_STATIC_ASSERT,
            BuiltinFuncKind::Assert => intern::INTERNED_ASSERT,
        };
        id.into_tagged::<UTF8Tag>()
    }

    // It depends on the actual return type though. If we insert logn(2, 8) we will get an int,
    // input 9 is float, maybe we just return float by default? require ilogn?
    //
    // Could make it so we just delay inference until we get a return type. <- Like this idea but
    // we'll just do float by default for now.
    pub fn ret_type_behavior(self) -> RetTypeBehavior {
        match self {
            //Not sure about this
            BuiltinFuncKind::Add
            | BuiltinFuncKind::Sub
            | BuiltinFuncKind::Mult
            | BuiltinFuncKind::Abs
            | BuiltinFuncKind::Div => RetTypeBehavior::ArgIdx(0),
            BuiltinFuncKind::IsEmpty
            | BuiltinFuncKind::IsWhitespace
            | BuiltinFuncKind::Contains
            | BuiltinFuncKind::Range
            | BuiltinFuncKind::StartsW
            | BuiltinFuncKind::EndsW
            | BuiltinFuncKind::Equals
            | BuiltinFuncKind::StaticAssert
            | BuiltinFuncKind::Assert => RetTypeBehavior::Only(FuncSpecificType::Bool),
            BuiltinFuncKind::Log => RetTypeBehavior::Only(FuncSpecificType::Float),
            BuiltinFuncKind::ILog => RetTypeBehavior::Only(FuncSpecificType::Integer),
        }
    }

    pub fn form(self) -> FuncForm {
        match self {
            BuiltinFuncKind::Equals
            | BuiltinFuncKind::Range
            | BuiltinFuncKind::StartsW
            | BuiltinFuncKind::EndsW
            | BuiltinFuncKind::Contains
            | BuiltinFuncKind::Add
            | BuiltinFuncKind::Sub
            | BuiltinFuncKind::Mult
            | BuiltinFuncKind::Div
            | BuiltinFuncKind::Abs
            | BuiltinFuncKind::Log
            | BuiltinFuncKind::StaticAssert
            | BuiltinFuncKind::Assert
            | BuiltinFuncKind::ILog => FuncForm::Call,
            BuiltinFuncKind::IsEmpty | BuiltinFuncKind::IsWhitespace => FuncForm::Predicate,
        }
    }
}

impl FuncForm {
    pub fn is_callable(self) -> bool {
        match self {
            FuncForm::Call => true,
            FuncForm::Predicate => false,
        }
    }
}

impl ChrnClassifiable for BuiltinFuncKind {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            BuiltinFuncKind::Contains => ChrnClassified::FuncContains,
            BuiltinFuncKind::IsWhitespace => ChrnClassified::IsWhitespace,
            BuiltinFuncKind::Range => ChrnClassified::FuncRange,
            BuiltinFuncKind::StartsW => ChrnClassified::FuncStartsW,
            BuiltinFuncKind::EndsW => ChrnClassified::FuncEndsW,
            BuiltinFuncKind::Equals => ChrnClassified::FuncEquals,
            BuiltinFuncKind::IsEmpty => ChrnClassified::IsEmpty,
            BuiltinFuncKind::Add => ChrnClassified::Plus,
            BuiltinFuncKind::Sub => ChrnClassified::Hyphen,
            BuiltinFuncKind::Mult => ChrnClassified::Asterisk,
            BuiltinFuncKind::Div => ChrnClassified::Slash,
            BuiltinFuncKind::Log => ChrnClassified::FuncLog,
            BuiltinFuncKind::ILog => ChrnClassified::FuncILog,
            BuiltinFuncKind::Abs => ChrnClassified::FuncAbs,
            BuiltinFuncKind::StaticAssert => ChrnClassified::FuncStaticAssert,
            BuiltinFuncKind::Assert => ChrnClassified::FuncAssert,
        }
    }
}
