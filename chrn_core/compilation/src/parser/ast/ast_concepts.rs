use chrn_utils::{
    arena::Arena,
    id_types::{AstId, InternedIdUTF8},
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};
use lang::{
    chrn_classified::{ChrnClassifiable, ChrnClassified},
    types::boundaries::TypeBoundaryFlags,
};

use crate::{
    lookup::scopes::scopes_concepts::{ScopeLookupPattern, ScopeType},
    parser::ast::{
        ast_exprs::{AstExpr, PathSegment, TypeExpr},
        ast_stmts::AstStmt,
    },
    semantic::hir::hir_impls::ConfigRootMetadataKind,
};

// Maybe this type of thing should go into an ast_concepts module?
/// Ast.
#[derive(Debug)]
pub struct AstInfo {
    /// Array that holds all 4 `chrn` sections.
    /// order: `neutral`, `front`, `nest`, `complex`
    pub sections: [Option<AbstractSection>; 4],
    pub items: Arena<Item, AstId>,
    pub param_directives: Vec<AbstractDirectiveParameterized>,
}

impl AstInfo {
    pub fn new() -> AstInfo {
        AstInfo {
            sections: [None, None, None, None],
            items: Arena::new(),
            param_directives: Vec::new(),
        }
    }

    pub fn with_capacities(items_cap: usize, directs_cap: usize) -> AstInfo {
        AstInfo {
            sections: [None, None, None, None],
            items: Arena::with_capacity(items_cap),
            param_directives: Vec::with_capacity(directs_cap),
        }
    }

    pub fn push_item(&mut self, kind: SectionKind, item: Item) {
        let ast_id = self.items.make_id();
        self.items.push(item);

        let sect = if let Some(sect) = &mut self.sections[kind as usize] {
            sect
        } else {
            self.push_sect(kind);
            &mut self.sections[kind as usize].as_mut().expect("Just created")
        };

        sect.nodes.push(ast_id);
    }

    pub fn push_sect(&mut self, kind: SectionKind) {
        self.sections[kind as usize] = AbstractSection::new(Vec::new(), kind).into();
    }

    pub fn sections(&self) -> &[Option<AbstractSection>] {
        &self.sections
    }

    pub fn items(&self) -> &Vec<Item> {
        // Oh my
        &self.items.items
    }

    pub fn get_decl(&self, ast_id: AstId) -> &AbstractDecl {
        match &self.items[ast_id] {
            Item::Decl(abs_decl) => abs_decl,
            _ => unreachable!(),
        }
    }

    pub fn get_impl(&self, ast_id: AstId) -> &AbstractImpl {
        match &self.items[ast_id] {
            Item::Impl(abs_impl) => abs_impl,
            Item::FreeExpr(_) | Item::Decl(_) => unreachable!(),
        }
    }

    pub fn get_typedef(&self, ast_id: AstId) -> &AbstractTypeDef {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::TypeDef(abs_typedef) => abs_typedef,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_struct(&self, ast_id: AstId) -> &AbstractStruct {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::Struct(abs_struct) => abs_struct,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_var(&self, ast_id: AstId) -> &AbstractVar {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::Var(abs_var) => abs_var,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_directive(&self, ast_id: AstId) -> &AbstractDirectiveParameterized {
        match &self.items[ast_id] {
            Item::Impl(abs_impl) => match abs_impl {
                AbstractImpl::Directive(abs_direct) => abs_direct,
                _ => unreachable!(),
            },
            Item::FreeExpr(_) | Item::Decl(_) => unreachable!(),
        }
    }

    /// The only actual configs that can be accessed are config roots from the ast so this
    /// guaranteed to output a config root.
    pub fn get_cfg_root(&self, ast_id: AstId) -> &AbstractConfig {
        match &self.items[ast_id] {
            item => match item {
                Item::Impl(abs_impl) => match abs_impl {
                    AbstractImpl::Config(abs_cfg) => abs_cfg,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_enum(&self, ast_id: AstId) -> &AbstractEnum {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::Enum(abs_enum) => abs_enum,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_alias(&self, ast_id: AstId) -> &AbstractAlias {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::Alias(abs_alias) => abs_alias,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub fn get_free_expr(&self, ast_id: AstId) -> &SpannedContainer<AstExpr> {
        match &self.items[ast_id] {
            item => match item {
                Item::FreeExpr(expr) => expr,
                _ => unreachable!(),
            },
        }
    }

    pub fn get_name_span(&self, ast_id: AstId) -> SourceSpan {
        match &self.items[ast_id] {
            item => match item {
                Item::Decl(abs_decl) => match abs_decl {
                    AbstractDecl::TypeDef(abs_typedef) => abs_typedef.name_span,
                    AbstractDecl::Struct(abs_struct) => abs_struct.name_span,
                    AbstractDecl::Enum(abs_enum) => abs_enum.name_span,
                    AbstractDecl::Alias(abs_alias) => abs_alias.name_span,
                    AbstractDecl::Var(abs_var) => abs_var.name_span,
                },
                _ => unreachable!(),
            },
        }
    }
}

/// Ast item
#[derive(Debug)]
pub enum Item {
    FreeExpr(SpannedContainer<AstExpr>),
    Decl(AbstractDecl),
    Impl(AbstractImpl),
}

// Better name...
/// Named ast declaration
#[derive(Debug)]
pub enum AbstractDecl {
    TypeDef(AbstractTypeDef),
    Struct(AbstractStruct),
    Enum(AbstractEnum),
    Alias(AbstractAlias),
    Var(AbstractVar),
}

impl AbstractDecl {
    pub fn span(&self) -> SourceSpan {
        match self {
            AbstractDecl::TypeDef(abs_typedef) => abs_typedef.name_span,
            AbstractDecl::Struct(abs_struct) => abs_struct.name_span,
            AbstractDecl::Enum(abs_enum) => abs_enum.name_span,
            AbstractDecl::Alias(abs_alias) => abs_alias.name_span,
            AbstractDecl::Var(abs_var) => abs_var.name_span,
        }
    }
}

/// Ast item that does alters an existent representation.
/// Most notably does not have an identifier.
#[derive(Debug)]
pub enum AbstractImpl {
    Config(AbstractConfig),
    Directive(AbstractDirectiveParameterized),
}

#[derive(Debug)]
pub struct AbstractSection {
    pub(crate) kind: SectionKind,
    pub(crate) nodes: Vec<AstId>,
}

impl AbstractSection {
    pub fn new(nodes: Vec<AstId>, kind: SectionKind) -> AbstractSection {
        AbstractSection { nodes, kind }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Neutral = 0,
    Front = 1,
    Nest = 2,
    Complex = 3,
}

impl SectionKind {
    pub fn to_scope_type(self) -> ScopeType {
        match self {
            SectionKind::Neutral => ScopeType::Neutral,
            SectionKind::Front => ScopeType::Front,
            SectionKind::Nest => ScopeType::Nest,
            SectionKind::Complex => ScopeType::Complex,
        }
    }
}

impl ChrnClassifiable for SectionKind {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            SectionKind::Neutral => ChrnClassified::SectNeutral,
            SectionKind::Front => ChrnClassified::SectFront,
            SectionKind::Nest => ChrnClassified::SectNest,
            SectionKind::Complex => ChrnClassified::SectComplex,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mult,
    Div,
    Greater,
    Less,
    GreaterOrEq,
    LessOrEq,
    Mod,
    And,
    Or,
    EqTo,
    NotEq,
    BitOr,
    BitAnd,
    BitRightShift,
    BitLeftShift,
    BitXor,
}

impl BinaryOp {
    pub fn is_arithmetic_op(&self) -> bool {
        match self {
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mult
            | BinaryOp::Div
            | BinaryOp::BitOr
            | BinaryOp::BitAnd
            | BinaryOp::BitRightShift
            | BinaryOp::BitLeftShift
            | BinaryOp::BitXor
            | BinaryOp::Mod => true,
            BinaryOp::Less
            | BinaryOp::GreaterOrEq
            | BinaryOp::Greater
            | BinaryOp::LessOrEq
            | BinaryOp::And
            | BinaryOp::Or
            | BinaryOp::EqTo
            | BinaryOp::NotEq => false,
        }
    }

    pub fn can_be_bool_op(&self) -> bool {
        match self {
            BinaryOp::Less
            | BinaryOp::GreaterOrEq
            | BinaryOp::LessOrEq
            | BinaryOp::And
            | BinaryOp::Or
            | BinaryOp::EqTo
            | BinaryOp::BitAnd
            | BinaryOp::NotEq => true,
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mult
            | BinaryOp::Div
            | BinaryOp::BitOr
            | BinaryOp::BitRightShift
            | BinaryOp::BitLeftShift
            | BinaryOp::BitXor
            | BinaryOp::Greater
            | BinaryOp::Mod => false,
        }
    }
    pub fn boundaries(self) -> TypeBoundaryFlags {
        match self {
            BinaryOp::Add => TypeBoundaryFlags::ADD,
            BinaryOp::Sub => TypeBoundaryFlags::SUB,
            BinaryOp::Mult => TypeBoundaryFlags::MULT,
            BinaryOp::Div => TypeBoundaryFlags::DIV,
            BinaryOp::Less | BinaryOp::GreaterOrEq | BinaryOp::Greater | BinaryOp::LessOrEq => {
                TypeBoundaryFlags::NUMERIC
            }
            BinaryOp::EqTo | BinaryOp::NotEq => TypeBoundaryFlags::COMPARABLE,
            BinaryOp::And | BinaryOp::Or => TypeBoundaryFlags::BOOL,
            BinaryOp::BitOr | BinaryOp::BitAnd => {
                TypeBoundaryFlags::BOOL | TypeBoundaryFlags::INTEGER
            }
            BinaryOp::Mod => TypeBoundaryFlags::NUMERIC,
            BinaryOp::BitRightShift | BinaryOp::BitLeftShift | BinaryOp::BitXor => {
                TypeBoundaryFlags::INTEGER
            }
        }
    }
}

impl ChrnClassifiable for BinaryOp {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            BinaryOp::Add => ChrnClassified::Plus,
            BinaryOp::Sub => ChrnClassified::Hyphen,
            BinaryOp::Mult => ChrnClassified::Asterisk,
            BinaryOp::Div => ChrnClassified::Slash,
            BinaryOp::Greater => ChrnClassified::CAngleBracket,
            BinaryOp::Less => ChrnClassified::OAngleBracket,
            BinaryOp::GreaterOrEq => ChrnClassified::GreaterOrEq,
            BinaryOp::LessOrEq => ChrnClassified::LessOrEq,
            BinaryOp::Mod => ChrnClassified::Percent,
            BinaryOp::And => ChrnClassified::DoubleAmpersand,
            BinaryOp::Or => ChrnClassified::DoubleVerticalBar,
            BinaryOp::EqTo => ChrnClassified::DoubleEquals,
            BinaryOp::NotEq => ChrnClassified::ExclamationPointEq,
            BinaryOp::BitOr => ChrnClassified::VerticalBar,
            BinaryOp::BitAnd => ChrnClassified::Ampersand,
            BinaryOp::BitRightShift => ChrnClassified::DoubleCAngleBracket,
            BinaryOp::BitLeftShift => ChrnClassified::DoubleOAngleBracket,
            BinaryOp::BitXor => ChrnClassified::Caret,
        }
    }
}

/// Ast variable
#[derive(Debug)]
pub struct AbstractVar {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    //// Type annotatoin
    // pub ty_ann: Option<SpannedContainer<TypeExpr>>,
    pub spanned_expr: SpannedContainer<AstExpr>,
    pub is_priv: bool,
}

impl AbstractVar {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        // ty_ann: Option<SpannedContainer<TypeExpr>>,
        spanned_expr: SpannedContainer<AstExpr>,
        is_priv: bool,
    ) -> AbstractVar {
        AbstractVar {
            name_id,
            name_span,
            spanned_expr,
            // ty_ann,
            is_priv,
        }
    }
}

/// A directive that has contextual value that does not take any parameters.
/// Syntax: `#{identifier}`
#[derive(Debug)]
pub struct AbstractDirectiveUnparameterized {
    pub sp_name_id: SpannedContainer<InternedIdUTF8>,
}

impl AbstractDirectiveUnparameterized {
    pub fn new(sp_name_id: SpannedContainer<InternedIdUTF8>) -> AbstractDirectiveUnparameterized {
        AbstractDirectiveUnparameterized { sp_name_id }
    }
}

// The preprocess naming removal is quite suspicious!
// Maybe being preprocessed is just a state that either directive may be in?
/// A directive that takes parameters.
/// Syntax: `#{identifier}({expr}, ..)`
#[derive(Debug)]
pub struct AbstractDirectiveParameterized {
    /// Spanned identifier of `Self`
    pub sp_name_id: SpannedContainer<InternedIdUTF8>,
    /// Arguments and the span of their enclosing parentheses.
    pub sp_args: SpannedContainer<Vec<SpannedContainer<AstExpr>>>,
}

impl AbstractDirectiveParameterized {
    pub fn new(
        sp_name_id: SpannedContainer<InternedIdUTF8>,
        sp_args: SpannedContainer<Vec<SpannedContainer<AstExpr>>>,
    ) -> Self {
        Self {
            sp_name_id,
            sp_args,
        }
    }
}

// Need a different name, typedef was not supposed to be permrnemanent permeation.
// TopLevelField? TopField? FrontField?
/// Ast front-defined type
#[derive(Debug)]
pub struct AbstractTypeDef {
    /// Identifier of `self`
    pub name_id: InternedIdUTF8,
    /// Span for identifer of `self`
    pub name_span: SourceSpan,
    pub sp_ty_expr: SpannedContainer<TypeExpr>,
    pub is_priv: bool,
    pub conds: Vec<SpannedContainer<AstExpr>>,
    pub directives: Vec<AbstractDirectiveUnparameterized>,
}

impl AbstractTypeDef {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        sp_ty_expr: SpannedContainer<TypeExpr>,
        directives: Vec<AbstractDirectiveUnparameterized>,
        is_priv: bool,
        conds: Vec<SpannedContainer<AstExpr>>,
    ) -> AbstractTypeDef {
        AbstractTypeDef {
            name_id,
            name_span,
            is_priv,
            sp_ty_expr,
            directives,
            conds,
        }
    }
}

/// Ast struct
#[derive(Debug)]
pub struct AbstractStruct {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub glob_conds: Vec<SpannedContainer<AstExpr>>,
    pub glob_directives: Vec<AbstractDirectiveUnparameterized>,
    pub fields: Vec<AbstractTypeDef>,
    pub is_priv: bool,
}

impl AbstractStruct {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        glob_conds: Vec<SpannedContainer<AstExpr>>,
        glob_directives: Vec<AbstractDirectiveUnparameterized>,
        fields: Vec<AbstractTypeDef>,
        is_priv: bool,
    ) -> AbstractStruct {
        AbstractStruct {
            name_id,
            name_span,
            glob_directives,
            glob_conds,
            fields,
            is_priv,
        }
    }
}

/// Ast enum
#[derive(Debug)]
pub struct AbstractEnum {
    // Would be SymbolId in symbol table anyways
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub variants: Vec<AbstractVariant>,
    pub glob_conds: Vec<SpannedContainer<AstExpr>>,
    pub glob_directives: Vec<AbstractDirectiveUnparameterized>,
    pub is_priv: bool,
    // pub(crate) visibility: Visibility,
}

impl AbstractEnum {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        variants: Vec<AbstractVariant>,
        glob_conds: Vec<SpannedContainer<AstExpr>>,
        glob_directives: Vec<AbstractDirectiveUnparameterized>,
        is_priv: bool,
    ) -> AbstractEnum {
        AbstractEnum {
            name_id,
            name_span,
            variants,
            glob_conds,
            glob_directives,
            is_priv,
        }
    }
}

// Hold that thought.
// What does that mean????
/// Ast enum variant
#[derive(Debug)]
pub struct AbstractVariant {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    // I think this is right?
    pub sp_ty_expr: Option<SpannedContainer<TypeExpr>>,
    pub directives: Vec<AbstractDirectiveUnparameterized>,
    pub conds: Vec<SpannedContainer<AstExpr>>,
}

impl AbstractVariant {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        // I think this is right?
        sp_ty_expr: Option<SpannedContainer<TypeExpr>>,
        conds: Vec<SpannedContainer<AstExpr>>,
        directives: Vec<AbstractDirectiveUnparameterized>,
    ) -> AbstractVariant {
        AbstractVariant {
            name_id,
            name_span,
            sp_ty_expr,
            directives,
            conds,
        }
    }
}

//FIX: Maybe rm
#[derive(Debug)]
pub struct AbstractFunc {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub params: Vec<SpannedContainer<AstExpr>>,
}

impl AbstractFunc {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        params: Vec<SpannedContainer<AstExpr>>,
    ) -> AbstractFunc {
        AbstractFunc {
            name_id,
            name_span,
            params,
        }
    }
}

#[derive(Debug)]
pub struct AbstractFuncDecl {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub params: Vec<AbstractParam>,
}

impl AbstractFuncDecl {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        params: Vec<AbstractParam>,
    ) -> AbstractFuncDecl {
        AbstractFuncDecl {
            name_id,
            name_span,
            params,
        }
    }
}
// Give parser distinct member, root configs?

/// Ast representation of config roots and members
#[derive(Debug)]
pub struct AbstractConfig {
    // In regards to "front->" defined variables, I think just allowing for, "front::inner" would be the
    // best in regards to accessing and changing fields
    // Could be a "Outer.a { }" where it is defining it's fields config specifically
    /// Name of assumed struct/enum type to configure
    // pub name_id: InternedIdUTF8,
    /// Span assocaited with name to configure
    // pub name_span: SourceSpan,
    //// Config specific to the origin of this metadata. ONLY `ConfigMember` can have this.
    pub kind: AbstractConfigKind,
    /// Configuration options for the current parent to apply
    pub ast_stmts: Vec<AstStmt>,
    /// `ScopeType` that should be looked within for the given identifier
    /// Can only be `ScopeLookupPattern::OnlyFront/NamespaceOnly`
    pub lookup_pat: ScopeLookupPattern,
    /// Configuration for inner fields to define recursively
    pub cfg_members: Vec<AbstractConfig>,
}

impl AbstractConfig {
    pub fn new(
        kind: AbstractConfigKind,
        lookup_pat: ScopeLookupPattern,
        ast_stmts: Vec<AstStmt>,
        cfg_members: Vec<AbstractConfig>,
    ) -> Self {
        Self {
            kind,
            lookup_pat,
            ast_stmts,
            cfg_members,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigRootKindFlat {
    Complex,
    Override,
}

#[derive(Debug)]
pub enum AbstractConfigKind {
    /// Name attached to root
    Root(Vec<SpannedContainer<PathSegment>>, ConfigRootMetadataKind),
    /// :(
    Member(
        SpannedContainer<InternedIdUTF8>,
        AstConfigMemberMetadataKind,
    ),
}

/// For allowing one config to hold different metadata depending on the context
#[derive(Debug)]
pub enum AstConfigMemberMetadataKind {
    Complex(AstConfigComplexMetadata),
    Override(AstConfigOverrideMetadata),
}

impl AstConfigMemberMetadataKind {
    /// Returns `true` if complex variant, false otherwise
    /// `override` section
    pub fn is_complex(&self) -> bool {
        match self {
            AstConfigMemberMetadataKind::Complex(_) => true,
            AstConfigMemberMetadataKind::Override(_) => false,
        }
    }

    /// Returns `true` if override variant, false otherwise
    pub fn is_override(&self) -> bool {
        match self {
            AstConfigMemberMetadataKind::Override(_) => true,
            AstConfigMemberMetadataKind::Complex(_) => false,
        }
    }

    pub fn expect_complex(&self) -> &AstConfigComplexMetadata {
        match self {
            AstConfigMemberMetadataKind::Complex(meta) => meta,
            _ => panic!("Expected `complex` metadata, found {:?}", self),
        }
    }

    pub fn expect_override(&self) -> &AstConfigOverrideMetadata {
        match self {
            AstConfigMemberMetadataKind::Override(meta) => meta,
            _ => panic!("Expected `override` metadata, found {:?}", self),
        }
    }
}

//NOTE: UNUSED
/// `complex` scope `ConfigMember` specific metadata
#[derive(Debug, Clone)]
pub struct AstConfigComplexMetadata {}

impl AstConfigComplexMetadata {
    pub const fn new() -> Self {
        Self {}
    }
}

/// `complex` scope `ConfigMember` specific metadata
#[derive(Debug, Clone)]
pub struct AstConfigOverrideMetadata {}

impl AstConfigOverrideMetadata {
    pub const fn new() -> Self {
        Self {}
    }
}

/// Ast parameter with type
#[derive(Debug)]
pub struct AbstractParam {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub sp_ty_expr: SpannedContainer<TypeExpr>,
}

impl AbstractParam {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        sp_ty_expr: SpannedContainer<TypeExpr>,
    ) -> AbstractParam {
        AbstractParam {
            name_id,
            name_span,
            sp_ty_expr,
        }
    }
}

#[derive(Debug)]
struct AbstractFieldDecl {
    pub name_id: InternedIdUTF8,
    pub fields: Vec<SpannedContainer<AstExpr>>,
}

// impl AbstractFieldDecl {
//     pub(crate) fn new(base: Box<Expr>, fields: Vec<Expr>) -> AbstractFieldDecl {
//         AbstractFieldDecl { base, fields }
//     }
// }

#[derive(Debug)]
pub struct AbstractAlias {
    pub name_id: InternedIdUTF8,
    pub name_span: SourceSpan,
    pub params: Vec<AbstractParam>,
    pub conds: Vec<SpannedContainer<AstExpr>>,
    pub directives: Vec<AbstractDirectiveUnparameterized>,
    pub is_priv: bool,
}

impl AbstractAlias {
    pub fn new(
        name_id: InternedIdUTF8,
        name_span: SourceSpan,
        params: Vec<AbstractParam>,
        conds: Vec<SpannedContainer<AstExpr>>,
        directives: Vec<AbstractDirectiveUnparameterized>,
        is_priv: bool,
    ) -> AbstractAlias {
        AbstractAlias {
            name_id,
            name_span,
            params,
            conds,
            directives,
            is_priv,
        }
    }
}

#[derive(Debug)]
pub struct AbstractMemberAccess {
    pub base: Box<SpannedContainer<AstExpr>>,
    pub field: InternedIdUTF8,
}

impl AbstractMemberAccess {
    pub fn new(
        base: Box<SpannedContainer<AstExpr>>,
        field: InternedIdUTF8,
    ) -> AbstractMemberAccess {
        AbstractMemberAccess { base, field }
    }
}

#[derive(Debug)]
pub struct Unary {
    pub op: UnaryOp,
    pub sp_expr: Box<SpannedContainer<AstExpr>>,
}

impl Unary {
    pub fn new(op: UnaryOp, sp_expr: Box<SpannedContainer<AstExpr>>) -> Unary {
        Unary { op, sp_expr }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum UnaryOp {
    Not,
    Negate,
    BitNot,
}

impl UnaryOp {
    /// Boundaries only for arbitrary types to use.
    /// For example, `-x` where x: u64 is valid for arbitraries since they are meant convert
    /// themselves implicitly.
    pub fn boundaries_arbitrary(&self) -> TypeBoundaryFlags {
        match self {
            UnaryOp::Not => TypeBoundaryFlags::BOOL,
            UnaryOp::Negate => TypeBoundaryFlags::NUMERIC,
            UnaryOp::BitNot => TypeBoundaryFlags::INTEGER,
        }
    }

    /// Boundaries only for actual type semantics, i.e., `-x` where x: u8 should be an error.
    pub fn boundaries_actual(&self) -> TypeBoundaryFlags {
        match self {
            UnaryOp::Negate => TypeBoundaryFlags::SIGNED_INTEGER,
            UnaryOp::Not | UnaryOp::BitNot => self.boundaries_arbitrary(),
        }
    }
}

impl ChrnClassifiable for UnaryOp {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            UnaryOp::Not => ChrnClassified::ExclamationPoint,
            UnaryOp::Negate => ChrnClassified::Hyphen,
            UnaryOp::BitNot => ChrnClassified::Tilde,
        }
    }
}
