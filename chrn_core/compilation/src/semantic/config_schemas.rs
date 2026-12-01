//TODO: Refactor?
use chrn_utils::{
    arena::Arena,
    id_types::{InternedId, TypeId},
    intern::UTF8Tag,
};
use lang::types::{
    boundaries::TypeBoundaryFlags,
    builtins::{
        self, BuiltinType, BuiltinTypeKind, BuiltinTypeMetadataKind, FloatMetadata, IntegerMetadata,
    },
};
use std::fmt::Display;

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::semantic::{
    canonical_repre::CanonicalRepre,
    hir::hir_concepts::{Type, TypeInfo},
    values::Value,
};

/// Represent a configurataion description that must be followed,
#[derive(Debug)]
pub struct ConfigSchema {
    pub kind: ConfigSchemaKind,
    pub opt_schema: &'static [OptionSchema],
}

impl ConfigSchema {
    pub const fn new(kind: ConfigSchemaKind, opt_schema: &'static [OptionSchema]) -> ConfigSchema {
        ConfigSchema { kind, opt_schema }
    }
    //TODO: Change to O(1) with interned id -> idx mapppppppppppppppppppppppppppppping
    //Huh

    /// Attempts to find option from the given identifier and returns it's `OptionSchema`
    pub const fn get_opt(&self, target_name_id: InternedIdUTF8) -> Option<&OptionSchema> {
        let mut i = 0;
        while i < self.opt_schema.len() {
            let opt = &self.opt_schema[i];
            if opt.name_id.inner().id == target_name_id.inner().id {
                return Some(opt);
            }
            i += 1;
        }
        None
    }

    /// Attempts to find option from the given identifier
    ///
    /// Returns `true` if present, `false` if not
    pub const fn has_opt(&self, target_name_id: InternedIdUTF8) -> bool {
        self.get_opt(target_name_id).is_some()
    }
}

/// Represents a configs options, that are preloaded by the compiler as schemas to follow
#[derive(Debug)]
pub struct OptionSchema {
    pub name_id: InternedIdUTF8,
    pub constraints: Option<&'static OptionSchemaConstraint>,
}

impl OptionSchema {
    pub const fn new(
        name_id: InternedIdUTF8,
        constraints: Option<&'static OptionSchemaConstraint>,
    ) -> OptionSchema {
        OptionSchema {
            name_id,
            constraints,
        }
    }
}

#[derive(Debug)]
pub enum ConfigSchemaKind {
    Struct,
    Enum,
    Member,
}

impl Display for ConfigSchemaKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let out = match self {
            ConfigSchemaKind::Struct => "struct",
            ConfigSchemaKind::Enum => "enum",
            ConfigSchemaKind::Member => "member",
        };
        write!(f, "{out}")
    }
}

/// All known preset schemas and the options associated with them
pub static PRESET_CONFIG_SCHEMAS: [ConfigSchema; 3] = [
    ConfigSchema::new(ConfigSchemaKind::Struct, &[OPT_CASES, OPT_IDENTS]),
    ConfigSchema::new(ConfigSchemaKind::Enum, &[OPT_CASES, OPT_IDENTS]),
    ConfigSchema::new(
        ConfigSchemaKind::Member,
        &[OPT_CASES, OPT_IDENTS, OPT_DEFAULT_VAL, OPT_SERIALIZE_AS],
    ),
];

/// Types of option restrictions
#[derive(Debug)]
pub enum OptionSchemaConstraint {
    // Boundaries(TypeBoundaryFlags),
    Type(OptionSchemaType),
    // The issue with concrete is very rarely is the type expected to be the EXACT same type,
    // especially since chrn internally uses arbitrary types for certain values.
    // Concrete(ConcreteThing),
    SameTypeAsConfig,
    // None,
}
//TODO: We need to be able to lock things like "List<str>" but we can't do that with `Type`
//as well. Technically could use built-in. I guessssssssssssssssssssss. s. :(

const fn new_list(opt: &'static OptionSchemaType) -> OptionSchemaType {
    OptionSchemaType::List(opt)
}

//TODO: Need a more sophisticated type checking system here since we need something like #bin to be
//an integer AND the actual given input to be integer.
//TODO: Should check if it's something like bin, scient, etc.
const OPT_SERIALIZE_AS: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_SERIALIZE_AS).into_tagged::<UTF8Tag>(),
    // str
    Some(&OptionSchemaConstraint::Type(OptionSchemaType::Str)),
);

const OPT_DEFAULT_VAL: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_DEFAULT_VAL).into_tagged::<UTF8Tag>(),
    Some(&OptionSchemaConstraint::SameTypeAsConfig),
);

const OPT_IDENTS: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_IDENTS).into_tagged::<UTF8Tag>(),
    // List<str>
    Some(&OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
);

const OPT_CASES: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_CASES).into_tagged::<UTF8Tag>(),
    // List<str>
    Some(&OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
);

//TODO: Split modules
/// Shape of input in relation to something like an integer, set, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionSchemaInputShape {
    Scalar,
    Composite,
}

impl OptionSchemaInputShape {
    /// Converts the given `TypeId` to `Self`
    pub fn from_ty(types: &Arena<TypeInfo, TypeId>, mut type_id: TypeId) -> Self {
        let ground_type_id = Type::grind_type(types, type_id);
        match &types[ground_type_id].ty {
            Type::BuiltinTypeInfo(info) => Self::from_ty_builtin(info.ty.kind()),
            // Shapes don't exist for these yet
            // Maybe this should rely on type metadata instead?
            Type::Struct(struct_def) => todo!(),
            Type::Enum(enum_def) => todo!(),
            Type::Func(func_def) => todo!(),
            Type::Alias(alias_def) => todo!(),
            Type::TypeDef(type_def) => todo!(),
            Type::Boundaries(type_boundary_flags) => todo!(),
            Type::Unknown => todo!(),
            Type::Deferred(type_id) => unreachable!(),
        }
    }

    pub fn from_val(syms: &Arena<TypeInfo, TypeId>, val: Value) -> Self {
        match val {
            Value::ArbitraryInt(_)
            | Value::ArbitraryFloat(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::InternedStr(_)
            | Value::RuntimeStr(_) => OptionSchemaInputShape::Scalar,
            Value::List(_) | Value::Tuple(_) => OptionSchemaInputShape::Composite,
            // Return type
            Value::Func(symbol_id) => todo!(),
            Value::Unknown => todo!(),
        };
        todo!()
    }

    /// Converts the given `BuiltinTypeKind` to `Self`
    pub const fn from_ty_builtin(kind: BuiltinTypeKind) -> Self {
        if kind.is_data_structure() {
            Self::Composite
        } else {
            Self::Scalar
        }
    }
}

#[derive(Debug)]
pub enum OptionSchemaType {
    Integer(IntegerMetadata),
    Float(FloatMetadata),
    Str,
    Bool,
    Char,
    // Maybe
    Boundaries(TypeBoundaryFlags),
    List(&'static OptionSchemaType),
}

// static DOUBLE: &OptionSchemaType = &new_list(&new_list(&new_list(&OptionSchemaType::Str)));
impl OptionSchemaType {
    // This could be compile-time
    pub fn canonical_repre(&self) -> CanonicalRepre {
        let mut s = String::new();
        let mut current_opt = self;
        let mut openings = 0;

        loop {
            match current_opt {
                OptionSchemaType::Integer(_) => s.push_str(builtins::GENERAL_INTEGER_NAME),
                OptionSchemaType::Float(_) => s.push_str(builtins::GENERAL_FLOAT_NAME),
                OptionSchemaType::Str => s.push_str(BuiltinTypeKind::Str.name_str()),
                OptionSchemaType::Bool => s.push_str(BuiltinTypeKind::Bool.name_str()),
                OptionSchemaType::Char => s.push_str(BuiltinTypeKind::Char.name_str()),
                // Wouldn't you want the highest? or like, all of them?
                OptionSchemaType::Boundaries(boundaries) => s.push_str(&boundaries.to_string()),
                OptionSchemaType::List(inner_opt_ty) => {
                    openings += 1;
                    s.push_str("List<");
                    current_opt = inner_opt_ty;
                    continue;
                }
            }

            s.push_str(&">".repeat(openings));
            break;
        }
        CanonicalRepre::new(s)
    }

    //TEST: This is here because the parser interprets everything it's given as an array of
    //something, meaning we need to later check if the schema is internally expecting an array of
    //something or not so that it can remove the outer list type at it's own discretion
    /// Expected shape of input to be checked against
    pub const fn input_shape(&self) -> OptionSchemaInputShape {
        match self {
            OptionSchemaType::Integer(_)
            | OptionSchemaType::Float(_)
            | OptionSchemaType::Str
            | OptionSchemaType::Bool
            | OptionSchemaType::Char
            | OptionSchemaType::Boundaries(_) => OptionSchemaInputShape::Scalar,
            OptionSchemaType::List(_) => OptionSchemaInputShape::Composite,
        }
    }

    /// Checks if the given `TypeId` aligns with the constraints expressed by `Self`
    pub fn allows_ty(&self, types: &Arena<TypeInfo, TypeId>, type_id: TypeId) -> bool {
        let ground_type_id = Type::grind_type(&types, type_id);
        let ty = &types[ground_type_id].ty;

        match (self, ty) {
            (_, Type::BuiltinTypeInfo(info)) => self.allows_ty_builtin(types, &info.ty),
            // (
            //     Type::Boundaries(type_boundary_flags),
            //     OptionSchemaType::Integer(integer_metadata),
            // ) => {
            //     todo!()
            // }
            // (Type::Boundaries(type_boundary_flags), OptionSchemaType::Str) => todo!(),
            (
                OptionSchemaType::Boundaries(type_boundary_flags_),
                Type::Boundaries(type_boundary_flags),
            ) => todo!(),
            // Maybe this just takes ret_type_id recursively and thats it
            // (Type::Func(func_def), OptionSchemaType::Integer(integer_metadata)) => todo!(),
            // (Type::Func(func_def), OptionSchemaType::Str) => todo!(),
            // (Type::Func(func_def), OptionSchemaType::Boundaries(type_boundary_flags)) => todo!(),
            // (Type::Func(func_def), OptionSchemaType::List(option_schema_type)) => todo!(),
            _ => false,
        }
    }

    /// Checks if the given `BuiltinType` aligns with the constraints expressed by `Self`
    pub fn allows_ty_builtin(
        &self,
        types: &Arena<TypeInfo, TypeId>,
        builtin: &BuiltinType,
    ) -> bool {
        //TODO: When the rest of this is used for the compile-time opts make it share with the
        //existing metadata check which is almost identicial
        match (self, builtin) {
            (
                OptionSchemaType::Integer(opt_meta),
                BuiltinType::I8
                | BuiltinType::U8
                | BuiltinType::U16
                | BuiltinType::I16
                | BuiltinType::I32
                | BuiltinType::U32
                | BuiltinType::U64
                | BuiltinType::I64
                | BuiltinType::I128
                | BuiltinType::U128
                | BuiltinType::BigInt,
            ) => {
                let BuiltinTypeMetadataKind::Integer(int_meta) = builtin.kind().type_metadata()
                else {
                    todo!()
                };
                todo!()
            }
            // This should be impossible. You cannot type a value of uptr/iptr
            // (OptionSchemaType::Integer(integer_metadata), BuiltinType::IPtr) => todo!(),
            // (OptionSchemaType::Integer(integer_metadata), BuiltinType::UPtr) => todo!(),
            (
                OptionSchemaType::Float(opt_meta),
                BuiltinType::F16
                | BuiltinType::F32
                | BuiltinType::F64
                | BuiltinType::F128
                | BuiltinType::BigFloat,
            ) => todo!(),
            //NOTE: This is basically all the exact same code in the type metadata constraint check,
            //should this be more generalized? Meaning, option schema type & BuiltinTypeMetadataKind
            //just share the same layer. !
            (OptionSchemaType::Bool, BuiltinType::Bool)
            | (OptionSchemaType::Char, BuiltinType::Char)
            | (OptionSchemaType::Str, BuiltinType::Str) => true,
            // Ok.
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::I8) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::U8) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::I16) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::U16) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::F16) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::I32) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::U32) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::F32) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::I64) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::U64) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::F64) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::I128) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::U128) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::F128) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::IPtr) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::UPtr) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Bool) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Nil) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Char) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Str) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::BigInt) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::BigFloat) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::List(type_id)) => {
            //     todo!()
            // }
            // (
            //     OptionSchemaType::Boundaries(type_boundary_flags),
            //     BuiltinType::Map(type_id, type_id1),
            // ) => todo!(),
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Set(type_id)) => {
            //     todo!()
            // }
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Tuple(type_ids)) => {
            //     todo!()
            // }
            // (OptionSchemaType::Boundaries(type_boundary_flags), BuiltinType::Runtime) => todo!(),
            (OptionSchemaType::List(opt_inner), BuiltinType::List(type_id)) => {
                // todo!();
                // Is this it?
                opt_inner.allows_ty(types, *type_id)
            }
            _ => false,
        }
    }
}

pub const fn get_cfg_schema(kind: ConfigSchemaKind) -> &'static ConfigSchema {
    match kind {
        ConfigSchemaKind::Struct => &PRESET_CONFIG_SCHEMAS[0],
        ConfigSchemaKind::Enum => &PRESET_CONFIG_SCHEMAS[1],
        ConfigSchemaKind::Member => &PRESET_CONFIG_SCHEMAS[2],
    }
}
