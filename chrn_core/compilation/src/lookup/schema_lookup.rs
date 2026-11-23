use chrn_utils::{
    arena::Arena,
    id_types::{InternedIdUTF8, TypeId, ValueId, ValueInfoId},
};
use lang::types::{
    boundaries::TypeBoundaryFlags,
    builtins::{BuiltinType, BuiltinTypeKind},
};

use crate::{
    constraints,
    script_compiler::ScriptCompiler,
    semantic::{
        config_schemas::{
            self, ConfigSchema, ConfigSchemaKind, OptionSchemaConstraint, OptionSchemaType,
        },
        hir::hir_concepts::{Type, TypeInfo},
        type_metadata::{self},
    },
    walk_type_id_deferred,
};

/// Result type for schema lookups. This exists due to the fact that there is no `Ok` or `Err`
/// inherit concept behind whether or not something was found.
#[derive(Debug, Clone)]
pub enum SchemaResult {
    /// The schema was...valid
    Valid,
    // How about "bounds"?
    /// Contains the index of the value that failed from the slice of values given
    BoundaryMismatch {
        err_idx: usize,
        required_boundaries: TypeBoundaryFlags,
        err_boundaries: TypeBoundaryFlags,
    },
    // Do functions have boundaries based off return type?
    /// Option has boundaries but the value being checked is invalid in regards to having boundaries
    /// in the first place.
    ///
    /// Contains the index of the value that failed from the slice of values given
    NoBoundariesInValue {
        err_idx: usize,
        required_boundaries: TypeBoundaryFlags,
    },
    /// An example of this is an option like `default_val` being used for something like an
    /// enum variant "State { state }" where state doesn't actually have a type attached.
    /// This would mean that `state` fundamentally has no boundaries so any option that may
    /// require the config it's apart of to fulfill some form of boundary would be impossible,
    /// since `state` cannot support boundaries.
    CannotSupportBoundaries,
    // A little too specific right now. Likely need to collapse this just like the arg constraints
    // were where they have their to_string so that all of these cases are RO#$I@#O
    /// Expected each value to be of the same as the config having it's properties defined.
    SameTypeAsUserMismatch {
        err_idx: usize,
        err_boundaries_opt: Option<TypeBoundaryFlags>,
        user_boundaries: TypeBoundaryFlags,
    },
    /// Identifier given doesn't exist for particular schema kind.
    UnknownOptionName,
}

//TEST: This language construct is still confusing to find the best version of.
/// Uses `TypeId` to search for if there is a schema available to match contents against
pub fn get_schema_from_type_id(
    types: &Arena<TypeInfo, TypeId>,
    mut type_id: TypeId,
) -> Option<&'static ConfigSchema> {
    let checked = walk_type_id_deferred!(&types, type_id);
    match &types[checked.inner].ty {
        //TEST:
        Type::Struct(_) => config_schemas::get_cfg_schema(ConfigSchemaKind::Struct).into(),
        Type::Enum(_) => config_schemas::get_cfg_schema(ConfigSchemaKind::Enum).into(),
        // WARN: Not sure about this but tyepdefs are internally literally fields, but that depends
        // on if the inner of the typedef is actually a field. Um. Seems fine for now.
        Type::TypeDef(_) => config_schemas::get_cfg_schema(ConfigSchemaKind::Member).into(),
        Type::Alias(_)
        | Type::Boundaries(_)
        | Type::BuiltinTypeInfo(_)
        | Type::Func(_)
        | Type::Unknown => None,
        Type::Deferred(_) => unreachable!(),
    }
}

/// GIVE ME THE RIGHT SCHEMA question_mark
pub fn validate_opt(
    compiler: &ScriptCompiler,
    schema: &ConfigSchema,
    // User as in the config member/root's boundaries not an actual user
    //
    // This is more like, cfg_ty_boundaries
    user_boundaries_opt: Option<TypeBoundaryFlags>,
    // Given like this so it doesn't matter if it's a root or member option
    opt_name_id: InternedIdUTF8,
    opt_val_infos: &[ValueInfoId],
    user_type_id: TypeId,
) -> SchemaResult {
    // This messes with past conventions of opt meaning Option<T> not option option Options..
    let Some(schema_opt) = schema.get_opt(opt_name_id) else {
        return SchemaResult::UnknownOptionName;
    };

    // Specific checks like, if this is a field, can this use this option, are answered by the
    // schema itself, assuming the schema given is right.
    match &schema_opt.constraints {
        Some(required_opt_constraints) => {
            match required_opt_constraints {
                // [1]
                OptionSchemaConstraint::Boundaries(required_boundaries) => {
                    let required_boundaries = *required_boundaries;
                    // Ok
                    for (i, val_info_id) in opt_val_infos.iter().enumerate() {
                        let val_id = compiler.val_infos[*val_info_id]
                            .const_val_id
                            .expect("Must have be given const array");
                        let val = &compiler.vals[val_id];
                        // Since valid or not is not descriptive, we should probably have this
                        // as spanned as the other non-assuming result types
                        let Some(current_boundaries) = val.kind().boundaries() else {
                            return SchemaResult::NoBoundariesInValue {
                                err_idx: i,
                                required_boundaries,
                            };
                        };

                        if !current_boundaries.overlaps(required_boundaries) {
                            return SchemaResult::BoundaryMismatch {
                                err_idx: i,
                                required_boundaries,
                                err_boundaries: current_boundaries,
                            };
                        }
                    }
                }
                // [2]
                OptionSchemaConstraint::SameTypeAsConfig => {
                    let ty_meta = type_metadata::get_type_metadata(&compiler.types, user_type_id);
                    //TODO: Will have maybe "can_be_type" (horrible name) as a method where types
                    //check if a value can be their type, which is derived from `TypeMetadata` which has the
                    //bit range and signedness.
                    for (i, val_info_id) in opt_val_infos.iter().enumerate() {
                        //TODO: The question is more so, can the opt value fit in `user_type_id` concretely.
                        let val_info = &compiler.val_infos[*val_info_id];
                        let val_id = val_info
                            .const_val_id
                            .expect("Must have be given const array");
                        let val = &compiler.vals[val_id];

                        //TEST: Seems ok
                        // let min = IntegerMetadataValue::U64(0);
                        // let max = IntegerMetadataValue::Inf;
                        // let int_meta = IntegerMetadata::new(min, max);
                        let fits = constraints::can_be_type(&ty_meta, val);
                        // dbg!(fits);
                        // panic!("Dont");
                        // Type::can_hold_val(compiler, user_type_id, val);
                        // dbg!(val.kind().boundaries(), user_boundaries_opt);

                        // Is matching all cases because this will have more cases, eventually.
                        let current_boundaries_opt = val.kind().boundaries();
                        match (current_boundaries_opt, user_boundaries_opt) {
                            (Some(current), Some(user)) => {
                                //TODO: Check concrete numerics?
                                if !current.overlaps(user) {
                                    //TODO: This is an odd issue because `UnsignedInteger` & `SIgnedInteger`
                                    //ARE different, but
                                    // dbg!(user);
                                    // dbg!(current.overlaps(user), current, user);
                                    return SchemaResult::SameTypeAsUserMismatch {
                                        err_idx: i,
                                        err_boundaries_opt: current_boundaries_opt,
                                        user_boundaries: user,
                                    };
                                }
                            }
                            // None from user boundaries could mean something like an enum with no
                            // type attached was used, where the user boundaries now reflect a None
                            // boundary and is trying to be matched against say, numbers. Should
                            // this get it's own variant since it's more so, this thing CANNOT
                            // fulfill any boundaries and you gave it a value with boundaries.
                            (Some(_), None) => {
                                return SchemaResult::CannotSupportBoundaries;
                            }
                            // None from current means it blatantly isn't capable of fulfilling any
                            // user boundaries, I believe.
                            (None, Some(user)) => {
                                return SchemaResult::SameTypeAsUserMismatch {
                                    err_idx: i,
                                    err_boundaries_opt: current_boundaries_opt,
                                    user_boundaries: user,
                                };
                            }
                            // This isn't BAD it's just not something that exists right now since
                            // the schema constraint itself wouldn't exist if it didn't have boundaries
                            (None, None) => unreachable!(),
                        }
                    }
                }
                OptionSchemaConstraint::Type(opt_ty) => {
                    // let required_boundaries = *required_boundaries;
                    for (i, val_info_id) in opt_val_infos.iter().enumerate() {
                        let val_info = &compiler.val_infos[*val_info_id];
                        let val_id = val_info
                            .const_val_id
                            .expect("Must have been given a const array");
                        let val_type_id = val_info.type_id;
                        if !opt_ty.allows_ty(&compiler.types, val_type_id) {
                            todo!("wronk")
                        }

                        // Since valid or not is not descriptive, we should probably have this
                        // as spanned as the other non-assuming result types
                        // let Some(current_boundaries) = val.kind().boundaries() else {
                        //     return SchemaResult::NoBoundariesInValue {
                        //         err_idx: i,
                        //         required_boundaries,
                        //     };
                        // };
                        //
                        // if !current_boundaries.overlaps(required_boundaries) {
                        //     return SchemaResult::BoundaryMismatch {
                        //         err_idx: i,
                        //         required_boundaries,
                        //         err_boundaries: current_boundaries,
                        //     };
                        // }
                    }
                }
            }

            SchemaResult::Valid
        }
        // Nothing to actually check against value-wise since there are no boundaries
        None => SchemaResult::Valid,
    }
}
