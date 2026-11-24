//TODO: Refactor?
use chrn_utils::{
    arena::Arena,
    id_types::{InternedId, TypeId},
    intern::UTF8Tag,
};
use lang::types::{
    boundaries::TypeBoundaryFlags,
    builtins::{BuiltinType, BuiltinTypeMetadataKind, FloatMetadata, IntegerMetadata},
};
use std::fmt::Display;

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::semantic::hir::hir_concepts::{Type, TypeInfo};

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
    pub constraints: Option<OptionSchemaConstraint>,
}

impl OptionSchema {
    pub const fn new(
        name_id: InternedIdUTF8,
        constraints: Option<OptionSchemaConstraint>,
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
    Boundaries(TypeBoundaryFlags),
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
    Some(OptionSchemaConstraint::Type(OptionSchemaType::Str)),
);

const OPT_DEFAULT_VAL: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_DEFAULT_VAL).into_tagged::<UTF8Tag>(),
    Some(OptionSchemaConstraint::SameTypeAsConfig),
);

const OPT_IDENTS: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_IDENTS).into_tagged::<UTF8Tag>(),
    // List<str>
    Some(OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
);

const OPT_CASES: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_CASES).into_tagged::<UTF8Tag>(),
    // List<str>
    Some(OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
);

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

/// Shape of input in relation to something like an integer, set, etc.
pub enum OptionSchemaInputShape {
    Scalar,
    Composite,
}

impl OptionSchemaType {
    //TEST: This is here because the parser interprets everything it's given as an array of
    //something, meaning we need to later check if the schema is internally expecting an array of
    //something or not so that it can remove the outer list type at it's own discretion
    /// Expected shape of input to be checked against
    pub fn input_shape(&self) -> OptionSchemaInputShape {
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

        match (ty, self) {
            (Type::BuiltinTypeInfo(info), _) => self.allows_ty_builtin(types, &info.ty),
            // (
            //     Type::Boundaries(type_boundary_flags),
            //     OptionSchemaType::Integer(integer_metadata),
            // ) => {
            //     todo!()
            // }
            // (Type::Boundaries(type_boundary_flags), OptionSchemaType::Str) => todo!(),
            (
                Type::Boundaries(type_boundary_flags),
                OptionSchemaType::Boundaries(type_boundary_flags_),
            ) => todo!(),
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
            (OptionSchemaType::Bool, BuiltinType::Bool) => todo!(),
            (OptionSchemaType::Str, BuiltinType::Str) => true,
            (OptionSchemaType::Char, BuiltinType::Char) => todo!(),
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
