// Not entirely sure what to do with this module
use chrn_utils::{id_types::id_tags::ArenaIndexTag, tag_decl};
tag_decl!(
    TypeDefTag,
    StructTag,
    FuncDefTag,
    FuncInstanceTag,
    EnumTag,
    AliasTag,
    VarTag,
    ConfigRootTag,
    DirectiveTag,
    DirectiveParameterizedTag,
    DirectiveUnparameterizedTag,
    FieldTag,
    VariantTag,
    ExternTypeTag,
    ConfigMemberTag,
    OptionAssignmentRootTag,
    OptionAssignmentMemberTag,
    MultiTypeAssignmentTag,
);
