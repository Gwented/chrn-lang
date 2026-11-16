//TODO: Refactor?
use chrn_utils::{id_types::InternedId, intern::UTF8Tag};
use lang::types::{boundaries::TypeBoundaryFlags, builtins::BuiltinType};
use std::fmt::Display;

use chrn_utils::{id_types::InternedIdUTF8, intern};

use crate::semantic::hir::hir_concepts::Type;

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
        &[OPT_CASES, OPT_IDENTS, OPT_DEFAULT_VAL],
    ),
];

/// Types of option restrictions
#[derive(Debug)]
pub enum OptionSchemaConstraint {
    Boundaries(TypeBoundaryFlags),
    // The issue with concrete is very rarely is the type expected to be the EXACT same type,
    // especially since chrn internally uses arbitrary types for certain values.
    // Concrete(ConcreteThing),
    SameTypeAsConfig,
    // None,
}
//TODO: We need to be able to lock things like "List<str>" but we can't do that with `Type`
//as well. Technically could use built-in. I guessssssssssssssssssssss. s. :(

const OPT_DEFAULT_VAL: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_DEFAULT_VAL).into_tagged::<UTF8Tag>(),
    Some(OptionSchemaConstraint::SameTypeAsConfig),
);
const OPT_IDENTS: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_IDENTS).into_tagged::<UTF8Tag>(),
    Some(OptionSchemaConstraint::Boundaries(TypeBoundaryFlags::STR)),
);
const OPT_CASES: OptionSchema = OptionSchema::new(
    InternedId::new(intern::INTERNED_CASES).into_tagged::<UTF8Tag>(),
    Some(OptionSchemaConstraint::Boundaries(TypeBoundaryFlags::STR)),
);

pub const fn get_cfg_schema(kind: ConfigSchemaKind) -> &'static ConfigSchema {
    match kind {
        ConfigSchemaKind::Struct => &PRESET_CONFIG_SCHEMAS[0],
        ConfigSchemaKind::Enum => &PRESET_CONFIG_SCHEMAS[1],
        ConfigSchemaKind::Member => &PRESET_CONFIG_SCHEMAS[2],
    }
}
