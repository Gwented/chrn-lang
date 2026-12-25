//TODO: Schema validation
//TODO: Condition validation
//TODO: Proper directive validation
mod opt_context;
use chrn_utils::{
    err_codes::ErrorCode,
    id_types::{ExprId, ImplId, InternedIdUTF8, SymbolId, TypeId, id_tags::TaggedId},
    intern::Intern,
    source_utils::{
        source_diagnostic::{
            DiagnosticLevel, SourceDiagnostic, SourceDiagnosticSink, SourceDiagnosticSummary,
            annotations::AnnotationKind,
        },
        source_span::{self, SourceSpan},
    },
    utils::containers::{SpannedContainer, SpannedContainerRef},
};
use lang::{
    chrn_classified::{ChrnClassifiable, ChrnClassified},
    types::builtins::BuiltinType,
};

use crate::{
    chrn_compiler::ChrnCompiler,
    chrn_config::{ChrnConfig, chrn_perf::ChrnPerfStage},
    id_tag_decls::{
        AliasTag, ConfigRootTag, DirectiveParameterizedTag, EnumTag, OptionAssignmentMemberTag,
        OptionAssignmentRootTag, StructTag, TypeDefTag, VarTag,
    },
    lookup::schema_lookup::{self, MismatchTarget, SchemaResult},
    parser::ast::ast_concepts::UnaryOp,
    resolvers::{
        USER_DEFINED_TYPE_EXPECTED, USER_SYMBOL_EXPECTED,
        constraint_resolver::opt_context::OptionContext, resolver_env::ResolverEnv,
        resolver_state::CompilerStage, typechecker,
    },
    semantic::{
        canonical_repre::{
            CanonicalRepreOptions, CanonicalTypeRepre, GeneralIdentOption, IdentOption,
        },
        compilation_unit::CompilationUnit,
        config_schemas::{self, ConfigSchema, ConfigSchemaKind, OptionSchemaInputShape},
        hir::{
            hir_concepts::Type,
            hir_directives::{
                Directive, DirectiveClass, DirectivePreprocessExpectInput,
                DirectivePreprocessSchema, DirectiveUnparameterized,
            },
            hir_exprs::{DescendTreeDepth, DescendTreeReturn, ExprHir},
            hir_impls::{ConfigMember, ConfigMemberMetadataKind, ConfigRootKind},
            hir_symbols::{MemberSymbolKind, hir_funcs::FuncArgTypeConstraint},
        },
        preset_reporter::{
            self,
            preset_err::{DirectiveError, PresetErr, PresetErrReturn},
        },
        values::{CONST_VALUE_EXPECTED, Value},
    },
};

const VARIANT_TYPE_EXPR_EXPECTED: &str = "Typed enum variant should have a type expression";

// ConstraintChecker?
/// This resolver is focused on ensuring correctness in the semantic information collected from
/// previous stages.
pub struct ConstraintResolver<'a> {
    pub(crate) cfg: &'a mut ChrnConfig,
    pub(crate) interner: &'a Intern,
    pub(crate) compiler: &'a mut ChrnCompiler,
    pub(crate) summary: SourceDiagnosticSummary,
}

impl<'a> ConstraintResolver<'a> {
    /// Instantiation requires that the compiler's state is valid and will panic otherwise
    pub fn new(
        cfg: &'a mut ChrnConfig,
        interner: &'a Intern,
        compiler: &'a mut ChrnCompiler,
    ) -> ConstraintResolver<'a> {
        debug_assert_eq!(CompilerStage::Constraint, compiler.comp_stage);
        compiler.comp_stage.advance();
        ConstraintResolver {
            cfg,
            interner,
            compiler,
            summary: SourceDiagnosticSummary::default(),
        }
    }

    pub fn resolve(&mut self, env: &ResolverEnv) -> SourceDiagnosticSummary {
        self.cfg.perf_tracker_mut().start(env.region.src_id);
        // Everything skipped is not a factor in this compilation step.
        for comp_unit in env.comp_syms.iter().copied() {
            match comp_unit {
                CompilationUnit::TypeDef(sym_id) => self.resolve_typedef(sym_id, env),
                CompilationUnit::Struct(sym_id) => self.resolve_struct(sym_id, env),
                CompilationUnit::Enum(sym_id) => self.resolve_enum(sym_id, env),
                CompilationUnit::Alias(sym_id) => self.resolve_alias(sym_id, env),
                CompilationUnit::ConfigRoot(impl_id) => self.resolve_cfg_root(impl_id, env),
                CompilationUnit::DirectiveParameterized(impl_id) => {
                    self.resolve_param_directive(impl_id, env)
                }
                // Both only serve to make the above constructs easier to work with.
                // `TypeResolver` has already compiled out their purpose.
                CompilationUnit::Var(_) | CompilationUnit::FreeExprHir(_) => (),
            }
        }

        self.cfg
            .perf_tracker_mut()
            .stop(ChrnPerfStage::ConstraintResolver);
        let mut summary = SourceDiagnosticSummary::default();
        summary.append_summary(&mut self.summary);
        summary
    }

    fn resolve_param_directive(
        &mut self,
        parent_impl_id: TaggedId<ImplId, DirectiveParameterizedTag>,
        env: &ResolverEnv,
    ) {
        let direct = self.compiler.get_directive_param(parent_impl_id);
        let Some(class) = &direct.class else {
            return;
        };
        let sp_args = &direct.sp_args;

        match class {
            // Has no directive that uses this yet
            DirectiveClass::Standard => unimplemented!(),
            DirectiveClass::Preprocess => {
                let schema =
                    DirectivePreprocessSchema::try_from_interned_id(direct.sp_name_id.inner)
                        .expect("`TypeResolver` not assign `DirectiveClass` correctly");

                // To avoid diagnostic pollution
                let mut times_reported = 0;

                // Does not return as to not lose the more granular arg diagnostics
                if sp_args.inner.len() != schema.arg_layout.arg_len() {
                    let preset_err = PresetErr::ArgCountMismatch {
                        expected: schema.arg_layout.arg_len() as u32,
                        found: sp_args.inner.len() as u32,
                        span: sp_args.span,
                    };
                    preset_reporter::report_preset(
                        self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                    times_reported += 1;
                }

                for (schema_arg_idx, schema_arg) in schema.arg_layout.args().iter().enumerate() {
                    // Making sure we don't exceed either of their len
                    if schema_arg_idx == sp_args.inner.len() {
                        break;
                    }

                    let expr = &self.compiler.exprs[sp_args.inner[schema_arg_idx]];
                    // Was already reported so we need to skip
                    let Some(val_id) = expr.const_val_id(self.compiler) else {
                        continue;
                    };

                    let val = &self.compiler.vals[val_id];
                    let Some(input) = DirectivePreprocessExpectInput::from_val(val, &expr.expr_hir)
                    else {
                        let core_msg =
                            format!("no directive uses input `{}`", val.kind().to_classified());
                        let builder = SourceDiagnostic::builder(
                            None,
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(expr.meta.expect_user().span, AnnotationKind::Primary, None)
                        .add_note("may change");
                        self.summary.push_diag(builder.build());
                        continue;
                    };

                    if let Err(constraint_err) = schema_arg.allows(&input) {
                        let direct_err = DirectiveError::ParameterMismatch {
                            direct_schema_kind: schema.kind,
                            arg_idx: schema_arg_idx,
                            constraint_err,
                            sp_found_val_kind: SpannedContainer::new(
                                val.kind(),
                                expr.meta.expect_user().span,
                            ),
                        };
                        preset_reporter::report_preset(
                            self.compiler,
                            &mut self.summary,
                            direct_err.into(),
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                        times_reported += 1;
                    };
                }

                if times_reported > 0 {
                    return;
                }
            }
        }
        // May not need more here

        // debug_assert!(schema.preprocess_kind_from_inputs(&inputs).is_some());
    }

    //TODO: We need to track the current_sym_id for override so that it knows to target a member or
    //root
    //
    // The code below is far far worse than all prior because the concept of what a config is and
    // enforces is not 100% done, but the end-behavior exists so the specifics will be sorted later.
    fn resolve_cfg_root(
        &mut self,
        parent_impl_id: TaggedId<ImplId, ConfigRootTag>,
        env: &ResolverEnv,
    ) {
        // let ast_id = self.compiler.symbols[parent_sym_id]
        //     .ast_id
        //     .expect("Should be user symbols only");
        // let abs_cfg_root = env.ast_info.get_cfg_root(ast_id);

        // leconstraint_reot module = &self.compiler.mods[env.current_mod];
        let cfg_root = self.compiler.get_cfg_root(parent_impl_id);

        let Some(linked_sym_id) = cfg_root.linked_sym_id else {
            return;
        };

        //FIXME: This was artisinally crafted slop to get an idea of how to do this at first. Will
        // be handled closer to directive arg layouts

        //NOTE: Doesn't seem like multi-type assignment has any action needed here.
        // `TypeResolver` already guarantees it's a built-in type, since it's compiler-generated
        // there are no impossible paths for `change` assignments.
        //
        // When the intent of extern type is gone into more will possibly have this map out what is
        // altering what on what level to deal with possible conflicts like override being applied
        // to `JAVA` twice emitting a warn or err. But won't do anything right now since it'll
        // probably be too hallucinated.
        match cfg_root.kind {
            ConfigRootKind::Override => {
                debug_assert_eq!(
                    cfg_root.stmts.len(),
                    0,
                    "No compiler generated or user instantiated stmts should be given to `override`"
                );
            }
            ConfigRootKind::Complex => {
                let mut initial_linked_ty_id = self
                    .compiler
                    .get_ty_id_from_sym_id(linked_sym_id)
                    .expect("Should have been processed by type resolver");
                let initial_linked_ty = &self.compiler.types[initial_linked_ty_id].ty;

                let cfg_root_ty_span = self
                    .compiler
                    .get_span_from_ty_id(initial_linked_ty_id)
                    .expect(USER_DEFINED_TYPE_EXPECTED);

                // If this isn't done it will for a front defined type "len: uptr" in error
                // messages say `is type len` when the type is actually `uptr`"
                //
                // These variables are marked as "initial" and "usable" because front-defined
                // types must extract their inner `TypeDef.ty_id` if present. No front-defined
                // type means initial stays the same.
                // The collected `usable_linked_ty_id` may or may not be used.
                let (ty_name_id_opt, usable_linked_ty_id) =
                    if let Type::TypeDef(typedef) = &initial_linked_ty {
                        let name_id = self.compiler.get_name_id_from_ty_id(typedef.ty_id);
                        (name_id, typedef.ty_id)
                    } else {
                        let name_id = self.compiler.get_name_id_from_ty_id(initial_linked_ty_id);
                        (name_id, initial_linked_ty_id)
                    };

                // If the bar is ever moved to where the linking is possible even with an invalid config
                // this will be false.
                //
                // This should probably never change because the odds of linking a symbol id to such a
                // broken config being useful error message wise seems unlikely

                for opt_root_id in cfg_root.stmts.iter().copied() {
                    let opt_root = self.compiler.get_opt_assignment_root(
                        opt_root_id.into_tagged::<OptionAssignmentRootTag>(),
                    );

                    // Our schema is technically right right?
                    let schema = schema_lookup::get_schema_from_ty_id(
                        &self.compiler.types,
                        initial_linked_ty_id,
                    )
                    .expect("`TypeResolver` should only give linked sym ids to valid configs");

                    let sp_opt_name_id =
                        SpannedContainer::new(opt_root.name_id, opt_root.name_span);
                    let boundaries_opt = Type::boundaries(self.compiler, initial_linked_ty_id);

                    let opt_ctx = OptionContext::new(
                        ty_name_id_opt,
                        cfg_root_ty_span,
                        //WARN: Maybe don't use usable because it removes outer structure and identifier
                        Some(initial_linked_ty_id),
                        sp_opt_name_id,
                    );

                    if let Err(preset_err) = self.check_opt(schema, opt_ctx, opt_root.expr_id, env)
                    {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    };
                }

                for cfg_memb_id in cfg_root.common.cfg_membs.iter().copied() {
                    //WARN: Suspicious
                    if self.compiler.impl_membs[cfg_memb_id.inner()].is_unknown() {
                        continue;
                    }

                    let cfg_memb = self.compiler.get_cfg_member(cfg_memb_id);

                    match &cfg_memb.meta {
                        ConfigMemberMetadataKind::Complex(meta) => {
                            //TODO: Given the scope type, should react differently to depths of members.
                            //Or, maybe `TypeResolver` can just do this? This actually isn't that hard to check.
                            for opt_memb_id in cfg_memb.stmts.iter().copied() {
                                // Variant and field specific schemas?
                                let opt_memb = self.compiler.get_opt_assignment_member(
                                    opt_memb_id.into_tagged::<OptionAssignmentMemberTag>(),
                                );
                                let schema =
                                    config_schemas::get_cfg_schema(ConfigSchemaKind::Member);
                                // let schema = schema_lookup::get_schema_from_ty_id(self.compiler, linked_ty_id)
                                //     .expect("`TypeResolver` should only give linked sym ids to valid configs");
                                let sp_opt_name_id =
                                    SpannedContainer::new(opt_memb.name_id, opt_memb.name_span);

                                // An option may not care if the config it's being put against has a
                                // type id or not so this has to be option. Nice. Nice. Nice.
                                // Nice.nicenicenice
                                let member_ty_name_id_opt = meta
                                    .linked_memb_ty_id
                                    .map(|id| self.compiler.get_name_id_from_ty_id(id))
                                    .flatten();

                                let opt_ctx = OptionContext::new(
                                    member_ty_name_id_opt,
                                    // WARN: Is this the right span?
                                    cfg_memb.common.name_span,
                                    meta.linked_memb_ty_id,
                                    sp_opt_name_id,
                                );
                                if let Err(preset_err) =
                                    self.check_opt(schema, opt_ctx, opt_memb.expr_id, env)
                                {
                                    preset_reporter::report_preset_return(
                                        &self.compiler,
                                        &mut self.summary,
                                        preset_err,
                                        env.region,
                                        self.cfg,
                                        self.interner,
                                    );
                                };
                            }
                        }
                        // `MultiAssignType` requires no handling here which is `override`'s only
                        // current job
                        ConfigMemberMetadataKind::Override(_) => (),
                    }
                }
            }
        }
    }

    fn check_cfg_memb(&self, cfg_memb: &ConfigMember) {}

    // Coupled so it's not member option or root option specific
    //
    // For certain errors like the same type as user one, it needs to point at the member or symbol
    // it's attached to
    /// Convenience method that checks the validity of `OptionAssignment(Root/Member)`
    fn check_opt(
        // We need the config details associated with the given option, but in pieces.
        &self,
        schema: &ConfigSchema,
        opt_ctx: OptionContext,
        // Is option since if the root option is typedef, it has user boundaries to account for. If
        // the root option is a struct, there are none.
        expr_id: ExprId,
        env: &ResolverEnv,
    ) -> Result<(), PresetErrReturn> {
        //TODO: Help us
        //
        // Beep
        let opt_expr = &self.compiler.exprs[expr_id];
        //FIXME: When a non-const function is found here it panics.
        // The only scenario where non-const functions are used is inside "conditions".
        // In a config context only const ones where we DO have a const array here should pass.
        let const_val_id = opt_expr
            .const_val_id(self.compiler)
            .expect(CONST_VALUE_EXPECTED);

        match schema_lookup::validate_opt(
            self.compiler,
            self.interner,
            schema,
            opt_ctx.sp_opt_name_id.inner,
            opt_expr.val_info_id,
            const_val_id,
            opt_ctx.cfg_ty_id,
        ) {
            SchemaResult::Valid => Ok(()),
            res => {
                let opt_name = self.interner.extract_utf8_str(opt_ctx.sp_opt_name_id.inner);
                // let should_mention_idx =
                //     self.compiler.vals[const_val_id].is_composite(self.compiler);

                let src_diag = match res {
                    //WARN: Unused
                    SchemaResult::ShapeMismatch {
                        expected_shape,
                        found_shape,
                    } => {
                        // This is inline because the terms "scalar" and "composite" are more
                        // academic-coded
                        let expect_str = match expected_shape {
                            OptionSchemaInputShape::Scalar => "a single value",
                            OptionSchemaInputShape::Composite => "a list of values",
                        };

                        // TODO: It's type being acknowledged may help
                        let core_msg = format!("expected {expect_str}");

                        let err_span = opt_expr.meta.expect_user().span;

                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(err_span, AnnotationKind::Primary, None)
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "required by this option".to_string().into(),
                        )
                    }
                    SchemaResult::SameTypeAsConfigMismatch { cfg_ty_id } => {
                        let cfg_ty_repre = Type::canonical_repre_with_opts(
                            self.compiler,
                            self.interner,
                            cfg_ty_id,
                            CanonicalRepreOptions::only_general_ident_opt(
                                GeneralIdentOption::Internal,
                            ),
                        );

                        //TODO: Be more specific maybe
                        //Tried to be more specific and got generated val info ids so span couldn't
                        //be extracted. Fix me later.
                        let core_msg = format!("expected the config's type `{cfg_ty_repre}`",);

                        //
                        // let err_expr_id = opt_expr.inputs[err_idx_opt];
                        // TODO: Should the idx still be accounted for to specifically not where the
                        // error is in compatibility?
                        // let err_span = self.compiler.exprs[err_expr_id].meta.expect_user().span;

                        let err_span = opt_expr.meta.expect_user().span;

                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(err_span, AnnotationKind::Primary, None)
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "requires type of the config".to_string().into(),
                        )
                    }
                    SchemaResult::TypeMismatch {
                        // err_idx,
                        required_opt_ty,
                        invalid_ty_id,
                    } => {
                        let err_repre =
                            Type::canonical_repre(self.compiler, self.interner, invalid_ty_id);
                        let required_opt_repre = required_opt_ty.canonical_repre();
                        // Preset should probably use canonicals

                        //TODO: All error messages should probably not use capitalization.
                        let core_msg = format!(
                            "option `{opt_name}` expected `{required_opt_repre}`, found `{err_repre}`"
                        );

                        // let err_expr_id = opt_expr.inputs[err_idx];
                        // let err_span = self.compiler.exprs[err_expr_id].meta.expect_user().span;
                        let err_span = opt_expr.meta.expect_user().span;

                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(err_span, AnnotationKind::Primary, None)
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "required by this option".to_string().into(),
                        )
                    }
                    //TODO: Specify if the option value expects it or the option itself
                    SchemaResult::BoundariesMismatch {
                        mismatch_target,
                        expected_boundaries,
                        err_ty_id,
                    } => {
                        let (idx_mention, err_span) = match mismatch_target {
                            MismatchTarget::Config => ("".to_string(), opt_ctx.cfg_name_span),
                            MismatchTarget::ValueInfoId { val_info_id, idx } => {
                                let err_expr_id = self.compiler.val_infos[val_info_id].expr_id;
                                let err_span =
                                    self.compiler.exprs[err_expr_id].meta.expect_user().span;
                                (format!(" (index {idx})"), err_span)
                            }
                        };

                        let err_repre_opts = CanonicalRepreOptions::new(
                            IdentOption::Inner,
                            GeneralIdentOption::General,
                        );
                        let err_repre = Type::canonical_repre_with_opts(
                            self.compiler,
                            self.interner,
                            err_ty_id,
                            err_repre_opts,
                        );

                        let core_msg = format!(
                            "option `{opt_name}` expected `{expected_boundaries}` to be satisfied, type `{err_repre}` does not satisfy this{idx_mention}",
                        );

                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            err_span,
                            AnnotationKind::Primary,
                            format!("does not satisfy `{expected_boundaries}`").into(),
                        )
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "required by this option".to_string().into(),
                        )
                    }
                    SchemaResult::CannotSupportBoundaries {
                        expected_boundaries,
                    } => {
                        //FIXME: Should not be `Option`
                        // opt_ctx.cfg_ty_name_id;

                        let expected_boundaries_str = expected_boundaries.to_string();
                        let opt_name = self.interner.extract_utf8_str(opt_ctx.sp_opt_name_id.inner);
                        let core_msg = format!(
                            "option `{opt_name}` requires that the config satisfies `{expected_boundaries_str}`"
                        );

                        // let err_expr_id = array_expr.inputs[err_idx];
                        // let err_span = self.compiler.exprs[err_expr_id].span;
                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            opt_ctx.cfg_name_span,
                            AnnotationKind::Primary,
                            "has no type so cannot hold boundaries".to_string().into(),
                        )
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "required by this option".to_string().into(),
                        )
                    }
                    SchemaResult::UnknownOptionName => {
                        let opt_name = self.interner.extract_utf8_str(opt_ctx.sp_opt_name_id.inner);
                        let core_msg = format!(
                            "option `{opt_name}` does not exist for schema `{}`",
                            schema.kind
                        );
                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(opt_ctx.sp_opt_name_id.span, AnnotationKind::Primary, None)
                        .add_annotation(
                            opt_ctx.cfg_name_span,
                            AnnotationKind::Secondary,
                            format!("uses schema `{}`", schema.kind).into(),
                        )
                    }
                    SchemaResult::ValueOptionDoesNotExist {
                        mismatch_target,
                        restricted_vals,
                    } => {
                        //TODO: Maybe at most try to match 3 similar values then print.
                        let (idx_mention, err_span, val_str) = match mismatch_target {
                            MismatchTarget::Config => {
                                let val_str = self.compiler.vals[const_val_id]
                                    .to_string(self.compiler, self.interner);
                                let err_span = opt_expr.meta.expect_user().span;
                                ("".to_string(), err_span, val_str)
                            }
                            MismatchTarget::ValueInfoId { idx, val_info_id } => {
                                let val_info = &self.compiler.val_infos[val_info_id];
                                let err_expr = &self.compiler.exprs[val_info.expr_id];
                                let err_span = err_expr.meta.expect_user().span;
                                let val_id = val_info.const_val_id.expect(CONST_VALUE_EXPECTED);
                                let val = &self.compiler.vals[val_id];
                                let val_str = val.to_string(self.compiler, self.interner);
                                (format!(" (index `{idx}`)"), err_span, val_str)
                            }
                        };

                        let core_msg = format!(
                            "value `{val_str}` does not exist for option `{opt_name}`{idx_mention}",
                        );

                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(err_span, AnnotationKind::Primary, None)
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            None,
                        )
                    }
                    SchemaResult::Valid => unreachable!(),
                    SchemaResult::SameTypeAsConfigMissingConfigType => {
                        let core_msg = format!(
                            "option `{opt_name}` expects the config to have a type, found none"
                        );
                        SourceDiagnostic::builder(
                            ErrorCode::SchemaOptionErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            opt_ctx.cfg_name_span,
                            AnnotationKind::Primary,
                            "has no type".to_string().into(),
                        )
                        .add_annotation(
                            opt_ctx.sp_opt_name_id.span,
                            AnnotationKind::Secondary,
                            "requires type of the config to work".to_string().into(),
                        )
                    }
                };

                Err(PresetErr::General(src_diag).into())
            }
        }
    }

    fn resolve_typedef(
        &mut self,
        parent_sym_id: TaggedId<SymbolId, TypeDefTag>,
        env: &ResolverEnv,
    ) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let abs_typedef = env.ast_info.get_typedef(ast_id);

        let type_def = self.compiler.get_typedef(parent_sym_id);
        let ty_info = &self.compiler.types[type_def.ty_id];

        // Checking if condition is valid for the given type
        // Using the Ast node's condition so that the span information is not lost
        let ty_span = abs_typedef.sp_ty_expr.span;
        for (i, &cond_expr_id) in type_def.conds.iter().enumerate() {
            let ast_span = &abs_typedef.conds[i].span;

            match &ty_info.ty {
                Type::Struct(_) | Type::Enum(_) => {
                    //NOTE: Would be better as a note
                    // The issue with allowing this is if it were not restricted, and p: Person was
                    // typed, that would mean that "other_p: Person" inside the same front-> would
                    // need to align with whatever conditions or arguments given, which would be
                    // problematic. Hence, it just has to be a shallowly applied directive instead.
                    let core_msg = "cannot give a `front->` defined type a condition when it has a `struct` or `enum` type, define\nthis within `nest->`".to_string();

                    //TODO: Maybe add an error code but this isn't a final decision so not yet
                    let src_diag = SourceDiagnostic::basic(
                        None,
                        DiagnosticLevel::Error,
                        core_msg,
                        env.region.src_id,
                        *ast_span,
                    );
                    self.summary.push_diag(src_diag);
                }
                _ => (),
            }

            if let Err(preset_err) = self.check_cond(type_def.ty_id, ty_span, cond_expr_id, env) {
                preset_reporter::report_preset_return(
                    &self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
            }
        }

        for sp_directive in &type_def.directives {
            let Directive::Unparameterized(directive) =
                &self.compiler.directives[sp_directive.inner]
            else {
                unreachable!()
            };
            match &ty_info.ty {
                Type::Struct(_) | Type::Enum(_) => {
                    if directive.has_restrictions() {
                        let preset_err = PresetErr::VagueDirective(SpannedContainer::new(
                            *directive,
                            sp_directive.span,
                        ));

                        preset_reporter::report_preset(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );

                        continue;
                    }
                }
                _ => (),
            }

            if let Err(preset_err) = self.check_directive(
                type_def.ty_id,
                abs_typedef.name_span,
                ty_span,
                &SpannedContainerRef::new(directive, sp_directive.span),
                &mut Vec::new(),
                env,
            ) {
                preset_reporter::report_preset_return(
                    &self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
            }
        }
    }

    // Needs:
    // Check that only known parameters are used in condition expressions.
    //
    // Check if it's removable depending on if it ONLY has args.
    //
    // Check that all args used align with all function constraints
    //
    // Check that only functions that align with the alias's specific type is used if there is a
    // "Default" expression inside, which just means if all params are not of type `Unknown`
    //
    // Need constraints to be added if anything like range, is_empty, etc is used which would mean
    // that the alias must be a number or CharacterMappable

    // Alias should probably be ran first by default
    // Also needs to infer it's own constraints
    fn resolve_alias(&mut self, parent_sym_id: TaggedId<SymbolId, AliasTag>, env: &ResolverEnv) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let abs_alias = env.ast_info.get_alias(ast_id);

        //TODO: Need to typecheck based off of the conditional expressions found

        // let alias_ty_id = self.compiler.get_ty_id(sym_id);
        let alias_def = self.compiler.get_alias(parent_sym_id);
        let alias_ty_id = self.compiler.extract_ty_id(parent_sym_id.inner());

        // TODO: This should now just check instead of infer

        // let mut found_constraints: Vec<Option<TypeBoundaryFlags>> =
        //     vec![None; alias_def.params.len()];
        //
        // for (i, param) in alias_def.params.iter().enumerate() {
        //     let current_constraints_opt = &mut found_constraints[i];
        //
        //     for cond_expr_id in alias_def.conds.iter().copied() {
        //         let param_span = abs_alias.params[i].name_span;
        //
        //         let name_id = self.compiler.symbols[param.sym_id ].name_id;
        //         // New constraints were found which would need to be lowerable
        //         match self.infer_type_constraint_from_expr(cond_expr_id, name_id, param_span) {
        //             Some(new_constraints) => {
        //                 dbg!(new_constraints.to_type_constraint_vec());
        //                 if let Some(current) = current_constraints_opt {
        //                     if new_constraints == *current {
        //                         continue;
        //                     }
        //
        //                     dbg!(&current, new_constraints);
        //                     if current.contains(*&new_constraints) {
        //                         if let Some(lowered) = current.try_lower_to(new_constraints) {
        //                             *current_constraints_opt = Some(lowered);
        //                         } else {
        //                             // let msg = format!("Cannot lower `{}` to `{}`");
        //                             // self.reporter.report_spanned(msg, err_name, spans, metadata);
        //                             todo!("Beep");
        //                         }
        //                     } else {
        //                         let cond_expr = &self.compiler.exprs[cond_expr_id ];
        //
        //                         let preset_err = SemanticError::TypeBoundaryBoundConflict(
        //                             *current,
        //                             new_constraints,
        //                             vec![param_span, cond_expr.span],
        //                         );
        //
        //                         let module = &self.compiler.mods[env.current_mod.id];
        //                         self.reporter.report_semantic(
        //                             preset_err,
        //                             &module
        //                                 .src_metadata
        //                                 .as_ref()
        //                                 .expect("Should be user symbols only"),
        //                         );
        //                     }
        //                     // There is no previous so it is initialized
        //                 } else {
        //                     *current_constraints_opt = Some(new_constraints);
        //                     // dbg!(new_constraints.to_type_constraints());
        //                 }
        //
        //                 // No constraint was stored so this one takes precedence
        //             }
        //             // No new constraints were found
        //             None => (),
        //         }
        //         dbg!("Looped");
        //     }
        // }
        // panic!("Paraming");

        // Filter out duplicates in the type resolver!!
        // let mut ty_constraint: Option<TypeBoundary> = None;
        // for (i, sp_directive) in abs_alias.args.iter().enumerate() {
        //     let param_span = abs_alias.params[i].name_span;
        //     match self.infer_type_constraint_from_arg(sp_directive, param_span) {
        //         Ok(constraint_opt) => {
        //             todo!("Constraining contraint check of cocnsctraint");
        //         }
        //         Err(preset_err) => {
        //             let module = &self.compiler.mods[env.current_mod.id];
        //             self.reporter.report_semantic(
        //                 preset_err,
        //                 &module
        //                     .src_metadata
        //                     .as_ref()
        //                     .expect("Should be user symbols only"),
        //             );
        //         }
        //     }
        // }

        // FIX: Ok so maybe we can keep both systems to where, if it's constrained, check
        // constraints, otherwise, keep the same concrete type checks with builtins

        // Only the type of functions used matter if they depend on self.
        let alias_def = self.compiler.get_alias_mut(parent_sym_id);
        // alias_def.ty_constraints = found_constraints.iter().filter_map(|c| c.is_some());

        // Currently assuming that if we see none here it's fine since technically, you could
        // declare a parameter and have it just not be used and never face any type errors.

        let alias_def = self.compiler.get_alias(parent_sym_id);
        // Need a system where it takes a local variable, looks through each expression, sees if
        // it's used, then if so attempts to assign the constraint to the used argument.

        let module = &self.compiler.mods[env.current_mod];
        // NO
        unimplemented!("Stop using the alias please");

        // NOTE: Small issue here is that when we check an alias, and it has an error, it's
        // emitted. But then if we have something that USES the alias, it also gets that error.
        let sym_span = env.ast_info.get_name_span(ast_id);
        for cond_expr_id in &alias_def.conds {
            if let Err(preset_err) = self.check_cond(alias_ty_id, sym_span, *cond_expr_id, env) {
                preset_reporter::report_preset_return(
                    &self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
            }
        }
    }

    // // Not quite sure what to do with this yet since it's only used for alias, if it were used for
    // // more than alias then a recursive check would be needed. But currently, not muc helse needs
    // // to be done with this since most is unerachable
    // fn infer_type_constraint_from_expr(
    //     &self,
    //     expr_id: ExprId,
    //     // Should this be sym_id?
    //     // Can't really do that right now because expressions aren't symbols, but x usage
    //     // represents the x symbol in the local scope
    //     param_name_id: InternedIdUTF8,
    //     param_span: SourceSpan,
    // ) -> Option<TypeBoundaryFlags> {
    //     let expr = &self.compiler.exprs[expr_id ];
    //     match &expr.expr_hir {
    //         ExprHir::Val(val_info_id) => {
    //             panic!("Val id");
    //         }
    //         ExprHir::Var(sym_id) => {
    //             let symbol = &self.compiler.symbols[sym_id ];
    //
    //             match &self.compiler.symbols[sym_id ].kind {
    //                 SymbolKind::Type(ty_id) => match &self.compiler.types[ty_id ].ty
    //                 {
    //                     Type::BuiltinType(builtin_ty) => {
    //                         // If we go from symbol -> Type, that means the previous symbol can be
    //                         // checked for same identifier/symbol id since we are looking at
    //                         // something that looks like, x: SomeType, rather than Func(x) where
    //                         // the symbol represents the function, not the inner x.
    //                         //
    //                         // Not final in how this works.
    //                         if symbol.name_id != param_name_id {
    //                             return None;
    //                         }
    //
    //                         Some(builtin_ty.kind().type_constraints())
    //                     }
    //                     // rec check
    //                     Type::Struct(struct_def) => todo!(),
    //                     Type::Enum(enum_def) => todo!(),
    //                     Type::Func(func_def) => {
    //                         if func_def.is_callable {
    //                             Some(func_def.type_constraints)
    //                         } else {
    //                             None
    //                         }
    //                     }
    //                     Type::Alias(alias_def) => todo!(),
    //                     Type::TypeDef(type_def) => todo!(),
    //                     Type::Unknown => todo!("Unknown"),
    //                     Type::Constrained(constraint) => {
    //                         if symbol.name_id != param_name_id {
    //                             return None;
    //                         }
    //
    //                         Some(*constraint)
    //                     }
    //                 },
    //                 SymbolKind::Val(_) => {
    //                     // Need a function to get this
    //                     let symbol = &self.compiler.symbols[sym_id ];
    //                     if param_name_id == symbol.name_id {
    //                         let ty_id = self.compiler.exprs[expr_id ].ty_id;
    //                         return constraints::get_type_constraints(
    //                             self.compiler,
    //                             ty_id,
    //                             param_span,
    //                             false,
    //                         );
    //                     }
    //
    //                     None
    //                 }
    //                 SymbolKind::Module(mod_id) => todo!("I'm a module"),
    //                 SymbolKind::Unknown => todo!("Unknown"),
    //             }
    //         }
    //         ExprHir::Default(sym_expr_id, expr_id) => {
    //             todo!()
    //         }
    //         ExprHir::Call { caller: callee_id, args: arg_ids } => {
    //             let mut has_param_name = false;
    //
    //             for arg_expr_id in arg_ids {
    //                 let expr_hir = &self.compiler.exprs[arg_expr_id ].expr_hir;
    //                 if let ExprHir::Var(sym_id) = expr_hir {
    //                     let sym = &self.compiler.symbols[sym_id ];
    //                     if sym.name_id == param_name_id {
    //                         has_param_name = true;
    //                     }
    //                 }
    //             }
    //
    //             if has_param_name {
    //                 return self.infer_type_constraint_from_expr(
    //                     *callee_id,
    //                     param_name_id,
    //                     param_span,
    //                 );
    //             }
    //
    //             None
    //         }
    //         // Maybe operators also need to carry constraints since that does
    //         //TODO: Not quite sure what this should do yet
    //         ExprHir::Unary { op, operand } => {
    //             self.infer_type_constraint_from_expr(*operand, param_name_id, param_span)
    //         }
    //         ExprHir::BinaryExpr { lhs, op, rhs } => {
    //             let ty = &self.compiler.types[expr.ty_id ].ty;
    //             match ty {
    //                 Type::BuiltinType(builtin_ty) => Some(builtin_ty.kind().type_constraints()),
    //                 Type::Struct(struct_def) => todo!(),
    //                 Type::Enum(enum_def) => todo!(),
    //                 Type::Func(func_def) => todo!(),
    //                 Type::Alias(alias_def) => todo!(),
    //                 Type::TypeDef(type_def) => todo!(),
    //                 Type::Constrained(constraint) => Some(*constraint),
    //                 Type::Unknown => todo!(),
    //             }
    //         }
    //     }
    // }
    //
    // fn infer_type_constraint_from_arg(
    //     &self,
    //     sp_directive: &SpannedInnerArgs,
    //     param_span: SourceSpan,
    // ) -> Result<Option<TypeBoundary>, SemanticError> {
    //     todo!()
    // }

    // //NOTE: The reason this would need to look at the struct again would be because it is iterating
    // // through items despite there already being a known struct id, which could be prevented if the
    // // struct id itself was passed, but then the loop would iterate over everything by default
    // // which seems bad if they're just builtins etc.

    // Needs:
    //
    fn resolve_struct(&mut self, parent_sym_id: TaggedId<SymbolId, StructTag>, env: &ResolverEnv) {
        //TODO: global condition and argument setting.
        //field arg and cond settings.
        //same for enums.

        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let abs_struct = env.ast_info.get_struct(ast_id);

        let struct_def = self.compiler.get_struct(parent_sym_id);

        // Glob conds
        for (i, memb_id) in struct_def.fields.iter().enumerate() {
            let field = self.compiler.get_field(*memb_id);
            let ty_span = abs_struct.fields[i].sp_ty_expr.span;

            for cond_expr in &struct_def.glob_conds {
                if let Err(preset_err) = self.check_cond(field.ty_id, ty_span, *cond_expr, env) {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                }
            }
        }

        // Field conds
        for (i, memb_id) in struct_def.fields.iter().enumerate() {
            let field = self.compiler.get_field(*memb_id);
            let ty_span = abs_struct.fields[i].sp_ty_expr.span;

            for cond_expr in &field.conds {
                if let Err(preset_err) = self.check_cond(field.ty_id, ty_span, *cond_expr, env) {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                }
            }
        }

        // Glob directives
        for (i, memb_id) in struct_def.fields.iter().enumerate() {
            let field = self.compiler.get_field(*memb_id);
            let ty_span = abs_struct.fields[i].sp_ty_expr.span;

            for sp_direct in &struct_def.glob_directives {
                //TODO: Change this when a single paramaterized directive is made that is
                //not a compiler effect
                let Directive::Unparameterized(direct) = &self.compiler.directives[sp_direct.inner]
                else {
                    unreachable!()
                };
                if let Err(preset_err) = self.check_directive(
                    field.ty_id,
                    abs_struct.name_span,
                    ty_span,
                    &SpannedContainerRef::new(&direct, sp_direct.span),
                    &mut vec![],
                    env,
                ) {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                }
            }
        }

        // Field directives
        for (i, memb_id) in struct_def.fields.iter().enumerate() {
            let field = self.compiler.get_field(*memb_id);
            //WARN: Type spanning is not done yet
            let field_ty_span = &abs_struct.fields[i].sp_ty_expr.span;

            for sp_direct in &field.directives {
                let Directive::Unparameterized(direct) = &self.compiler.directives[sp_direct.inner]
                else {
                    unreachable!()
                };
                if let Err(preset_err) = self.check_directive(
                    field.ty_id,
                    abs_struct.name_span,
                    *field_ty_span,
                    &SpannedContainerRef::new(&direct, sp_direct.span),
                    &mut vec![],
                    env,
                ) {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                }
            }
        }
    }

    fn resolve_enum(&mut self, parent_sym_id: TaggedId<SymbolId, EnumTag>, env: &ResolverEnv) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let abs_enum = env.ast_info.get_enum(ast_id);

        let enum_def = &self.compiler.get_enum(parent_sym_id);

        // Glob conds
        for (i, memb_id) in enum_def.variants.iter().enumerate() {
            let variant = self.compiler.get_variant(*memb_id);
            if let Some(inner_id) = variant.ty_id {
                let ty_span = abs_enum.variants[i]
                    .sp_ty_expr
                    .as_ref()
                    .expect(VARIANT_TYPE_EXPR_EXPECTED)
                    .span;

                for cond_expr in &enum_def.glob_conds {
                    if let Err(preset_err) = self.check_cond(inner_id, ty_span, *cond_expr, env) {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    }
                }
            }
        }

        // Variant conds
        for (i, memb_id) in enum_def.variants.iter().enumerate() {
            let variant = self.compiler.get_variant(*memb_id);
            if let Some(inner_id) = variant.ty_id {
                let ty_span = abs_enum.variants[i]
                    .sp_ty_expr
                    .as_ref()
                    .expect(VARIANT_TYPE_EXPR_EXPECTED)
                    .span;

                for cond_expr in &variant.conds {
                    if let Err(preset_err) = self.check_cond(inner_id, ty_span, *cond_expr, env) {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    }
                }
            }
        }

        // Glob args
        for (i, memb_id) in enum_def.variants.iter().enumerate() {
            let variant = self.compiler.get_variant(*memb_id);
            if let Some(inner_id) = variant.ty_id {
                let ty_span = abs_enum.variants[i]
                    .sp_ty_expr
                    .as_ref()
                    .expect(VARIANT_TYPE_EXPR_EXPECTED)
                    .span;

                for sp_directive in &enum_def.glob_directives {
                    let directive = &self.compiler.directives[sp_directive.inner];
                    if let Err(preset_err) = self.check_directive(
                        inner_id,
                        abs_enum.name_span,
                        ty_span,
                        todo!(),
                        // &SpannedContainerRef::new(&directive.clone().into(), sp_directive.span),
                        &mut vec![],
                        env,
                    ) {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    }
                }
            }
        }

        // Variant args
        for (i, memb_id) in enum_def.variants.iter().enumerate() {
            let variant = self.compiler.get_variant(*memb_id);
            if let Some(inner_id) = variant.ty_id {
                let abs_variant = &abs_enum.variants[i];
                let variant_ty_span = abs_variant
                    .sp_ty_expr
                    .as_ref()
                    .expect(VARIANT_TYPE_EXPR_EXPECTED)
                    .span;

                for sp_directive in &variant.directives {
                    let directive = &self.compiler.directives[sp_directive.inner];
                    if let Err(preset_err) = self.check_directive(
                        inner_id,
                        abs_enum.name_span,
                        variant_ty_span,
                        todo!(),
                        // &SpannedContainerRef::new(&directive.clone().into(), sp_directive.span),
                        &mut vec![],
                        env,
                    ) {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    }
                }
            }
        }
    }

    // TODO: Type alignment with the used function
    //NOTE: The goal is to check that all conditions align with the
    // parent's type
    //
    // Invariants:
    // - Every expr must evaluate to a boolean in the end
    // - `self` must be tracked for valid usage (Would this be innate snice it alread takes the
    // type?)
    /// Attempts to deduce any errors with a condition that may be caught at compile-time related to
    /// `self`, i.e., `self == -1` where `self: u8` is caught.
    fn check_cond(
        &self,
        parent_ty_id: TypeId,
        parent_span: SourceSpan,
        cond_expr_id: ExprId,
        env: &ResolverEnv,
    ) -> Result<(), PresetErrReturn> {
        // Will go down tree and check if all usage of `self` is valid
        let cond_expr = &self.compiler.exprs[cond_expr_id];
        //
        // match ExprHir::descend_tree(self.compiler, cond_expr_id, DescendTreeDepth::Fully, 0) {
        //     DescendTreeReturn::One(expr_id) => todo!(),
        //     DescendTreeReturn::Many(expr_ids) => {
        //         dbg!(expr_ids.len());
        //         panic!();
        //     }
        // };
        //
        // Maybe we do check these things at `TypeResolver`?
        // typechecker::?
        //
        //maybe not
        // TODO:
        // - Give typechecker a function to check `self` validity.
        // - Add other functions for
        // general acts like checking if a unary operation outputs a negative or positive to examine
        // something like is `---self` valid for a u8.
        // - Add ExprHir function that returns deepest depth of expr_hir. If binary is encountered
        // then return  enum of all split paths and their deepest.
        // Could catch the deepest depth during typresolver at some point
        //
        // For now just traverse down and after one report terminate :(

        // Need to walk down the tree for proper assesment since something like
        // `x: bool [(self + 1) == 3]` is possible due to `self` + 1 being one level down.
        match &cond_expr.expr_hir {
            ExprHir::Unary { op, operand } => {
                let operand_expr = &self.compiler.exprs[*operand];
                if !operand_expr.expr_hir.is_self() {
                    // Warn if a const val is present? Maybe not

                    // Check if `self` is anywhere down tree
                    return self.check_cond(parent_ty_id, parent_span, *operand, env);
                }

                if !typechecker::check_unary_op_aligns_with_ty(
                    self.compiler,
                    operand_expr.ty_id,
                    *op,
                ) {
                    let opts = CanonicalRepreOptions::new(
                        IdentOption::Inner,
                        GeneralIdentOption::Internal,
                    );
                    let ty_repre = Type::canonical_repre_with_opts(
                        self.compiler,
                        self.interner,
                        operand_expr.ty_id,
                        opts,
                    );
                    let core_msg =
                        format!("type `{ty_repre}` cannot apply `{}`", op.to_classified());
                    let span = operand_expr.meta.expect_user().span;

                    // Should use err code
                    let builder = SourceDiagnostic::basic_builder(
                        None,
                        DiagnosticLevel::Error,
                        core_msg,
                        env.region.src_id,
                        span,
                    );
                    let preset_err = PresetErr::General(builder);
                    return Err(preset_err.into());
                }

                self.check_cond(parent_ty_id, parent_span, *operand, env)?;
                Ok(())
            }
            ExprHir::BinaryExpr { lhs, op, rhs } => {
                let lhs_expr = &self.compiler.exprs[*lhs];
                let rhs_expr = &self.compiler.exprs[*rhs];

                let lhs_is_self = lhs_expr.expr_hir.is_self();
                let rhs_is_self = rhs_expr.expr_hir.is_self();

                // Check if `self` is anywhere down tree
                if !lhs_is_self && !rhs_is_self {
                    self.check_cond(parent_ty_id, parent_span, *lhs, env)?;
                    return self.check_cond(parent_ty_id, parent_span, *rhs, env);
                }

                let target_ty_id = if lhs_is_self {
                    lhs_expr.ty_id
                } else {
                    rhs_expr.ty_id
                };

                let is_valid_self_usage =
                    typechecker::check_binary_op_aligns_with_ty(self.compiler, target_ty_id, *op);

                // You can't actually reach this! Maybe in unknown cases. That should be caught
                // earlier and ignored here.
                if !is_valid_self_usage {
                    let opts = CanonicalRepreOptions::new(
                        IdentOption::Inner,
                        GeneralIdentOption::Internal,
                    );
                    let span = if lhs_is_self {
                        let span = lhs_expr.meta.expect_user().span;
                        span
                    } else {
                        let span = rhs_expr.meta.expect_user().span;
                        span
                    };
                    let ty_repre = Type::canonical_repre_with_opts(
                        self.compiler,
                        self.interner,
                        target_ty_id,
                        opts,
                    );
                    let core_msg = format!(
                        "type `{ty_repre}` cannot use operator `{}`",
                        op.to_classified()
                    );
                    let builder = SourceDiagnostic::basic_builder(
                        None,
                        DiagnosticLevel::Error,
                        core_msg,
                        env.region.src_id,
                        span,
                    );
                    let preset_err = PresetErr::General(builder);
                    return Err(preset_err.into());
                }

                // Maybe we should just collect more errs
                self.check_cond(parent_ty_id, parent_span, *lhs, env)?;
                self.check_cond(parent_ty_id, parent_span, *rhs, env)?;
                Ok(())
            }
            //TODO: Can check these as well
            ExprHir::Call { .. }
            | ExprHir::Array(_)
            | ExprHir::Tuple(_)
            | ExprHir::Index { .. }
            // Check not needed for these since they either already sent an err at `TypeResolver` or
            // cannot have a `self` related error
            | ExprHir::Self_
            | ExprHir::LiteralVal(_)
            | ExprHir::Var(_) => Ok(()),
        }

        // I think we do need to go inside the exp_hirs and check for self, unless we want to store
        // that as flags (store it as flags)
        // todo!()
        //
        // // if visited.contains(&field.ty_id) {
        // //     if spanned_directive.arg.has_restrictions() {
        // //         let name = self.interner.extract_utf8_str(symbol.name_id );
        // //
        // //         let msg = format!(
        // //             "The type `{name}` cannot have `#{}` applied due to recursively relying on itself satisfying the argument",
        // //             spanned_directive.arg
        // //         );
        // //
        // //         return Err(SemanticError::General(
        // //             msg,
        // //             vec![spanned_directive.span, active_span],
        // //         ));
        // //     }
        // match &cond_expr.expr_hir {
        //     ExprHir::Call { caller: callee_expr_id, args: arg_expr_ids } => {
        //         let callee = &self.compiler.exprs[callee_expr_id ];
        //         let ty = &self.compiler.types[callee.ty_id ].ty;
        //
        //         match ty {
        //             Type::Func(func_def) => {
        //                 if !func_def.is_callable {
        //                     let msg = "Predicate keywords cannot use parameters".to_string();
        //                     return Err(vec![SemanticError::General(msg, vec![cond_expr.span])]);
        //                 }
        //
        //                 // Top level functions or predicates used within type constraints must
        //                 // evaluate to a boolean
        //                 let ret_type = &self.compiler.types[func_def.ret_type ].ty;
        //
        //                 if let Type::BuiltinType(BuiltinType::Bool) = ret_type {
        //                     // Maybbe tturrnrn in tot a fucntinson
        //                     if let Err(preset_err) = self.check_arg_constraints(
        //                         parent_ty_id,
        //                         parent_span,
        //                         cond_expr_id,
        //                         arg_expr_ids,
        //                         &func_def.arg_constraints,
        //                     ) {
        //                         return Err(preset_err);
        //                     };
        //
        //                     match constraints::check_type_constraint(
        //                         self.compiler,
        //                         parent_ty_id,
        //                         parent_span,
        //                         cond_expr.span,
        //                         &mut Vec::new(),
        //                         func_def.type_constraints,
        //                     ) {
        //                         Ok(_) => Ok(()),
        //                         Err(preset_err) => return Err(vec![preset_err]),
        //                     }
        //                 } else {
        //                     let msg = "Top level functions or predicates used within type constraint blocks must evaluate to a boolean"
        //                         .to_string();
        //                     Err(vec![SemanticError::General(msg, vec![cond_expr.span])])
        //                 }
        //             }
        //             Type::Alias(alias_def) => {
        //                 let mut preset_errs: Vec<SemanticError> = Vec::new();
        //
        //                 // Checking the arguments given in the call against the arg constraints of
        //                 // the alias
        //                 if let Err(preset_err) = self.check_arg_constraints(
        //                     parent_ty_id,
        //                     parent_span,
        //                     cond_expr_id,
        //                     arg_expr_ids,
        //                     &alias_def.arg_constraints,
        //                 ) {
        //                     return Err(preset_err);
        //                 };
        //
        //                 // Checking if say, ch: char, aligns with each condition given. Where, is
        //                 // is_empty was used it would not be a `Collection` type, but if
        //                 // `is_whitespace` was used it would be fine
        //                 // for inner_cond_expr_id in &alias_def.conds {
        //
        //                 //WARN: I think this is wrong
        //                 for inner_cond_expr_id in &alias_def.conds {
        //                     if let Err(mut preset_err) =
        //                         self.check_cond(parent_ty_id, parent_span, *inner_cond_expr_id, env)
        //                     {
        //                         preset_errs.append(&mut preset_err);
        //                     }
        //                 }
        //
        //                 // Checking the parameter's type constraints, if present, against the
        //                 // corresponding argument
        //                 for (i, param) in alias_def.params.iter().enumerate() {
        //                     let constraint_flags =
        //                         match self.compiler.types[param.ty_id ].ty {
        //                             Type::Constrained(constraint) => constraint,
        //                             // Type::BuiltinType(builtin_type) => todo!(),
        //                             // Type::Struct(struct_def) => todo!(),
        //                             // Type::Enum(enum_def) => todo!(),
        //                             // Type::Func(func_def) => todo!(),
        //                             // Type::Alias(alias_def) => todo!(),
        //                             // Type::TypeDef(type_def) => todo!(),
        //                             // Type::Unknown => todo!(),
        //                             _ => unimplemented!("not yet"),
        //                         };
        //
        //                     let arg_expr_id = arg_expr_ids[i];
        //                     let arg_ty_id = &self.compiler.exprs[arg_expr_id ].ty_id;
        //
        //                     dbg!(&self.compiler.types[arg_ty_id ]);
        //                     panic!();
        //
        //                     if let Err(preset_err) = constraints::check_type_constraint(
        //                         self.compiler,
        //                         *arg_ty_id,
        //                         parent_span,
        //                         cond_expr.span,
        //                         &mut Vec::new(),
        //                         constraint_flags,
        //                     ) {
        //                         preset_errs.push(preset_err);
        //                     }
        //                 }
        //
        //                 if !preset_errs.is_empty() {
        //                     return Err(preset_errs);
        //                 }
        //
        //                 Ok(())
        //             }
        //             Type::BuiltinType(builtin_type) => todo!(),
        //             Type::Struct(struct_def) => todo!(),
        //             Type::Enum(enum_def) => todo!(),
        //             Type::TypeDef(type_def) => todo!(),
        //             Type::Unknown => todo!(),
        //             Type::Constrained(type_constraint) => todo!(),
        //         }
        //     }
        //     // Ok
        //     ExprHir::Var(sym_id) => {
        //         let sym = &self.compiler.symbols[sym_id ];
        //         match sym.kind {
        //             SymbolKind::Type(ty_id) => match &self.compiler.types[ty_id ].ty
        //             {
        //                 Type::Func(func_def) => {
        //                     // Anything used in a condition must return a boolean
        //                     let ret_type = &self.compiler.types[func_def.ret_type ].ty;
        //
        //                     if let Type::BuiltinType(BuiltinType::Bool) = ret_type {
        //                         // self.check_arg_constraints(
        //                         //     cond_expr_id,
        //                         //     &[],
        //                         //     &func_def.arg_constraints,
        //                         //     func_def.kind,
        //                         // )?;
        //
        //                         match constraints::check_type_constraint(
        //                             self.compiler,
        //                             parent_ty_id,
        //                             parent_span,
        //                             cond_expr.span,
        //                             &mut Vec::new(),
        //                             func_def.type_constraints,
        //                         ) {
        //                             Ok(_) => Ok(()),
        //                             Err(preset_err) => Err(vec![preset_err]),
        //                         }
        //                     } else {
        //                         let msg =
        //                             "Every value within a condition must be a boolean".to_string();
        //                         Err(vec![SemanticError::General(msg, vec![cond_expr.span])])
        //                     }
        //
        //                     // We need to know if it matches the type given, but only if we are
        //                     // matching against something that isn't an alias or another function
        //                     // since that of course wouldn't match.
        //                 }
        //                 Type::BuiltinType(builtin_type) => todo!(),
        //                 Type::Struct(struct_def) => todo!(),
        //                 Type::Unknown => todo!(),
        //                 Type::Enum(enum_def) => todo!(),
        //                 Type::Alias(alias_def) => todo!(),
        //                 Type::TypeDef(type_def) => unreachable!("Not syntactically possible"),
        //                 Type::Constrained(type_constraint) => todo!(),
        //             },
        //             SymbolKind::Val(_) | SymbolKind::Unknown => {
        //                 let ty_id = &self.compiler.val_infos[cond_expr.val_info_id].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(BuiltinType::Bool) = ty {
        //                     Ok(())
        //                 } else {
        //                     // Confusing?
        //                     let msg = "Top level values used within type constraint blocks must evaluate to a boolean"
        //                         .to_string();
        //                     Err(vec![SemanticError::General(msg, vec![cond_expr.span])])
        //                 }
        //             }
        //             SymbolKind::Module(module_id) => {}
        //         }
        //     }
        //     // Only `BinaryExpr` can actually evaluate to a boolean here, just re-using the logic
        //     ExprHir::BinaryExpr { .. } | ExprHir::Unary { .. } | ExprHir::Default(..) => {
        //         let ty_id = &self.compiler.val_infos[cond_expr.val_info_id].ty_id;
        //         let ty = &self.compiler.types[ty_id ].ty;
        //
        //         if let Type::BuiltinType(BuiltinType::Bool) = ty {
        //             Ok(())
        //         } else {
        //             Err(vec![SemanticError::General(
        //                 "Top level expressions used within type constraint blocks must evaluate to a boolean".to_string(),
        //                 vec![cond_expr.span],
        //             )])
        //         }
        //     }
        //     ExprHir::Val(_) => {
        //         let ty_id = &self.compiler.val_infos[cond_expr.val_info_id].ty_id;
        //         let ty = &self.compiler.types[ty_id ].ty;
        //
        //         if let Type::BuiltinType(BuiltinType::Bool) = ty {
        //             Ok(())
        //         } else {
        //             let msg =
        //                 "Top level values used within type constraint blocks must evaluate to a boolean".to_string();
        //             Err(vec![SemanticError::General(msg, vec![cond_expr.span])])
        //         }
        //     }
        // }
    }

    // This should really send signals
    //
    //TODO: Make this a loop
    fn check_directive(
        &self,
        ty_id: TypeId,
        parent_span: SourceSpan,
        active_span: SourceSpan,
        spanned_directive: &SpannedContainerRef<DirectiveUnparameterized>,
        visited: &mut Vec<TypeId>,
        env: &ResolverEnv,
        // Making this vec makes error messages painful depending on which message failed, so it
        // needs some signal to say to stop going.
    ) -> Result<(), PresetErrReturn> {
        match &self.compiler.types[ty_id].ty {
            Type::Struct(struct_def) => {
                visited.push(ty_id);

                // No cross module reporting so all messages are shallow in spanning
                for memb_id in &struct_def.fields {
                    let field = self.compiler.get_field(*memb_id);
                    // Checking if one of it's variants are self referencing, or if the type from
                    // the last call stack, possibly a tuple, is self referencing the current
                    // struct.
                    if visited.contains(&field.ty_id) {
                        if spanned_directive.inner.has_restrictions() {
                            return Err(PresetErrReturn::One(PresetErr::CircularDirective {
                                sp_classified_parent: SpannedContainer::new(
                                    ChrnClassified::Struct,
                                    struct_def.name_span,
                                ),
                                sp_directive: spanned_directive.into_owned(),
                                err_ty_span: field.name_span,
                            }));
                        }

                        continue;
                    }

                    let ty = &self.compiler.types[field.ty_id].ty;
                    if !matches!(ty, Type::BuiltinTypeInfo(_)) {
                        visited.push(field.ty_id);
                    }

                    //TODO: Needs to separate path and errors depending on fjailfjialfn path
                    self.check_directive(
                        field.ty_id,
                        struct_def.name_span,
                        field.name_span,
                        spanned_directive,
                        visited,
                        env,
                    )?;
                }

                Ok(())
            }
            Type::Enum(enum_def) => {
                visited.push(ty_id);

                for memb_id in &enum_def.variants {
                    let variant = self.compiler.get_variant(*memb_id);
                    if let Some(inner) = variant.ty_id {
                        // Checking if one of it's variants are self referencing, or if the type we
                        // just came from, possibly a tuple, is referring to itself from a
                        // different context.
                        if visited.contains(&inner) {
                            if spanned_directive.inner.has_restrictions() {
                                return Err(PresetErrReturn::One(PresetErr::CircularDirective {
                                    sp_classified_parent: SpannedContainer::new(
                                        ChrnClassified::Enum,
                                        enum_def.name_span,
                                    ),
                                    sp_directive: spanned_directive.into_owned(),
                                    err_ty_span: variant.name_span,
                                }));
                            }

                            continue;
                        }

                        let ty = &self.compiler.types[inner].ty;
                        if !matches!(ty, Type::BuiltinTypeInfo(_)) {
                            visited.push(inner);
                        }

                        self.check_directive(
                            inner,
                            enum_def.name_span,
                            variant.name_span,
                            spanned_directive,
                            visited,
                            env,
                        )?;
                    }
                }

                Ok(())
            }
            Type::BuiltinTypeInfo(builtin_info) => {
                match &builtin_info.ty {
                    BuiltinType::List(ty_id) | BuiltinType::Set(ty_id) => self.check_directive(
                        *ty_id,
                        parent_span,
                        active_span,
                        spanned_directive,
                        visited,
                        env,
                    ),
                    BuiltinType::Map(key_id, val_id) => {
                        // This looks weird...
                        self.check_directive(
                            *key_id,
                            parent_span,
                            active_span,
                            spanned_directive,
                            visited,
                            env,
                        )?;
                        self.check_directive(
                            *val_id,
                            parent_span,
                            active_span,
                            spanned_directive,
                            visited,
                            env,
                        )
                    }
                    BuiltinType::Tuple(elements) => {
                        visited.push(ty_id);
                        for element in elements {
                            if visited.contains(&*element) {
                                if spanned_directive.inner.has_restrictions() {
                                    return Err(PresetErrReturn::One(
                                        PresetErr::CircularDirective {
                                            sp_classified_parent: SpannedContainer::new(
                                                ChrnClassified::Tuple,
                                                parent_span,
                                            ),
                                            sp_directive: spanned_directive.into_owned(),
                                            err_ty_span: active_span,
                                        },
                                    ));
                                }
                            }

                            let ty = &self.compiler.types[*element].ty;
                            match ty {
                                Type::BuiltinTypeInfo(_) => (),
                                _ => visited.push(*element),
                            }

                            self.check_directive(
                                *element,
                                active_span,
                                parent_span,
                                spanned_directive,
                                visited,
                                env,
                            )?;
                        }

                        Ok(())
                    }
                    // Need a function where it obtains type constraints given the recursive types
                    // since shallow checks accept more than proven
                    builtin_ty => {
                        let ty_boundaries = builtin_ty.kind().boundaries();
                        let directive_boundaries = spanned_directive.inner.boundaries();
                        if !directive_boundaries.overlaps(ty_boundaries) {
                            return Err(PresetErrReturn::One(PresetErr::UnsupportedDirective {
                                sp_directive: SpannedContainer::new(
                                    spanned_directive.inner.clone().into(),
                                    spanned_directive.span,
                                ),
                                classified_direct: spanned_directive.inner.to_classified(),
                                sym_span: active_span,
                            }));
                        }

                        Ok(())
                    }
                }
            }
            Type::Alias(alias_def) => {
                let alias_constraints = alias_def.ty_constraints;
                let arg_constraints = spanned_directive.inner.boundaries();

                if !arg_constraints.overlaps(alias_constraints) {
                    return Err(PresetErrReturn::One(PresetErr::TypeBoundaryBoundConflict {
                        inferred: alias_constraints,
                        conflicting: arg_constraints,
                        spans: vec![spanned_directive.span, active_span],
                    }));
                }

                Ok(())
            }
            // I kinda would rather it just did nothing rather than report
            Type::Unknown => Err(PresetErrReturn::None),
            Type::Func(_) => {
                let core_msg = "functions can only be in condition blocks".to_string();

                //NOTE: I don't THINK this warrants a code?
                let src_diag = SourceDiagnostic::basic_builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                    active_span,
                );
                Err(PresetErrReturn::One(PresetErr::General(src_diag)))
            }
            // Function.
            Type::TypeDef(_) => {
                unreachable!("Not syntactically possible")
            }
            Type::Deferred(deferred_ty_id) => self.check_directive(
                *deferred_ty_id,
                parent_span,
                active_span,
                spanned_directive,
                visited,
                env,
            ),
            Type::Boundaries(current_boundaries) => {
                let directive_boundaries = spanned_directive.inner.boundaries();

                if !directive_boundaries.overlaps(*current_boundaries) {
                    return Err(PresetErrReturn::One(PresetErr::TypeBoundaryBoundConflict {
                        inferred: *current_boundaries,
                        conflicting: directive_boundaries,
                        spans: vec![spanned_directive.span, active_span],
                    }));
                }

                Ok(())
            }
        }
    }
    // Maybe alias specific method not needed since alias is just a wrapper for calling multiple
    // functions
    // Maybe we should have continue on success so that the cconstraint can immediately be reported
    // rather than inlined same code

    /// Returns a tuple with the collected errors, and a boolean to decide error reporting
    /// continuation on `Err`
    // TODO: Can be simplified eventually
    // Need to redo this so that it accounts for the constraints, not just builtin types
    //
    // Wow. This code is horrible. I don't think a model could come up with something this bad it's
    // almost beautiful. Amazing.
    fn check_arg_constraints(
        &self,
        parent_ty_id: TypeId,
        parent_span: SourceSpan,
        cond_expr_id: ExprId,
        expr_id_args: &[ExprId],
        arg_constraints: &[FuncArgTypeConstraint],
        // Maybe a more explicit state of Recoverabilitiy as an enum of some sort would be better
        // eventually or at least a wrapper
    ) -> Result<(), PresetErrReturn> {
        let mut preset_errs: Vec<PresetErr> = Vec::new();
        todo!();
        // for constraint in arg_constraints {
        //     match constraint {
        //         ArgConstraint::ArgCount(arg_count_constraint) => {
        //             let found_arg_count = expr_id_args.len() as u32;
        //
        //             if found_arg_count != *arg_count_constraint {
        //                 let mut spans: Vec<SourceSpan> = expr_id_args
        //
        //                     .iter()
        //                     .map(|ex_id| self.compiler.exprs[ex_id ].span)
        //                     .collect();
        //
        //                 if spans.is_empty() {
        //                     let cond_span = &self.compiler.exprs[cond_expr_id ].span;
        //                     spans.push(*cond_span);
        //                 }
        //
        //                 preset_errs.push(SemanticError::ArgCountMismatch(
        //                     *constraint,
        //                     found_arg_count,
        //                     spans,
        //                 ));
        //
        //                 // Going further would likely lead to misleading errors
        //                 return Err(preset_errs);
        //             }
        //         }
        //         ArgConstraint::MatchingArgumentTypes => {
        //             // If no arguments then it innately succeeds
        //             let req_expr_id = match expr_id_args.first() {
        //                 Some(id) => id,
        //                 None => continue,
        //             };
        //
        //             let req_ty_id = self.compiler.exprs[req_expr_id ].ty_id;
        //
        //             for expr_id in expr_id_args.iter().skip(1) {
        //                 let other_ty_id = self.compiler.exprs[expr_id ].ty_id;
        //
        //                 if !crate::resolvers::typechecker::is_same_ty(
        //                     &self.compiler.types,
        //                     req_ty_id,
        //                     other_ty_id,
        //                 ) {
        //                     let req_span = self.compiler.exprs[req_expr_id ].span;
        //                     let other_span = self.compiler.exprs[expr_id ].span;
        //
        //                     let ty = &self.compiler.types[req_ty_id ].ty;
        //
        //                     preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                         *constraint,
        //                         ty.to_fmt(),
        //                         vec![req_span, other_span],
        //                     ));
        //                 }
        //             }
        //         }
        //         ArgConstraint::Numeric => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if !builtin_ty.kind().is_numeric() {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::Integer => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if !builtin_ty.kind().is_integer() {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::Float => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if !builtin_ty.kind().is_float() {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::Str => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if builtin_ty.kind() != BuiltinTypeKind::Str {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::CharacterMappable => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if !builtin_ty.kind().is_character_mappable() {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::Bool => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 if let Type::BuiltinType(builtin_ty) = ty {
        //                     if builtin_ty.kind() != BuiltinTypeKind::Bool {
        //                         let span = self.compiler.exprs[expr_id ].span;
        //
        //                         preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                             *constraint,
        //                             ty.to_fmt(),
        //                             vec![span],
        //                         ));
        //                     }
        //                 }
        //             }
        //         }
        //         ArgConstraint::Variadic | ArgConstraint::DynType => (),
        //         ArgConstraint::Comparable => {
        //             for expr_id in expr_id_args {
        //                 let ty_id = &self.compiler.exprs[expr_id ].ty_id;
        //                 // let ty = &self.compiler.types[ty_id ].ty;
        //
        //                 let expr_span = self.compiler.exprs[expr_id ].span;
        //                 let cond_span = self.compiler.exprs[cond_expr_id ].span;
        //
        //                 if let Err(preset_err) = constraints::check_type_constraint(
        //                     self.compiler,
        //                     *ty_id,
        //                     expr_span,
        //                     cond_span,
        //                     &mut Vec::new(),
        //                     TypeBoundaryFlags::new(TypeBoundary::Comparable.to_u64()),
        //                 ) {
        //                     preset_errs.push(preset_err);
        //                 };
        //                 todo!("TOdol");
        //
        //                 // dbg!(ty);
        //                 // match ty {
        //                 //     Type::BuiltinType(builtin_ty) => {
        //                 //         if !builtin_ty.kind().is_comparable() {
        //                 //             let span = self.compiler.exprs[expr_id ].span;
        //                 //
        //                 //             preset_errs.push(SemanticError::FuncConstraintMismatch(
        //                 //                 *constraint,
        //                 //                 ty.to_fmt(),
        //                 //                 vec![span],
        //                 //             ));
        //                 //         }
        //                 //     }
        //                 //     Type::Struct(struct_def) => todo!(),
        //                 //     Type::Enum(enum_def) => todo!(),
        //                 //     Type::Func(func_def) => todo!(),
        //                 //     Type::Alias(alias_def) => todo!(),
        //                 //     Type::TypeDef(type_def) => todo!(),
        //                 //     Type::Constrained(type_constraint_flags) => todo!(),
        //                 //     Type::Unknown => todo!(),
        //                 // }
        //             }
        //         }
        //         // Should be more constrsaint based
        //         ArgConstraint::SameTypeAsSelf => {
        //             let parent_ty = &self.compiler.types[parent_ty_id ];
        //             for expr_id in expr_id_args.iter().skip(1) {
        //                 let other_ty_id = self.compiler.exprs[expr_id ].ty_id;
        //                 let types = &self.compiler.types;
        //                 let ty = &types[parent_ty_id ];
        //                 dbg!(ty);
        //
        //                 panic!();
        //                 if !crate::resolvers::typechecker::is_same_ty(
        //                     types,
        //                     parent_ty_id,
        //                     other_ty_id,
        //                 ) {
        //                     let other_span = self.compiler.exprs[expr_id ].span;
        //                     let msg = "Must be the same type as `self`".to_string();
        //
        //                     preset_errs
        //                         .push(SemanticError::General(msg, vec![parent_span, other_span]));
        //                 }
        //             }
        //         }
        //     }
        // }
        //
        // if !preset_errs.is_empty() {
        //     return Err(preset_errs);
        // }
        //
        // Ok(())
    }
}
