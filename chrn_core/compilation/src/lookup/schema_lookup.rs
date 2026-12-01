use chrn_utils::{
    arena::Arena,
    id_types::{InternedIdUTF8, TypeId, ValueId, ValueInfoId},
};
use lang::types::boundaries::TypeBoundaryFlags;

use crate::{
    constraints,
    resolvers::typechecker,
    script_compiler::ScriptCompiler,
    semantic::{
        config_schemas::{
            self, ConfigSchema, ConfigSchemaKind, OptionSchemaConstraint, OptionSchemaInputShape,
            OptionSchemaType,
        },
        hir::hir_concepts::{Type, TypeInfo},
        type_metadata::{self},
        values::{Value, ValueInfo},
    },
    walk_type_id_deferred,
};

/// Result type for schema lookups. This exists due to the fact that there is no `Ok` or `Err`
/// inherit concept behind whether or not something was found.
#[derive(Debug, Clone)]
pub enum SchemaResult {
    /// Valid schema
    Valid,
    // How about "bounds"?
    /// Contains the index of the value that failed from the slice of values given
    TypeMismatch {
        //// The index failed at
        // err_idx: usize,
        /// Option schema constraints that the given type did not satisfy
        required_opt_ty: &'static OptionSchemaType,
        /// Type that failed the opt's constraints
        invalid_type_id: TypeId,
    },
    /// Expected a particular `OptionSchemaInputShape` but got something else
    ShapeMismatch {
        expected_shape: OptionSchemaInputShape,
        found_shape: OptionSchemaInputShape,
    },
    /// An example of this is an option like `default_val` being used for something like an
    /// enum variant "enum State { state }" where state doesn't actually have a type attached.
    /// This would mean that `state` fundamentally has no boundaries so any option that may
    /// require the config it's apart of to fulfill some form of boundary would be impossible,
    /// since `state` cannot support boundaries.
    CannotSupportBoundaries,
    /// Expected each value to be the same type as the config
    SameTypeAsUserMismatch {},
    /// Identifier given doesn't exist for the particular schema
    UnknownOptionName,
    //TODO: Remove when ready
    /// Contains the index of the value that failed from the slice of values given
    BoundariesMismatch {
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
}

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
    // user_boundaries_opt: Option<TypeBoundaryFlags>,
    // Given like this so it doesn't matter if it's a root or member option
    opt_name_id: InternedIdUTF8,
    opt_val_info: &ValueInfo,
    opt_val_id: ValueId,
    user_type_id: TypeId,
) -> SchemaResult {
    // This messes with past conventions of opt meaning Option<T> not option option Options..
    let Some(schema_opt) = schema.get_opt(opt_name_id) else {
        return SchemaResult::UnknownOptionName;
    };

    // WARN: This SHOULD be valid (I think)
    // (Probably should remove)
    // if opt_val_info.is_empty() {
    //     return SchemaResult::Valid;
    // }

    // Change me
    // let const_val_id = opt_val_info.const_val_id.expect("Should be const");

    // Specific checks like, if this is a field, can this use this option, are answered by the
    // schema itself, assuming the schema given is right.
    match &schema_opt.constraints {
        Some(required_opt_constraints) => {
            match required_opt_constraints {
                // [1]
                //TODO: Merge into `OptionSchemaType`
                // OptionSchemaConstraint::Boundaries(required_boundaries) => {
                //     let required_boundaries = *required_boundaries;
                //     // Ok
                //     for (i, val_info_id) in opt_val_info.iter().enumerate() {
                //         let val_id = compiler.val_infos[*val_info_id]
                //             .const_val_id
                //             .expect("Must have be given const array");
                //         let val = &compiler.vals[val_id];
                //         // Since valid or not is not descriptive, we should probably have this
                //         // as spanned as the other non-assuming result types
                //         let Some(current_boundaries) = val.kind().boundaries() else {
                //             return SchemaResult::NoBoundariesInValue {
                //                 err_idx: i,
                //                 required_boundaries,
                //             };
                //         };
                //
                //         if !current_boundaries.overlaps(required_boundaries) {
                //             return SchemaResult::BoundariesMismatch {
                //                 err_idx: i,
                //                 required_boundaries,
                //                 err_boundaries: current_boundaries,
                //             };
                //         }
                //     }
                // }
                // [2]
                OptionSchemaConstraint::SameTypeAsConfig => {
                    // TODO: The metadata extraction depends on the type.
                    // We need to iteratively check if all const values fit within `user_type_id` .
                    // We're missing the List -> List -> i32, traversal so currently a
                    // List<List<i32>> will be a failed typecheck since we're asking if "40" fits in
                    // `List` which is just incompatible.
                    // let ty_meta = type_metadata::get_type_metadata(&compiler.types, user_type_id);
                    // Don't we still need a shape check?
                    // let user_shape = OptionSchemaInputShape::from_ty(&compiler.types, user_type_id);

                    // match user_shape {
                    //     OptionSchemaInputShape::Scalar => {
                    //         if opt_val_info {
                    //             return SchemaResult::ShapeMismatch {
                    //                 expected_shape: user_shape,
                    //                 found_shape: OptionSchemaInputShape::Composite,
                    //             };
                    //         }
                    //     }
                    //     OptionSchemaInputShape::Composite => (),
                    // }

                    if !typechecker::val_aligns_with_ty(compiler, user_type_id, opt_val_id) {
                        return SchemaResult::SameTypeAsUserMismatch {};
                    }
                    //FIX: Should have a function that uses a left type id as the absolute source of
                    //what the type structure should look like, and compare each value inside the
                    //right const val. Type to value alignment check.
                    // match &compiler.vals[opt_val_id] {
                    //     Value::Tuple(value_info_ids) | Value::List(value_info_ids) => {
                    //         for (i, val_info_id) in value_info_ids.iter().enumerate() {
                    //             let val_info = &compiler.val_infos[*val_info_id];
                    //             let val_id =
                    //                 val_info.const_val_id.expect("Must be given a const value");
                    //
                    //             if !typechecker::val_aligns_with_ty(compiler, user_type_id, val_id)
                    //             {
                    //                 return SchemaResult::SameTypeAsUserMismatch {
                    //                     err_idx_opt: Some(i),
                    //                 };
                    //             }
                    //             // Want something like "The value given does not fit in type `type`"
                    //         }
                    //     }
                    //     Value::ArbitraryInt(_)
                    //     | Value::ArbitraryFloat(_)
                    //     | Value::Bool(_)
                    //     | Value::Char(_)
                    //     | Value::Unknown
                    //     | Value::InternedStr(_)
                    //     | Value::RuntimeStr(_) => {
                    //         if !typechecker::val_aligns_with_ty(compiler, user_type_id, opt_val_id)
                    //         {
                    //             return SchemaResult::SameTypeAsUserMismatch { err_idx_opt: None };
                    //         }
                    //     }
                    //     Value::Func(sym_id) => todo!(),
                    // }
                }
                OptionSchemaConstraint::Type(opt_ty) => {
                    //TODO: Take variableeeeeeeeeeeeeeeefebaehfai
                    // let true_type_id = match opt_ty.input_shape() {
                    //     // Needs this shape check so that we properly discard of the `List` type and
                    //     // only account for the inner type.
                    //     OptionSchemaInputShape::Scalar => {
                    //         if opt_const_val.is_data_structure(compiler) {
                    //             return SchemaResult::ShapeMismatch {
                    //                 expected_shape: opt_ty.input_shape(),
                    //                 found_shape: OptionSchemaInputShape::Composite,
                    //             };
                    //         }
                    //
                    //         compiler.val_infos[opt_val_info[0]].type_id
                    //     }
                    //     OptionSchemaInputShape::Composite => {
                    //         // No extra step since it's `List` innately
                    //         opt_type_id
                    //     }
                    // };

                    // todo!();
                    if !opt_ty.allows_ty(&compiler.types, opt_val_info.type_id) {
                        return SchemaResult::TypeMismatch {
                            // err_idx: 0,
                            required_opt_ty: opt_ty,
                            invalid_type_id: opt_val_info.type_id,
                        };
                    }
                }
            }

            SchemaResult::Valid
        }
        // Nothing to actually check against
        None => SchemaResult::Valid,
    }
}
