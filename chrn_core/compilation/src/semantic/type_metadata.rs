use lang::types::BuiltinTypeMetadataKind;

#[derive(Debug)]
pub enum TypeMetadataKind {
    Builtin(BuiltinTypeMetadataKind),
    // TODO:
    TypeDef,
    Struct,
    Func,
    Alias,
    Boundaries,
    Enum,
    // Should this be a `None` instead of explicitly depicted?
    Unknown,
}
