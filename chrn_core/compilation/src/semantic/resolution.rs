//! General resolution functions

use chrn_utils::id_types::{ExprId, SymbolId};
use chrn_utils::intern::{Intern, UTF8Tag};
pub(crate) mod resolution_concepts;
pub(crate) mod resolution_helpers;

use chrn_utils::source_utils::source_diagnostic::annotations::AnnotationKind;
use chrn_utils::source_utils::source_diagnostic::{DiagnosticLevel, SourceDiagnostic};
use chrn_utils::{
    id_types::TypeId, intern, source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};
use dashu_float::DBig;
use dashu_int::IBig;
use lang::types::builtins::{BuiltinType, BuiltinTypeKind};

use crate::chrn_config::ChrnConfig;
use crate::parser::ast::ast_concepts::BinaryOp;
use crate::semantic::arbitraries::{ArbitraryFloatKind, ArbitraryIntKind};
use crate::semantic::evaluator::{self, BinaryOpResult};
use crate::semantic::hir::hir_symbols::{BuiltinFuncKind, hir_funcs};
use crate::semantic::preset_reporter::preset_err::PresetErr;
use crate::semantic::resolution::resolution_concepts::{FoundStaticAccessInfo, ResolveFuncResult};
use crate::semantic::values::{CONST_VALUE_EXPECTED, Value};
use crate::{
    chrn_compiler::ChrnCompiler,
    lookup::scopes::{
        self,
        scopes_concepts::{
            AssociatedScopeKind, ScopeLookupPattern, ScopeLookupPreferenceFlags, ScopeType,
            SymbolLookupOutput,
        },
    },
    parser::ast::{
        ast_concepts::AbstractDirectiveUnparameterized,
        ast_exprs::{AbstractGeneric, PathSegment, TypeExpr},
    },
    resolvers::resolver_env::ResolverEnv,
    semantic::{
        hir::{
            hir_concepts::{BuiltinTypeInfo, Type, TypeInfo},
            hir_directives::DirectiveUnparameterized,
            hir_symbols::{Symbol, SymbolKind, SymbolOrigin},
        },
        resolution::resolution_concepts::{StaticAccessOption, StaticAccessResult, TypeExprResult},
    },
};
/// - associated_scope: The environment to search in
/// - sp_ty_expr: The current type expression
/// - scope_type: The ScopeType environment
/// - lookup_pattern: The type of lookup which is recursively changed depending on if a direct
/// member access is being searched, or if a library such as core can be searched externally.
pub fn resolve_type_expr(
    compiler: &mut ChrnCompiler,
    associated_scope: AssociatedScopeKind,
    sp_ty_expr: &SpannedContainer<TypeExpr>,
    scope_type: ScopeType,
    lookup_pat: ScopeLookupPattern,
    env: &ResolverEnv,
) -> TypeExprResult {
    //WARN: This system is starting to feel al ittle dangerous. If any place even slightly messes up
    //their preferences and happens to match with `core` in naming it's always going to pick the
    //last `core` one which is likely the wrong one.
    let lookup_pref = ScopeLookupPreferenceFlags::new(Some(
        ScopeLookupPreferenceFlags::TYPE | ScopeLookupPreferenceFlags::NAMESPACE,
    ));
    match &sp_ty_expr.inner {
        TypeExpr::Var(name_id) => {
            let sp_name_id = SpannedContainer::new(*name_id, sp_ty_expr.span);

            //NOTE: Should encode that, it prefers a namespace over a type,
            match scopes::find_sym_id(
                compiler,
                associated_scope,
                *name_id,
                scope_type,
                lookup_pat,
                lookup_pref,
            ) {
                Some(SymbolLookupOutput { found_sym_id, .. }) => {
                    let found_sym = &compiler.syms[found_sym_id];
                    match found_sym.kind {
                        SymbolKind::Type(ty_id) => {
                            let sym = &compiler.syms[found_sym_id];

                            // If the symbol being looked up is private and the owner isn't the current
                            // module then failed
                            // Should probably return the type id with it since this isn't
                            // supposed to assume any errors
                            if let SymbolOrigin::Module(mod_origin_id) = sym.sym_origin {
                                if sym.is_priv && mod_origin_id != env.current_mod {
                                    return TypeExprResult::PrivateTypeAccess {
                                        sp_found_ty_id: SpannedContainer::new(
                                            ty_id,
                                            sp_ty_expr.span,
                                        ),
                                        found_sym_id,
                                        current_mod_id: env.current_mod,
                                    };
                                }
                            }

                            TypeExprResult::Type(ty_id)
                        }
                        SymbolKind::Namespace | SymbolKind::Variable(_) => {
                            //TODO: Declaration span for this?
                            return TypeExprResult::NotAType {
                                found_sym_id,
                                sp_name_id,
                                scope_found_in: associated_scope,
                            };
                        }
                        // NOTE:
                        // External types are too restricted to their particular scope that this is
                        // not actually possible. `override` doesn't have access to type expression
                        // declarations.
                        // This is IMPOSSIBLE to reach unless extern types become some general type
                        // usable, which would be against the language's intent.
                        SymbolKind::ExternType(_) => unreachable!(),
                    }
                }
                None => {
                    return TypeExprResult::SymbolNotFound(sp_name_id, associated_scope);
                }
            }
        }
        TypeExpr::Generic(generic) => resolve_generic(
            compiler,
            generic,
            associated_scope,
            sp_ty_expr.span,
            scope_type,
            env,
        ),
        TypeExpr::Path(sp_path_segs) => {
            let info = match resolve_static_access(
                compiler,
                sp_path_segs,
                associated_scope,
                scope_type,
                lookup_pref,
                StaticAccessOption::Type,
            ) {
                StaticAccessResult::Found(info) => info,
                other => return TypeExprResult::StaticAccessFailure(other),
            };

            let last_segment = &sp_path_segs[sp_path_segs.len() - 1];

            match &last_segment.inner {
                PathSegment::Ident(interned_id) => {
                    // Is this a sign that resolve_type_expr should have an identifier only version
                    // which doesn't need this translation layer and instead is just a spanned container?
                    let inline_ty_expr =
                        SpannedContainer::new(TypeExpr::Var(*interned_id), last_segment.span);

                    resolve_type_expr(
                        compiler,
                        info.associated_scope,
                        &inline_ty_expr,
                        scope_type,
                        info.lookup_pat_found_in,
                        env,
                    )
                }
                PathSegment::Generic(generic) => {
                    //This avoids turning the generic into a new owned type expr by giving the
                    //generic a specific resolution function, which isn't under a generic
                    //requirement for an owned `TypeExpr`
                    return resolve_generic(
                        compiler,
                        generic,
                        info.associated_scope,
                        sp_ty_expr.span,
                        scope_type,
                        env,
                    );
                }
            }
        }
    }
}

// I don't think this can use the .variant_to_preset_err()
/// Generic-specific resolution function
fn resolve_generic(
    compiler: &mut ChrnCompiler,
    // Span me a new container
    generic: &AbstractGeneric,
    associated_scope: AssociatedScopeKind,
    ty_expr_span: SourceSpan,
    scope_type: ScopeType,
    env: &ResolverEnv,
) -> TypeExprResult {
    match BuiltinTypeKind::try_from_interned_id(generic.base.inner()) {
        Some(kind) => match kind {
            BuiltinTypeKind::List | BuiltinTypeKind::Set => {
                if generic.inputs.len() != 1 {
                    return TypeExprResult::InvalidGenericArgCount {
                        base: generic.base,
                        expected: 1,
                        inputs_span: ty_expr_span,
                    };
                }

                let inner = match resolve_type_expr(
                    compiler,
                    associated_scope,
                    &generic.inputs[0],
                    scope_type,
                    ScopeLookupPattern::NoRestrictions,
                    env,
                ) {
                    TypeExprResult::Type(tid) => tid,
                    other => return other,
                };
                //TEST:

                let sym_id = compiler.syms.make_id();
                let ty_id = compiler.types.make_id();

                let (interned_id, ty) = if kind == BuiltinTypeKind::List {
                    let ty = Type::BuiltinTypeInfo(BuiltinTypeInfo::new(BuiltinType::List(inner)));
                    (intern::INTERNED_LIST, ty)
                } else {
                    let ty = Type::BuiltinTypeInfo(BuiltinTypeInfo::new(BuiltinType::Set(inner)));
                    (intern::INTERNED_SET, ty)
                };

                //WARN: Definitely not sure about this setup
                let sym = Symbol::new(
                    interned_id,
                    sym_id,
                    None,
                    SymbolOrigin::Module(env.current_mod),
                    true,
                    None,
                    ScopeType::Compiler,
                    SymbolKind::Type(ty_id),
                );

                //WARN: Still not sure about this
                let ty_info = TypeInfo::new(ty, compiler.intrinsic_registry.core_mod_id);
                compiler.types.push(ty_info);
                compiler.syms.push(sym);

                return TypeExprResult::Type(ty_id);
            }
            BuiltinTypeKind::Tuple => {
                let mut elems: Vec<TypeId> = Vec::with_capacity(generic.inputs.len());

                for input in &generic.inputs {
                    match resolve_type_expr(
                        compiler,
                        associated_scope,
                        input,
                        scope_type,
                        ScopeLookupPattern::NoRestrictions,
                        env,
                    ) {
                        TypeExprResult::Type(tid) => elems.push(tid),
                        other => return other,
                    }
                }

                let sym_id = compiler.syms.make_id();
                let ty_id = compiler.types.make_id();

                //WARN: Definitely not sure about this setup
                let sym = Symbol::new(
                    intern::INTERNED_TUPLE,
                    sym_id,
                    None,
                    SymbolOrigin::Module(env.current_mod),
                    true,
                    None,
                    ScopeType::Compiler,
                    SymbolKind::Type(ty_id),
                );

                let tuple = Type::BuiltinTypeInfo(BuiltinTypeInfo::new(BuiltinType::Tuple(elems)));

                let ty_info = TypeInfo::new(tuple, compiler.intrinsic_registry.core_mod_id);
                compiler.types.push(ty_info);
                compiler.syms.push(sym);

                return TypeExprResult::Type(ty_id);
            }
            BuiltinTypeKind::Map => {
                if generic.inputs.len() != 2 {
                    return TypeExprResult::InvalidGenericArgCount {
                        base: generic.base,
                        expected: 2,
                        inputs_span: ty_expr_span,
                    };
                }

                let key = match resolve_type_expr(
                    compiler,
                    AssociatedScopeKind::Module(env.current_mod),
                    &generic.inputs[0],
                    scope_type,
                    ScopeLookupPattern::NoRestrictions,
                    env,
                ) {
                    TypeExprResult::Type(tid) => tid,
                    other => return other,
                };

                let val = match resolve_type_expr(
                    compiler,
                    AssociatedScopeKind::Module(env.current_mod),
                    &generic.inputs[1],
                    scope_type,
                    ScopeLookupPattern::NoRestrictions,
                    env,
                ) {
                    TypeExprResult::Type(tid) => tid,
                    other => return other,
                };

                //TEST: TEST:
                let sym_id = compiler.syms.make_id();
                let ty_id = compiler.types.make_id();

                let sym = Symbol::new(
                    intern::INTERNED_MAP,
                    sym_id,
                    None,
                    SymbolOrigin::Module(env.current_mod),
                    true,
                    None,
                    // Compiler generated but user created...
                    // Not sure about this one buddy
                    ScopeType::Compiler,
                    SymbolKind::Type(ty_id),
                );

                let map = Type::BuiltinTypeInfo(BuiltinTypeInfo::new(BuiltinType::Map(key, val)));

                let ty_info = TypeInfo::new(map, compiler.intrinsic_registry.core_mod_id);
                compiler.types.push(ty_info);
                compiler.syms.push(sym);

                return TypeExprResult::Type(ty_id);
            }
            _ => (),
        },
        None => (),
    }

    TypeExprResult::UnknownGenericIdent(SpannedContainer::new(generic.base, ty_expr_span))
}

// Should privacy cause termination or just leave metadata which contains the symbol blocker if
// privacy is an issue, otherwise returns the final scope? That sounds better.
// The `scopes.rs` functions can't report privacy issues because given `other::thing::VALUE`, if
// `thing` is private in module `other`, the scopes function won't actually know because it's just
// performing a lookup. It's not going into a namespace or anything.
/// Traverses scopes inside of static access.
///
/// Takes in the segments to traverse, scope to start in, scope type for scoping rules, and
/// whether or not type expression restrictions should be applied.
/// - sp_path_segs: Segments that will be traversed
/// - current_scope: Scope environment to start in
/// - scope_type: ScopeType environment
/// - opt: What rules should be applied for when to return a particular result, given a value or
/// type only setting.
///
/// NOTE: If `sp_path_seg.len()` == 1, `current_scope` is returned as `AssociatedScopeKind`,
/// resulting in a no-op. This is done because if there is no `::` after the current segment,
/// then going further does no real help for resolution.
pub fn resolve_static_access(
    compiler: &ChrnCompiler,
    sp_path_segs: &[SpannedContainer<PathSegment>],
    initial_scope: AssociatedScopeKind,
    scope_type: ScopeType,
    lookup_pref: ScopeLookupPreferenceFlags,
    opt: StaticAccessOption,
) -> StaticAccessResult {
    let mut current_scope = initial_scope;
    let mut current_lookup_pat = ScopeLookupPattern::NoRestrictions;
    //If the path segment len == 1 this will not do anything because this is not actually
    //accessing anything. Doing this because if we have something like "Thing::Thingy" and either
    //could be a type or symbol, being able to call this without explicitly at the call site
    //skipping sounds like a more valid argument than, if you call this without accounting for that
    //your system breaks. For example in the intrinsic scope "JAVA" if "JAVA {}" is typed, it goes
    //into the namespace of JAVA as though it acutally had access used, but in reality it should be
    //a no-op.
    if sp_path_segs.len() == 1 {
        let info = FoundStaticAccessInfo::new(current_scope, ScopeLookupPattern::NoRestrictions);
        return StaticAccessResult::Found(info);
    }

    // Can't really do this because `other::Person` ENDS at `Person`, so we never actually see if
    // `Person` is from another module and private.
    // Sym id that is private, scope that was ended at when accessing the private one.
    // segment index
    // For tracking when privacy is breached without breaking immediately.
    // let mut in_priv_opt: Option<(SymbolId, usize)> = None;

    for (i, sp_path_seg) in sp_path_segs.iter().enumerate() {
        // Means at most `module::something` was done, so nothing further should have access to
        // more than it's own namespace.
        if i == 1 {
            current_lookup_pat = ScopeLookupPattern::NamespaceOnly;
        }

        match &sp_path_seg.inner {
            PathSegment::Ident(interned_id) => {
                if let Some(SymbolLookupOutput { found_sym_id, .. }) = scopes::find_sym_id(
                    compiler,
                    current_scope,
                    *interned_id,
                    scope_type,
                    current_lookup_pat,
                    lookup_pref,
                ) {
                    let sym = &compiler.syms[found_sym_id];
                    match sym.associated_scope {
                        Some(new_scope) => {
                            // Transitioning to next namespace
                            current_scope = new_scope;

                            // Prevents situations like `core::u8` accessing then namespace inside
                            // `u8` by checking if we are 1 before the end so that we avoid trying
                            // to get a namespace out of the final segment.
                            if i + 2 == sp_path_segs.len() {
                                break;
                            }
                        }
                        None => {
                            // Reached an intermediate static access but no namespace exists, i.e.,
                            // `namespace::no_namespace::last` where `no_namespace` isn't i == len
                            // meaning the full traversal wasn't completed.
                            if i + 1 < sp_path_segs.len() {
                                return StaticAccessResult::NoNamespace(SpannedContainer::new(
                                    *interned_id,
                                    sp_path_seg.span,
                                ));
                            }
                            break;
                        }
                    }
                } else {
                    let prev_seg = if i > 0 {
                        match &sp_path_segs[i - 1].inner {
                            PathSegment::Ident(prev_name_id) => Some(SpannedContainer::new(
                                *prev_name_id,
                                sp_path_segs[i - 1].span,
                            )),
                            PathSegment::Generic(_) => None,
                        }
                    } else {
                        None
                    };

                    return StaticAccessResult::SymNotFound {
                        current_seg: SpannedContainer::new(*interned_id, sp_path_seg.span),
                        prev_seg,
                    };
                }
            }
            PathSegment::Generic(_) if opt == StaticAccessOption::Val => {
                if i + 1 != sp_path_segs.len() {
                    return StaticAccessResult::GenericUsingStaticPath(sp_path_seg.span);
                }
                break;
            }
            PathSegment::Generic(_) => {
                unreachable!("Cannot have generics within expr at the language level");
                // return StaticAccessResult::GenericInExpr(sp_path_seg.span);
            }
        }
    }

    // Since len must be > 1 we know it's `NamespaceOnly`
    let info = FoundStaticAccessInfo::new(current_scope, ScopeLookupPattern::NamespaceOnly);
    StaticAccessResult::Found(info)
}

//TEST:
/// Expects the argument count to have been checked and each argument to have a const value.
///
/// This should NOT be called unless the constraints of the actual function were already checked
/// through `TypeResolver::resolve_call`
pub fn resolve_func(
    compiler: &ChrnCompiler,
    kind: BuiltinFuncKind,
    // Doesn't take in `[ValueId]` since we need spanning info to report.
    args: &[ExprId],
    interner: &mut Intern,
    cfg: &ChrnConfig,
    env: &ResolverEnv,
) -> ResolveFuncResult {
    match kind {
        BuiltinFuncKind::Add
        | BuiltinFuncKind::Sub
        | BuiltinFuncKind::Mult
        | BuiltinFuncKind::Div => {
            let op = match kind {
                BuiltinFuncKind::Add => BinaryOp::Add,
                BuiltinFuncKind::Sub => BinaryOp::Sub,
                BuiltinFuncKind::Mult => BinaryOp::Mult,
                BuiltinFuncKind::Div => BinaryOp::Div,
                _ => unreachable!(),
            };
            // Is invariant based where this shouldn't be used unless prior checks were done so a
            // debug_assert is done instead of a classified error
            debug_assert_eq!(args.len(), 2);
            let lhs_expr = &compiler.exprs[args[0]];
            let rhs_expr = &compiler.exprs[args[1]];

            let lhs_const_val_id = lhs_expr.const_val_id(compiler).expect(CONST_VALUE_EXPECTED);
            let rhs_const_val_id = rhs_expr.const_val_id(compiler).expect(CONST_VALUE_EXPECTED);
            let lhs_const_val = &compiler.vals[lhs_const_val_id];
            let rhs_const_val = &compiler.vals[rhs_const_val_id];

            let lhs_span = lhs_expr.meta.expect_user().span;
            let rhs_span = rhs_expr.meta.expect_user().span;
            let max_bits = cfg.max_numeric_bits();
            // Build the preset here while the operand expressions are available.
            let preset_err = match evaluator::apply_binary_op_with_limit(
                compiler,
                lhs_const_val,
                op,
                rhs_const_val,
                interner,
                max_bits as u64,
            ) {
                BinaryOpResult::Output(val) => return ResolveFuncResult::Val(val),
                res @ BinaryOpResult::Invalid => {
                    let lhs_kind = Type::to_kind(compiler, lhs_expr.ty_id);
                    let rhs_kind = Type::to_kind(compiler, rhs_expr.ty_id);
                    let sp_lhs = SpannedContainer::new(lhs_kind, lhs_span);
                    let sp_rhs = SpannedContainer::new(rhs_kind, rhs_span);
                    res.to_binary_op_mismatch(sp_lhs, lhs_expr.ty_id, sp_rhs, rhs_expr.ty_id, op)
                        .into()
                }
                res @ BinaryOpResult::DivideByZero => {
                    res.to_divide_by_zero(lhs_span, rhs_span).into()
                }
                res @ BinaryOpResult::InvalidShift => {
                    res.to_invalid_shift(lhs_span, rhs_span).into()
                }
                res @ BinaryOpResult::NumericLimitExceeded => {
                    res.to_numeric_limit_exceeded(lhs_span, rhs_span, max_bits)
                }
            };
            ResolveFuncResult::Preset(preset_err)
        }
        BuiltinFuncKind::IsEmpty => {
            hir_funcs::intrinsic_is_empty();
            todo!();
        }
        BuiltinFuncKind::IsWhitespace => todo!(),
        BuiltinFuncKind::Contains => todo!(),
        BuiltinFuncKind::Range => todo!(),
        BuiltinFuncKind::StartsW => todo!(),
        BuiltinFuncKind::EndsW => todo!(),
        BuiltinFuncKind::Equals => todo!(),
        // Function already constrains base > 1
        // Need unbounded log ::::::
        BuiltinFuncKind::Log => {
            let base = &compiler.exprs[args[0]];
            let x = &compiler.exprs[args[1]];
            todo!()
        }
        BuiltinFuncKind::ILog => {
            let base = &compiler.exprs[args[0]];
            let x = &compiler.exprs[args[1]];
            todo!()
        }
        BuiltinFuncKind::Abs => {
            debug_assert_eq!(args.len(), 1);
            let expr = &compiler.exprs[args[0]];
            let val_id = expr.const_val_id(compiler).expect(CONST_VALUE_EXPECTED);
            let val = match &compiler.vals[val_id] {
                Value::ArbitraryInt(val) => {
                    let is_negative = match val {
                        ArbitraryIntKind::I64(v) => *v < 0,
                        ArbitraryIntKind::U64(_) => false,
                        ArbitraryIntKind::BigInt(v) => v < &IBig::ZERO,
                    };
                    if !is_negative {
                        return ResolveFuncResult::ValueId(val_id);
                    }
                    Value::ArbitraryInt(-val)
                }
                Value::ArbitraryFloat(val) => {
                    let is_negative = match val {
                        ArbitraryFloatKind::F64(v) => v.is_sign_negative(),
                        ArbitraryFloatKind::BigFloat(v) => v < &DBig::ZERO,
                    };
                    if !is_negative {
                        return ResolveFuncResult::ValueId(val_id);
                    }
                    Value::ArbitraryFloat(-val)
                }
                _ => unreachable!("abs expects a numeric argument"),
            };
            ResolveFuncResult::Val(val)
        }
        BuiltinFuncKind::StaticAssert | BuiltinFuncKind::Assert => {
            debug_assert_eq!(args.len(), 1);
            let arg_expr = &compiler.exprs[args[0]];
            let arg_const_val_id = arg_expr.const_val_id(compiler).expect(CONST_VALUE_EXPECTED);
            let arg_const_val = &compiler.vals[arg_const_val_id];
            let Value::Bool(ok) = *arg_const_val else {
                unreachable!()
            };

            // What if we just returned nil for fun?
            if ok {
                ResolveFuncResult::ValueId(arg_const_val_id)
            } else {
                // Would this be of use where `{}` is just the full expr?
                // let core_msg = "assertion `{}` failed";
                let core_msg = "assertion failed";
                // What if we had like DELAYED source diagnostic creation to not force env to be somewhere?
                let arg_span = arg_expr.meta.expect_user().span;
                let builder = SourceDiagnostic::builder(
                    None,
                    DiagnosticLevel::Error,
                    core_msg,
                    env.region.src_id,
                )
                .add_annotation(arg_span, AnnotationKind::Primary, None);
                ResolveFuncResult::Preset(PresetErr::General(builder))
            }
        }
        // Need similar len_utf8, len_utf16 char
        // Would take in List, Set, Str, Char, Map
        BuiltinFuncKind::Len => {
            debug_assert_eq!(args.len(), 1);
            let arg_expr = &compiler.exprs[args[0]];
            let arg_const_val_id = arg_expr.const_val_id(compiler).expect(CONST_VALUE_EXPECTED);
            // usize can exceed u64 on wider platforms sooooooooooo
            let len = match &compiler.vals[arg_const_val_id] {
                Value::Char(_) => todo!("len_utf8 n stoof. but that would be different"),
                // What about sets what about setttttttts. WE NEED SETS. SETS AS VALUES FUNCTION OR
                // CONSTRUCTOR YOU CHOOSE.
                // Function? Ok.
                Value::List(value_info_ids) => todo!(),
                Value::InternedStr(id) => interner.extract_utf8_str(*id).len(),
                // Tuple: (k, v) <=> Map. Maybe store as method to just can_be_map which is if 2 types.
                // Or make new_map((k, v), ...)
                Value::Tuple(things) => todo!(),
                Value::RuntimeStr(s) => s.len(),
                _ => unreachable!(),
            };

            let kind = ArbitraryIntKind::from_usize(len);
            ResolveFuncResult::Val(Value::ArbitraryInt(kind))
        }
    }
}

// I KNOW WHAT THIS LOOKS LIKE BUT IT MIGHT BECOME MORE THAN THIS SO IT STILL GETS ITS OWN FUNCTION
/// Resolves directive
pub fn resolve_unparameterized_directive(
    abs_directive: &AbstractDirectiveUnparameterized,
) -> Option<DirectiveUnparameterized> {
    DirectiveUnparameterized::try_from_interned_str(abs_directive.sp_name_id.inner)
}
