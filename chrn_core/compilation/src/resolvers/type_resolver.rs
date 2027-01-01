//! The reason there's so much code in this one file is because this resolution stage is supposed to
//! handle all deep semantic properties that need tracking machinery, and certain other type
//! resolution based parts.
//!
//! This entire file could very well be split into different resolution stages where now,
//! `TypeContext` is simply a composed set of pure functions that have a check and graph updating stage,
//! but that would also mean that later stages must iterate through all compilation units again,
//! then again, then again depending on the composition which seems wasteful, and is objectively
//! slower, just for the sake of composition. Iteration could be reduced by sorting and then each
//! composed stage goes through the different portions it wants, but that's still more allocations
//! and contexts to account for that don't really NEED to exist.
//!
//! May change in the future but right now this seems reasonable enough, even with the 4K+ LOC
// Artisinal hand-coded slop
mod cfg_context;
pub mod type_context;

use std::collections::HashSet;

use chrn_utils::PROVEN_INVARIANT;
use chrn_utils::err_codes::ErrorCode;
use chrn_utils::id_types::id_tags::TaggedId;
use chrn_utils::id_types::{
    AstId, DirectiveId, ExprId, FreeExprId, ImplId, ImplMemberId, InternedId, InternedIdUTF8,
    MemberId, ModuleId, ScopeId, SourceId, SymbolId, TypeId, ValueId, ValueInfoId,
};
use chrn_utils::intern::Intern;
use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_diagnostic::{
    DiagnosticLevel, SourceDiagnostic, SourceDiagnosticSink, SourceDiagnosticSummary,
};
use chrn_utils::source_utils::source_span::{self, SourceSpan};
use chrn_utils::utils::containers::{SpannedContainer, SpannedContainerRef};
use lang::chrn_classified::ChrnClassified;
use lang::types::builtins::BuiltinType;

use crate::chrn_compiler::{self, ChrnCompiler, compiler_consts};
use crate::chrn_config::ChrnConfig;
use crate::chrn_config::chrn_perf::ChrnPerfStage;
use crate::id_tag_decls::{
    AliasTag, ConfigMemberTag, ConfigRootTag, DirectiveParameterizedTag, EnumTag, ExternTypeTag,
    FieldTag, MultiTypeAssignmentTag, OptionAssignmentMemberTag, OptionAssignmentRootTag,
    StructTag, TypeDefTag, VarTag,
};
use crate::lookup::member_lookup::{self, MemberLookupPattern, MemberLookupResult};
use crate::lookup::scopes::scopes_concepts::{
    AssociatedScopeKind, ScopeLookupPattern, ScopeLookupPreferenceFlags, ScopeType,
    SymbolLookupOutput,
};
use crate::lookup::scopes::{self, scopes_helpers};
use crate::parser::ast::ast_concepts::{
    AbstractConfig, AbstractConfigKind, AbstractDirectiveUnparameterized,
    AstConfigMemberMetadataKind, BinaryOp, UnaryOp,
};
use crate::parser::ast::ast_exprs::{AstExpr, PathSegment};
use crate::parser::ast::ast_stmts::AstStmt;
use crate::resolvers::resolver_env::ResolverEnv;
use crate::resolvers::resolver_state::CompilerStage;
use crate::resolvers::type_resolver::cfg_context::{
    ConfigMemberComplexContext, ConfigMemberContextKind, ConfigMemberOverrideContext,
    ConfigRootComplexContext, ConfigRootContextKind, ConfigRootOverrideContext,
};
use crate::resolvers::typechecker::typechecker_concepts::ExpectedKindType;
use crate::resolvers::{USER_DEFINED_TYPE_EXPECTED, USER_SYMBOL_EXPECTED, typechecker};
use crate::semantic::arbitraries::{
    ArbitraryFloatKind, ArbitraryIntKind, NumericFloatParseError, NumericIntParseError,
};
use crate::semantic::canonical_repre::{CanonicalRepreOptions, GeneralIdentOption};
use crate::semantic::checker_helpers::{DuplicateIdentResult, DuplicateTracker};
use crate::semantic::compilation_unit::CompilationUnit;
use crate::semantic::evaluator::{BinaryOpResult, UnaryOpResult};
use crate::semantic::hir::hir_concepts::{BuiltinTypeInfo, Type, TypeInfo, TypeKind};
use crate::semantic::hir::hir_directives::{DirectiveClass, DirectivePreprocessSchema};
use crate::semantic::hir::hir_exprs::{
    ExprHir, Param, ResolvedExpr, ResolvedExprMetadata, UserResolvedExprMetadata,
};
use crate::semantic::hir::hir_impls::{
    ConfigMember, ConfigMemberCommon, ConfigMemberComplexMetadata, ConfigMemberMetadataKind,
    ConfigMemberOverrideMetadata, ConfigRootMetadataKind, FuncInstance, FuncInstanceKey,
    FuncSpecificType, ImplMemberKind, LinkedConfigOverrideMemberKind, MultiTypeAssignment,
    OptionAssignmentMember, OptionAssignmentRoot,
};
use crate::semantic::hir::hir_symbols::hir_funcs::{
    FuncArgLayout, FuncArgTypeConstraint, FuncArgValConstraint, HigherFuncArgConstraint,
};
use crate::semantic::hir::hir_symbols::{
    Symbol, SymbolKind, SymbolKindFlat, SymbolOrigin, VarDef, VariableMetadata, VariableState,
};
use crate::semantic::preset_reporter::preset_err::{
    FuncError, IndexError, LookupError, MathError, NumericLimitSpans, PresetErr, PresetErrReturn,
};
use crate::semantic::resolution::resolution_concepts::{ResolveFuncResult, StaticAccessOption};
use crate::semantic::resolution::resolution_helpers;
use crate::semantic::values::{Value, ValueInfo};
use crate::semantic::{checker_helpers, evaluator, inference, preset_reporter, resolution};
use crate::{constraints, walk_ty_id_deferred};

use crate::resolvers::type_resolver::type_context::{
    NeedsConstEval, ParentInfo, ParentState, ParentStateBase, PendingEnv, PendingExpr,
    PendingExprKind, PendingSymbol, StandingExprState, TypeContext,
};

const PENDING_SYMBOL_EXPECTED: &str = "Pending symbol should still be queued";
const USER_IMPL_EXPECTED: &str = "Should be user impls only";
const ACCESSED_TYPE_SPAN_EXPECTED: &str =
    "Type searched for a member should have a declaration span";

enum BinaryResolution {
    // Registration can use the inferred type while an operand is still unknown.
    Pending(Option<TypeId>),
    Resolved(TypeId, Option<ValueId>),
}

/// Resolves types and builds the rest of compilation units that can be const
/// evaluated. Does so by mutating the compiler given, and maintaining context to retain it's last
/// state.
pub struct TypeResolver<'a> {
    cfg: &'a mut ChrnConfig,
    interner: &'a mut Intern,
    compiler: &'a mut ChrnCompiler,
    ty_ctx: TypeContext,
    summary: SourceDiagnosticSummary,
}
//
// TODO: Make me less terminal I want to infer and I want to give no matter the scenario.
//😭😭

//TODO: Apply either rule to rest of code-duplicated stuffies
//
// `traverse_expr` and `register_expr` should have shared functions if their handling exceeds a
// certain amount of complexity.
//
// 3 types of resolve versions:
// - Requires that the `register_expr` part allocates at most an `Unknown` type version so that it
// can use it's expr_id directly. `traverse_expr` conveniently just calls it the same way.
// (i.e., `resolve_call`)
// - Requires `regiseter_expr` to allocate before calling it since it mutates everything with
// bias to the `traverse_expr` stage (i.e., `refresh_tuple`)
// - Can be called in `register_expr` without pre-allocation of an `ExprId` (i.e., `resolve_index`)

// These `resolve` functions for the exprs that are supposed to be reusable for the hir and astexpr
// can either be used during initial creation without allocating an unknown type, or NEED the
// unknown type to exist first so that the outer part of the expr exists and can be mutated
// or checked agnostic to traversal being done or not.
impl<'res> TypeResolver<'res> {
    /// Instantiation requires that the compiler's state is valid and will panic otherwise
    pub fn new(
        cfg: &'res mut ChrnConfig,
        interner: &'res mut Intern,
        compiler: &'res mut ChrnCompiler,
    ) -> TypeResolver<'res> {
        debug_assert_eq!(CompilerStage::Type, compiler.comp_stage);
        compiler.comp_stage.advance();
        TypeResolver {
            cfg,
            ty_ctx: TypeContext::new(),
            summary: SourceDiagnosticSummary::default(),
            interner,
            compiler,
        }
    }

    /// Finalizes const evaluation related diagnostics if needed
    pub fn finish(self) -> SourceDiagnosticSummary {
        // The diagnostics are always emptied each `resolve()` so no point in using the one owned by
        // `self` if we're just going to transfer to a variable for ownership purposes
        let mut summary = SourceDiagnosticSummary::default();
        for NeedsConstEval { expr_id, src_id } in self.ty_ctx.needs_const_eval {
            let expr = &self.compiler.exprs[expr_id];
            let span = expr.meta.expect_user().span;
            // TODO: Specifically mention what parts were unknown
            let core_msg = "cannot be evaluated at compile time";
            let builder = SourceDiagnostic::builder(None, DiagnosticLevel::Error, core_msg, src_id)
                .add_annotation(span, AnnotationKind::Primary, None);
            summary.push_diag(builder.build());
        }
        summary
    }

    //TODO: Refactor complex. It should only allow for the top-level type to mutate parts like it's
    //acutal type identifier and casing. The inner should only go one layer deep inside the type
    //itself.
    //For example:
    //```
    //nest->
    //  struct Point {state1: State, state2: State}
    //  enum State {Low, Medium, High: i32}
    //complex->
    //  // CANNOT go any deeper. It can only mutate the field/variant naming and default value if
    //  present, but not the type of the inner itself in any regard.
    //  Point {x {} y {} }
    //
    //```
    //
    //The issue with this going deeper right now is that if x and y can mutate type `State`, who
    //takes priority? Do they just append to each others properties?
    //The biggest issue is actually that the split between who can implement is an unnecessary
    //complexity which turns a simple config into a question of if the behavior being seen in
    //serialized behavior is because more than one complex declaration configurates at the same time.
    //
    //This probably means that something like, "other::x {}" needs to be allowed, or allow other
    //modules to define config and keep that in mind for the script file/block being compiled.
    // Perhaps, if you re-configure from another module you can override, but not sure.
    //
    // Current idea is just: Only one layer deep of configs, configs are isolates, and maybe
    // cross-module config declarations.

    /// Mutates inner `ChrnCompiler` and `TypeContext` given the `env`.
    ///
    /// * `env`: The current environment the resolver is operating in. This being passed in
    /// allows for `TypeResolver` to maintain it's state throughout resolution while
    /// mutating off of given envs.
    pub fn resolve<'env>(&mut self, env: &'env ResolverEnv) -> SourceDiagnosticSummary {
        self.cfg.perf_tracker_mut().start(env.region.src_id);

        let speculated_seen = if env.comp_syms.len() > 0 { 4 } else { 0 };
        // Re-used hash-set for when identifiers are checked, like for configs, alias params, etc.
        let mut ident_tracker: DuplicateTracker<SpannedContainer<InternedIdUTF8>> =
            DuplicateTracker::with_capacities(speculated_seen, 0);

        // Everything skipped is not a factor in this compilation step.
        for comp_unit in env.comp_syms.iter().copied() {
            match comp_unit {
                CompilationUnit::TypeDef(sym_id) => self.resolve_typedef(sym_id, env),
                CompilationUnit::Struct(sym_id) => self.resolve_struct(sym_id, env),
                CompilationUnit::Enum(sym_id) => self.resolve_enum(sym_id, env),
                CompilationUnit::Alias(sym_id) => {
                    self.resolve_alias(sym_id, &mut ident_tracker, env)
                }
                CompilationUnit::Var(sym_id) => self.resolve_var(sym_id, env),
                CompilationUnit::ConfigRoot(impl_id) => {
                    self.resolve_cfg_root(impl_id, &mut ident_tracker, env)
                }
                CompilationUnit::DirectiveParameterized(impl_id) => {
                    self.resolve_parameterized_directive(impl_id, env)
                }
                CompilationUnit::FreeExprHir(free_expr_id) => {
                    self.resolve_free_expr(free_expr_id, env)
                }
            }
            ident_tracker.clear();
        }

        //NOTE: TRYING TO COMPRESS THE EXPLANATION BELOW.
        // This expression resolution dependency system tracks whether the type or const value is
        // resolved using a T/F state. These two booleans are in held by `PendingSymbol`. This
        // is a `TypeContext` specific structure that only exists within the context of
        // resolving expression, as it is merely a wrapper around the expr for metadata
        // purposes (More info in struct's doc). The `Vec<PendingExpr>` stores all exprs that depend
        // on the pending symbol.
        //
        // Pending exprs register themselves by storing themselves inside the pending symbols list.
        // If we have:
        // ```
        // let a = b
        // let b = 3
        // ```
        // The resolution ends with `b` having type `i64` and a const val of 3. `a`
        // has no value or type because b wasn't resolved when `a` was seen. When `a` was seen
        // it created `PendingSymbol` for `b`, then it put itself inside `b`'s pending exprs as
        // `b -> [a]`. If we also had "let c = b", `c` would check if b is already a pending symbol,
        // see that it is, then push itself as a pending expr. `b` would then have [a, c].
        // After b is seen, and has at least a const type and possibly a const value, b sets
        // `needs_check` to true in `TypeContext`, so that pending symbols are checked for further
        // resolution.
        // The loop then goes through all pending symbols and checks the ones that have at least a
        // resolved type. When the loop gets to b's pending symbol, it finds `a`, which has
        // `ParentState::Unresolved`, meaning it should have it's resolution attempted since
        // we know `b` can help resolve `a`. Resolution traverses "let a = b" by
        // starting with the root `b`. The resolution ALWAYS starts by resolving the root, because
        // the root is always the pending symbol. Since in this scenario, "let a = b" only has `b`,
        // that means solving the root is all that is done. `b` is then removed as a pending symbol
        // now that all pending exprs are resolved.
        //
        //
        //
        // The core idea behind this system is that everything uses a tree which ALWAYS start at the
        // root and stops at a `None` point
        // Given:
        // ```
        // let a = b + d // b -> b + d -> None AND d -> b + d -> None
        // let b = c + e // c -> c + e -> None AND e -> c + e -> None
        // let c = e // e -> None
        // let d = b // b -> None
        // let e = 3 // Const
        // ```
        // Every root has one job, go as far as possible up the tree.
        // If we have "let a = b + c" and `c` is unresolved, b resolves itself, goes b -> b + c, sees
        // that c is unresolved, then stops. If c is resolved, c -> b + c, c sees that both b and
        // itself are resolved, it creates the const value, c -> None, returns. This process
        // involves mutated already stored addresses, so this root's only job is to repair
        // everything that was not yet resolved.
        //
        //NOTE: TRYING TO COMPRESS THE EXPLANATION BELOW.

        // This is a system of tracking to where it dynamically through knowing the result
        // of the expression incremental resolution, and accounting for stale caching in regards
        // to not setting it's parent to resolved multiple times.
        // (which may be a little bit of over-complication but it works)
        //
        // The architecture is, say we have, let a = b, let b = c, let c = d + 5, let d = 4.
        // a and d have no resolved type or const value. c has a type because of inference regarding
        // literal 5, d has a const value AND type. In resolution, a, b and d remain unchanged, but c
        // being set to d is noticed, and d has a const value and const type, which results in the
        // incremental update marking c as both const booleans. Because expressions that were pending
        // inside of pending symbols know how far they went, they are checked. So, c would have b checked,
        // b would have it's parent's info that it's fully const and resolved, we then check if b is
        // dependended on, a depends on b, so now b has it's expressions attempted to be resolved, which
        // leads to a realizing it has 2 const values, which makes a resolved.

        if self.ty_ctx.needs_check {
            // These variables are the sole determining factors as to how long the expression context
            // is looped, given any new information.
            let mut last_resolved_count: u32 = 0;
            let mut current_resolved_count: u32 = 0;

            // Is drained during loop so it can be re-used
            let mut removable_syms: Vec<SymbolId> = Vec::new();

            // TODO: SHOULD REDUCE CONFUSING TUPLE
            //
            // The pending symbol the expression was found in
            // The index of the expression to set as stale.
            // The actual parent's info to fill in.
            let mut resolved_parents: Vec<(SymbolId, usize, ParentInfo)> = Vec::new();

            while self.ty_ctx.needs_check {
                self.ty_ctx.needs_check = false;

                for (&sym_id, pending_sym) in self.ty_ctx.sym_queue.iter_mut() {
                    // If there is no resolved type then there cannot be a const value
                    if !pending_sym.has_resolved_ty {
                        continue;
                    }

                    let pending_env = PendingEnv::new(
                        self.compiler,
                        self.cfg,
                        &mut self.summary,
                        &mut self.ty_ctx.needs_const_eval,
                        self.interner,
                    );

                    match Self::try_resolve_pending(pending_env, sym_id, pending_sym, env) {
                        //TODO: Can something be done with these?
                        //Succeeding just means no errors occurred, not that new information was found,
                        //so maybe we can check here for removable symbols, say, if queue is empty?
                        //Is removing even worth it?
                        Ok(can_remove) => {
                            // dbg!(&self.compiler.syms[sym_id]);

                            // Not sure about this yet
                            if can_remove {
                                removable_syms.push(sym_id);
                            }
                        }
                        // Nothing to be done here since diagnostics are sent internally
                        Err(_) => (),
                    };
                }

                // Also needs to check if there exists a pending symbol which has ONLY stale
                // expressions inside, meaning it should be removed.

                // Finding all parents that recieved new information by checking if a pending expr
                // has the `Resolved` variant.
                for (pending_sym_id, pending_sym) in &self.ty_ctx.sym_queue {
                    for (i, pending_expr) in pending_sym.pending_exprs.iter().enumerate() {
                        match &pending_expr.kind {
                            // If the pending expr has a parent base that means it can be updated
                            PendingExprKind::Parent(parent_base) => {
                                //NOTE: On every iteration, checking all pending symbols, and
                                // if a pending expr inside of it is set as resolved, which can
                                // only happen in `traverse_expr`, it checks if the parent exists
                                // inside the symbol queue, if it does it alters the parent state
                                // to notified so that this loop doesn't increment resolved count.
                                // It's only changed from `Notified` to `Resolved` if  `traverse_expr`
                                // changes it to `Resolved`. Since `Notified` is ONLY set if the `Resolved`
                                // state is accounted for, this prevents the loop from being infinite.
                                if let ParentState::Resolved {
                                    has_resolved_ty,
                                    has_const_val,
                                } = parent_base.state
                                {
                                    // if it is within sym_queue then we should update it
                                    if self
                                        .ty_ctx
                                        .sym_queue
                                        .contains_key(&parent_base.parent_sym_id)
                                    {
                                        current_resolved_count += 1;
                                        let parent_info = ParentInfo::new(
                                            parent_base.parent_sym_id,
                                            has_resolved_ty,
                                            has_const_val,
                                        );

                                        resolved_parents.push((*pending_sym_id, i, parent_info));
                                    }
                                }
                            }
                            //Doesn't need to update anything since it's a "Standing" expr which has no
                            //parent attached.
                            //
                            //This does not increment the resolved count because `Standing`
                            //exprs cannot be depended on, meaning having it contribute to looping
                            //again would have no innate value.
                            PendingExprKind::Standing(_) => (),
                        }
                    }
                }

                // Loop that sets whatever resolution information regarding the parent to
                // true, so that it can actually be accounted for as a resolved pending symbol. Pending
                // symbol's expressions are never attempted for resolution unless they are marked to at
                // least have a resolved type. So, resolution trigerring is lazy and fully dependent on
                // signals.
                //
                // All are expects since the previous loop only builds up info that guarantees these
                // parts exist.
                //WARN: As of right now, this **ONLY** accounts for a parent attached pending expr.
                //If this were to ever need to expand this would probably be delegated to a method of
                //some sort so that it's a clear encoded operation rather than an inline loop.
                for (pending_sym_id, pending_expr_idx, parent_info) in resolved_parents.drain(..) {
                    // Setting expr to `Notified`
                    let pending_sym = self
                        .ty_ctx
                        .sym_queue
                        .get_mut(&pending_sym_id)
                        .expect(PENDING_SYMBOL_EXPECTED);

                    let PendingExprKind::Parent(parent_base) =
                        &mut pending_sym.pending_exprs[pending_expr_idx].kind
                    else {
                        unreachable!()
                    };

                    parent_base.state = ParentState::Notified {
                        has_resolved_ty: parent_info.has_resolved_ty,
                        has_const_val: parent_info.has_const_val,
                    };

                    // Allowing for parent to be searched in resolution
                    let parent = self
                        .ty_ctx
                        .sym_queue
                        .get_mut(&parent_info.pending_sym_id)
                        .expect(PENDING_SYMBOL_EXPECTED);

                    parent.has_resolved_ty = parent_info.has_resolved_ty;
                    parent.has_const_val = parent_info.has_const_val;
                }

                //WARN: By logic this seems fine since if the queue is empty then that means everything
                //found in pending_expr has a fully resolved parent.
                //
                // These are removed since if there are a lot of expressions that
                // need resolution tracked, this would hold memory longer than required.
                for sym_id in removable_syms.drain(..) {
                    self.ty_ctx.sym_queue.remove(&sym_id);
                }

                if current_resolved_count == last_resolved_count {
                    break;
                }

                last_resolved_count = current_resolved_count;
                self.ty_ctx.needs_check = true;
            }
        }

        // if env.current_mod
        //     == self.compiler.mods[ModuleId::new((self.compiler.mods.len() - 2) as u32)].self_id
        // {
        //     for symbol in &self.compiler.syms {
        //         if self.interner.extract_utf8_str(symbol.name_id) == "chrn" {
        //             let name = self.interner.extract_utf8_str(symbol.name_id);
        //             dbg!(name);
        //             match symbol.kind {
        //                 SymbolKind::Variable(var_id) => {
        //                     let state = &self.compiler.vars[var_id].state;
        //                     match state {
        //                         VariableState::ReservedTypeSlot(ty_id) => {
        //                             dbg!("Reserved variable but not seen");
        //                         }
        //                         VariableState::ValueInfo(val_info_id) => {
        //                             let val_info = &self.compiler.val_infos[*val_info_id];
        //                             let expr = &self.compiler.exprs[val_info.expr_id];
        //                             // dbg!(expr.val_info_id, expr);
        //                             dbg!(expr, val_info);
        //                             let val_id = val_info.const_val_id.unwrap();
        //                             let val = &self.compiler.vals[val_id];
        //                             dbg!(val);
        //                         }
        //                     }
        //                 }
        //                 SymbolKind::Type(ty_id) => {
        //                     let ty_info = &self.compiler.types[ty_id];
        //                     match &ty_info.ty {
        //                         Type::BuiltinTypeInfo(info) => {
        //                             dbg!(&info.ty);
        //                         }
        //                         Type::Struct(struct_def) => todo!(),
        //                         Type::Enum(enum_def) => todo!(),
        //                         Type::Func(func_def) => todo!(),
        //                         Type::Alias(alias_def) => todo!(),
        //                         Type::TypeDef(type_def) => {
        //                             let ty = &self.compiler.types[type_def.ty_id];
        //                             dbg!(ty);
        //                         }
        //                         Type::Unknown => todo!(),
        //                         _ => todo!(),
        //                     }
        //                 }
        //                 _ => todo!(),
        //             }
        //             panic!("Done");
        //         }
        //     }
        // }

        self.cfg
            .perf_tracker_mut()
            .stop(ChrnPerfStage::TypeResolver);

        let mut summary = SourceDiagnosticSummary::default();
        summary.append_summary(&mut self.summary);
        summary
    }

    fn resolve_free_expr(&mut self, free_expr_id: FreeExprId, env: &ResolverEnv) {
        let free_expr = &self.compiler.free_exprs[free_expr_id];
        let ast_id = free_expr.ast_id.expect(USER_SYMBOL_EXPECTED);
        let scope_ty = free_expr.scope_origin;
        let sp_ast_expr = env.ast_info.get_free_expr(ast_id);

        let initial_scope = AssociatedScopeKind::Module(env.current_mod);

        let expr_id = match self.register_expr(
            sp_ast_expr,
            RegisterExprContext::new(
                None,
                None,
                None,
                initial_scope,
                ScopeLookupPattern::NoRestrictions,
                scope_ty,
                env,
                RegisterExprFlags::FLAG_DEFAULT,
            ),
        ) {
            Ok(id) => id,
            Err(preset_err) => {
                preset_reporter::report_preset_return(
                    self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
                return;
            }
        };
        let free_expr = &mut self.compiler.free_exprs[free_expr_id];
        debug_assert!(free_expr.sp_expr_id_opt.inner.is_none());

        free_expr.sp_expr_id_opt.inner = Some(expr_id);
    }

    fn resolve_parameterized_directive(
        &mut self,
        parent_impl_id: TaggedId<ImplId, DirectiveParameterizedTag>,
        env: &ResolverEnv,
    ) {
        let impl_hir = &self.compiler.impls[parent_impl_id.inner()];
        let scope_type = impl_hir.scope_origin;
        let ast_id = impl_hir.ast_id.expect(USER_IMPL_EXPECTED);
        let abs_direct = env.ast_info.get_directive(ast_id);

        let initial_scope = AssociatedScopeKind::Module(env.current_mod);

        let class = match DirectiveClass::try_from_interned_id(abs_direct.sp_name_id.inner) {
            Some(class) => class,
            None => {
                let preset_err = PresetErr::UnknownDirective(abs_direct.sp_name_id.clone());
                preset_reporter::report_preset(
                    self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
                return;
            }
        };

        let mut args = Vec::with_capacity(abs_direct.sp_args.inner.len());
        for ast_expr in &abs_direct.sp_args.inner {
            let expr_id = match self.register_expr(
                &ast_expr,
                RegisterExprContext::new(
                    None,
                    None,
                    None,
                    initial_scope,
                    ScopeLookupPattern::NoRestrictions,
                    scope_type,
                    env,
                    RegisterExprFlags::FLAG_DEFAULT,
                ),
            ) {
                Ok(id) => id,
                Err(preset_err) => {
                    preset_reporter::report_preset_return(
                        self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                    // No valid symbol exists so nothing can actually be done here. Could typecheck the
                    // options since they're always valid to check but not now.
                    return;
                }
            };
            args.push(expr_id);
        }

        let direct = self.compiler.get_directive_param_mut(parent_impl_id);

        debug_assert_eq!(direct.sp_args.inner.is_empty(), true);
        debug_assert_eq!(direct.class, None);
        direct.sp_args.inner = args;
        direct.class = Some(class);
    }

    fn resolve_var(&mut self, parent_sym_id: TaggedId<SymbolId, VarTag>, env: &ResolverEnv) {
        // Maybe we should get ast id from the outside since this is a little awkward
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let scope_type = sym.scope_origin;
        let associated_scope = AssociatedScopeKind::Module(env.current_mod);
        let default_lookup_pat = ScopeLookupPattern::NoRestrictions;

        let abs_var = env.ast_info.get_var(ast_id);

        // This can either be a check done during the type expr resolution itself to make sure
        // annotation matches the actual type, or just checked after resoution.
        // let ty_id_opt = if let Some(ty_ann) = &abs_var.ty_ann {
        //     match resolution_helpers::resolve_type_expr_ret_preset(
        //         self.compiler,
        //         associated_scope,
        //         ty_ann,
        //         scope_type,
        //         ScopeLookupPattern::NoRestrictions,
        //         self.interner,
        //         env,
        //     ) {
        //         Ok(id) => id.into(),
        //         Err(preset_err) => {
        //             preset_reporter::report_preset(
        //                 &self.compiler,
        //                 &mut self.summary,
        //                 preset_err,
        //                 env.region,
        //                 self.cfg,
        //                 self.interner,
        //             );
        //             None
        //         }
        //     }
        // } else {
        //     None
        // };

        //NOTE: Pipeline where expressions are always returned, just that some may have
        //unresolved parts, which are put into the queue, not the variable itself.
        let expr_id = match self.register_expr(
            &abs_var.spanned_expr,
            RegisterExprContext::new(
                parent_sym_id.inner().into(),
                None,
                None,
                associated_scope,
                default_lookup_pat,
                scope_type,
                env,
                RegisterExprFlags::FLAG_DEFAULT,
            ),
        ) {
            Ok(expr_id) => expr_id,
            Err(preset_err) => {
                preset_reporter::report_preset_return(
                    &self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );

                //TODO: use AstExpr::Error
                return;
            }
        };

        let expr = &self.compiler.exprs[expr_id];

        let has_resolved_ty = !self.compiler.check_unknown(expr.ty_id);
        let has_const_val = expr.const_val_id(self.compiler).is_some();

        // The top expr is given as the value innately for the variable.
        let val_info_id = expr.val_info_id;

        // Sets the symbol's value to be the last expression's value so that later, if it's
        // expression is resolved further, since it's already pointing the the same expression it
        // will by proxy be updated

        let var = self.compiler.get_var_mut(parent_sym_id);
        var.state = VariableState::ValueInfo(val_info_id);

        // If the symbol that was just examined is a pending symbol AND it was actually resolved,
        // then it'll be marked as resolved
        if let Some(pending_sym) = self.ty_ctx.sym_queue.get_mut(&parent_sym_id.inner()) {
            // Three flags for resolver use
            pending_sym.has_resolved_ty = has_resolved_ty;
            pending_sym.has_const_val = has_const_val;

            self.ty_ctx.needs_check = true;
        }
    }

    fn resolve_typedef(
        &mut self,
        parent_sym_id: TaggedId<SymbolId, TypeDefTag>,
        env: &ResolverEnv,
    ) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let scope_type = sym.scope_origin;
        let associated_scope = AssociatedScopeKind::Module(env.current_mod);
        let default_lookup_pat = ScopeLookupPattern::NoRestrictions;

        let abs_typedef = env.ast_info.get_typedef(ast_id);

        let ty_id = match resolution_helpers::resolve_type_expr_ret_preset(
            &mut self.compiler,
            AssociatedScopeKind::Module(env.current_mod),
            &abs_typedef.sp_ty_expr,
            scope_type,
            default_lookup_pat,
            self.interner,
            env,
        ) {
            Ok(ty_id) => {
                // Can use this since front defined types use the same semantics
                if !typechecker::check_field_or_variant(&self.compiler.types, ty_id) {
                    let classified = Type::to_classified(&self.compiler.types, ty_id);
                    let core_msg =
                        format!("cannot use type `{classified}` for a front defined type");

                    let builder = SourceDiagnostic::builder(
                        None,
                        DiagnosticLevel::Error,
                        core_msg,
                        env.region.src_id,
                    )
                    .add_annotation(
                        abs_typedef.sp_ty_expr.span,
                        AnnotationKind::Primary,
                        None,
                    );
                    self.summary.push_diag(builder.build());
                    compiler_consts::CORE_UNKNOWN
                } else {
                    ty_id
                }
            }
            Err(preset_err) => {
                preset_reporter::report_preset(
                    &self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
                compiler_consts::CORE_UNKNOWN
            }
        };

        // `self` needs this to be done immediately to function. This could be solved by instead
        // making a way for `TypeDef` to check if it has any exprs waiting for it but this does the
        // same thing and doesn't involve inserting dependency tracking complexities into type
        // resolution.
        self.compiler.get_typedef_mut(parent_sym_id).ty_id = ty_id;

        //TODO: Need local scope or something to just say `self` is allowed.
        let mut conds: Vec<ExprId> = Vec::with_capacity(abs_typedef.conds.len());
        for sp_expr in &abs_typedef.conds {
            //FIX: Scope type is a little wrong here since it's a condition
            match self.register_expr(
                sp_expr,
                RegisterExprContext::new(
                    parent_sym_id.inner().into(),
                    None,
                    None,
                    associated_scope,
                    default_lookup_pat,
                    scope_type,
                    env,
                    RegisterExprFlags::FLAG_ALLOWS_SELF,
                ),
            ) {
                // For allowing for more diagnostics instead of leaving the rest of the struct
                // unfinished upon singular errors
                Ok(c) => conds.push(c),
                Err(preset_err) => {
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

        let (directs, preset_errs) =
            self.handle_unparameterized_directives(&abs_typedef.directives, env);
        preset_reporter::report_preset_return(
            &self.compiler,
            &mut self.summary,
            preset_errs,
            env.region,
            self.cfg,
            self.interner,
        );

        let type_def = self.compiler.get_typedef_mut(parent_sym_id);

        debug_assert_eq!(type_def.conds.len(), 0);
        debug_assert_eq!(type_def.directives.len(), 0);

        // Assinging from `Unknown` to it's actual type if found
        type_def.ty_id = ty_id;
        type_def.conds = conds;
        // Maybe directives will stay defined here
        type_def.directives = directs;
    }

    fn resolve_struct(&mut self, parent_sym_id: TaggedId<SymbolId, StructTag>, env: &ResolverEnv) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let abs_struct = env.ast_info.get_struct(ast_id);
        // Not sure of if this should stay a Field type or just be a TypeDef since their intent
        // somewhat conflicts. For now, typedef is just consumed differently depending on if it's a
        // field declared in front-> or not since front-> fields may be made possible to reference, but
        // fields in structures can't. Will possibly just be unified in the future.

        let associated_scope = AssociatedScopeKind::Module(env.current_mod);
        let scope_type = sym.scope_origin;
        let default_lookup_pat = ScopeLookupPattern::NoRestrictions;

        let fields: Vec<TaggedId<MemberId, FieldTag>> =
            self.compiler.get_struct(parent_sym_id).fields.clone();

        for (i, current_memb_id) in fields.iter().enumerate() {
            let abs_field = &abs_struct.fields[i];
            let mut conds: Vec<ExprId> = Vec::with_capacity(abs_field.conds.len());

            // TODO: Use the member ID to resolve `self`.
            for cond in &abs_field.conds {
                match self.register_expr(
                    &cond,
                    RegisterExprContext::new(
                        parent_sym_id.inner().into(),
                        Some(current_memb_id.inner()),
                        None,
                        associated_scope,
                        default_lookup_pat,
                        scope_type,
                        env,
                        RegisterExprFlags::FLAG_ALLOWS_SELF,
                    ),
                ) {
                    Ok(c) => conds.push(c),
                    Err(preset_err) => {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                    }
                };
            }

            let (directives, preset_errs) =
                self.handle_unparameterized_directives(&abs_field.directives, env);
            preset_reporter::report_preset_return(
                &self.compiler,
                &mut self.summary,
                preset_errs,
                env.region,
                self.cfg,
                self.interner,
            );

            let field = self.compiler.get_field_mut(*current_memb_id);

            debug_assert_eq!(field.conds.len(), 0);
            debug_assert_eq!(field.directives.len(), 0);

            field.conds = conds;
            field.directives = directives;
        }

        let mut glob_conds: Vec<ExprId> = Vec::with_capacity(abs_struct.glob_conds.len());

        //WARN: May remove this. We could make a flag where `self` should instead assign itself as
        //unknown or some other new type but that would involve a lot of other changes that don't
        //seem appropriate.
        //This is useless for now since something like `struct A {b: i32} [self == 3]` will always
        //say `A` doesn't satisfy whatever the expr is suspecting.
        for cond in &abs_struct.glob_conds {
            match self.register_expr(
                cond,
                RegisterExprContext::new(
                    parent_sym_id.inner().into(),
                    None,
                    None,
                    associated_scope,
                    default_lookup_pat,
                    scope_type,
                    env,
                    RegisterExprFlags::FLAG_ALLOWS_SELF,
                ),
            ) {
                Ok(c) => glob_conds.push(c),
                Err(preset_err) => {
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

        let (glob_directives, preset_errs) =
            self.handle_unparameterized_directives(&abs_struct.glob_directives, env);

        preset_reporter::report_preset_return(
            &self.compiler,
            &mut self.summary,
            preset_errs,
            env.region,
            self.cfg,
            self.interner,
        );

        let struct_def = self.compiler.get_struct_mut(parent_sym_id);

        debug_assert_eq!(struct_def.glob_conds.len(), 0);
        debug_assert_eq!(struct_def.glob_directives.len(), 0);

        struct_def.glob_conds = glob_conds;
        struct_def.glob_directives = glob_directives;
    }

    fn resolve_enum(&mut self, parent_sym_id: TaggedId<SymbolId, EnumTag>, env: &ResolverEnv) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let associated_scope = AssociatedScopeKind::Module(env.current_mod);
        let scope_type = sym.scope_origin;
        let default_lookup_pat = ScopeLookupPattern::NoRestrictions;

        let abs_enum = env.ast_info.get_enum(ast_id);

        // Clone needed so iteration doesn't make the compiler borrow itself twice
        let variants = self.compiler.get_enum(parent_sym_id).variants.clone();

        for (i, &current_memb_id) in variants.iter().enumerate() {
            let abs_variant = &abs_enum.variants[i];
            let mut conds: Vec<ExprId> = Vec::with_capacity(abs_variant.conds.len());

            for cond in &abs_variant.conds {
                let cond_opt = match self.register_expr(
                    &cond,
                    RegisterExprContext::new(
                        parent_sym_id.inner().into(),
                        Some(current_memb_id.inner()),
                        None,
                        associated_scope,
                        default_lookup_pat,
                        scope_type,
                        env,
                        RegisterExprFlags::FLAG_ALLOWS_SELF,
                    ),
                ) {
                    Ok(c) => Some(c),
                    Err(preset_err) => {
                        preset_reporter::report_preset_return(
                            &self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                        None
                    }
                };

                if let Some(cond) = cond_opt {
                    conds.push(cond);
                }
            }

            let (directives, preset_errs) =
                self.handle_unparameterized_directives(&abs_variant.directives, env);
            preset_reporter::report_preset_return(
                &self.compiler,
                &mut self.summary,
                preset_errs,
                env.region,
                self.cfg,
                self.interner,
            );

            let variant = self.compiler.get_variant_mut(current_memb_id);

            debug_assert_eq!(variant.conds.len(), 0);
            debug_assert_eq!(variant.directives.len(), 0);

            variant.conds = conds;
            variant.directives = directives;
        }

        let mut glob_conds: Vec<ExprId> = Vec::with_capacity(abs_enum.glob_conds.len());
        for cond in &abs_enum.glob_conds {
            let cond_opt = match self.register_expr(
                cond,
                RegisterExprContext::new(
                    parent_sym_id.inner().into(),
                    None,
                    None,
                    associated_scope,
                    default_lookup_pat,
                    scope_type,
                    env,
                    RegisterExprFlags::FLAG_ALLOWS_SELF,
                ),
            ) {
                Ok(c) => Some(c),
                Err(preset_err) => {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                    None
                }
            };

            if let Some(cond) = cond_opt {
                glob_conds.push(cond);
            }
        }

        let (glob_directives, preset_errs) =
            self.handle_unparameterized_directives(&abs_enum.glob_directives, env);
        preset_reporter::report_preset_return(
            &self.compiler,
            &mut self.summary,
            preset_errs,
            env.region,
            self.cfg,
            self.interner,
        );

        let enum_def = self.compiler.get_enum_mut(parent_sym_id);

        debug_assert_eq!(enum_def.glob_conds.len(), 0);
        debug_assert_eq!(enum_def.glob_directives.len(), 0);
        enum_def.glob_conds = glob_conds;
        enum_def.glob_directives = glob_directives;
    }

    fn resolve_alias(
        &mut self,
        parent_sym_id: TaggedId<SymbolId, AliasTag>,
        ident_tracker: &mut DuplicateTracker<SpannedContainer<InternedIdUTF8>>,
        env: &ResolverEnv,
    ) {
        let sym = &self.compiler.syms[parent_sym_id.inner()];
        let ast_id = sym.ast_id.expect(USER_SYMBOL_EXPECTED);
        let scope_type = sym.scope_origin;
        let associated_scope = AssociatedScopeKind::Module(env.current_mod);
        let local_scope_id = self.compiler.get_alias(parent_sym_id).local_scope_id;
        let default_lookup_pat = ScopeLookupPattern::NoRestrictions;

        let abs_alias = env.ast_info.get_alias(ast_id);

        let mut params: Vec<Param> = Vec::with_capacity(abs_alias.params.len());

        // Just a bit crowded in here..
        // WARN: Ok this just looks like an inlined function now
        for (i, abs_param) in abs_alias.params.iter().enumerate() {
            let sp_name_id = SpannedContainer::new(abs_param.name_id, abs_param.name_span);
            ident_tracker.insert_or_store(sp_name_id);

            //TODO: SHOULD THIS BE A VARIABLE?
            let expr_id = self.compiler.exprs.make_id();
            let val_info_id = self.compiler.val_infos.make_id();

            let ty_id = match resolution_helpers::resolve_type_expr_ret_preset(
                self.compiler,
                AssociatedScopeKind::Module(env.current_mod),
                &abs_param.sp_ty_expr,
                scope_type,
                ScopeLookupPattern::NoRestrictions,
                self.interner,
                env,
            ) {
                Ok(ty_id) => ty_id,
                Err(preset_err) => {
                    preset_reporter::report_preset(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                    compiler_consts::CORE_UNKNOWN
                }
            };

            let param_sym_id = self.compiler.syms.make_id();
            let var_id = self.compiler.vars.make_id();

            let var = VarDef::new(
                param_sym_id.into_tagged::<VarTag>(),
                abs_param.name_id,
                VariableMetadata::User(abs_param.name_span),
                VariableState::ValueInfo(val_info_id),
            );

            let param_sym = Symbol::new(
                abs_param.name_id,
                param_sym_id,
                Some(AstId::new(i as u32)),
                SymbolOrigin::Module(env.current_mod),
                true,
                None,
                ScopeType::Local,
                SymbolKind::Variable(var_id),
            );

            let expr_hir = ExprHir::Var(param_sym_id);
            let resolved_expr = ResolvedExpr::new(
                ty_id,
                expr_hir,
                val_info_id,
                ResolvedExprMetadata::User(UserResolvedExprMetadata::new(abs_param.name_span)),
                Vec::new(),
            );

            let val_info = ValueInfo::new(ty_id, expr_id, None);

            self.compiler.syms.push(param_sym);
            self.compiler.vars.push(var);
            self.compiler.exprs.push(resolved_expr);
            self.compiler.val_infos.push(val_info);

            let local_scope = &mut self.compiler.get_scope_mut(local_scope_id).scope;
            local_scope
                .table
                .interned_to_sym
                .insert(abs_param.name_id, param_sym_id);

            let param = Param::new(param_sym_id, ty_id, AstId::new(i as u32));

            params.push(param);
        }

        for found in ident_tracker.found_dups.drain(..) {
            let preset_err = PresetErr::DuplicateIdents {
                sp_original: found.original,
                sp_dup: found.dup,
                classification: ChrnClassified::Parameter,
            };

            let builder = preset_reporter::create_diag_builder_preset(
                self.compiler,
                preset_err,
                env.region,
                self.cfg,
                self.interner,
            )
            .add_annotation(
                abs_alias.name_span,
                AnnotationKind::Secondary,
                "found inside this alias".to_string().into(),
            );
            self.summary.push_diag(builder.build());
        }

        let mut conds: Vec<ExprId> = Vec::with_capacity(abs_alias.conds.len());
        for spanned_expr in &abs_alias.conds {
            let cond_opt = match self.register_expr(
                spanned_expr,
                RegisterExprContext::new(
                    Some(parent_sym_id.inner()),
                    None,
                    Some(local_scope_id),
                    //NOTE: Could this change?
                    associated_scope,
                    default_lookup_pat,
                    scope_type,
                    env,
                    // Doesn't allow `self` because that would imply being able to do
                    // `x: i32 [alias(self)]` where `alias(x: i32) = [x + self]` which is
                    // a redundant capability. Nothing is gained from allowing it.
                    RegisterExprFlags::FLAG_DEFAULT,
                ),
            ) {
                Ok(c) => Some(c),
                Err(preset_err) => {
                    preset_reporter::report_preset_return(
                        &self.compiler,
                        &mut self.summary,
                        preset_err,
                        env.region,
                        self.cfg,
                        self.interner,
                    );
                    None
                }
            };

            if let Some(cond) = cond_opt {
                conds.push(cond);
            }
        }

        let (directives, preset_errs) =
            self.handle_unparameterized_directives(&abs_alias.directives, env);
        preset_reporter::report_preset_return(
            &self.compiler,
            &mut self.summary,
            preset_errs,
            env.region,
            self.cfg,
            self.interner,
        );

        //TODO: Arg constraint and option tpe constraint.
        //Could technically happen in constraint resolver since it. Yes.
        let alias_def = self.compiler.get_alias_mut(parent_sym_id);

        debug_assert_eq!(alias_def.conds.len(), 0);
        debug_assert_eq!(alias_def.directives.len(), 0);

        alias_def.params = params;
        // This could just be an explicit field, but in case of future changes keeping it under the
        // same layer of arg constraints so it's compatible with the already present checks in
        // `ConstraintResolver`.
        // Maybe just make this arg count.
        // alias_def.arg_constraints.push(todo!());

        alias_def.conds = conds;
        alias_def.directives = directives;
    }

    // The lifetime used here is needed so that the vectors that are pushed into during the recursive
    // maintaining of seen identifiers know that their shortest lifetime is more than long enough to
    // where the borrow cheker is satisfied.
    fn resolve_cfg_root<'env>(
        &mut self,
        parent_impl_id: TaggedId<ImplId, ConfigRootTag>,
        ident_tracker: &mut DuplicateTracker<SpannedContainer<InternedIdUTF8>>,
        env: &'env ResolverEnv,
    ) {
        let impl_hir = &self.compiler.impls[parent_impl_id.inner()];
        let scope_type = impl_hir.scope_origin;
        let ast_id = impl_hir.ast_id.expect(USER_IMPL_EXPECTED);
        let abs_cfg_root = env.ast_info.get_cfg_root(ast_id);

        let initial_scope = AssociatedScopeKind::Module(env.current_mod);
        let lookup_pat = abs_cfg_root.lookup_pat;

        let AbstractConfigKind::Root(sp_path_segs, root_meta) = &abs_cfg_root.kind else {
            unreachable!()
        };

        // FIX: There is an issue where say we have function `sub`. Given namespace `sub`,
        // `for sub::Sub {}` will yield `sub(x,y)` instead of `sub (namespace)`
        // Why is that happening if `core` is supposed to be last? Global only works if the currnet
        // module HAS a global namespace symbol, which user modules cannot even use.
        let (lookup_pref, static_access_opt) = match root_meta {
            ConfigRootMetadataKind::Complex => {
                let pref = ScopeLookupPreferenceFlags::new(
                    (ScopeLookupPreferenceFlags::TYPE | ScopeLookupPreferenceFlags::NAMESPACE)
                        .into(),
                );
                (pref, StaticAccessOption::None)
            }
            ConfigRootMetadataKind::Override => {
                // Not that important, but since intrinsic only points to namespaces only (as of right
                // now at least) this is done
                let pref =
                    ScopeLookupPreferenceFlags::new(ScopeLookupPreferenceFlags::NAMESPACE.into());
                (pref, StaticAccessOption::None)
            }
        };

        //TODO: Preset err version

        // Wouldn't this pretty much always want namespaces as it's preference? It's a namespace
        // traversal function so it can't really use anything but namespaces, with the last
        // namespace being hte only one that actually matters.
        let access_info = match resolution_helpers::resolve_static_access_ret_preset(
            self.compiler,
            sp_path_segs,
            initial_scope,
            scope_type,
            lookup_pref,
            static_access_opt,
            self.interner,
            env,
        ) {
            Ok(scope) => scope,
            Err(preset_err) => {
                preset_reporter::report_preset(
                    self.compiler,
                    &mut self.summary,
                    preset_err,
                    env.region,
                    self.cfg,
                    self.interner,
                );
                // No valid symbol exists so nothing can actually be done here. Could typecheck the
                // options since they're always valid to check but not now.
                return;
            }
        };

        // For checking privacy later
        let in_initial_scope = access_info.associated_scope == initial_scope;

        // Getting last segment to search in the static path
        let last_seg = &sp_path_segs[sp_path_segs.len() - 1];

        // Check if it's a namespace or type (that's contextually valid)
        // Could be generic so can't go by scopes::find_sym_id
        let sym_id_opt = match &last_seg.inner {
            PathSegment::Ident(interned_id) => {
                let res = match root_meta {
                    ConfigRootMetadataKind::Complex => scopes_helpers::find_sym_id_ret_preset(
                        self.compiler,
                        access_info.associated_scope,
                        SpannedContainer::new(*interned_id, last_seg.span),
                        scope_type,
                        // Needs to use the ast retrieved lookup pattern since it could have
                        // `OnlyNest/Front`
                        lookup_pat,
                        lookup_pref,
                    ),
                    ConfigRootMetadataKind::Override => {
                        scopes_helpers::find_sym_id_intrinsic_ret_preset(
                            self.compiler,
                            access_info.associated_scope,
                            SpannedContainer::new(*interned_id, last_seg.span),
                            scope_type,
                        )
                    }
                };

                match res {
                    Ok(out) => out.found_sym_id.into(),
                    Err(preset_err) => {
                        preset_reporter::report_preset(
                            self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                        None
                    }
                }
            }
            PathSegment::Generic(_) => {
                let builder = SourceDiagnostic::builder(
                    ErrorCode::GenericsErr.into(),
                    DiagnosticLevel::Error,
                    "config root must be a user defined type",
                    env.region.src_id,
                )
                .add_annotation(last_seg.span, AnnotationKind::Primary, None);
                self.summary.push_diag(builder.build());
                None
            }
        };

        // Is `Option` so the option exprs can be validated before exiting since those don't care
        // about whether or not the symbol or type id valid
        //
        // Is mutable so that if the typecheck fails, it can be set to `None`, which then allows for
        // the same return signal to be used on failure.

        let mut memb_stmts: Vec<ImplMemberId> = Vec::with_capacity(abs_cfg_root.ast_stmts.len());

        for abs_stmt in &abs_cfg_root.ast_stmts {
            //TODO: Um, method!
            //Was about to say the same thing.
            //Could also just converge into a match guarded set of arms, which at the end reports all
            //Hi
            match abs_stmt {
                AstStmt::OptAssignment(opt) => {
                    //TODO: Should not skip so that the semantics are still picked up by tooling
                    if !matches!(root_meta, ConfigRootMetadataKind::Complex) {
                        // Should make this a general typechecker act
                        // can_use_* or can use based enum for cfg root/memb
                        let core_msg = "cannot use options outside of `complex`";
                        let builder = SourceDiagnostic::builder(
                            //TODO: Member and root specific version maybe since this is getting pretty
                            //specific
                            ErrorCode::ConfigDeclErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            opt.name_span,
                            AnnotationKind::Primary,
                            None,
                        );
                        self.summary.push_diag(builder.build());
                        continue;
                    }

                    //TODO: Needs (opt, associated_scope, scope_type, env)
                    let sp_name_id = SpannedContainer::new(opt.name_id, opt.name_span);
                    ident_tracker.insert_or_store(sp_name_id);

                    // Is this supposed to be starting at last scope??
                    let expr_id = match self.register_expr(
                        &opt.expr,
                        RegisterExprContext::new(
                            None,
                            None,
                            None,
                            initial_scope,
                            ScopeLookupPattern::NoRestrictions,
                            scope_type,
                            env,
                            RegisterExprFlags::FLAG_DEFAULT,
                        ),
                    ) {
                        Ok(expr_id) => expr_id,
                        Err(preset_err) => {
                            preset_reporter::report_preset_return(
                                &self.compiler,
                                &mut self.summary,
                                preset_err,
                                env.region,
                                self.cfg,
                                self.interner,
                            );
                            continue;
                        }
                    };

                    let impl_memb_id = self.compiler.impl_membs.make_id();
                    let tagged = impl_memb_id.into_tagged::<OptionAssignmentRootTag>();
                    let opt = OptionAssignmentRoot::new(
                        parent_impl_id,
                        tagged,
                        opt.name_id,
                        opt.name_span,
                        expr_id,
                    );

                    self.compiler
                        .impl_membs
                        .push(ImplMemberKind::OptAssignmentRoot(opt));
                    memb_stmts.push(impl_memb_id);
                }
                //NOTE: There is no point where a root override would have access to a type
                //multi-assign. Could change but as of right now this is a guarantee.
                AstStmt::MultiAssignType(abs_multi) => {
                    let core_msg = if !matches!(root_meta, ConfigRootMetadataKind::Override) {
                        "cannot use `change` outside of `override`"
                    } else {
                        "no override context expects `change` at root"
                    };

                    let span = if let Some(first) = abs_multi.to_assign.get(0) {
                        let start = first.span.start;
                        let end = abs_multi.assign_to[abs_multi.assign_to.len() - 1].span.end;
                        SourceSpan::new(env.region.self_id, start, end)
                    } else {
                        let start = abs_multi.assign_to[0].span.start;
                        let end = abs_multi.assign_to[abs_multi.assign_to.len() - 1].span.end;
                        SourceSpan::new(env.region.self_id, start, end)
                    };

                    //TODO: Would like a help message with this specifying that namespaces are
                    //required to do something like this, or even the specific `types` on and use a
                    //preset error
                    let builder = SourceDiagnostic::builder(
                        //TODO: Member and root specific version maybe since this is getting pretty
                        //specific
                        ErrorCode::ConfigDeclErr.into(),
                        DiagnosticLevel::Error,
                        core_msg,
                        env.region.src_id,
                    )
                    .add_annotation(span, AnnotationKind::Primary, None);
                    self.summary.push_diag(builder.build());
                }
            }
        }

        for found in ident_tracker.found_dups.drain(..) {
            let preset_err = PresetErr::DuplicateIdents {
                sp_original: found.original,
                sp_dup: found.dup,
                classification: ChrnClassified::ConfigOption,
            };

            let builder = preset_reporter::create_diag_builder_preset(
                self.compiler,
                preset_err,
                env.region,
                self.cfg,
                self.interner,
            )
            .add_annotation(
                last_seg.span,
                AnnotationKind::Secondary,
                "found inside this config root".to_string().into(),
            );
            self.summary.push_diag(builder.build());
        }
        // Clearing for cfg members to use for their options
        ident_tracker.clear();

        // No other scope types can hold configs. If this is reached than this is an internal error.

        let Some(found_sym_id) = sym_id_opt else {
            return;
        };

        // To collect privacy and invalid root errors
        let mut reported = false;

        if !typechecker::check_cfg_root(&self.compiler, found_sym_id) {
            let classified = SymbolKind::to_classified(&self.compiler, found_sym_id);
            let core_msg = format!("cannot use type `{classified}` as a config root");

            let builder = SourceDiagnostic::builder(
                ErrorCode::ConfigDeclErr.into(),
                DiagnosticLevel::Error,
                core_msg,
                env.region.src_id,
            )
            .add_annotation(last_seg.span, AnnotationKind::Primary, None)
            .add_note("only user defined types and `override` namespaces are valid config roots");
            self.summary.push_diag(builder.build());
            reported = true;
        };

        let sym = &self.compiler.syms[found_sym_id];
        if sym.is_priv && !in_initial_scope {
            let span = source_span::merge_spans(sp_path_segs).expect(PROVEN_INVARIANT);
            let lookup_err = LookupError::PrivateSymbolAccess {
                sp_found_sym_id: SpannedContainer::new(found_sym_id, span),
            };
            preset_reporter::report_preset(
                self.compiler,
                &mut self.summary,
                lookup_err.into(),
                env.region,
                self.cfg,
                self.interner,
            );
        }

        if reported {
            return;
        }

        // This is getting suspicious
        //
        let root_ctx = match root_meta {
            ConfigRootMetadataKind::Complex => {
                // Was just typechecked so we know it's valid
                let ty_id = self
                    .compiler
                    .get_ty_id_from_sym_id(found_sym_id)
                    .expect(PROVEN_INVARIANT);
                // Types only
                let ctx = ConfigRootComplexContext::new(ty_id);
                ConfigRootContextKind::Complex(ctx)
            }
            ConfigRootMetadataKind::Override => {
                // Can only be a namespace currently
                let ctx = ConfigRootOverrideContext::new(found_sym_id);
                ConfigRootContextKind::Override(ctx)
            }
        };

        // Expected to be `ConfigMember`
        let mut cfg_members: Vec<TaggedId<ImplMemberId, ConfigMemberTag>> =
            Vec::with_capacity(abs_cfg_root.cfg_members.len());

        // Tracks where this current config was positionally so that it can perform a
        // set_len which will immediately ignore any other recursive call-site data
        let mut seen_cfg_len = 0;

        // Tracking duplicate identifiers for `AbstractConfig`
        let mut seen_cfg_idents: Vec<SpannedContainer<InternedIdUTF8>> =
            Vec::with_capacity(abs_cfg_root.cfg_members.len());

        //NOTE: Maybe should be tracked from SymbolId/MemberId instead
        //
        // Tracks invalid recursive usage
        //
        // If we have Parent {p: parent} and the config is "Parent { p {} }" this is a recursive
        // error because the outer parent already defined what the Parent type should have as set
        // properties, making it a recursive definition of something that was already defined
        // let mut cfg_dfs: Vec<(TypeId, SourceSpan)> = vec![(found_ty_id, sp_ty_expr.span)];

        // Best way for us to represent this root only accepts namespaces, or this root accepts
        // namespaces and members
        // This needs to carry over to how members are allowed to be looked up, but that depends on
        // if "override" is typed, which is covered.
        // This means that members need to carry how they want to be looked up.
        for abs_cfg_memb in &abs_cfg_root.cfg_members {
            let AbstractConfigKind::Member(sp_memb_name_id, meta_kind) = &abs_cfg_memb.kind else {
                unreachable!()
            };

            seen_cfg_idents.push(sp_memb_name_id.clone());
            seen_cfg_len += 1;

            //NOTE: Do we diverge into seperate methods here? We need a guarantee that the config
            //members have a type id, which may or may not be the case for complex.
            let cfg_memb_id = match meta_kind {
                AstConfigMemberMetadataKind::Complex(_) => {
                    // The typechecker enforces that a complex root has a type, and override cannot
                    // have `complex` members (only `complex` can have `override` members)
                    // so this should be impossible
                    let parent_ty_id = self
                        .compiler
                        .get_ty_id_from_sym_id(found_sym_id)
                        .expect("Override should not reach this");

                    // This member id is the member id that the member information in the specific config
                    // being looked at has access to.
                    //
                    // This is **NOT** used beyond being assigned as the parent origin for the `ConfigMember`
                    // that will be created inside the recursive resolution method.
                    let memb_id = match member_lookup::lookup_member(
                        self.compiler,
                        parent_ty_id,
                        sp_memb_name_id.inner,
                        MemberLookupPattern::NoRestrictions,
                    ) {
                        // Is split so Err path can be shared
                        MemberLookupResult::Found(memb_id) => memb_id,
                        lookup_res => {
                            // In case the lookup error points to an issue with the actual symbol we found
                            // rather than the member not existing or some non-terminal lookup error
                            //
                            // This is done because the validity of the symbol isn't checked before we
                            // actually lookup it's members
                            let mut should_break = false;

                            //FIX: This has odd phrasing and pointers
                            // If we get a variable, this is matched, but the error is more so, you
                            // cannot use a variable in config, rather than the member
                            // access itself
                            let src_diag = match lookup_res {
                                MemberLookupResult::ImpossibleTypeMemberAccess => {
                                    should_break = true;
                                    let decl_span = self
                                        .compiler
                                        .get_span_from_ty_id(parent_ty_id)
                                        .expect(ACCESSED_TYPE_SPAN_EXPECTED);

                                    //FIX:
                                    let found_type_name_id = self
                                        .compiler
                                        .get_name_id_from_ty_id(parent_ty_id)
                                        .expect("NOT DONE YET");
                                    let found_name =
                                        self.interner.extract_utf8_str(found_type_name_id);

                                    let preset_err =
                                        PresetErr::Lookup(LookupError::ImpossibleTypeMemberAccess(
                                            SpannedContainer::new(
                                                Type::to_classified(
                                                    &self.compiler.types,
                                                    parent_ty_id,
                                                ),
                                                decl_span,
                                            ),
                                        ));

                                    let start = sp_path_segs[0].span.start;
                                    let end = sp_path_segs[sp_path_segs.len() - 1].span.end;
                                    let path_span = SourceSpan::new(env.region.self_id, start, end);

                                    preset_reporter::create_diag_builder_preset(
                                        &self.compiler,
                                        preset_err,
                                        env.region,
                                        self.cfg,
                                        self.interner,
                                    )
                                        .add_annotation(
                                            path_span,
                                            AnnotationKind::Secondary,
                                            format!("`{found_name}` used here").into(),
                                        )
                                        .add_annotation(
                                            sp_memb_name_id.span,
                                            AnnotationKind::Secondary,
                                            "member searched for".to_string().into(),
                                        )
                                        .add_help(format!("if this was meant to reference a `front` defined variable, prefix with \"front {found_name}\""))
                                        .build()
                                }
                                MemberLookupResult::MemberNotFoundInType => {
                                    let decl_span = self
                                        .compiler
                                        .get_span_from_ty_id(parent_ty_id)
                                        .expect(ACCESSED_TYPE_SPAN_EXPECTED);
                                    let fmtted_ty =
                                        Type::to_classified(&self.compiler.types, parent_ty_id);

                                    let found_type_name_id = self
                                        .compiler
                                        .get_name_id_from_ty_id(parent_ty_id)
                                        .expect(USER_DEFINED_TYPE_EXPECTED);

                                    let start = sp_path_segs[0].span.start;
                                    let end = sp_path_segs[sp_path_segs.len() - 1].span.end;
                                    let path_span = SourceSpan::new(env.region.self_id, start, end);

                                    let preset_err =
                                        PresetErr::Lookup(LookupError::MemberNotFound {
                                            searched_ty_id: parent_ty_id,
                                            sp_searched_type_name_id: SpannedContainer::new(
                                                found_type_name_id,
                                                path_span,
                                            ),
                                            not_found_name_id: sp_memb_name_id.inner,
                                        });

                                    preset_reporter::create_diag_builder_preset(
                                        &self.compiler,
                                        preset_err,
                                        env.region,
                                        self.cfg,
                                        self.interner,
                                    )
                                    .add_annotation(
                                        decl_span,
                                        AnnotationKind::Secondary,
                                        format!("{} defined here", fmtted_ty).into(),
                                    )
                                    .add_annotation(
                                        sp_memb_name_id.span,
                                        AnnotationKind::Secondary,
                                        "searched for this member".to_string().into(),
                                    )
                                    .build()
                                }
                                // I don't know if this is possible anymore
                                MemberLookupResult::Unknown => {
                                    // let var = self.compiler.get_var(found_sym_id);
                                    // let name = self.interner.extract_utf8_str(var.name_id);

                                    // dbg!(&self.compiler.types[var.ty_id ]);
                                    todo!("RUST_BACKTRACE=1");
                                }
                                MemberLookupResult::InvalidAccess { .. }
                                | MemberLookupResult::Found(_) => unreachable!(),
                            };

                            self.summary.push_diag(src_diag);

                            if should_break {
                                break;
                            }

                            continue;
                        }
                    };

                    //NOTE: This is more like a root context, and member context. Should we make
                    //this or is that over-complication?
                    let memb_ctx = ConfigMemberComplexContext::new(memb_id);

                    //NOTE: Maybe use
                    // let current_cfg_memb_id =
                    //     self.compiler.impl_membs.make_id();
                    // self.compiler.impl_membs.push(ImplMemberKind::Unknown {
                    //     sp_name_id: sp_memb_name_id.clone(),
                    //     reserved_memb_id: current_cfg_memb_id,
                    // });

                    let id = self.resolve_cfg_member(
                        parent_impl_id,
                        // The type expr is derivative of path segments which may or may not be a valid type
                        // expr hence this is using last segment
                        last_seg.span,
                        &root_ctx,
                        &ConfigMemberContextKind::Complex(memb_ctx),
                        abs_cfg_memb,
                        &mut seen_cfg_idents,
                        // NOTE: Opt ident tracker
                        ident_tracker,
                        scope_type,
                        1,
                        env,
                    );
                    id.into_tagged::<ConfigMemberTag>()
                }
                // `override` applied to root
                AstConfigMemberMetadataKind::Override(_) => {
                    // Based off root, either get the namespace from the already existent intrinsic
                    // scope root.
                    // Or do the lookup inline

                    // Type checker already makes sure it's not a module namespace
                    //
                    // These are both made by deriving facts, but the safer decision is probably to
                    // use the root information directly.
                    let override_sym_id = match root_meta {
                        // Definitely need a different name for this. Override is FROM complex,
                        // BOTH are complex.
                        ConfigRootMetadataKind::Complex => {
                            match scopes_helpers::find_sym_id_intrinsic_ret_preset(
                                self.compiler,
                                access_info.associated_scope,
                                sp_memb_name_id.clone(),
                                scope_type,
                            ) {
                                Ok(out) => out.found_sym_id,
                                Err(preset_err) => {
                                    preset_reporter::report_preset(
                                        self.compiler,
                                        &mut self.summary,
                                        preset_err,
                                        env.region,
                                        self.cfg,
                                        self.interner,
                                    );
                                    continue;
                                }
                            }
                        }
                        // If it's an override root that means we semantically start from there
                        ConfigRootMetadataKind::Override => {
                            let root_scope = self.compiler.syms[found_sym_id]
                                .associated_scope
                                .expect(PROVEN_INVARIANT);
                            match scopes_helpers::find_sym_id_ret_preset(
                                self.compiler,
                                root_scope,
                                sp_memb_name_id.clone(),
                                scope_type,
                                ScopeLookupPattern::NamespaceOnly,
                                ScopeLookupPreferenceFlags::new_namespace(),
                            ) {
                                Ok(out) => out.found_sym_id,
                                Err(preset_err) => {
                                    preset_reporter::report_preset(
                                        self.compiler,
                                        &mut self.summary,
                                        preset_err,
                                        env.region,
                                        self.cfg,
                                        self.interner,
                                    );
                                    continue;
                                }
                            }
                        }
                    };
                    //TODO: Member id or sym id?

                    // This particular override context wants to alter the root symbol id so it is
                    // given `Some`
                    let linked = LinkedConfigOverrideMemberKind::Root(found_sym_id);
                    let memb_ctx = ConfigMemberOverrideContext::new(override_sym_id, linked);

                    let impl_memb_id = self.resolve_cfg_member(
                        parent_impl_id,
                        // The type expr is derivative of path segments which may or may not be a valid type
                        // expr hence this is using last segment
                        last_seg.span,
                        &root_ctx,
                        &ConfigMemberContextKind::Override(memb_ctx),
                        abs_cfg_memb,
                        // sp_path_segs,
                        // &mut cfg_dfs,
                        &mut seen_cfg_idents,
                        // NOTE: Opt ident tracker
                        ident_tracker,
                        scope_type,
                        1,
                        env,
                    );
                    impl_memb_id.into_tagged::<ConfigMemberTag>()
                }
            };

            cfg_members.push(cfg_memb_id);
            seen_cfg_idents.truncate(seen_cfg_len);
        }

        //NOTE: Maybe it's worth using function-specific trait-bounded concepts to where it CAN
        // generically examine it's defined name id where it simply reports back the duplicate found
        // and the caller still reports it since spans and messages vary.
        for (i, current_cfg) in seen_cfg_idents.iter().enumerate() {
            // Since this root cfg's made `seen_cfg_vec` it does not need any deeper checks
            if let Some((_, original_cfg)) = seen_cfg_idents
                .iter()
                .enumerate()
                // If the other index was declared after the current index and they have the same identifier
                //
                // Since this iteration specifically checks if the current was declared after the
                // last and the iteration terminates upon the first match, this correctly points at
                // the original field for all duplicates.
                .find(|(other_i, cfg)| *other_i < i && current_cfg.inner == cfg.inner)
            {
                let dup_name = self.interner.extract_utf8_str(current_cfg.inner);

                let orig_span = original_cfg.span;
                let current_cfg_span = current_cfg.span;

                let core_msg = format!("more than one config member has identifier `{dup_name}`");

                // Must have > 0 paths to be picked up as a segment of any kind
                let sp_path_span = source_span::merge_spans(&sp_path_segs).expect(PROVEN_INVARIANT);

                // Maybe give `None` here..
                let src_diag = SourceDiagnostic::builder(
                    ErrorCode::ConfigDeclErr.into(),
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                )
                .add_annotation(
                    sp_path_span,
                    AnnotationKind::Secondary,
                    "found inside this config root".to_string().into(),
                )
                .add_annotation(
                    orig_span,
                    AnnotationKind::Secondary,
                    format!("original usage of `{dup_name}` here").into(),
                )
                .add_annotation(current_cfg_span, AnnotationKind::Primary, None)
                .build();

                self.summary.push_diag(src_diag);
            }
        }

        let cfg_root = self.compiler.get_cfg_root_mut(parent_impl_id);

        debug_assert!(matches!(cfg_root.linked_sym_id, None));
        debug_assert_eq!(cfg_root.stmts.len(), 0);
        debug_assert_eq!(cfg_root.common.cfg_membs.len(), 0);
        debug_assert!(matches!(
            cfg_root.common.lookup_pat,
            ScopeLookupPattern::NamespaceOnly
                | ScopeLookupPattern::OnlyFront
                | ScopeLookupPattern::OnlyNest
        ));

        cfg_root.linked_sym_id = Some(found_sym_id);
        cfg_root.stmts = memb_stmts;
        cfg_root.common.cfg_membs = cfg_members;
    }

    /// Method that recursively resolves `ConfigMember` and `OptionAssignmentMember`
    ///
    /// This has no failure case because unknown fields have a diagnostic given to them then they're
    /// ignored, meaning there is no real discernment.
    fn resolve_cfg_member<'env>(
        &mut self,
        root_impl_id: TaggedId<ImplId, ConfigRootTag>,
        root_span: SourceSpan,
        cfg_root_ctx: &ConfigRootContextKind,
        parent_cfg_memb_ctx: &ConfigMemberContextKind,
        // parent_cfg_memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
        parent_abs_cfg: &'env AbstractConfig,
        // NOTE: Recursive errors no longer exist at the moment because override can only access known
        // configs like "types" inside of "RUST { types {} }".
        //
        // `complex` can only go two nesting levels so recursion isn't an issue there besides the
        // parent symbol which should be accounted for since it no longer innately is with this
        // being removed.
        // For tracking invalid recursive usage
        // cfg_dfs: &mut Vec<(TypeId, SourceSpan)>,
        //TEST: For identifier tracking right now. Trying out something questionable.
        seen_cfg_idents: &mut Vec<SpannedContainer<InternedIdUTF8>>,
        // Carried over and reset through cfg member recursive resolution to track duplicate
        // identifiers.
        seen_opt_idents: &mut DuplicateTracker<SpannedContainer<InternedIdUTF8>>,
        scope_type: ScopeType,
        depth: u8,
        env: &ResolverEnv,
    ) -> ImplMemberId {
        let AbstractConfigKind::Member(sp_parent_name_id, parent_ast_meta_kind) =
            &parent_abs_cfg.kind
        else {
            unreachable!()
        };

        // Does this have to be reserved?
        //
        // Reserving spot since this is a recursive function
        let current_cfg_memb_id = self.compiler.impl_membs.make_id();
        self.compiler.impl_membs.push(ImplMemberKind::Unknown {
            sp_name_id: sp_parent_name_id.clone(),
            reserved_memb_id: current_cfg_memb_id,
        });

        //TODO: MAKE THIS, UM, NOT THIS. LOOKS BAD.
        // THIS IS PROBABLY NOT GOING TO BE THAT BAD SINCE OVERRIDE WOULD HAVE AN ENTIRELY
        // DIFFERENT PROCESS FOR HOW IT CONSUMES DATA. I AM SCARED.
        // Don't be scared.

        //NOTE: How do we account for override?
        // Override doens't exist yet, but maybe, override has it's own specific method of
        // resolution, which makes the check make sense because it ONLY fails if it wasn't delegated
        // override, since override wouldn't account for depth.

        let associated_scope = AssociatedScopeKind::Module(env.current_mod);

        let mut impl_membs: Vec<ImplMemberId> = Vec::with_capacity(parent_abs_cfg.ast_stmts.len());
        // Expected to be `ConfigMember`
        let mut cfg_members: Vec<TaggedId<ImplMemberId, ConfigMemberTag>> =
            Vec::with_capacity(parent_abs_cfg.cfg_members.len());

        // Whether or not the parent config has a type doesn't matter for options since they only
        // apply to the current config, so this is fine.
        // &parent_abs_cfg.ast_stmts
        for ast_stmt in &parent_abs_cfg.ast_stmts {
            match ast_stmt {
                AstStmt::OptAssignment(abs_opt) => {
                    // This ONLY checks for if the member id exists so that if anything were added
                    // in the future it would already encode a semantic like if a `MemberId` exists,
                    // rather than just the context.
                    // Currently `override` is the only wrong case so msg stays targeted.
                    let Some(parent_memb_id) = parent_cfg_memb_ctx.memb_id() else {
                        debug_assert!(matches!(
                            parent_cfg_memb_ctx,
                            ConfigMemberContextKind::Override(_)
                        ));

                        // May be more specific
                        let core_msg = "cannot declare options in `override` context";
                        let builder = SourceDiagnostic::builder(
                            ErrorCode::ConfigDeclErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            abs_opt.name_span,
                            AnnotationKind::Primary,
                            None,
                        );
                        self.summary.push_diag(builder.build());
                        continue;
                    };

                    let sp_name_id = SpannedContainer::new(abs_opt.name_id, abs_opt.name_span);
                    seen_opt_idents.insert_or_store(sp_name_id);

                    let expr_id = match self.register_expr(
                        &abs_opt.expr,
                        RegisterExprContext::new(
                            None,
                            Some(parent_memb_id),
                            None,
                            associated_scope,
                            // This purposeful setting is done on purpose.
                            ScopeLookupPattern::NoRestrictions,
                            scope_type,
                            env,
                            RegisterExprFlags::FLAG_DEFAULT,
                        ),
                    ) {
                        Ok(expr_id) => expr_id,
                        Err(preset_err) => {
                            preset_reporter::report_preset_return(
                                &self.compiler,
                                &mut self.summary,
                                preset_err,
                                env.region,
                                self.cfg,
                                self.interner,
                            );

                            continue;
                        }
                    };

                    // Really seems like this should have a direct tie to the exact member of symbol
                    // it's affecting.
                    let self_impl_memb_id = self.compiler.impl_membs.make_id();
                    // Should this maybe not be it's own id member holder?
                    let opt = OptionAssignmentMember::new(
                        //TODO:
                        // todo!(),
                        parent_memb_id,
                        self_impl_memb_id.into_tagged::<OptionAssignmentMemberTag>(),
                        abs_opt.name_id,
                        abs_opt.name_span,
                        expr_id,
                    );

                    self.compiler
                        .impl_membs
                        .push(ImplMemberKind::OptAssignmentMember(opt));
                    impl_membs.push(self_impl_memb_id);
                }
                AstStmt::MultiAssignType(abs_multi) => {
                    // Checks for override later so type errors are still emitted

                    let mut to_assign = Vec::with_capacity(abs_multi.to_assign.len());
                    for sp_ty_expr in &abs_multi.to_assign {
                        let ty_id = match resolution_helpers::resolve_type_expr_ret_preset(
                            self.compiler,
                            associated_scope,
                            sp_ty_expr,
                            scope_type,
                            ScopeLookupPattern::NoRestrictions,
                            self.interner,
                            env,
                        ) {
                            Ok(id) => id,
                            Err(preset_err) => {
                                preset_reporter::report_preset(
                                    self.compiler,
                                    &mut self.summary,
                                    preset_err,
                                    env.region,
                                    self.cfg,
                                    self.interner,
                                );
                                continue;
                            }
                        };

                        // May never accept more than built-in since that may be over-complicating
                        // for little benefit.
                        //
                        // WARN: This removed the invalid built-in so later stages don't have to
                        // worry about filtering wrong data. But not sure if that's best especially
                        // in regards to the LSP.
                        if !typechecker::is_expected_ty(
                            self.compiler,
                            ExpectedKindType::AnyBuiltin,
                            ty_id,
                        ) {
                            let preset_err = PresetErr::TypeMismatch {
                                expected_kind: ExpectedKindType::AnyBuiltin,
                                sp_found_ty_id: SpannedContainer::new(ty_id, sp_ty_expr.span),
                            };
                            preset_reporter::report_preset(
                                self.compiler,
                                &mut self.summary,
                                preset_err,
                                env.region,
                                self.cfg,
                                self.interner,
                            );
                            continue;
                        }

                        to_assign.push(ty_id);
                    }

                    //NOTE: Slightly inconvenient that the type is inferred but there is no variable
                    //showing what type was inferred. But at the same time it's just inferring the
                    //config member/root using it, which you'd know.
                    //
                    // `change` is applied to `self` if empty
                    if to_assign.is_empty() {
                        let mut should_warn = true;

                        if let ConfigMemberContextKind::Override(ov_ctx) = parent_cfg_memb_ctx {
                            match ov_ctx.linked_kind {
                                LinkedConfigOverrideMemberKind::Global => (),
                                LinkedConfigOverrideMemberKind::Root(sym_id) => {
                                    if let Some(ty_id) = self.compiler.get_ty_id_from_sym_id(sym_id)
                                    {
                                        should_warn = false;
                                        to_assign.push(ty_id);
                                    }
                                }
                                //NOTE: Maybe the member can be preserved meaningfully here but just
                                //skips. (Also should point to location showing that it has no type?)
                                LinkedConfigOverrideMemberKind::Member(memb_id) => {
                                    if let Some(ty_id) =
                                        self.compiler.get_ty_id_from_memb_id(memb_id)
                                    {
                                        should_warn = false;
                                        to_assign.push(ty_id);
                                    };
                                }
                            }
                        }

                        if should_warn {
                            let core_msg = "Assigns nothing";
                            let start = abs_multi.assign_to[0].span.start;
                            let end = abs_multi.assign_to[abs_multi.assign_to.len() - 1].span.end;
                            let span = SourceSpan::new(env.region.self_id, start, end);

                            let builder = SourceDiagnostic::builder(
                                None,
                                DiagnosticLevel::Warn,
                                core_msg,
                                env.region.src_id,
                            )
                            .add_annotation(
                                span,
                                AnnotationKind::Secondary,
                                None,
                            );
                            self.summary.push_diag(builder.build());
                        }
                    }

                    // Namespace specifically needs to swap so that it can detect intrinsic
                    // namespaces for whatever the current override is
                    //
                    // Given: "
                    // JAVA { types { i32 = java::int } }
                    // "
                    // Assuming we are currently inside `types`, that means we have access to the `java` namespace
                    // compiler intrinsic. This intrinsic has extern java type representations,
                    // which are ONLY routed to inside the `to` portion of the multi assign.
                    let initial_scope = if let Some(sym_id) = parent_cfg_memb_ctx.sym_id() {
                        // This IS confusing but this is just to avoid assumptions that override
                        // WILL be the only `override` user
                        debug_assert!(
                            matches!(parent_cfg_memb_ctx, ConfigMemberContextKind::Override(_),),
                            "Address me"
                        );

                        // TODO: Would probably be best as a preset error so that it could call out, given
                        // something like "types { types {}}" that it should remove some form of
                        // nesting or at least nest differently in some form, depending on how `override`
                        // is iterated upon.
                        if let Some(sc) = self.compiler.syms[sym_id].associated_scope {
                            sc
                        } else {
                            // Override scopes are compiler generated. This is not a possible state.
                            unreachable!("Nothing reaches me yet")
                        }
                    } else {
                        // Catches non-override
                        let core_msg = "cannot use `change` outside of `override`";

                        let start = abs_multi.to_assign[0].span.start;
                        let end = abs_multi.assign_to[abs_multi.assign_to.len() - 1].span.end;
                        let span = SourceSpan::new(env.region.self_id, start, end);

                        let builder = SourceDiagnostic::builder(
                            //TODO: Member and root specific version maybe since this is getting pretty
                            //specific
                            ErrorCode::ConfigDeclErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            env.region.src_id,
                        )
                        .add_annotation(
                            span,
                            AnnotationKind::Primary,
                            None,
                        );
                        self.summary.push_diag(builder.build());
                        continue;
                    };

                    let extern_type_sym_id =
                        match scopes_helpers::find_sym_id_with_static_ret_preset(
                            self.compiler,
                            initial_scope,
                            &abs_multi.assign_to,
                            scope_type,
                            StaticAccessOption::Val,
                            ScopeLookupPreferenceFlags::new_namespace(),
                            self.interner,
                            env,
                        ) {
                            Ok(out) => out.found_sym_id,
                            Err(preset_err) => {
                                preset_reporter::report_preset(
                                    self.compiler,
                                    &mut self.summary,
                                    preset_err,
                                    env.region,
                                    self.cfg,
                                    self.interner,
                                );
                                continue;
                            }
                        };

                    // May mark it as an unknown type on purpose upon failure instead
                    // of discarding
                    if !typechecker::is_expected_sym(
                        &self.compiler,
                        SymbolKindFlat::ExternType,
                        extern_type_sym_id,
                    ) {
                        let start = abs_multi.assign_to[0].span.start;
                        let end = abs_multi.assign_to[abs_multi.assign_to.len() - 1].span.end;
                        let span = SourceSpan::new(env.region.self_id, start, end);

                        let preset_err = PresetErr::SymbolMismatch {
                            expected_kind: SymbolKindFlat::ExternType,
                            sp_found_sym_id: SpannedContainer::new(extern_type_sym_id, span),
                        };
                        preset_reporter::report_preset(
                            self.compiler,
                            &mut self.summary,
                            preset_err,
                            env.region,
                            self.cfg,
                            self.interner,
                        );
                        continue;
                    };

                    let extern_tag = extern_type_sym_id.into_tagged::<ExternTypeTag>();

                    let impl_memb_id = self.compiler.impl_membs.make_id();
                    let self_tag = impl_memb_id.into_tagged::<MultiTypeAssignmentTag>();
                    let multi_assign = MultiTypeAssignment::new(self_tag, to_assign, extern_tag);
                    self.compiler
                        .impl_membs
                        .push(ImplMemberKind::MultiTypeAssignment(multi_assign));

                    impl_membs.push(impl_memb_id);
                }
            }
        }

        for found in seen_opt_idents.found_dups.drain(..) {
            let preset_err = PresetErr::DuplicateIdents {
                sp_original: found.original,
                sp_dup: found.dup,
                classification: ChrnClassified::ConfigOption,
            };

            let builder = preset_reporter::create_diag_builder_preset(
                self.compiler,
                preset_err,
                env.region,
                self.cfg,
                self.interner,
            )
            .add_annotation(
                sp_parent_name_id.span,
                AnnotationKind::Secondary,
                "found inside this config member".to_string().into(),
            );
            self.summary.push_diag(builder.build());
        }

        // Clearing for cfg members to use for their options
        seen_opt_idents.clear();

        // len() to truncate from `seen_cfg_member`
        let mut seen_cfg_len = seen_cfg_idents.len();
        // So that it knows where to start slicing up to len
        let seen_cfg_start = seen_cfg_len;

        //TODO: This accounts for config member context, but it does NOT account for config root &&
        //config member context together.
        //Maybe it may not have to if we go for an idea similar to the above opt checks where it
        //only cares about if a member id exists, rather than if the parent cfg is from complex.
        //
        // TODO: This maybe should be based off of the member's config member kind, rather than the
        // parent.
        let meta = match parent_cfg_memb_ctx {
            ConfigMemberContextKind::Complex(ctx) => {
                // Override inside complex doesn't actually care if there's a type inside the parent
                // or not, but override has no use-case if the parent doesn't have a type because it
                // can't apply to anything, so the control flow is staying the same. If this were
                // ever made false, would probably just check each time iff `complex`. Not much of a difference.
                let parent_ty_id_opt = self.compiler.get_ty_id_from_memb_id(ctx.memb_id);
                for abs_cfg_memb in &parent_abs_cfg.cfg_members {
                    let AbstractConfigKind::Member(sp_memb_name_id, memb_ast_meta_kind) =
                        &abs_cfg_memb.kind
                    else {
                        unreachable!()
                    };

                    seen_cfg_len += 1;
                    seen_cfg_idents.push(sp_memb_name_id.clone());
                    //This. Looks. BAD.
                    //Will fix when the code works.

                    //TODO: We want to do the same thing we do at the root version. So, we now
                    //switch root to override, and route through overrides.
                    //Is this the point where we add `current_root`
                    let inner_memb_ctx = match memb_ast_meta_kind {
                        AstConfigMemberMetadataKind::Complex(_) => {
                            let memb_ctx = if let Some(parent_ty_id) = parent_ty_id_opt {
                                // -- DEPTH HANDLING START --
                                // If the scope is complex, it's not override (which is an exception for deeper
                                // nesting in complex), and depth + 1 is 2 then err.
                                //
                                // This is handled in this specific context on purpose. If this were handled AFTER
                                // recursively going deeper instead of + 1, it would lose spanning information for
                                // the actual useful context to point at, and implementing history is likely not
                                // worth it to report one error.

                                // If the CURRENT config member, is NOT using override semantics, account for
                                // nesting depth.
                                //TODO: Maybe make this a method
                                if depth + 1 == crate::CFG_MAX_COMPLEX_NEST_LEVEL {
                                    // Is this confusing?
                                    // Maybe from the perspective of ownership this could make more sense?
                                    let core_msg = "nesting level of 2 is too deep for a `complex` scope config";

                                    let builder = SourceDiagnostic::builder(
                                        ErrorCode::ConfigDeclErr.into(),
                                        DiagnosticLevel::Error,
                                        core_msg,
                                        env.region.src_id,
                                    )
                                    // Pointing first nesting point
                                    .add_annotation(
                                        sp_parent_name_id.span,
                                        AnnotationKind::Secondary,
                                        "one level nesting".to_string().into(),
                                    )
                                    // Pointing to root
                                    .add_annotation(
                                        root_span,
                                        AnnotationKind::Secondary,
                                        "root".to_string().into(),
                                    )
                                    // Pointing second nesting point
                                    .add_annotation(
                                        sp_memb_name_id.span,
                                        AnnotationKind::Primary,
                                        "two level nesting is too deep".to_string().into(),
                                    )
                                    // Is this ok to add?
                                    // It's hard to tell what information to add since we have the type name and
                                    // could point out just making a different top level config for it but - !{}}}
                                    // Ok maybe that should happen
                                    .add_help("prefer defining another config root instead");
                                    self.summary.push_diag(builder.build());

                                    // Breaks instead of returning so that the present information about the current
                                    // member can still be returned.
                                    break;
                                }
                                // -- DEPTH HANDLING END --

                                let memb_id = match member_lookup::lookup_member(
                                    self.compiler,
                                    parent_ty_id,
                                    sp_memb_name_id.inner,
                                    MemberLookupPattern::NoRestrictions,
                                ) {
                                    // These are split so that the theoretical ok and err paths are able to reduce
                                    // boilerplate where needed
                                    MemberLookupResult::Found(id) => id,
                                    lookup_res => {
                                        // For if something like an impossible member access is attempted, where it
                                        // would duplicate diagnostics if there are more `ConfigMember`s associated
                                        // with the current config member.
                                        let mut should_break = false;

                                        let parent_memb_fmtted_ty =
                                            Type::to_classified(&self.compiler.types, parent_ty_id);

                                        //WARN: COMPLEX SPAN ROUTING FOR ALL OF THESE SO COULD NEED ALTERING
                                        let src_diag = match lookup_res {
                                            MemberLookupResult::ImpossibleTypeMemberAccess => {
                                                should_break = true;

                                                // NOTE: These cannot be defined earlier because not all lookups have
                                                // the same guarantees
                                                //
                                                let parent_memb_span = self
                                                    .compiler
                                                    .get_span_from_memb_id(ctx.memb_id);

                                                let preset_err = PresetErr::Lookup(
                                                    LookupError::ImpossibleTypeMemberAccess(
                                                        SpannedContainer::new(
                                                            Type::to_classified(
                                                                &self.compiler.types,
                                                                parent_ty_id,
                                                            ),
                                                            parent_memb_span,
                                                        ),
                                                    ),
                                                );

                                                preset_reporter::create_diag_builder_preset(
                                                    &self.compiler,
                                                    preset_err,
                                                    env.region,
                                                    self.cfg,
                                                    self.interner,
                                                )
                                                .add_annotation(
                                                    sp_parent_name_id.span,
                                                    AnnotationKind::Secondary,
                                                    format!("is type `{parent_memb_fmtted_ty}`")
                                                        .into(),
                                                )
                                                .add_annotation(
                                                    sp_memb_name_id.span,
                                                    AnnotationKind::Secondary,
                                                    "impossible member access".to_string().into(),
                                                )
                                                //TODO:
                                                .build()
                                            }
                                            MemberLookupResult::MemberNotFoundInType => {
                                                //WARN: I BELIEVE this is fine because for this lookup result to be reached,
                                                // that would mean the type found CAN hold members, but it just didn't
                                                // have the identifier specified, which means it must be a symbol of
                                                // some kind. There are not built-in types for enums or
                                                // structs, which means all member holders are user-defined,
                                                // as of right now.

                                                // Start of type declaration info
                                                let ty_sym_id = self
                                                    .compiler
                                                    .get_sym_id_from_ty_id(parent_ty_id)
                                                    .expect(USER_DEFINED_TYPE_EXPECTED);

                                                // May change depending on if structural types are compiler built-in to
                                                // where they don't have an innate attached span anymore.
                                                let ty_name_id =
                                                    self.compiler.syms[ty_sym_id].name_id;
                                                let ty_span = self
                                                    .compiler
                                                    .get_span_from_ty_id(parent_ty_id)
                                                    .expect(USER_DEFINED_TYPE_EXPECTED);
                                                // End of type declaration info

                                                let preset_err = PresetErr::Lookup(
                                                    LookupError::MemberNotFound {
                                                        searched_ty_id: parent_ty_id,
                                                        sp_searched_type_name_id:
                                                            SpannedContainer::new(
                                                                ty_name_id,
                                                                sp_parent_name_id.span,
                                                            ),
                                                        not_found_name_id: sp_memb_name_id.inner,
                                                    },
                                                );

                                                preset_reporter::create_diag_builder_preset(
                                                    &self.compiler,
                                                    preset_err,
                                                    env.region,
                                                    self.cfg,
                                                    self.interner,
                                                )
                                                .add_annotation(
                                                    ty_span,
                                                    AnnotationKind::Secondary,
                                                    format!(
                                                        "{} defined here",
                                                        parent_memb_fmtted_ty
                                                    )
                                                    .into(),
                                                )
                                                .add_annotation(
                                                    sp_memb_name_id.span,
                                                    AnnotationKind::Secondary,
                                                    "searched for this member".to_string().into(),
                                                )
                                                .build()
                                            }
                                            MemberLookupResult::Unknown => {
                                                // NOTE: Skipped because this will emit
                                                // low value errors. If the member parent is
                                                // unknown, and some random config member like "l" was typed, that would
                                                // make this emit `Type is not known` when "l" is just a random identifier.
                                                continue;
                                            }
                                            MemberLookupResult::InvalidAccess { .. }
                                            | MemberLookupResult::Found(_) => unreachable!(),
                                        };

                                        self.summary.push_diag(src_diag);

                                        if should_break {
                                            break;
                                        }
                                        continue;
                                    }
                                };
                                ConfigMemberComplexContext::new(memb_id)
                            } else {
                                // Branch of no type being present within the parent config member.

                                // If this is the case, that means inner config members aren't allowed because a config
                                // member is directly tied to the type's members, but if the type literally doesn't
                                // exist then it cannot have members.
                                // Only possible error for a complex semantic section. Members without types can
                                // only use options.
                                if let Some(first) = parent_abs_cfg.cfg_members.first() {
                                    let AbstractConfigKind::Member(sp_memb_name_id, _) =
                                        &first.kind
                                    else {
                                        unreachable!()
                                    };

                                    let core_msg = "cannot define config members for a type that has no members";
                                    let builder = SourceDiagnostic::builder(
                                        ErrorCode::ConfigDeclErr.into(),
                                        DiagnosticLevel::Error,
                                        core_msg,
                                        env.region.src_id,
                                    )
                                    .add_annotation(
                                        sp_parent_name_id.span,
                                        AnnotationKind::Primary,
                                        "has no members".to_string().into(),
                                    )
                                    // Also Into<String>?
                                    .add_annotation(
                                        sp_memb_name_id.span,
                                        AnnotationKind::Secondary,
                                        "can't exist".to_string().into(),
                                    );
                                    self.summary.push_diag(builder.build());
                                    continue;
                                }
                                // Is valid because a config member, that can't hold members, not
                                // having members, means that no impossible action was taken.
                                ConfigMemberComplexContext::new(ctx.memb_id)
                            };

                            ConfigMemberContextKind::Complex(memb_ctx)
                        }
                        //TODO: Recycle
                        AstConfigMemberMetadataKind::Override(_) => {
                            // This is specifically a complex scope embedding an override context so
                            // we always need to search for the intrinsic.
                            let override_sym_id =
                                match scopes_helpers::find_sym_id_intrinsic_ret_preset(
                                    self.compiler,
                                    associated_scope,
                                    sp_memb_name_id.clone(),
                                    scope_type,
                                ) {
                                    Ok(out) => out.found_sym_id,
                                    Err(preset_err) => {
                                        preset_reporter::report_preset(
                                            self.compiler,
                                            &mut self.summary,
                                            preset_err,
                                            env.region,
                                            self.cfg,
                                            self.interner,
                                        );
                                        continue;
                                    }
                                };

                            let linked = LinkedConfigOverrideMemberKind::Member(ctx.memb_id);
                            let memb_ctx =
                                ConfigMemberOverrideContext::new(override_sym_id, linked);
                            ConfigMemberContextKind::Override(memb_ctx)
                        }
                    };

                    let cfg_memb_id = self.resolve_cfg_member(
                        root_impl_id,
                        root_span,
                        cfg_root_ctx,
                        &inner_memb_ctx,
                        abs_cfg_memb,
                        // cfg_dfs,
                        seen_cfg_idents,
                        seen_opt_idents,
                        scope_type,
                        depth + 1,
                        env,
                    );

                    cfg_members.push(cfg_memb_id.into_tagged::<ConfigMemberTag>());

                    // If any cfg was added during the recursive descent, this truncates so that the vector
                    // can be re-used where it left off.
                    seen_cfg_idents.truncate(seen_cfg_len);
                }
                let complex_meta = ConfigMemberComplexMetadata::new(ctx.memb_id, parent_ty_id_opt);
                ConfigMemberMetadataKind::Complex(complex_meta)
            }
            //NOTE: We don't really do anything with override namespaces themselves. We just want
            //the extern types they store.
            //
            //This is also the only location where override actually has it's config members
            //iterated through, other than the root.
            ConfigMemberContextKind::Override(ctx) => {
                let parent_override_sym = &self.compiler.syms[ctx.override_sym_id];
                // If the parent didn't have a scope it would have errored earlier
                let Some(ns) = parent_override_sym.associated_scope else {
                    unreachable!();
                };

                for abs_cfg_memb in &parent_abs_cfg.cfg_members {
                    let AbstractConfigKind::Member(sp_memb_name_id, memb_ast_meta_kind) =
                        &abs_cfg_memb.kind
                    else {
                        unreachable!()
                    };

                    let override_sym_id = match scopes_helpers::find_sym_id_ret_preset(
                        self.compiler,
                        ns,
                        sp_memb_name_id.clone(),
                        scope_type,
                        ScopeLookupPattern::NamespaceOnly,
                        ScopeLookupPreferenceFlags::new_namespace(),
                    ) {
                        Ok(out) => out.found_sym_id,
                        Err(preset_err) => {
                            preset_reporter::report_preset(
                                self.compiler,
                                &mut self.summary,
                                preset_err,
                                env.region,
                                self.cfg,
                                self.interner,
                            );
                            continue;
                        }
                    };

                    // No new information except the current override environment is needed.
                    let memb_ctx =
                        ConfigMemberOverrideContext::new(override_sym_id, ctx.linked_kind);

                    let cfg_memb_id = self.resolve_cfg_member(
                        root_impl_id,
                        root_span,
                        cfg_root_ctx,
                        &ConfigMemberContextKind::Override(memb_ctx),
                        abs_cfg_memb,
                        seen_cfg_idents,
                        seen_opt_idents,
                        scope_type,
                        depth + 1,
                        env,
                    );
                    impl_membs.push(cfg_memb_id);

                    debug_assert!(
                        matches!(memb_ast_meta_kind, AstConfigMemberMetadataKind::Override(_)),
                        "Override should have set all future cfg membs to override in parser"
                    );
                }

                //WARN: Not sure about if this is the right value to give yet
                let override_meta = ConfigMemberOverrideMetadata::new(ctx.linked_kind);
                ConfigMemberMetadataKind::Override(override_meta)
            }
        };

        // Explicit declaration of slice range for duplicate naming to check for
        //
        // Start is the only variable that needs to be tracked here since the len being truncated
        // inherently sets end
        let seen_cfg_slice = &seen_cfg_idents[seen_cfg_start..];

        if let DuplicateIdentResult::Duplicate {
            sp_original,
            sp_dup,
        } = checker_helpers::check_duplicate_ident(seen_cfg_slice)
        {
            let preset_err = PresetErr::DuplicateIdents {
                sp_original,
                sp_dup,
                classification: ChrnClassified::ConfigRoot,
            };

            let builder = preset_reporter::create_diag_builder_preset(
                self.compiler,
                preset_err,
                env.region,
                self.cfg,
                self.interner,
            )
            .add_annotation(
                root_span,
                AnnotationKind::Secondary,
                "found inside this config root".to_string().into(),
            );
            self.summary.push_diag(builder.build());
        };

        // Final step of assigning the actual config member

        let common = ConfigMemberCommon::new(
            sp_parent_name_id.inner,
            sp_parent_name_id.span,
            current_cfg_memb_id.into_tagged::<ConfigMemberTag>(),
        );
        //TODO: Should...do something
        //Like what??
        let cfg_member = ConfigMember::new(
            common,
            meta,
            parent_abs_cfg.lookup_pat,
            impl_membs,
            cfg_members,
        );

        self.compiler.impl_membs[current_cfg_memb_id] = ImplMemberKind::ConfigMember(cfg_member);

        // Always returns a `ConfigMember` no matter how broken since diagnostics are already pushed
        current_cfg_memb_id
    }

    /// Attempts to resolve any `PendingExpr` in the given `PendingSymbol`
    ///
    /// resolved_sym_id: Symbol that wasn't able to be resolved, but now may have new information that can
    /// be given to `pendind_sym`.
    /// pending_sym: `PendingSymbol` metadata of `resolved_sym_id`
    /// res_env: Current environment
    fn try_resolve_pending(
        mut pending_env: PendingEnv,
        resolved_sym_id: SymbolId,
        pending_sym: &mut PendingSymbol,
        res_env: &ResolverEnv,
        // Eyes
        // No actually why did this say eyes?
        // I feel close to why this said eyes. Still thinking.
        // I've got nothing I think I'm just going to delete it, we lost.
    ) -> Result<bool, ()> {
        // Tells the caller if the given pending symbol is fully resolved to where it can be
        // removed as a pending symbol
        let mut can_remove = false;
        // (Idx insinde `pending_sym`, Corresponding Expr)
        let mut queue: Vec<(usize, ExprId)> =
            Vec::with_capacity(pending_sym.pending_exprs.len() / 3);

        for (i, pending_expr) in pending_sym.pending_exprs.iter().enumerate() {
            match &pending_expr.kind {
                PendingExprKind::Parent(parent_base) => {
                    // Error being treated the same as a resolved expression since it can't be mutated
                    // further
                    //
                    // If fully resolved or err (impossible to solve) skip
                    if matches!(
                        parent_base.state,
                        ParentState::Notified {
                            has_resolved_ty: true,
                            has_const_val: true
                        } | ParentState::Error
                    ) {
                        continue;
                    }
                }
                PendingExprKind::Standing(state) => {
                    // Standing version of same check
                    if matches!(
                        state,
                        StandingExprState::Resolved {
                            has_resolved_ty: true,
                            has_const_val: true
                        } | StandingExprState::Error
                    ) {
                        continue;
                    }
                }
            }

            //WARN: Changed to store the tuple BEFORE the queue iteration since if an earlier part
            //of the resolution where to ever be skipped, the indexing into the queue would be wrong
            //because enumerate() over the queue may be smaller and misaligned with `pending_exprs`
            queue.push((i, pending_expr.pending_id));
        }

        // In the example:
        //
        // ```
        // let y = x + 2
        // let x = 2
        // ```
        //
        // root_expr = x
        // So, it needs to go x -> x + 2 -> None
        //

        // Needs to resolve first root
        for (i, root_id) in queue.iter().copied() {
            // Still need to repair root expr
            let root_expr = &mut pending_env.compiler.exprs[root_id];
            match pending_env.compiler.syms[resolved_sym_id].kind {
                SymbolKind::Variable(var_id) => {
                    let var = &pending_env.compiler.vars[var_id];
                    let VariableState::ValueInfo(val_info_id) = var.state else {
                        continue;
                    };

                    if pending_sym.has_resolved_ty {
                        let val_info = &pending_env.compiler.val_infos[val_info_id];
                        let other_ty_id = val_info.ty_id;

                        // Avoid creating a self-referential `Deferred` type when the pending
                        // reference expression shares the same type slot as the symbol it depends on
                        //
                        // Could be a real issue that this needs to do this in the first place, but
                        // it's fine for now
                        if root_expr.ty_id != other_ty_id {
                            pending_env.compiler.types[root_expr.ty_id].ty =
                                Type::Deferred(other_ty_id);
                        }

                        let inner_val_info =
                            &mut pending_env.compiler.val_infos[root_expr.val_info_id];
                        if inner_val_info.ty_id != other_ty_id {
                            pending_env.compiler.types[inner_val_info.ty_id].ty =
                                Type::Deferred(other_ty_id);
                        }
                    }

                    if pending_sym.has_const_val {
                        let val_info = &pending_env.compiler.val_infos[val_info_id];
                        // Copies id to same value, avoiding deep clones.
                        let const_val_id_opt = val_info.const_val_id;

                        let inner_val_info =
                            &mut pending_env.compiler.val_infos[root_expr.val_info_id];
                        inner_val_info.const_val_id = const_val_id_opt;
                    }
                }
                // - NOT SURE WHAT THIS WAS RELATED TO -
                // NOTE: Since expressions are initialized as `ReservedTypeSlot`, if there is say,
                // a cyclic dependency error, the error will exist and emit later, but this
                // technically still exists and needs to be ignored. Not currently aware of any
                // direct issues with this. Maybe an Error tag on a pending expression could help?
                // - NOT SURE WHAT THIS WAS RELATED TO -
                //
                // These are unreachable because their symbols are never delayed in resolution.
                // Only expressions have a complex instantiation process.
                SymbolKind::ExternType(_) | SymbolKind::Type(_) | SymbolKind::Namespace => {
                    unreachable!("Not possible")
                }
            }

            if let Some(user) = root_expr.user {
                // NOTE: This has yet to have had a bug in a long time even with the tests
                // surrounding it, which test particular types of dependency chains that put more pressure
                // on the more subject to error parts like the children notifying parents.
                let src_id = pending_sym.pending_exprs[i].src_id;
                match Self::traverse_expr(&mut pending_env, res_env, user, src_id) {
                    Ok((has_resolved_ty, has_const_val)) => {
                        let pending_expr = &mut pending_sym.pending_exprs[i];

                        match &mut pending_expr.kind {
                            PendingExprKind::Parent(parent_base) => {
                                let has_new_info = match parent_base.state {
                                    ParentState::Unresolved => true,
                                    // Only value matters here since being resolved previous means there at
                                    // least is a resolved type present.
                                    ParentState::Resolved {
                                        has_resolved_ty: _,
                                        has_const_val: old_val,
                                    }
                                    | ParentState::Notified {
                                        has_resolved_ty: _,
                                        has_const_val: old_val,
                                    } => {
                                        // If we found a const and the value wasn't const previously
                                        // then this is a new const and returns true for new info.
                                        has_const_val && !old_val
                                    }
                                    ParentState::Error => false,
                                };

                                // NOTE: Can't remember why resolved type is checked
                                if has_new_info && has_resolved_ty {
                                    // Setting as resolved so main loop knows to update the parent
                                    parent_base.state = ParentState::Resolved {
                                        has_resolved_ty,
                                        has_const_val,
                                    };
                                }
                            }
                            PendingExprKind::Standing(state) => {
                                let has_new_info = match &state {
                                    StandingExprState::Unresolved => true,
                                    StandingExprState::Resolved {
                                        has_resolved_ty: _,
                                        has_const_val: old_val,
                                        // If we found a const and the value wasn't const previously
                                        // then this is a new const and returns true for new info.
                                    } => has_const_val && !old_val,
                                    StandingExprState::Error => false,
                                };

                                //WARN: Missing?
                                if has_new_info {
                                    // Setting as resolved so it can be removed if needed during
                                    // initial queue check
                                    *state = StandingExprState::Resolved {
                                        has_resolved_ty,
                                        has_const_val,
                                    };
                                }
                            }
                        };
                    }
                    Err(preset_err) => {
                        // Extracting module of origin from the pending expression by using the symbol
                        // attached to the expression upon it's creation
                        // TODO: Maybe mark the parent as error?

                        preset_reporter::report_preset_return(
                            &pending_env.compiler,
                            pending_env.summary,
                            preset_err,
                            res_env.region,
                            pending_env.cfg,
                            pending_env.interner,
                        );
                    }
                };
            } else {
                // If the root has no users, then that means its, let y = x where there is nothing else
                // that needs resolution since the root is always a single variable.

                // Also sending signal that the parent of this is resolved since it's a root.

                let pending_expr = &mut pending_sym.pending_exprs[i];
                let has_resolved_ty = pending_sym.has_resolved_ty;
                let has_const_val = pending_sym.has_const_val;

                match &mut pending_expr.kind {
                    PendingExprKind::Parent(parent_base) => {
                        let has_new_info = match parent_base.state {
                            ParentState::Unresolved => true,
                            // Only value matters here since being resolved previous means there at
                            // least is a resolved type present.
                            ParentState::Resolved {
                                has_resolved_ty: _,
                                has_const_val: old_val,
                            }
                            | ParentState::Notified {
                                has_resolved_ty: _,
                                has_const_val: old_val,
                            } => {
                                // If we found a const and the value wasn't const previously
                                // then this is a new const and returns true for new info.
                                has_const_val && !old_val
                            }
                            ParentState::Error => false,
                        };

                        // NOTE: Can't remember why resolved type is checked
                        if has_new_info && has_resolved_ty {
                            // Setting as resolved so main loop knows to update the parent
                            parent_base.state = ParentState::Resolved {
                                has_resolved_ty,
                                has_const_val,
                            };
                        }
                    }
                    PendingExprKind::Standing(state) => {
                        let has_new_info = match state {
                            StandingExprState::Unresolved => true,
                            StandingExprState::Resolved {
                                has_resolved_ty: _,
                                has_const_val: old_val,
                                // If we found a const and the value wasn't const previously
                                // then this is a new const and returns true for new info.
                            } => has_const_val && !*old_val,
                            StandingExprState::Error => false,
                        };

                        if has_new_info {
                            // Setting as resolved so it can be removed if needed during
                            // initial queue check
                            *state = StandingExprState::Resolved {
                                has_resolved_ty,
                                has_const_val,
                            };
                        }
                    }
                };
                break;
            }
        }

        // All being skipped means further resolution is not possible
        if queue.is_empty() {
            can_remove = true;
        }

        Ok(can_remove)
    }

    // Follows general pattern of: expr.type = new_ty_id, get expr's val_info, val_info.ty_id =
    // new_ty_id, val_info.const_val = new_const_val_id.
    /// A version of `register_expr`
    ///
    /// Returns an `Ok(true)` upon fully resolving a tree of expressions.
    /// Returns an `Ok(false)` if the resolution failed because a value was unknown.
    /// Returns `Err` upon user errors.
    ///
    /// Method to recursively mutate tree of unresolved expression
    /// This works as root -> user -> user -> ... -> None
    fn traverse_expr(
        pending_env: &mut PendingEnv,
        res_env: &ResolverEnv,
        current_expr_id: ExprId,
        src_id: SourceId,
    ) -> Result<(bool, bool), PresetErrReturn> {
        let expr = &pending_env.compiler.exprs[current_expr_id];

        let mut has_resolved_ty = !pending_env.compiler.check_unknown(expr.ty_id);
        let mut has_const_val = expr.const_val_id(pending_env.compiler).is_some();

        // But doesn't the queue disallow expressions that are resolved fully anyways? Wouldn't
        // this only need a const value check? Maybe.

        //TODO: Should use the booleans to prevent costly traversal operations
        match &pending_env.compiler.exprs[current_expr_id].expr_hir {
            ExprHir::Unary { op, operand } => {
                let Some((new_ty_id, const_val_id)) =
                    Self::resolve_unary(pending_env.compiler, pending_env.cfg, *op, *operand)?
                else {
                    return Ok((false, false));
                };
                has_resolved_ty = true;
                has_const_val = const_val_id.is_some();

                // Should this be deferred or new?
                //
                // Mutating expression's type so that the symbol using this expr reflects the new
                // information
                let expr = &mut pending_env.compiler.exprs[current_expr_id];
                pending_env.compiler.types[expr.ty_id].ty = Type::Deferred(new_ty_id);

                // Mutating inner value so that the symbol using this value reflects the new
                let inner_val = &mut pending_env.compiler.val_infos[expr.val_info_id];
                pending_env.compiler.types[inner_val.ty_id].ty = Type::Deferred(new_ty_id);
                inner_val.const_val_id = const_val_id;
            }
            ExprHir::BinaryExpr { lhs, op, rhs } => {
                let BinaryResolution::Resolved(new_ty_id, const_val_id) = Self::resolve_binary(
                    pending_env.compiler,
                    pending_env.cfg,
                    pending_env.interner,
                    *op,
                    *lhs,
                    *rhs,
                )?
                else {
                    return Ok((false, false));
                };
                has_resolved_ty = true;
                has_const_val = const_val_id.is_some();

                let expr = &mut pending_env.compiler.exprs[current_expr_id];
                expr.ty_id = new_ty_id;

                let inner_val_info = &mut pending_env.compiler.val_infos[expr.val_info_id];
                inner_val_info.ty_id = new_ty_id;
                inner_val_info.const_val_id = const_val_id;
            }
            ExprHir::Call { .. } => {
                if !has_const_val {
                    let needs_const_eval = NeedsConstEval::new(current_expr_id, src_id);
                    let (res, state) = Self::resolve_call(
                        pending_env.compiler,
                        pending_env.cfg,
                        pending_env.interner,
                        res_env,
                        current_expr_id,
                    )
                    //TODO: Fix the envs then uunnunremove this
                    .inspect_err(|_| {
                        pending_env.needs_const_eval.remove(&needs_const_eval);
                    })?;

                    // Needs or else it won't report if it's not resolved in time
                    Self::handle_needs_const_eval_state(
                        pending_env.needs_const_eval,
                        state,
                        needs_const_eval,
                    );

                    if let ResolveCallSuccess::Info(ty_id, val_id_opt) = res {
                        has_resolved_ty = true;
                        let call_expr = &mut pending_env.compiler.exprs[current_expr_id];
                        call_expr.ty_id = ty_id;
                        let val_info = &mut pending_env.compiler.val_infos[call_expr.val_info_id];
                        val_info.ty_id = ty_id;

                        if let Some(val_id) = val_id_opt {
                            has_const_val = true;
                            val_info.const_val_id = Some(val_id);
                        }
                    }
                }
            }
            ExprHir::Tuple(_) => {
                (has_resolved_ty, has_const_val) =
                    Self::refresh_tuple(pending_env.compiler, current_expr_id);
            }
            ExprHir::Array(expr_ids) => {
                let array_len = expr_ids.len();

                let mut ty_id_opt: Option<TypeId> = None;
                let mut found_const_vals = 0;

                //NOTE: Can't use check_unknown on the array because arrays having a type or not
                //does not have anything to do with if it has all const values. Maybe cache this
                //elsewhere? Probably.

                // If unknown then try to find an element that has a type inferred
                for expr_id in expr_ids {
                    let expr = &pending_env.compiler.exprs[*expr_id];

                    // Check every known element against the first known element's full type.
                    if !pending_env.compiler.check_unknown(expr.ty_id) && ty_id_opt.is_none() {
                        ty_id_opt = Some(expr.ty_id);
                    }

                    if let Some(current_ty_id) = ty_id_opt
                        && !pending_env.compiler.check_unknown(expr.ty_id)
                    {
                        //NOTE: Should this only report if the array get's all const?
                        //
                        // Checking for type mismatch like "[2, 'c']"
                        //TODO: Just as the tuple, maybe try to catch the last typecheck because hwo
                        //knows how deep these are going (I do)
                        if !typechecker::is_same_ty(
                            &pending_env.compiler.types,
                            current_ty_id,
                            expr.ty_id,
                        ) {
                            let expected_kind = Type::to_kind(pending_env.compiler, current_ty_id);
                            return Err(PresetErr::TypeMismatch {
                                expected_kind: expected_kind.into(),
                                sp_found_ty_id: SpannedContainer::new(
                                    expr.ty_id,
                                    expr.meta.expect_user().span,
                                ),
                            }
                            .into());
                        }
                    }

                    if expr.const_val_id(pending_env.compiler).is_some() {
                        found_const_vals += 1;
                    }
                }

                if !has_const_val && found_const_vals == array_len {
                    has_const_val = true;

                    let mut val_info_ids: Vec<ValueInfoId> = Vec::with_capacity(expr_ids.len());
                    for expr_id in expr_ids {
                        let val_info_id = pending_env.compiler.exprs[*expr_id].val_info_id;
                        val_info_ids.push(val_info_id);
                    }

                    let array_expr = &mut pending_env.compiler.exprs[current_expr_id];
                    let array_val = &mut pending_env.compiler.val_infos[array_expr.val_info_id];
                    let list_val_id = pending_env.compiler.vals.push(Value::List(val_info_ids));
                    array_val.const_val_id = Some(list_val_id);
                }

                if !has_resolved_ty {
                    if let Some(inner_ty_id) = ty_id_opt {
                        let array = &mut pending_env.compiler.exprs[current_expr_id];
                        // Preserve the slot referenced by enclosing arrays and pending users.
                        pending_env.compiler.types[array.ty_id] = TypeInfo::new(
                            Type::BuiltinTypeInfo(BuiltinTypeInfo::new(BuiltinType::List(
                                inner_ty_id,
                            ))),
                            //TODO: Maybe current module id but this doesn't really matter right now
                            pending_env.compiler.intrinsic_registry.core_mod_id,
                        );
                        pending_env.compiler.val_infos[array.val_info_id].ty_id = array.ty_id;
                        has_resolved_ty = true;
                    }
                }
            }
            ExprHir::Var(_) => {
                // The root before traversal MUST be a singular expr that has a SymbolId inside of
                // it, which means anything further up the tree cannot reach that singular symbol
                // point again.
                unreachable!()
            }
            ExprHir::LiteralVal(val_info_id) => {
                // The root before traversal MUST be a singular expr that has a SymbolId inside of
                // it, which means anything further up the tree cannot reach that singular symbol
                // point again.
                unreachable!();
                // This snippet is kept because the semantics encoded in this are very important for
                // if a change is needed later
                // let val_info = &compiler.val_infos[*val_info_id];
                //
                // let new_ty_id = val_info.ty_id;
                // let const_val_opt = val_info.const_val.clone();
                //
                // has_resolved_ty = compiler.check_unknown(new_ty_id);
                // has_const_val = const_val_opt.is_some();
                //
                // let expr = &mut compiler.exprs[current_expr_id];
                // // Mutating the type address so that it is now deferred to it's real type
                // compiler.types[expr.ty_id].ty = Type::Deferred(new_ty_id);
                //
                // let inner_val = &mut compiler.val_infos[expr.val_info_id];
                // compiler.types[inner_val.ty_id].ty = Type::Deferred(new_ty_id);
                //
                // inner_val.ty_id = new_ty_id;
                // inner_val.const_val = const_val_opt;
            }
            ExprHir::Index { base, idx, .. } => {
                if !has_const_val {
                    let Some((ty_id, const_val_id)) = Self::resolve_index(
                        pending_env.compiler,
                        pending_env.interner,
                        *base,
                        *idx,
                    )?
                    else {
                        return Ok((false, false));
                    };

                    let expr = &pending_env.compiler.exprs[current_expr_id];
                    if !has_resolved_ty {
                        // Preserve the type slot already referenced by pending users.
                        pending_env.compiler.types[expr.ty_id].ty = Type::Deferred(ty_id);
                        has_resolved_ty = true;
                    }
                    pending_env.compiler.val_infos[expr.val_info_id].const_val_id = const_val_id;
                    has_const_val = const_val_id.is_some();
                }
            }
            // Does not and should not use the dependency tracker
            ExprHir::Self_ => unreachable!(),
        }

        // Traversing up tree
        let expr = &pending_env.compiler.exprs[current_expr_id];
        //WARN: Seems to be working
        if let Some(user) = expr.user {
            return Self::traverse_expr(pending_env, res_env, user, src_id);
        }

        Ok((has_resolved_ty, has_const_val))
    }

    /// For updating a tuple during registration and while resolving pending elements.
    /// Returns `(has_resolved_ty, has_const_val)`
    fn refresh_tuple(compiler: &mut ChrnCompiler, expr_id: ExprId) -> (bool, bool) {
        let tup_expr = &compiler.exprs[expr_id];
        let ExprHir::Tuple(elems) = &tup_expr.expr_hir else {
            unreachable!();
        };
        let tup_ty_id = tup_expr.ty_id;
        let tup_val_info_id = tup_expr.val_info_id;
        let mut has_resolved_ty = !compiler.check_unknown(tup_ty_id);
        let mut has_const_val = tup_expr.const_val_id(compiler).is_some();

        if has_resolved_ty && has_const_val {
            return (true, true);
        }
        //TODO: Maybe we can cache somewhere later since this check is pretty SCARY depending on size.
        if has_resolved_ty {
            let Type::BuiltinTypeInfo(BuiltinTypeInfo {
                ty: BuiltinType::Tuple(ty_ids),
                ..
            }) = &mut compiler.types[tup_ty_id].ty
            else {
                unreachable!();
            };

            //TODO: We need to MAYBE think of a healthier way of making this not required.
            // Just using `Deferred` on everything sounds like a bad decision. Closest solution now
            // is to just flatten depending on the deferred level maybe? The main issue is that we
            // could see `Deferred(Deferred(Deferred(...)))` and so on take affect egregiously.

            // Even though the type is resolved this is needed because if one of the type ids
            // assigned changed because perhaps they were inferred before, this would need to be
            // updated as well.
            //
            // Test "tuple_expr_preserves_order_and_resolves_forward_elements" shows this issue if
            // this branch were removed.
            for (ty_id, &elem_id) in ty_ids.iter_mut().zip(elems) {
                *ty_id = compiler.exprs[elem_id].ty_id;
            }
        } else if elems.iter().all(|&elem_id| {
            let elem = &compiler.exprs[elem_id];
            !compiler.check_unknown(elem.ty_id)
        }) {
            // Every elements type was found to be known
            let mut ty_ids = Vec::with_capacity(elems.len());
            for &elem_id in elems {
                ty_ids.push(compiler.exprs[elem_id].ty_id);
            }
            let info = BuiltinTypeInfo::new(BuiltinType::Tuple(ty_ids));

            compiler.types[tup_ty_id] = TypeInfo::new(
                Type::BuiltinTypeInfo(info),
                compiler.intrinsic_registry.core_mod_id,
            );
            has_resolved_ty = true;
        }

        // Every elements value is const
        if !has_const_val
            && elems.iter().all(|&elem_id| {
                let elem = &compiler.exprs[elem_id];
                elem.const_val_id(compiler).is_some()
            })
        {
            let mut val_info_ids = Vec::with_capacity(elems.len());
            for &elem_id in elems {
                val_info_ids.push(compiler.exprs[elem_id].val_info_id);
            }
            let val_id = compiler.vals.push(Value::Tuple(val_info_ids));
            compiler.val_infos[tup_val_info_id].const_val_id = Some(val_id);
            has_const_val = true;
        }

        (has_resolved_ty, has_const_val)
    }

    /// `Ok(None)` means a type is still pending.
    /// A `None` for `Option<ValueId>` means the type is known but there is no const value
    fn resolve_index(
        compiler: &mut ChrnCompiler,
        interner: &Intern,
        base: ExprId,
        idx: ExprId,
    ) -> Result<Option<(TypeId, Option<ValueId>)>, PresetErr> {
        let base_resolved_expr = &compiler.exprs[base];
        let idx_resolved_expr = &compiler.exprs[idx];
        let mut initial_base_ty_id = base_resolved_expr.ty_id;
        let mut initial_idx_ty_id = idx_resolved_expr.ty_id;

        let base_ty_id = walk_ty_id_deferred!(compiler.types, initial_base_ty_id);
        let idx_ty_id = walk_ty_id_deferred!(compiler.types, initial_idx_ty_id);

        // Since pending index operations can call `resolve_index` we check here
        if compiler.check_unknown(base_ty_id.inner) || compiler.check_unknown(idx_ty_id.inner) {
            return Ok(None);
        }

        let base_ty = &compiler.types[base_ty_id.inner].ty;
        let idx_ty = &compiler.types[idx_ty_id.inner].ty;

        let base_inner_ty_id = match base_ty {
            Type::BuiltinTypeInfo(BuiltinTypeInfo {
                ty: BuiltinType::List(inner_ty_id),
                ..
            }) => *inner_ty_id,
            Type::BuiltinTypeInfo(BuiltinTypeInfo {
                ty: BuiltinType::Str,
                ..
            }) => compiler_consts::CORE_CHAR,
            _ => {
                let span = match base_resolved_expr.expr_hir {
                    ExprHir::Index { bracket_span, .. } => bracket_span,
                    _ => base_resolved_expr.meta.expect_user().span,
                };
                let found = SpannedContainer::new(base_resolved_expr.ty_id, span);
                return Err(IndexError::InvalidBase(found).into());
            }
        };

        if !matches!(idx_ty, Type::BuiltinTypeInfo(info) if info.ty.kind().is_int()) {
            let found = SpannedContainer::new(
                idx_resolved_expr.ty_id,
                idx_resolved_expr.meta.expect_user().span,
            );
            return Err(IndexError::NonInteger(found).into());
        }

        // A `List` may still have elements of an unknown type.
        if compiler.check_unknown(base_inner_ty_id) {
            return Ok(None);
        }

        // Returning what was found so far in the case of it being new info
        let Some(idx_val_id) = idx_resolved_expr.const_val_id(compiler) else {
            return Ok(Some((base_inner_ty_id, None)));
        };

        let Value::ArbitraryInt(val) = &compiler.vals[idx_val_id] else {
            unreachable!("Already checked `is_int()`");
        };

        let sp_idx_val_id =
            SpannedContainer::new(idx_val_id, idx_resolved_expr.meta.expect_user().span);
        let base_val_info = &compiler.val_infos[base_resolved_expr.val_info_id];

        let idx_usize_opt = match val {
            ArbitraryIntKind::I64(val) => usize::try_from(*val).ok(),
            ArbitraryIntKind::U64(val) => usize::try_from(*val).ok(),
            ArbitraryIntKind::BigInt(val) => usize::try_from(val).ok(),
        };

        let Some(idx_usize) = idx_usize_opt else {
            return Err(IndexError::InvalidIndex(sp_idx_val_id).into());
        };

        let Some(base_val_id) = base_val_info.const_val_id else {
            let base_hir = &compiler.exprs[base_val_info.expr_id].expr_hir;
            if let ExprHir::Array(elems) = base_hir {
                if idx_usize >= elems.len() {
                    let base_span = base_resolved_expr.meta.expect_user().span;
                    return Err(IndexError::OutOfBounds {
                        sp_idx_val_id,
                        base_span,
                        len: elems.len(),
                    }
                    .into());
                }
            }
            return Ok(Some((base_inner_ty_id, None)));
        };

        // Handles strings outside since they can share control flow
        let string = match &compiler.vals[base_val_id] {
            Value::List(elems) => {
                let val_info_id_opt = elems.get(idx_usize);
                let val_info_id = val_info_id_opt.ok_or(IndexError::OutOfBounds {
                    sp_idx_val_id,
                    base_span: base_resolved_expr.meta.expect_user().span,
                    len: elems.len(),
                })?;
                let val_id = compiler.val_infos[*val_info_id].const_val_id;
                return Ok(Some((base_inner_ty_id, val_id)));
            }
            Value::InternedStr(id) => interner.extract_utf8_str(*id),
            // Unused
            Value::RuntimeStr(s) => s,
            _ => unreachable!("Type does not align with value (have fun)"),
        };

        // Since `len()` goes off bytes held, this needs to get the actual `char` count.
        let val_opt = string.chars().nth(idx_usize);
        let Some(val) = val_opt else {
            let base_span = base_resolved_expr.meta.expect_user().span;
            return Err(IndexError::OutOfBounds {
                sp_idx_val_id,
                base_span,
                len: string.chars().count(),
            }
            .into());
        };
        let val_id = compiler.vals.push(Value::Char(val));
        Ok(Some((base_inner_ty_id, Some(val_id))))
    }

    /// On `Ok`, Creates a HIR expression type and returns the `ExprId` which is either going to be
    /// fully resolved, or marked as pending to be resolved later if possible.
    fn register_expr(
        &mut self,
        spanned_expr: &SpannedContainer<AstExpr>,
        ctx: RegisterExprContext<'_>,
    ) -> Result<ExprId, PresetErrReturn> {
        let lookup_pref = ScopeLookupPreferenceFlags::new(Some(
            ScopeLookupPreferenceFlags::TYPE
                | ScopeLookupPreferenceFlags::VARIABLE
                | ScopeLookupPreferenceFlags::NAMESPACE,
        ));
        match &spanned_expr.inner {
            AstExpr::Var(name_id) => {
                let in_initial_scope = ctx.initial_associated_scope == ctx.current_associated_scope;
                // Shouldn't a local scope ONLY be searched iff initial scope != current scope?
                // Otherwise it means we see `main::x` inside of a local scope and still conclude
                // local::x should be searched first. Also might remove this since might entirely
                // remove aliases for macros.
                if let Some(scope_id) = ctx.local_scope_id
                    && in_initial_scope
                {
                    //TODO:
                    if let Some(local_sym_id) =
                        scopes::find_sym_id_local(self.compiler, scope_id, *name_id)
                    {
                        // Stores it like this because local symbols can only be parameters, and
                        // parameters are inferred in type, so they are basically just variables
                        // that have their own process of being resolved

                        // Not sure if this should be a known index or not yet depending on what
                        // the constraint type becomes
                        let expr_id = self.compiler.exprs.make_id();
                        let expr = match self.compiler.syms[local_sym_id].kind {
                            SymbolKind::Variable(var_id) => {
                                let var = &self.compiler.vars[var_id];
                                let expr_hir = ExprHir::Var(local_sym_id);

                                let VariableState::ValueInfo(val_info_id) = var.state else {
                                    unreachable!("Not possible right now")
                                };

                                let ty_id = self.compiler.val_infos[val_info_id].ty_id;

                                ResolvedExpr::new(
                                    ty_id,
                                    expr_hir,
                                    val_info_id,
                                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(
                                        spanned_expr.span,
                                    )),
                                    Vec::new(),
                                )
                            }
                            // Local scopes can't reach these right now
                            SymbolKind::Type(ty_id) => todo!(),
                            SymbolKind::Namespace => todo!(),
                            SymbolKind::ExternType(_) => todo!(),
                        };

                        self.compiler.exprs.push(expr);

                        return Ok(expr_id);
                    }
                }

                // Searching if the given identifier is within the current environment
                if let Some(SymbolLookupOutput { found_sym_id, .. }) = scopes::find_sym_id(
                    self.compiler,
                    ctx.current_associated_scope,
                    *name_id,
                    ctx.scope_type,
                    //TODO: Probably not.
                    // Should this be no restrictions?
                    ctx.lookup_pat,
                    lookup_pref,
                ) {
                    //WARN: Constant iteration upon seeing any symbol instead of a single check
                    //elsewhere
                    // Code duplication reduction
                    //
                    // If
                    if let Some(parent_sym_id) = ctx.parent_sym_id_opt {
                        self.check_cycle(parent_sym_id, found_sym_id, ctx.env)?;
                    }

                    let sym = &self.compiler.syms[found_sym_id];

                    if sym.is_priv && !in_initial_scope {
                        let sp_found_sym_id =
                            SpannedContainer::new(found_sym_id, spanned_expr.span);
                        let lookup_err = LookupError::PrivateSymbolAccess { sp_found_sym_id };
                        return Err(PresetErr::Lookup(lookup_err).into());
                    }

                    let expr_id = self.compiler.exprs.make_id();

                    // I don't think this is needed since types are already known
                    let resolved_expr = match sym.kind {
                        //WARN: Should this be the same?
                        SymbolKind::Type(ty_id) => {
                            // Not sure what to do with this yet
                            // This would make types expressions, which wasn't true before
                            let ty_info = &self.compiler.types[ty_id];
                            //TODO: Alias is being looked up and seen as a type, not a
                            //function-like entity
                            match &ty_info.ty {
                                Type::Func(_) | Type::Alias(_) => {
                                    let val_info_id = self.compiler.val_infos.make_id();
                                    let val_info = ValueInfo::new(ty_id, expr_id, None);
                                    self.compiler.val_infos.push(val_info);

                                    let expr_hir = ExprHir::Var(found_sym_id);

                                    ResolvedExpr::new(
                                        ty_id,
                                        expr_hir,
                                        val_info_id,
                                        ResolvedExprMetadata::User(UserResolvedExprMetadata::new(
                                            spanned_expr.span,
                                        )),
                                        Vec::new(),
                                    )
                                }
                                Type::Boundaries(_)
                                | Type::BuiltinTypeInfo(_)
                                | Type::Struct(_)
                                | Type::Enum(_)
                                | Type::TypeDef(_)
                                | Type::Unknown => {
                                    let core_msg =
                                        "cannot have a type within expressions".to_string();

                                    let src_diag = SourceDiagnostic::builder(
                                        None,
                                        DiagnosticLevel::Error,
                                        core_msg,
                                        ctx.env.region.src_id,
                                    )
                                    .add_annotation(
                                        spanned_expr.span,
                                        AnnotationKind::Primary,
                                        None,
                                    );

                                    return Err(PresetErr::General(src_diag).into());
                                }
                                Type::Deferred(_) => unreachable!(
                                    "A deferred type is an internal concept. Not user selected."
                                ),
                            }
                        }
                        SymbolKind::Variable(var_id) => {
                            let var = &self.compiler.vars[var_id];

                            match var.state {
                                // A type and possibly const val is attached to the variable found
                                VariableState::ValueInfo(val_info_id) => {
                                    let val_info = &self.compiler.val_infos[val_info_id];

                                    // The type or const value of the variable is unknown meaning it still needs
                                    // to await
                                    //WARN: Will this cause duplication?
                                    if self.compiler.check_unknown(val_info.ty_id)
                                        || val_info.const_val_id.is_none()
                                    {
                                        let pending_kind = if let Some(id) = ctx.parent_sym_id_opt {
                                            let parent_base =
                                                ParentStateBase::new(id, ParentState::Unresolved);
                                            PendingExprKind::Parent(parent_base)
                                        } else {
                                            PendingExprKind::Standing(StandingExprState::Unresolved)
                                        };

                                        let pending_expr = PendingExpr::new(
                                            expr_id,
                                            ctx.env.region.src_id,
                                            pending_kind,
                                        );
                                        self.ty_ctx.store_pending_expr(found_sym_id, pending_expr);
                                    }

                                    let expr_hir = ExprHir::Var(found_sym_id);

                                    ResolvedExpr::new(
                                        val_info.ty_id,
                                        expr_hir,
                                        val_info_id,
                                        ResolvedExprMetadata::User(UserResolvedExprMetadata::new(
                                            spanned_expr.span,
                                        )),
                                        Vec::new(),
                                    )
                                }
                                VariableState::ReservedTypeSlot(reserved_ty_id) => {
                                    let expr_id = self.compiler.exprs.make_id();
                                    let expr_hir = ExprHir::Var(found_sym_id);

                                    let pending_kind = if let Some(id) = ctx.parent_sym_id_opt {
                                        let parent_base =
                                            ParentStateBase::new(id, ParentState::Unresolved);
                                        PendingExprKind::Parent(parent_base)
                                    } else {
                                        PendingExprKind::Standing(StandingExprState::Unresolved)
                                    };

                                    let pending_expr = PendingExpr::new(
                                        expr_id,
                                        ctx.env.region.src_id,
                                        pending_kind,
                                    );

                                    //NOTE: ONLY THIS POINT SHOULD STORE THE SYMBOL. This is how the
                                    //connection is made so that, y = x + 2, goes from x -> x + 2 -> None
                                    //after x is resolved.
                                    self.ty_ctx.store_pending_expr(found_sym_id, pending_expr);
                                    // Will possibly call for others to be resolved here, or do it from the
                                    // var resolution method itself

                                    // Creates value id that has an unknown type, no constant value, and an
                                    // unresolved expression.
                                    let val_info_id = self.compiler.val_infos.make_id();
                                    let val_info = ValueInfo::new(reserved_ty_id, expr_id, None);

                                    self.compiler.val_infos.push(val_info);

                                    ResolvedExpr::new(
                                        reserved_ty_id,
                                        expr_hir,
                                        val_info_id,
                                        ResolvedExprMetadata::User(UserResolvedExprMetadata::new(
                                            spanned_expr.span,
                                        )),
                                        Vec::new(),
                                    )
                                }
                            }
                        }
                        SymbolKind::Namespace => {
                            let err_mod_name = self.interner.extract_utf8_str(*name_id);
                            // TODO: Should send help, which should be done after re-doing how
                            // errors are rendered
                            let core_msg = format!(
                                "`{err_mod_name}` is a namspace which cannot be assigned as an expression"
                            );

                            let src_diag = SourceDiagnostic::builder(
                                None,
                                DiagnosticLevel::Error,
                                core_msg,
                                ctx.env.region.src_id,
                            )
                            .add_annotation(
                                spanned_expr.span,
                                AnnotationKind::Primary,
                                None,
                            );

                            return Err(PresetErr::General(src_diag).into());
                        }
                        // NOTE: Symbols can't resolve to an extern type, it's
                        // something built-in to.
                        SymbolKind::ExternType(_) => unreachable!(),
                    };

                    self.compiler.exprs.push(resolved_expr);

                    Ok(expr_id)
                } else {
                    let ident = self.interner.extract_utf8_str(*name_id);

                    let module = &self.compiler.mods[ctx.env.current_mod];
                    let mod_name = self.interner.extract_utf8_str(module.name_id);

                    let and_local = if ctx.local_scope_id.is_some() {
                        " and local scopes"
                    } else {
                        ""
                    };

                    let core_msg = format!("`{ident}` not found in module `{mod_name}`{and_local}");

                    let src_diag = SourceDiagnostic::builder(
                        ErrorCode::ScopeErr.into(),
                        DiagnosticLevel::Error,
                        core_msg,
                        ctx.env.region.src_id,
                    )
                    .add_annotation(
                        spanned_expr.span,
                        AnnotationKind::Primary,
                        None,
                    );

                    Err(PresetErr::General(src_diag).into())
                }
            }
            AstExpr::Integer(name_id, notation) => {
                // Getting what it's spot would be when it's expression and value parts are
                // pushed
                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();

                // Creating it's default type to the literal value of integer, as well as it's
                // expression of just being a singular value type
                let expr_hir = ExprHir::LiteralVal(val_info_id);

                let s = self.interner.extract_utf8_str(*name_id);
                let max_bits = self.cfg.max_numeric_bits() as u64;
                let kind = match ArbitraryIntKind::from_str_with_limit(s, *notation, max_bits) {
                    Ok(kind) => kind,
                    Err(err) => match err {
                        NumericIntParseError::LimitExceeded => {
                            return Err(PresetErr::NumericLimitExceeded {
                                spans: NumericLimitSpans::Unary(spanned_expr.span),
                                max_bits: self.cfg.max_numeric_bits(),
                            }
                            .into());
                        }
                        NumericIntParseError::Invalid => {
                            return Err(PresetErr::NumericParseError {
                                sp_num: SpannedContainer::new(*name_id, spanned_expr.span),
                                classified_ty: ChrnClassified::Integer,
                            }
                            .into());
                        }
                    },
                };

                // Type can be directly retrieved from literal
                let ty_id = kind.ty_id();

                // Creating the actual value portion of the expression
                let val = Value::ArbitraryInt(kind);

                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    Vec::new(),
                );

                let const_val_id = self.compiler.vals.push(val);
                let val_info = ValueInfo::new(ty_id, expr_id, Some(const_val_id));

                self.compiler.val_infos.push(val_info);
                self.compiler.exprs.push(resolved_expr);

                Ok(expr_id)
            }
            AstExpr::Float(name_id, _) => {
                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();

                let expr_hir = ExprHir::LiteralVal(val_info_id);

                let s = self.interner.extract_utf8_str(*name_id);
                let max_bits = self.cfg.max_numeric_bits() as u64;
                let kind = match ArbitraryFloatKind::from_str_with_limit(s, max_bits) {
                    Ok(kind) => kind,
                    Err(err) => match err {
                        NumericFloatParseError::LimitExceeded => {
                            return Err(PresetErr::NumericLimitExceeded {
                                spans: NumericLimitSpans::Unary(spanned_expr.span),
                                max_bits: self.cfg.max_numeric_bits(),
                            }
                            .into());
                        }
                        NumericFloatParseError::Invalid => {
                            return Err(PresetErr::NumericParseError {
                                sp_num: SpannedContainer::new(*name_id, spanned_expr.span),
                                classified_ty: ChrnClassified::Float,
                            }
                            .into());
                        }
                    },
                };

                let ty_id = kind.ty_id();
                let expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    Vec::new(),
                );

                let val = Value::ArbitraryFloat(kind);
                let const_val_id = self.compiler.vals.push(val);
                let val_info = ValueInfo::new(ty_id, expr_id, Some(const_val_id));

                self.compiler.val_infos.push(val_info);
                self.compiler.exprs.push(expr);

                Ok(expr_id)
            }
            AstExpr::BinaryExpr { lhs, op, rhs } => {
                let lhs_id = self.register_expr(&*lhs, ctx)?;
                let rhs_id = self.register_expr(&*rhs, ctx)?;

                let resolution = Self::resolve_binary(
                    self.compiler,
                    self.cfg,
                    self.interner,
                    *op,
                    lhs_id,
                    rhs_id,
                )?;
                let (ty_id_opt, const_val_id) = match resolution {
                    BinaryResolution::Pending(ty_id_opt) => (ty_id_opt, None),
                    BinaryResolution::Resolved(ty_id, const_val_id) => (Some(ty_id), const_val_id),
                };

                let val_info_id = self.compiler.val_infos.make_id();
                let expr_id = self.compiler.exprs.make_id();

                let expr_hir = ExprHir::BinaryExpr {
                    lhs: lhs_id,
                    op: *op,
                    rhs: rhs_id,
                };

                // NOTE: Defer location
                //
                // If a type was inferred then we will use that, otherwise unknown is allocated
                //
                // This is allocated so that it can become `Deferred` where possible
                let ty_id = if let Some(inner_ty_id) = ty_id_opt {
                    inner_ty_id
                } else {
                    let ty_id = self.compiler.types.make_id();

                    let ty_info = TypeInfo::new(Type::Unknown, ctx.env.current_mod);
                    self.compiler.types.push(ty_info);
                    ty_id
                };

                // Assigning the user so that if unresolved, the expression can later go up a tree
                // of all expressions that use it and have them be resolved alongside it where
                // possible.
                self.compiler.exprs[lhs_id].user = Some(expr_id);
                self.compiler.exprs[rhs_id].user = Some(expr_id);

                // Expression points to the value so the expr_id is returned alone.
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    vec![lhs_id, rhs_id],
                );

                let val_info = ValueInfo::new(ty_id, expr_id, const_val_id);

                self.compiler.exprs.push(resolved_expr);
                self.compiler.val_infos.push(val_info);

                Ok(expr_id)
            }
            AstExpr::Char(c) => {
                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();
                let ty_id = compiler_consts::CORE_CHAR;

                let val = Value::Char(*c);
                let val_id = self.compiler.vals.push(val);
                let val_info = ValueInfo::new(ty_id, expr_id, Some(val_id));
                self.compiler.val_infos.push(val_info);

                let expr_hir = ExprHir::LiteralVal(val_info_id);
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    Vec::new(),
                );
                self.compiler.exprs.push(resolved_expr);

                Ok(expr_id)
            }
            AstExpr::Str(name_id) => {
                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();

                let ty_id = compiler_consts::CORE_STR;

                let val = Value::InternedStr(*name_id);
                let val_id = self.compiler.vals.push(val);
                let val_info = ValueInfo::new(ty_id, expr_id, Some(val_id));
                self.compiler.val_infos.push(val_info);

                let expr_hir = ExprHir::LiteralVal(val_info_id);
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    Vec::new(),
                );
                self.compiler.exprs.push(resolved_expr);

                Ok(expr_id)
            }
            AstExpr::Unary(unary) => {
                let operand_id = self.register_expr(&unary.sp_expr, ctx)?;

                let res = Self::resolve_unary(self.compiler, self.cfg, unary.op, operand_id)?;

                let val_info_id = self.compiler.val_infos.make_id();
                let unary_expr_id = self.compiler.exprs.make_id();

                let expr_hir = ExprHir::Unary {
                    op: unary.op,
                    operand: operand_id,
                };

                //NOTE: Defer location
                let (ty_id, const_val_id) = if let Some((ty_id, Some(val_id))) = res {
                    (ty_id, Some(val_id))
                } else {
                    let inferred_ty = inference::infer_type_from_unary_op(unary.op);
                    let info = BuiltinTypeInfo::new(inferred_ty);
                    // This was what was supposed to be true when first creating the deferred system
                    // but assignment doesn't EXACTLY work like this ALL the time which is why it's
                    // not always true. Need to specify when and why.
                    //FIX:
                    // Pushes instead of pointing to a known `TypeId` like `CORE_UNKNOWN` because
                    // depending on if more type info is found the actual type id location will be
                    // mutated. We don't want to mutate the reserved builtin locations hence we are
                    // allocating.
                    let ty_info = TypeInfo::new(Type::BuiltinTypeInfo(info), ctx.env.current_mod);
                    (self.compiler.push_ty(ty_info), None)
                };

                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    vec![operand_id],
                );

                self.compiler.exprs.push(resolved_expr);
                self.compiler.exprs[operand_id].user = Some(unary_expr_id);

                let val_info = ValueInfo::new(ty_id, unary_expr_id, const_val_id);
                self.compiler.val_infos.push(val_info);

                Ok(unary_expr_id)
            }
            // What were we doing here?????
            // Also maybe bring back value pre-allocation
            AstExpr::Bool(boolean) => {
                let ty_id = compiler_consts::CORE_BOOL;

                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();

                let val = Value::Bool(*boolean);
                let val_id = self.compiler.vals.push(val);
                let val_info = ValueInfo::new(ty_id, expr_id, Some(val_id));

                let expr_hir = ExprHir::LiteralVal(val_info_id);
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    vec![],
                );

                self.compiler.exprs.push(resolved_expr);
                self.compiler.val_infos.push(val_info);
                Ok(expr_id)
            }
            AstExpr::Self_ => {
                //WARN: NOT FINAL NOT SURE IF THIS IS WHAT IT REALLY WANTS
                //
                // Just to share error handling
                // `allows_self()` being true always implies there is a parent sym id and maybe a
                //member id.
                if !ctx.flags.allows_self() {
                    let core_msg = "cannot use `self` outside of condition blocks";
                    let builder = SourceDiagnostic::builder(
                        None,
                        DiagnosticLevel::Error,
                        core_msg,
                        ctx.env.region.src_id,
                    )
                    .add_annotation(
                        spanned_expr.span,
                        AnnotationKind::Primary,
                        None,
                    );
                    return Err(PresetErr::General(builder).into());
                };

                // The parent must be either a front-defined type, struct, or enum.
                // The member if present must be a field or variant
                //
                // Checks member first because in `struct A {b: i32}` we want `b` to win over `A`
                let ty_id = if let Some(id) = ctx.memb_id_opt {
                    // Enum members can have no type.
                    let Some(ty_id) = self.compiler.get_ty_id_from_memb_id(id) else {
                        let core_msg = "cannot use `self` without a type";
                        let memb_span = self.compiler.get_span_from_memb_id(id);
                        let builder = SourceDiagnostic::builder(
                            None,
                            DiagnosticLevel::Error,
                            core_msg,
                            ctx.env.region.src_id,
                        )
                        .add_annotation(spanned_expr.span, AnnotationKind::Primary, None)
                        .add_annotation(
                            memb_span,
                            AnnotationKind::Secondary,
                            "has no type".to_string().into(),
                        );
                        return Err(PresetErr::General(builder).into());
                    };
                    ty_id
                } else if let Some(id) = ctx.parent_sym_id_opt {
                    // Impossible for the parent to not have a known type.
                    // Control flow always at least assigns an unknown one if invalid.
                    self.compiler
                        .get_ty_id_from_sym_id(id)
                        .expect(PROVEN_INVARIANT)
                } else {
                    // The above check already matched all possible invalid cases
                    unreachable!()
                };

                //WARN: Could be side effects not removing the `TypeDef` part so doing this for
                //now
                let ty_id = Type::grind_type(&self.compiler.types, ty_id);
                // dbg!(&self.compiler.types[ty_id]);

                // Expecting shape `x: i32 [self == 3]` where we need to get `i32` from symbol `x`
                // since `self` is `x`
                let final_expr_id = self.compiler.exprs.make_id();

                // Keeping this just in case since it WOULD be valid to store the parent sym then at
                // the end of resolution like `TypeDef` just have it set any `self` that requested
                // anything as it's required type.
                // let parent_base = ParentStateBase::new(parent_sym_id, ParentState::Unresolved);
                // let pending_kind = PendingExprKind::Parent(parent_base);
                // let pending_expr =
                //     PendingExpr::new(final_expr_id, ctx.env.region.src_id, pending_kind);
                // // I DONT HAVE A SYMBOL ID WHAT DO I DO?
                // // Have we seen the affects of depending ourselves?
                // // I think dependeing on ourselves is the right thing.
                // //
                // self.ty_ctx.store_pending_expr(parent_sym_id, pending_expr);

                // I think we should abandon the idea of doing any of this through variables, where
                // we instead require the local context to have `self` through local scope id.
                let val_info_id = self.compiler.val_infos.make_id();

                // Shouldn't be feasibly possible to have a const value since `self` fills in for
                // for runtime
                let val_info = ValueInfo::new(ty_id, final_expr_id, None);

                let expr_hir = ExprHir::Self_;
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    vec![],
                );

                self.compiler.exprs.push(resolved_expr);
                self.compiler.val_infos.push(val_info);
                Ok(final_expr_id)
            }
            AstExpr::Call {
                caller,
                args: arg_exprs,
            } => {
                // May or may not be a callable type
                let caller_id = self.register_expr(caller, ctx)?;
                let mut call_arg_ids: Vec<ExprId> = Vec::with_capacity(arg_exprs.len());

                for sp_expr in arg_exprs {
                    let arg = self.register_expr(sp_expr, ctx)?;
                    call_arg_ids.push(arg);
                }

                // Allocates early because `resolve_call` relies on an already existing
                // `ExprHir::Call`
                let ty_id = self
                    .compiler
                    .push_ty(TypeInfo::new(Type::Unknown, ctx.env.current_mod));

                let final_expr_id = self.compiler.exprs.make_id();

                self.compiler.exprs[caller_id].user = Some(final_expr_id);
                for arg_expr_id in call_arg_ids.iter().copied() {
                    let expr = &mut self.compiler.exprs[arg_expr_id];
                    expr.user = Some(final_expr_id);
                }

                let val_info_id = self.compiler.val_infos.make_id();

                // The arguments count as inputs still because `x = add(2,3)` was created from the 2
                // and 3 exprs even though the output would technically just be a number.
                let inputs = call_arg_ids.clone();

                let expr_hir = ExprHir::Call {
                    caller: caller_id,
                    args: call_arg_ids,
                };
                // Are the arguments inputs if they are the expression itself?
                // Are these actually inputs though? If we do add(3, 4) the value was still
                // conttributed to by the args so it probably makes sense
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    inputs,
                );
                let val_info = ValueInfo::new(ty_id, final_expr_id, None);

                self.compiler.exprs.push(resolved_expr);
                self.compiler.val_infos.push(val_info);

                // Checks after so that the function can be re-used for `traverse_expr`
                let (res, state) = Self::resolve_call(
                    self.compiler,
                    self.cfg,
                    self.interner,
                    ctx.env,
                    final_expr_id,
                )?;

                Self::handle_needs_const_eval_state(
                    &mut self.ty_ctx.needs_const_eval,
                    state,
                    NeedsConstEval::new(final_expr_id, ctx.env.region.src_id),
                );

                if let ResolveCallSuccess::Info(ty_id, val_id_opt) = res {
                    let call_expr = &mut self.compiler.exprs[final_expr_id];
                    call_expr.ty_id = ty_id;
                    let val_info = &mut self.compiler.val_infos[call_expr.val_info_id];
                    val_info.ty_id = ty_id;

                    if let Some(val_id) = val_id_opt {
                        val_info.const_val_id = Some(val_id);
                    }
                }

                Ok(final_expr_id)
            }
            AstExpr::Index {
                base,
                idx_expr,
                bracket_span,
            } => {
                let base_expr_id = self.register_expr(&*base, ctx)?;

                let idx_expr_id = self.register_expr(&*idx_expr, ctx)?;

                let resolved_idx_res =
                    Self::resolve_index(self.compiler, self.interner, base_expr_id, idx_expr_id)?;
                let (ty_id, const_val_id) = resolved_idx_res.unwrap_or_else(|| {
                    let ty_info = TypeInfo::new(Type::Unknown, ctx.env.current_mod);
                    let ty_id = self.compiler.push_ty(ty_info);
                    (ty_id, None)
                });

                let expr_id = self.compiler.exprs.make_id();
                let val_info_id = self.compiler.val_infos.make_id();
                self.compiler.exprs[base_expr_id].user = Some(expr_id);
                self.compiler.exprs[idx_expr_id].user = Some(expr_id);

                let expr_hir = ExprHir::Index {
                    base: base_expr_id,
                    idx: idx_expr_id,
                    bracket_span: *bracket_span,
                };
                let resolved_expr = ResolvedExpr::new(
                    ty_id,
                    expr_hir,
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    vec![base_expr_id, idx_expr_id],
                );
                let val_info = ValueInfo::new(ty_id, expr_id, const_val_id);

                self.compiler.exprs.push(resolved_expr);
                self.compiler.val_infos.push(val_info);

                Ok(expr_id)
            }
            AstExpr::MethodCall {
                receiver,
                method,
                method_span,
                args,
            } => {
                todo!("method call resolution")
            }
            // Maybe span the field i don't knkow MAYBE span the actual fieeeldd I DONT KNOW
            AstExpr::MemberAccess(abs_memb_access) => {
                let base_expr_id = self.register_expr(&abs_memb_access.base, ctx)?;
                Self::resolve_memb_access(self.compiler, base_expr_id, abs_memb_access.field);
                // TODO:
                Err(PresetErr::UndefinedMember(spanned_expr.span).into())
            }
            AstExpr::StaticAccess(sp_segs) => {
                let info = resolution_helpers::resolve_static_access_ret_preset(
                    self.compiler,
                    sp_segs,
                    ctx.current_associated_scope,
                    ctx.scope_type,
                    lookup_pref,
                    StaticAccessOption::Val,
                    self.interner,
                    ctx.env,
                )?;

                let last_seg = &sp_segs[sp_segs.len() - 1];

                // This is a little odd, but it technically isn't different from if it were
                // classified as an expr in the first place. This is done since, making paths take
                // in a generic "Expr" would be an insanely large amount of possibilites for
                // something that is enforced at parse-time, making it more confusing. But,
                // creating inline expressions is also confusing so, not sure.
                let inline_expr = match &last_seg.inner {
                    PathSegment::Ident(interned_id) => {
                        SpannedContainer::new(AstExpr::Var(*interned_id), last_seg.span)
                    }
                    PathSegment::Generic(_) => {
                        let core_msg = "generics are only usable in type expressions".to_string();
                        let src_diag = SourceDiagnostic::builder(
                            // Maybe make this `None` since this is more so an obvious quick fix error
                            ErrorCode::GenericsErr.into(),
                            DiagnosticLevel::Error,
                            core_msg,
                            ctx.env.region.src_id,
                        )
                        .add_annotation(
                            last_seg.span,
                            AnnotationKind::Primary,
                            None,
                        );

                        return Err(PresetErr::General(src_diag).into());
                    }
                };

                self.register_expr(
                    &inline_expr,
                    RegisterExprContext {
                        current_associated_scope: info.associated_scope,
                        lookup_pat: info.lookup_pat_found_in,
                        ..ctx
                    },
                )
            }
            AstExpr::Tuple(elems) => {
                let mut inputs = Vec::with_capacity(elems.len());
                for sp_expr in elems {
                    let expr_id = self.register_expr(sp_expr, ctx)?;
                    inputs.push(expr_id);
                }

                let expr_id = self.compiler.exprs.make_id();
                for input in &inputs {
                    self.compiler.exprs[*input].user = Some(expr_id);
                }

                let ty_id = self
                    .compiler
                    .push_ty(TypeInfo::new(Type::Unknown, ctx.env.current_mod));
                let val_info = ValueInfo::new(ty_id, expr_id, None);
                let val_info_id = self.compiler.val_infos.push(val_info);
                let expr = ResolvedExpr::new(
                    ty_id,
                    ExprHir::Tuple(inputs.clone()),
                    val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    inputs,
                );

                self.compiler.exprs.push(expr);
                Self::refresh_tuple(self.compiler, expr_id);

                Ok(expr_id)
            }
            //TODO: Share code
            AstExpr::Array(array_expr) => {
                //NOTE: Need to store List type id
                let mut array: Vec<ExprId> = Vec::with_capacity(array_expr.elements.len());

                let mut found_const_vals = 0;
                let mut ty_id_opt = None;

                // Only stores the first mismatch
                let mut mismatch_err_opt: Option<PresetErr> = None;

                // Compare element types structurally, including nested collections.
                for sp_expr in &array_expr.elements {
                    // register as inputs?
                    let expr_id = self.register_expr(sp_expr, ctx)?;

                    let expr = &self.compiler.exprs[expr_id];
                    //TODO: Typechecker?

                    if expr.const_val_id(self.compiler).is_some() {
                        found_const_vals += 1;
                    }

                    // Only the first non-unknown type is used
                    if ty_id_opt.is_none() && !self.compiler.check_unknown(expr.ty_id) {
                        ty_id_opt = Some(expr.ty_id);
                    }

                    // Checking for type mismatch like "[2, 'c']"
                    if let Some(current_ty_id) = ty_id_opt
                        && mismatch_err_opt.is_none()
                        && !self.compiler.check_unknown(expr.ty_id)
                    {
                        //TODO:
                        if !typechecker::is_same_ty(&self.compiler.types, current_ty_id, expr.ty_id)
                        {
                            let expected_kind = Type::to_kind(self.compiler, current_ty_id);
                            mismatch_err_opt = Some(PresetErr::TypeMismatch {
                                expected_kind: expected_kind.into(),
                                sp_found_ty_id: SpannedContainer::new(
                                    expr.ty_id,
                                    expr.meta.expect_user().span,
                                ),
                            });
                        }
                    }

                    array.push(expr_id);
                }

                //NOTE: How about we instead use an enum that may or may not route to ourselves?
                let inputs = array.clone(); // <- This is insane. FIX:

                let array_expr_id = self.compiler.exprs.make_id();

                // Connecting all expressions to the array for resolution propagation purposes.
                //
                // Doing this loop AFTER pushing into the array because the registering of
                // expression ids would make it so the array indexes to the first element of the
                // array, rather than it's own position.
                for expr_id in &array {
                    let expr = &mut self.compiler.exprs[*expr_id];
                    expr.user = Some(array_expr_id);
                }

                let array_ty_id = if let Some(inner_ty_id) = ty_id_opt {
                    let info = BuiltinTypeInfo::new(BuiltinType::List(inner_ty_id));
                    let ty_info = TypeInfo::new(
                        Type::BuiltinTypeInfo(info),
                        //TODO: This seems a little wrong
                        self.compiler.intrinsic_registry.core_mod_id,
                    );
                    self.compiler.push_ty(ty_info)
                } else {
                    // TODO: May be a better way of handling
                    if array.is_empty() {
                        let core_msg = "empty array is inferred to have no type";
                        let builder = SourceDiagnostic::builder(
                            None,
                            DiagnosticLevel::Error,
                            core_msg,
                            ctx.env.region.src_id,
                        )
                        .add_annotation(
                            spanned_expr.span,
                            AnnotationKind::Primary,
                            None,
                        );
                        self.summary.push_diag(builder.build());
                    }

                    let ty_info = TypeInfo::new(Type::Unknown, ctx.env.current_mod);
                    self.compiler.push_ty(ty_info)
                };

                let const_val_opt = if found_const_vals == array.len() {
                    let mut val_info_ids: Vec<ValueInfoId> =
                        Vec::with_capacity(array_expr.elements.len());

                    for expr_id in &array {
                        let expr = &self.compiler.exprs[*expr_id];
                        val_info_ids.push(expr.val_info_id);
                    }

                    // Only reports when all values are const so that `traverse_expr` is in charge
                    // of reporting given an unknown type array, which avoids duplicate reports.
                    //
                    // Does NOT terminate on err so the semantic data is retained.
                    if let Some(err) = mismatch_err_opt {
                        preset_reporter::report_preset(
                            self.compiler,
                            &mut self.summary,
                            err,
                            ctx.env.region,
                            self.cfg,
                            self.interner,
                        );
                    }

                    Some(Value::List(val_info_ids))
                } else {
                    None
                };

                // Um?
                let array_val_info_id = self.compiler.val_infos.make_id();
                let const_val_id = if let Some(val) = const_val_opt {
                    let val_id = self.compiler.vals.push(val);
                    Some(val_id)
                } else {
                    None
                };
                let val_info = ValueInfo::new(array_ty_id, array_expr_id, const_val_id);

                let array_expr_hir = ExprHir::Array(array);

                let resolved_expr = ResolvedExpr::new(
                    array_ty_id,
                    array_expr_hir,
                    array_val_info_id,
                    ResolvedExprMetadata::User(UserResolvedExprMetadata::new(spanned_expr.span)),
                    inputs,
                );

                self.compiler.val_infos.push(val_info);
                self.compiler.exprs.push(resolved_expr);

                Ok(array_expr_id)
            }
        }
    }

    /// For resolving `outer.inner`/`owner.inner()`
    fn resolve_memb_access(
        compiler: &mut ChrnCompiler,
        base_expr_id: ExprId,
        field_name_id: InternedIdUTF8,
    ) -> Result<(), PresetErrReturn> {
        let base_expr = &compiler.exprs[base_expr_id];
        let base_expr_ty_id = base_expr.ty_id;
        if compiler.check_unknown(base_expr_ty_id) {
            todo!();
        }

        let lookup_pat = MemberLookupPattern::DotMember;
        match member_lookup::lookup_member(compiler, base_expr_ty_id, field_name_id, lookup_pat) {
            MemberLookupResult::Found(member_id) => todo!(),
            MemberLookupResult::ImpossibleTypeMemberAccess => todo!(),
            MemberLookupResult::MemberNotFoundInType => todo!(),
            MemberLookupResult::Unknown => todo!(),
            MemberLookupResult::InvalidAccess { expected } => todo!(),
        };
        todo!("Dee")
    }

    /// Returns `None` while the operand type is unknown.
    fn resolve_unary(
        compiler: &mut ChrnCompiler,
        cfg: &ChrnConfig,
        op: UnaryOp,
        operand_id: ExprId,
    ) -> Result<Option<(TypeId, Option<ValueId>)>, PresetErrReturn> {
        let operand_expr = &compiler.exprs[operand_id];
        let ty_id = operand_expr.ty_id;
        if compiler.check_unknown(ty_id) {
            return Ok(None);
        }

        // Unary resolution doesn't naturally hit this because unaries always infer a type on the
        // first instance, which means everytime `resolve_unary` is called and there does not exist
        // `const_val_id` it's just getting the same type each time. Still keeping this here since
        // theoretically if that were to change this would be of value.
        let Some(const_val_id) = operand_expr.const_val_id(compiler) else {
            return Ok(Some((ty_id, None)));
        };

        let const_val = &compiler.vals[const_val_id];
        let operand_span = operand_expr.meta.expect_user().span;
        let max_bits = cfg.max_numeric_bits();
        match evaluator::apply_unary_op_with_limit(op, const_val, max_bits as u64) {
            UnaryOpResult::Output(val) => {
                let val_id = compiler.vals.push(val);
                Ok(Some((ty_id, Some(val_id))))
            }
            res @ UnaryOpResult::NumericLimitExceeded => {
                Err(res.to_numeric_limit_exceeded(operand_span, max_bits).into())
            }
            res @ UnaryOpResult::Invalid => {
                let operand_kind = Type::to_kind(compiler, ty_id);
                let sp_operand = SpannedContainer::new(operand_kind, operand_span);
                let err = res.to_unary_op_mismatch(sp_operand, ty_id, op);
                Err(PresetErr::from(err).into())
            }
        }
    }

    //TODO: Destroying inference upon err, dont do that
    fn resolve_binary(
        compiler: &mut ChrnCompiler,
        cfg: &ChrnConfig,
        interner: &mut Intern,
        op: BinaryOp,
        lhs_id: ExprId,
        rhs_id: ExprId,
    ) -> Result<BinaryResolution, PresetErrReturn> {
        let lhs_expr = &compiler.exprs[lhs_id];
        let rhs_expr = &compiler.exprs[rhs_id];
        let lhs_ty_id = lhs_expr.ty_id;
        let rhs_ty_id = rhs_expr.ty_id;
        let lhs_is_unknown = compiler.check_unknown(lhs_ty_id);
        let rhs_is_unknown = compiler.check_unknown(rhs_ty_id);

        if lhs_is_unknown || rhs_is_unknown {
            let ty_id_opt = inference::infer_type_from_binary_op(
                lhs_ty_id,
                rhs_ty_id,
                lhs_is_unknown,
                op,
                rhs_is_unknown,
            );
            return Ok(BinaryResolution::Pending(ty_id_opt));
        }

        let lhs_const_val_id_opt = lhs_expr.const_val_id(compiler);
        let rhs_const_val_id_opt = rhs_expr.const_val_id(compiler);
        let lhs_span = lhs_expr.meta.expect_user().span;
        let rhs_span = rhs_expr.meta.expect_user().span;

        let (Some(lhs_const_val_id), Some(rhs_const_val_id)) =
            (lhs_const_val_id_opt, rhs_const_val_id_opt)
        else {
            //TODO: Just ret ty eventually pleasee with the error thank you
            //Err(Option<TypeId>, PresetErrReturn)
            //Idk I dont like how it looks.
            //"I don't like the word "all""
            let ty_id =
                inference::infer_type_from_binary_op(lhs_ty_id, rhs_ty_id, false, op, false)
                    .expect(PROVEN_INVARIANT);
            if !typechecker::check_binary_op_aligns_with_ty(compiler, lhs_ty_id, op, rhs_ty_id) {
                let lhs_kind = Type::to_kind(compiler, lhs_ty_id);
                let rhs_kind = Type::to_kind(compiler, rhs_ty_id);
                let math_err = MathError::BinaryOpMismatch {
                    sp_lhs: SpannedContainer::new(lhs_kind, lhs_span),
                    lhs_ty_id,
                    sp_rhs: SpannedContainer::new(rhs_kind, rhs_span),
                    rhs_ty_id,
                    op,
                };
                return Err(PresetErr::Math(math_err).into());
            }

            // Should probably delegate to a set of functions where it just encapsulates these extra
            // checks.
            if let Some(rhs_const_val_id) = rhs_const_val_id_opt
                && matches!(op, BinaryOp::BitLeftShift | BinaryOp::BitRightShift)
            {
                let rhs_const_val = &compiler.vals[rhs_const_val_id];
                if !typechecker::is_valid_bitwise_rhs(rhs_const_val) {
                    let math_err = MathError::InvalidShift { lhs_span, rhs_span };
                    return Err(PresetErr::Math(math_err).into());
                }
            }

            return Ok(BinaryResolution::Resolved(ty_id, None));
        };

        let lhs_const_val = &compiler.vals[lhs_const_val_id];
        let rhs_const_val = &compiler.vals[rhs_const_val_id];
        //TODO: Considering a span vector so that they dont need to be duplicated or
        //computed by going inside items anymore.
        let max_bits = cfg.max_numeric_bits();
        match evaluator::apply_binary_op_with_limit(
            compiler,
            lhs_const_val,
            op,
            rhs_const_val,
            interner,
            max_bits as u64,
        ) {
            BinaryOpResult::Output(val) => {
                let ty_id = inference::infer_type_from_val(compiler, &val);
                let val_id = compiler.vals.push(val);
                Ok(BinaryResolution::Resolved(ty_id, Some(val_id)))
            }
            res @ BinaryOpResult::DivideByZero => {
                let err = res.to_divide_by_zero(lhs_span, rhs_span);
                Err(PresetErr::from(err).into())
            }
            res @ BinaryOpResult::InvalidShift => {
                let err = res.to_invalid_shift(lhs_span, rhs_span);
                Err(PresetErr::from(err).into())
            }
            res @ BinaryOpResult::NumericLimitExceeded => Err(res
                .to_numeric_limit_exceeded(lhs_span, rhs_span, max_bits)
                .into()),
            res @ BinaryOpResult::Invalid => {
                let lhs_kind = Type::to_kind(compiler, lhs_ty_id);
                let rhs_kind = Type::to_kind(compiler, rhs_ty_id);
                let sp_lhs = SpannedContainer::new(lhs_kind, lhs_span);
                let sp_rhs = SpannedContainer::new(rhs_kind, rhs_span);
                let err = res.to_binary_op_mismatch(sp_lhs, lhs_ty_id, sp_rhs, rhs_ty_id, op);
                Err(PresetErr::from(err).into())
            }
        }
    }

    //TODO: Maybe
    // enum ResolutionOutput {
    //     Nothing,
    //     TypeOnly(TypeId),
    //     TypeAndVal(Type, ValueId)
    // }

    //TODO: Split actual attempt to call the function into something else
    /// Expects a `Call` expr to be given
    /// The returned state indicates how to update the const evaluation tracker.
    fn resolve_call(
        compiler: &mut ChrnCompiler,
        cfg: &ChrnConfig,
        interner: &mut Intern,
        env: &ResolverEnv,
        // Takes in the call entirely because otherwise `traverse_expr` wouldn't be able to mutably
        // borrow the compiler here since it would want `&[ExprId]` for args which is borrowed
        // from the compiler
        call_expr_id: ExprId,
    ) -> Result<(ResolveCallSuccess, NeedsConstEvalState), PresetErrReturn> {
        let mut needs_const_eval_state = NeedsConstEvalState::NoAction;
        if typechecker::has_any_unknown(compiler, call_expr_id) {
            return Ok((ResolveCallSuccess::None, needs_const_eval_state));
        }

        //NOTE: Callers that are correct cannot have a const val since function defininitons cannot
        //have const values
        let outer_call_expr = &compiler.exprs[call_expr_id];

        // TODO: Maybe make outer check this since it doesn't seem appropriate in here.
        // if compiler.val_infos[outer_call_expr.val_info_id].const_val_id.is_some() {
        //     return Ok(());
        // }

        let has_resolved_ty = !compiler.check_unknown(outer_call_expr.ty_id);

        let ExprHir::Call { caller, args } = &outer_call_expr.expr_hir else {
            unreachable!("See me after class >:[")
        };

        let caller_expr = &compiler.exprs[*caller];
        let caller_ty_id = caller_expr.ty_id;

        // We need to handle aliases somehow here maybe turn to `Callable` being expected since
        // aliases and funcs are call.
        if !typechecker::is_expected_ty(compiler, ExpectedKindType::Callable, caller_ty_id) {
            let span = caller_expr.meta.expect_user().span;
            let preset_err = PresetErr::TypeMismatch {
                expected_kind: ExpectedKindType::Callable,
                sp_found_ty_id: SpannedContainer::new(caller_ty_id, span),
            };
            return Err(preset_err.into());
        }
        debug_assert!(outer_call_expr.const_val_id(compiler).is_none());

        let func_def = match &compiler.types[caller_ty_id].ty {
            Type::Func(func_def) => func_def,
            // Need to re-evaluate what an alias is supposed to prove
            // Invariants:
            // - Aliases ALWAYS return bool
            Type::Alias(alias_def) => todo!(),
            _ => unreachable!(),
        };

        if func_def.flags.needs_const_eval() {
            needs_const_eval_state = NeedsConstEvalState::Store;
        }

        let arg_layout = &func_def.arg_layout;

        if !has_resolved_ty {
            let mut preset_errs = Vec::new();

            if arg_layout.args.len() != args.len() {
                //TODO: Maybe expand span
                let span = if args.is_empty() {
                    caller_expr.meta.expect_user().span
                } else {
                    let start_idx = if args.len() >= arg_layout.args.len() {
                        arg_layout.args.len()
                    } else {
                        0
                    };
                    let start_span = compiler.exprs[args[start_idx]].meta.expect_user().span;
                    args.iter()
                        .skip(start_idx)
                        .map(|e_id| compiler.exprs[*e_id].meta.expect_user().span)
                        .fold(start_span, |acc, x| acc.merge(&x))
                };
                let preset_err = PresetErr::ArgCountMismatch {
                    expected: arg_layout.args.len() as u32,
                    found: args.len() as u32,
                    span,
                };
                preset_errs.push(preset_err);
            }

            // So that later computations aren't repeated
            let mut all_same_func_ty = true;
            let mut prev_func_ty_opt: Option<FuncSpecificType> = None;

            // Maybe this should be a function in `constraints`
            // This should be a functionnn probablyyyy
            for (func_arg, &call_arg_expr_id) in arg_layout.args.iter().zip(args) {
                let call_arg_expr = &compiler.exprs[call_arg_expr_id];
                let val_info = &compiler.val_infos[call_arg_expr.val_info_id];
                for constraint in &func_arg.ty_constraints {
                    match constraint {
                        FuncArgTypeConstraint::ExpectedType(expected) => {
                            if !typechecker::is_expected_ty(compiler, *expected, val_info.ty_id) {
                                let span = call_arg_expr.meta.expect_user().span;
                                // Emits `Expected `
                                let preset_err = PresetErr::TypeMismatch {
                                    expected_kind: *expected,
                                    sp_found_ty_id: SpannedContainer::new(val_info.ty_id, span),
                                };
                                preset_errs.push(preset_err);
                                continue;
                            }
                        }
                        //TODO: There are constraints that can be checked while only knowing the type.
                        // There are ones that can be checked while only the value is known. We must
                        // separate where each are stored so that we can run them during appropriate
                        // segments. :)
                        FuncArgTypeConstraint::SameTypeAsSelf => todo!(),
                    }
                }

                // Will probably not exist as a class of error since it should probably cover all
                // argument types
                let Some(current_func_ty) =
                    FuncSpecificType::from_ty_id(&compiler.types, call_arg_expr.ty_id)
                else {
                    let arg_span = call_arg_expr.meta.expect_user().span;
                    let opts =
                        CanonicalRepreOptions::only_general_ident_opt(GeneralIdentOption::General);
                    let ty_repre = Type::canonical_repre_with_opts(
                        compiler,
                        interner,
                        call_arg_expr.ty_id,
                        opts,
                    );
                    let builder = SourceDiagnostic::builder(
                        None,
                        DiagnosticLevel::Error,
                        format!("type `{ty_repre}` is not supported as a function argument",),
                        env.region.src_id,
                    )
                    .add_annotation(arg_span, AnnotationKind::Primary, None);
                    let preset_err = PresetErr::General(builder);
                    preset_errs.push(preset_err);
                    continue;
                };

                if let Some(prev_func_ty) = prev_func_ty_opt {
                    all_same_func_ty &= prev_func_ty == current_func_ty;
                }
                prev_func_ty_opt = Some(current_func_ty);
            }

            //TODO: Not sure about how this works entirely
            for higher_constraint in &arg_layout.higher_arg_constraints {
                match higher_constraint {
                    // What if during the above loop we collected info like if all were matching just in
                    // case? Would be extremely inexpensive sooooooooo?
                    HigherFuncArgConstraint::AllSameFuncType => {
                        if !all_same_func_ty {
                            let caller_span = caller_expr.meta.expect_user().span;
                            // Should give full arg span
                            let func_err = FuncError::FailedHigherConstraint {
                                failed_constraint: *higher_constraint,
                                func_kind: func_def.builtin_kind,
                                args_span: caller_span,
                            };
                            preset_errs.push(func_err.into());
                        }
                    }
                }
            }

            if !preset_errs.is_empty() {
                return Err(preset_errs.into());
            }
        }

        // I don't think this can BE an error because !has_resolved_ty implies that very check was
        // already ran on the call, which also implies everything was convertible to
        // FuncSpecificType which is the only error in instance key.
        let key = constraints::make_func_instance_key(compiler, func_def.self_id, args)
            .expect(PROVEN_INVARIANT);

        // Having an existing instance removes the need to clone a new key and derive
        // the return type
        let ret_ty = if let Some(instance) = compiler.func_instance_key_to_func_instance.get(&key) {
            instance.ret_ty
        } else {
            let ret_ty =
                FuncSpecificType::from_builtin_func_kind(func_def.builtin_kind, &key.param_types);

            let instance = FuncInstance::new(func_def.self_id, key.param_types.clone(), ret_ty);
            compiler
                .func_instance_key_to_func_instance
                .insert(key, instance);
            ret_ty
        };

        let inferred_ty_id = inference::infer_type_from_func_specific(ret_ty);

        //TODO: Val constraints
        // -- Separaet efunction -- e
        // Concernign part is that we could be running these value checks several times. Maybe if we
        // get more expensive checks like jsut collect Vec<ValueId> BEFORE doing the checks.
        // Wouldn't allocation be longer than the checks themselves though?
        for (func_arg, &call_arg_expr_id) in arg_layout.args.iter().zip(args) {
            let expr = &compiler.exprs[call_arg_expr_id];
            let Some(const_val_id) = expr.const_val_id(compiler) else {
                let info = ResolveCallSuccess::Info(inferred_ty_id, None);
                return Ok((info, needs_const_eval_state));
            };
            let val = &compiler.vals[const_val_id];

            for constraint in &func_arg.val_constraints {
                match constraint {
                    FuncArgValConstraint::IntegerConstraint(integer_constraint) => {
                        let Value::ArbitraryInt(int_val) = val else {
                            unreachable!("{PROVEN_INVARIANT}");
                        };
                        if !integer_constraint.in_left_range(int_val)
                            || !integer_constraint.in_right_range(int_val)
                        {
                            let core_msg = "integer argument is outside the allowed range";
                            let span = expr.meta.expect_user().span;
                            let builder = SourceDiagnostic::builder(
                                None,
                                DiagnosticLevel::Error,
                                core_msg,
                                env.region.src_id,
                            )
                            .add_annotation(
                                span,
                                AnnotationKind::Primary,
                                None,
                            );
                            return Err(PresetErr::General(builder).into());
                        }
                    }
                    FuncArgValConstraint::FloatConstraint(float_constraint) => {
                        let Some(range) = &float_constraint.range else {
                            continue;
                        };
                        let Value::ArbitraryFloat(float_val) = val else {
                            unreachable!("{PROVEN_INVARIANT}");
                        };
                        if !range.in_left_range(float_val) || !range.in_right_range(float_val) {
                            let core_msg = "float argument is outside the allowed range";
                            let span = expr.meta.expect_user().span;
                            let builder = SourceDiagnostic::builder(
                                None,
                                DiagnosticLevel::Error,
                                core_msg,
                                env.region.src_id,
                            )
                            .add_annotation(
                                span,
                                AnnotationKind::Primary,
                                None,
                            );
                            return Err(PresetErr::General(builder).into());
                        }
                    }
                }
            }
        }
        let (final_ty_id, val_id) = match resolution::resolve_func(
            compiler,
            func_def.builtin_kind,
            args,
            interner,
            cfg,
            env,
        ) {
            ResolveFuncResult::Val(val) => {
                let ty_id = inference::infer_type_from_val(compiler, &val);
                (ty_id, compiler.vals.push(val))
            }
            ResolveFuncResult::ValueId(val_id) => {
                let ty_id = inference::infer_type_from_val_id(compiler, val_id);
                (ty_id, val_id)
            }
            ResolveFuncResult::Preset(preset_err) => return Err(preset_err.into()),
        };

        let info = ResolveCallSuccess::Info(final_ty_id, Some(val_id));
        Ok((info, NeedsConstEvalState::Remove))
    }

    /// Helper that checks for dependency cycle
    /// * parent_sym_id: The root symbol being evaluated as an expr.
    /// (i.e. "let x = 3 + y" would mean x is the root and y would be `found_sym_id`)
    /// * found_sym_id: A symbol that was found during expression evaluation, which innately is
    /// always a candidate for being circular.
    fn check_cycle(
        &self,
        parent_sym_id: SymbolId,
        found_sym_id: SymbolId,
        env: &ResolverEnv,
    ) -> Result<(), PresetErr> {
        // If `found_sym_id` can reach `parent_sym_id`, adding the new reference
        // would close a cycle.
        let mut stack: Vec<SymbolId> = vec![found_sym_id];
        let mut visited: Vec<SymbolId> = Vec::new();

        while let Some(current) = stack.pop() {
            // Directly checking if a cycle was had
            if current == parent_sym_id {
                let current_sym = &self.compiler.syms[parent_sym_id];
                let current_name = self.interner.extract_utf8_str(current_sym.name_id);
                let current_ast_id = current_sym.ast_id.expect(USER_SYMBOL_EXPECTED);

                let cycled_sym = &self.compiler.syms[found_sym_id];
                let cycled_ast_id = cycled_sym.ast_id.expect(USER_SYMBOL_EXPECTED);
                let cycled_name = self.interner.extract_utf8_str(cycled_sym.name_id);

                let cycled_span = env.ast_info.get_name_span(cycled_ast_id);
                let current_span = env.ast_info.get_name_span(current_ast_id);

                let core_msg = format!(
                    "`{}` depends on itself through `{}`",
                    current_name, cycled_name
                );

                let src_diag = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                )
                .add_annotation(
                    cycled_span,
                    AnnotationKind::Secondary,
                    "this has no value yet".to_string().into(),
                )
                .add_annotation(
                    current_span,
                    AnnotationKind::Primary,
                    format!("uses `{cycled_name}` before it has a value").into(),
                );

                return Err(PresetErr::General(src_diag));
            }

            if visited.contains(&current) {
                continue;
            }
            visited.push(current);

            // Find every symbol that `current` depends on by scanning the pending queue.
            for (sym_id, pending_sym) in &self.ty_ctx.sym_queue {
                for pending_expr in &pending_sym.pending_exprs {
                    if let PendingExprKind::Parent(parent_base) = &pending_expr.kind {
                        if parent_base.parent_sym_id == current {
                            stack.push(*sym_id);
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Unknown or invalid directives produce a `PresetErr` which is returned alongside any
    /// successfully resolved directive ids.
    fn handle_unparameterized_directives(
        &self,
        abs_directives: &[AbstractDirectiveUnparameterized],
        env: &ResolverEnv,
    ) -> (Vec<SpannedContainer<DirectiveId>>, PresetErrReturn) {
        let mut directive_ids = Vec::with_capacity(abs_directives.len());
        let mut preset_errs = Vec::new();

        for abs_directive in abs_directives {
            match resolution::resolve_unparameterized_directive(abs_directive) {
                Some(direct) => {
                    let directive_id = compiler_consts::directive_to_id_const(&direct);
                    let sp_directive_id =
                        SpannedContainer::new(directive_id, abs_directive.sp_name_id.span);
                    directive_ids.push(sp_directive_id);
                }
                None => {
                    let preset_err = PresetErr::UnknownDirective(abs_directive.sp_name_id.clone());
                    preset_errs.push(preset_err);
                }
            }
        }

        (directive_ids, preset_errs.into())
    }

    // Looks a lot like a method.
    fn handle_needs_const_eval_state(
        tracker: &mut HashSet<NeedsConstEval>,
        state: NeedsConstEvalState,
        needs_const_eval: NeedsConstEval,
    ) {
        match state {
            NeedsConstEvalState::Store => {
                tracker.insert(needs_const_eval);
            }
            NeedsConstEvalState::Remove => {
                tracker.remove(&needs_const_eval);
            }
            NeedsConstEvalState::NoAction => (),
        };
    }
}

#[derive(Clone, Copy)]
struct RegisterExprContext<'a> {
    // Is `Option` because not all expressions being registered are attached to variables.
    // So, in "let x = y" we would want the `SymbolId` of `x` to check for cyclic deps, but if
    // we were just typing "[x, y]" there are no cycles because there is no assignment
    /// In `struct A {b: i32}` the `A` is `parent_sym_id_opt`. Top level source.
    parent_sym_id_opt: Option<SymbolId>,
    /// Needed so that `self` usage can be applied correctly.
    ///
    /// For example, `struct A {b: i32 [self == 2]}` Cannot give `parent_sym_id_opt` to it since
    /// type `A` is the wrong type, we instead want the `i32` from the member id `b` holds which
    /// would yield the correct type.
    memb_id_opt: Option<MemberId>,
    // Only usable with something like, alias(x: Integer) where x is local, not section local
    // overall like front->
    local_scope_id: Option<ScopeId>,
    /// For privacy checks
    initial_associated_scope: AssociatedScopeKind,
    current_associated_scope: AssociatedScopeKind,
    lookup_pat: ScopeLookupPattern,
    scope_type: ScopeType,
    env: &'a ResolverEnv<'a>,
    flags: RegisterExprFlags,
}

impl<'a> RegisterExprContext<'a> {
    fn new(
        parent_sym_id_opt: Option<SymbolId>,
        memb_id_opt: Option<MemberId>,
        local_scope_id: Option<ScopeId>,
        associated_scope: AssociatedScopeKind,
        lookup_pat: ScopeLookupPattern,
        scope_type: ScopeType,
        env: &'a ResolverEnv<'a>,
        flags: RegisterExprFlags,
    ) -> Self {
        Self {
            parent_sym_id_opt,
            memb_id_opt,
            local_scope_id,
            initial_associated_scope: associated_scope,
            current_associated_scope: associated_scope,
            lookup_pat,
            scope_type,
            env,
            flags,
        }
    }
}

#[derive(Clone, Copy)]
struct RegisterExprFlags {
    flags: u32,
}

// maybe macro this construct
impl RegisterExprFlags {
    /// Default flag set
    pub const FLAG_DEFAULT: RegisterExprFlags = Self::new(1 << 1);
    /// If `self` usage is allowed
    pub const FLAG_ALLOWS_SELF: RegisterExprFlags = Self::new(1 << 2);

    pub const fn new(flags: u32) -> Self {
        Self { flags }
    }

    /// If `self` usage is allowed
    pub const fn allows_self(self) -> bool {
        (self.flags & Self::FLAG_ALLOWS_SELF.flags) != 0
    }
}

enum ResolveCallSuccess {
    /// There exists at least 1 unknown type from either the caller or args so no level of
    /// inference is possible.
    None,
    /// Function is known at this point
    Info(TypeId, Option<ValueId>),
}

enum NeedsConstEvalState {
    Store,
    Remove,
    NoAction,
}
