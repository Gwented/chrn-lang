//TODO: Refactor?
use chrn_utils::{arena::Arena, id_types::TypeId, intern::UTF8Tag};
use lang::types::{
    boundaries::TypeBoundaryFlags,
    builtins::{
        self, BuiltinType, BuiltinTypeKind, BuiltinTypeMetadataKind, FloatMetadata, IntegerMetadata,
    },
};
use std::fmt::Display;

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::semantic::{
    canonical_repre::CanonicalTypeRepre,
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

    //TODO: Use match if it grows further.
    /// Attempts to find option from the given identifier and returns it's `OptionSchema`
    pub const fn get_opt(&self, target_name_id: InternedIdUTF8) -> Option<&OptionSchema> {
        let mut i = 0;
        while i < self.opt_schema.len() {
            let opt = &self.opt_schema[i];
            if opt.kind.name_id().inner().id == target_name_id.inner().id {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionSchemaKind {
    Cases,
    SerializeAs,
    DefaultVal,
    Idents,
}

impl OptionSchemaKind {
    pub const fn name_id(self) -> InternedIdUTF8 {
        let id = match self {
            OptionSchemaKind::Cases => intern::INTERNED_CASES,
            OptionSchemaKind::SerializeAs => intern::INTERNED_SERIALIZE_AS,
            OptionSchemaKind::DefaultVal => intern::INTERNED_DEFAULT_VAL,
            OptionSchemaKind::Idents => intern::INTERNED_IDENTS,
        };
        InternedIdUTF8::new(id)
    }
}

/// Compile-time schema for options
#[derive(Debug)]
pub struct OptionSchema {
    /// Idnetifier of `self`
    pub kind: OptionSchemaKind,
    /// Constraints that must be met to use this option
    /// `None` means that there are no expected constraints,
    pub constraints: Option<&'static OptionSchemaConstraint>,
    /// Specified values that are allowed
    /// `None` means that there is no value restriction.
    pub allowed_vals: Option<AllowedOptionValue>,
}

impl OptionSchema {
    pub const fn new(
        kind: OptionSchemaKind,
        constraints: Option<&'static OptionSchemaConstraint>,
        allowed_vals: Option<AllowedOptionValue>,
    ) -> OptionSchema {
        OptionSchema {
            kind,
            constraints,
            allowed_vals,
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

//Ask me things
static STRUCT_OPT_SCHEMA: [OptionSchema; 2] = [OPT_CASES, OPT_IDENTS];
static ENUM_OPT_SCHEMA: [OptionSchema; 2] = [OPT_CASES, OPT_IDENTS];
static MEMBER_OPT_SCHEMA: [OptionSchema; 4] =
    [OPT_CASES, OPT_IDENTS, OPT_DEFAULT_VAL, OPT_SERIALIZE_AS];

/// All known preset schemas and the options associated with them
pub static PRESET_CONFIG_SCHEMAS: [ConfigSchema; 3] = [
    ConfigSchema::new(ConfigSchemaKind::Struct, &STRUCT_OPT_SCHEMA),
    ConfigSchema::new(ConfigSchemaKind::Enum, &ENUM_OPT_SCHEMA),
    ConfigSchema::new(ConfigSchemaKind::Member, &MEMBER_OPT_SCHEMA),
];

/// Types of option restrictions
#[derive(Debug)]
pub enum OptionSchemaConstraint {
    Type(OptionSchemaType),
    SameTypeAsConfig,
}

const fn new_list(opt: &'static OptionSchemaType) -> OptionSchemaType {
    OptionSchemaType::List(opt)
}

// Maybe specify in name thsi is for compeitmeoeamo nes
#[derive(Debug)]
pub struct AllowedOptionValue {
    /// Depth the value this allowed value is being compared to should be.
    /// Example: If we are given List<List<i32>>, we may want to ask for it to increment it's
    /// depth to just List<i32> so we can compare on a deeper level.
    pub depth: u32,
    pub proc: AllowedOptionValueProc,
}

impl AllowedOptionValue {
    pub const fn new(depth: u32, proc: AllowedOptionValueProc) -> Self {
        Self { depth, proc }
    }

    pub const fn new_one_depth(proc: AllowedOptionValueProc) -> Self {
        Self { depth: 1, proc }
    }

    pub const fn new_zero_depth(proc: AllowedOptionValueProc) -> Self {
        Self { depth: 0, proc }
    }
}

// Option value procedure? Really?
// YES REALLY
/// Procedure for a restricted value/values
#[derive(Debug)]
pub enum AllowedOptionValueProc {
    // And { and: &'static [Value] },
    /// OR comparison
    Or {
        or_vals: &'static [OptionSchemaRestrictedValue],
    },
    /// Expects to be compared to the inside of a composite
    OrContainsAny {
        or_vals: &'static [OptionSchemaRestrictedValue],
    },
    Exact(Value),
}

#[derive(Debug)]
pub struct OptionSchemaRestrictedValue {
    pub val: Value,
    pub boundaries: Option<TypeBoundaryFlags>,
}

impl OptionSchemaRestrictedValue {
    pub const fn new(val: Value, boundaries: Option<TypeBoundaryFlags>) -> Self {
        Self { val, boundaries }
    }
}

// This works with allowed vals because it's using scalars
static SERIALIZE_AS_VALS: [OptionSchemaRestrictedValue; 5] = [
    //TODO: Will probably rename these to being in full
    //Will probably need to make a struct where it holds this value, but it also has an `Option`
    //constraint itself which is likely to be `TypeBoundaryFlags`.
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_OCTAL.into_tagged::<UTF8Tag>()),
        Some(TypeBoundaryFlags::INTEGER),
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_HEX.into_tagged::<UTF8Tag>()),
        Some(TypeBoundaryFlags::INTEGER),
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_BIN.into_tagged::<UTF8Tag>()),
        Some(TypeBoundaryFlags::INTEGER),
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_SCIENT.into_tagged::<UTF8Tag>()),
        Some(TypeBoundaryFlags::FLOAT),
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_UNICODE.into_tagged::<UTF8Tag>()),
        Some(TypeBoundaryFlags::CHARACTER_MAPPABLE),
    ),
];

//TODO: Need a more sophisticated type checking system here since we need something like #bin to be
//an integer AND the actual given input to be integer.
//TODO: Should check if it's something like bin, scient, etc.
const OPT_SERIALIZE_AS: OptionSchema = OptionSchema::new(
    OptionSchemaKind::SerializeAs,
    // str
    Some(&OptionSchemaConstraint::Type(OptionSchemaType::Str)),
    Some(AllowedOptionValue::new_zero_depth(
        AllowedOptionValueProc::Or {
            or_vals: &SERIALIZE_AS_VALS,
        },
    )),
);

const OPT_DEFAULT_VAL: OptionSchema = OptionSchema::new(
    OptionSchemaKind::DefaultVal,
    Some(&OptionSchemaConstraint::SameTypeAsConfig),
    None,
);

const OPT_IDENTS: OptionSchema = OptionSchema::new(
    OptionSchemaKind::Idents,
    // List<str>
    Some(&OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
    None,
);

static CASES_VALS: [OptionSchemaRestrictedValue; 4] = [
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_CAMEL_CASE.into_tagged::<UTF8Tag>()),
        None,
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_UPPER_CAMEL_CASE.into_tagged::<UTF8Tag>()),
        None,
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_SNAKE_CASE.into_tagged::<UTF8Tag>()),
        None,
    ),
    OptionSchemaRestrictedValue::new(
        Value::InternedStr(intern::INTERNED_SCREAMING_SNAKE_CASE.into_tagged::<UTF8Tag>()),
        None,
    ),
];

const OPT_CASES: OptionSchema = OptionSchema::new(
    OptionSchemaKind::Cases,
    // List<str>
    Some(&OptionSchemaConstraint::Type(new_list(
        &OptionSchemaType::Str,
    ))),
    Some(AllowedOptionValue::new_zero_depth(
        AllowedOptionValueProc::OrContainsAny {
            or_vals: &CASES_VALS,
        },
    )),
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
            Value::Nil => todo!(),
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

/// Compile-time recursive type representation for config schemas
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
    pub fn canonical_repre(&self) -> CanonicalTypeRepre {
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
        CanonicalTypeRepre::new(s)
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
