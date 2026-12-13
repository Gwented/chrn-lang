use chrn_utils::{
    arena::Arena,
    id_types::{InternedIdUTF8, TypeId, ValueId},
    intern::Intern,
};
use lang::types::boundaries::TypeBoundaryFlags;

use crate::{
    resolvers::typechecker,
    script_compiler::ScriptCompiler,
    semantic::{
        config_schemas::{
            self, AllowedOptionValueProc, ConfigSchema, ConfigSchemaKind, OptionSchemaConstraint,
            OptionSchemaInputShape, OptionSchemaType,
        },
        hir::hir_concepts::{Type, TypeInfo},
        values::{Value, ValueInfo, ValueReduceToOptions, ValueReduceToOutput},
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
    SameTypeAsConfigMismatch,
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

/// Returns `SchemaResult` depending on the validity of the given opt
pub fn validate_opt(
    compiler: &ScriptCompiler,
    interner: &Intern,
    schema: &ConfigSchema,
    opt_name_id: InternedIdUTF8,
    opt_val_info: &ValueInfo,
    // Confirms that we are being given a const value
    opt_val_id: ValueId,
    cfg_type_id: TypeId,
) -> SchemaResult {
    // This messes with past conventions of opt meaning Option<T> not option option Options..
    let Some(schema_opt) = schema.get_opt(opt_name_id) else {
        return SchemaResult::UnknownOptionName;
    };

    // WARN: When arrays can be typed with no values inside without always being an error this
    // will be valid
    // if opt_val_info.is_empty() {
    //     return SchemaResult::Valid;
    // }

    // Specific checks like, if this is a field, can this use this option, are answered by the
    // schema itself, assuming the schema given is right.
    if let Some(opt_constraints) = schema_opt.constraints {
        match opt_constraints {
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
                if !typechecker::check_val_aligns_with_ty(compiler, cfg_type_id, opt_val_id) {
                    return SchemaResult::SameTypeAsConfigMismatch;
                }
            }
            OptionSchemaConstraint::Type(opt_ty) => {
                if !opt_ty.allows_ty(&compiler.types, opt_val_info.type_id) {
                    return SchemaResult::TypeMismatch {
                        // err_idx: 0,
                        required_opt_ty: opt_ty,
                        invalid_type_id: opt_val_info.type_id,
                    };
                }
            }
        }
    }

    if let Some(allowed_val_base) = &schema_opt.allowed_vals {
        let opt_val = &compiler.vals[opt_val_id];

        // Since the constraints check is done before this allowed check there is no way this will
        // fail since it's already the required type.
        let reduced_output = opt_val.reduce(
            compiler,
            ValueReduceToOptions::Depth(allowed_val_base.depth),
            0,
        );

        match &allowed_val_base.proc {
            AllowedOptionValueProc::Or { or_vals } => {
                match reduced_output {
                    ValueReduceToOutput::Val(reduced_val) => {
                        match reduced_val {
                            Value::ArbitraryInt(_)
                            | Value::ArbitraryFloat(_)
                            | Value::Bool(_)
                            | Value::Char(_)
                            | Value::InternedStr(_)
                            | Value::RuntimeStr(_) => {
                                let mut is_valid = false;
                                for restricted_val in or_vals.iter() {
                                    // Should return allowed value candidates, print at least 5, ...
                                    // Or maybe check similar first
                                    is_valid = typechecker::is_same_val(
                                        compiler,
                                        interner,
                                        &restricted_val.val,
                                        reduced_val,
                                    );

                                    if is_valid {
                                        if let Some(restricted_val_boundaries) =
                                            restricted_val.boundaries
                                        {
                                            let Some(cfg_boundaries) =
                                                Type::boundaries(compiler, cfg_type_id)
                                            else {
                                                todo!("Errno")
                                            };
                                            if !restricted_val_boundaries.overlaps(cfg_boundaries) {
                                                todo!("Error")
                                            }
                                        }

                                        break;
                                    }
                                }

                                if !is_valid {
                                    todo!("Not valid");
                                }
                            }
                            Value::Func(symbol_id) => todo!(),
                            // The contains match arms are the only ones that should be feasibly
                            // able to accept a list as composite as of right now.
                            Value::Tuple(value_info_ids) | Value::List(value_info_ids) => {
                                unreachable!()
                            }
                            Value::Unknown => todo!(),
                        }
                    }
                    ValueReduceToOutput::Lists(vals) | ValueReduceToOutput::Tuples(vals) => todo!(),
                }
            }
            AllowedOptionValueProc::Exact(val) => {
                todo!("Exact");
                todo!();
                // if !typechecker::is_same_val(compiler, interner, val, reduced_opt_val) {
                //     todo!("Failed")
                // }
            }
            AllowedOptionValueProc::OrContainsAny { or_vals } => {
                match reduced_output {
                    ValueReduceToOutput::Val(reduced_val) => match reduced_val {
                        Value::List(reduced_val_elems) => {
                            // Duplicates don't matter. Inputs just must all be valid.

                            let mut is_valid = false;
                            for current_val_info_id in reduced_val_elems.iter().copied() {
                                let current_val_info = &compiler.val_infos[current_val_info_id];
                                // opt_val_id means the value must be const
                                let const_val_id =
                                    current_val_info.const_val_id.expect("Should be const");
                                let current_val = &compiler.vals[const_val_id];

                                for restricted_val in or_vals.iter() {
                                    is_valid = typechecker::is_same_val(
                                        compiler,
                                        interner,
                                        &restricted_val.val,
                                        current_val,
                                    );
                                    if is_valid {
                                        if let Some(restricted_val_boundaries) =
                                            restricted_val.boundaries
                                        {
                                            let Some(cfg_boundaries) =
                                                Type::boundaries(compiler, cfg_type_id)
                                            else {
                                                todo!("Errno")
                                            };
                                            if !restricted_val_boundaries.overlaps(cfg_boundaries) {
                                                todo!("Error")
                                            }
                                        } else {
                                            break;
                                        }
                                    }
                                }
                                if !is_valid {
                                    break;
                                }
                            }
                            // Ok but did you check if it was REALLY valid?
                            if !is_valid {
                                todo!("Not valid")
                            }
                        }
                        Value::Tuple(value_info_ids) => todo!(),
                        // OrContains is only given composites
                        Value::Func(symbol_id) => todo!(),
                        Value::Unknown => todo!(),
                        Value::ArbitraryInt(_)
                        | Value::ArbitraryFloat(_)
                        | Value::Bool(_)
                        | Value::Char(_)
                        | Value::InternedStr(_)
                        | Value::RuntimeStr(_) => todo!(),
                    },
                    // Not used yet or supported by `Value::reduce`
                    ValueReduceToOutput::Lists(values) => todo!(),
                    ValueReduceToOutput::Tuples(values) => todo!(),
                }
            }
        }
    }

    SchemaResult::Valid
}
