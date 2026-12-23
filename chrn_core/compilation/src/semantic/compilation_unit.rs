use chrn_utils::id_types::{FreeExprId, ImplId, SymbolId, id_tags::TaggedId};

use crate::id_tag_decls::{
    AliasTag, ConfigRootTag, DirectiveParameterizedTag, DirectiveTag, EnumTag, StructTag,
    TypeDefTag, VarTag,
};

/// Represents all possible top-level user compilation units
#[derive(Debug, Copy, Clone)]
pub enum CompilationUnit {
    FreeExprHir(FreeExprId),
    TypeDef(TaggedId<SymbolId, TypeDefTag>),
    Struct(TaggedId<SymbolId, StructTag>),
    Enum(TaggedId<SymbolId, EnumTag>),
    Alias(TaggedId<SymbolId, AliasTag>),
    Var(TaggedId<SymbolId, VarTag>),
    DirectiveParameterized(TaggedId<ImplId, DirectiveParameterizedTag>),
    ConfigRoot(TaggedId<ImplId, ConfigRootTag>),
}
