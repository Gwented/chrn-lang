use std::collections::{HashMap, HashSet};

use chrn_utils::{
    id_types::{ExprId, SourceId, SymbolId, ValueInfoId},
    intern::Intern,
    source_utils::source_diagnostic::SourceDiagnosticSummary,
};

use crate::{
    chrn_compiler::ChrnCompiler, chrn_config::ChrnConfig, resolvers::resolver_env::ResolverEnv,
    semantic::compilation_unit::CompilationUnit,
};

// The idea here is to store a symbol that points to an expression at the bottom of a tree.
// So, let y = x + 2 would store x in the symbol queue, and he expression id "x" within this
// expression, basically marking where to start from as to avoid starting at the symbol level.
//
// When let x = 2 happens, x is searched for in the queue, we see the expression id for the x in
// y = x + 2, so now it traverses down, sees expression add, resolves the add, then stops whenever
// there are no more users.
#[derive(Debug)]
pub struct TypeContext {
    /// When `true` represents new information being found, which means `sym_queue`
    /// should be checked for any new resolution.
    pub(super) needs_check: bool,
    /// Stores values that should emit an error if not resolvable at comptime
    pub(super) needs_const_eval: HashSet<NeedsConstEval>,
    /// Queue of symbols that another symbol depends on which has not been resolved yet.
    /// Example: If we have, "let y = x + 2" we do not know the value of x yet, so x is stored as a
    /// symbol that is unresolved, y is pushed as a symbol that will be resolved later within the
    /// user_queue.
    pub(super) sym_queue: HashMap<SymbolId, PendingSymbol>,
}

impl TypeContext {
    pub fn new() -> TypeContext {
        TypeContext {
            needs_check: false,
            needs_const_eval: HashSet::new(),
            sym_queue: HashMap::new(),
        }
    }

    // This explanation is confusing! You're right it is kinda confusing.
    /// Takes the symbol that is pending and the expression that is pending.
    /// This method is intended to prevent boiler-plate of checking if the symbol exists inside
    /// `pending_exprs` each time
    pub(super) fn store_pending_expr(&mut self, sym_id: SymbolId, pending_expr: PendingExpr) {
        if let Some(pending_sym) = self.sym_queue.get_mut(&sym_id) {
            pending_sym.pending_exprs.push(pending_expr);
        } else {
            let pending_sym = PendingSymbol::new(vec![pending_expr]);
            self.sym_queue.insert(sym_id, pending_sym);
        }
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct NeedsConstEval {
    pub(super) expr_id: ExprId,
    /// So reporting can be properly routed if not resolved in time
    pub(super) src_id: SourceId,
}

impl NeedsConstEval {
    pub(super) fn new(expr_id: ExprId, src_id: SourceId) -> Self {
        Self { expr_id, src_id }
    }
}

/// Helper for `try_resolve_pending`
pub(super) struct PendingEnv<'a> {
    pub compiler: &'a mut ChrnCompiler,
    pub cfg: &'a mut ChrnConfig,
    pub summary: &'a mut SourceDiagnosticSummary,
    pub needs_const_eval: &'a mut HashSet<NeedsConstEval>,
    pub interner: &'a mut Intern,
}

impl<'a> PendingEnv<'a> {
    pub(super) fn new(
        compiler: &'a mut ChrnCompiler,
        cfg: &'a mut ChrnConfig,
        summary: &'a mut SourceDiagnosticSummary,
        needs_const_eval: &'a mut HashSet<NeedsConstEval>,
        interner: &'a mut Intern,
    ) -> Self {
        Self {
            compiler,
            cfg,
            needs_const_eval,
            summary,
            interner,
        }
    }
}

// Mainly exists so that metadata can be associated with `Symbol` without making every expr own
// it's own resolved state.
// Would just be noise and wasted byte padding outside of type resolution.
/// Represents a symbol that has users but isn't resolved yet.
/// For `x := y y := 3`, since `y` isn't known yet `y` will be set as `PendingSymbol`, and
/// the x := y expr itself will be put in `PendingExpr` so that when `y` is resolved the expr the
/// variable `x` is pointing to will be mutated to being resolved as well.
#[derive(Debug)]
pub(super) struct PendingSymbol {
    pub(super) has_const_val: bool,
    pub(super) has_resolved_ty: bool,
    /// All symbols the user is waiting on.
    pub(super) pending_exprs: Vec<PendingExpr>,
}

impl PendingSymbol {
    pub(super) fn new(pending_exprs: Vec<PendingExpr>) -> PendingSymbol {
        PendingSymbol {
            has_const_val: false,
            has_resolved_ty: false,
            pending_exprs,
        }
    }
}

/// Struct to represent an expr that any amount of other expression are waiting for so that they can
/// be resolved.
#[derive(Debug)]
pub(super) struct PendingExpr {
    pub(super) pending_id: ExprId,
    /// So reporting can be properly routed if not resolved
    pub(super) src_id: SourceId,
    pub(super) kind: PendingExprKind,
}

/// Encodes all possible expr kinds that require different handling
#[derive(Debug)]
pub(super) enum PendingExprKind {
    Parent(ParentStateBase),
    Standing(StandingExprState),
}

/// Expr that is pending but has no parent ties to update.
///
/// For example, something like an array with [x,y,z] cannot have a cycle
/// because there is no parent.
///
/// It's only responsibility is to wait for resolution and update accordingly.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum StandingExprState {
    Unresolved,
    Resolved {
        has_resolved_ty: bool,
        has_const_val: bool,
    },
    Error,
}

impl PendingExpr {
    pub(super) fn new(pending_id: ExprId, src_id: SourceId, kind: PendingExprKind) -> PendingExpr {
        PendingExpr {
            pending_id,
            src_id,
            kind,
        }
    }
}

/// Parent state intended to guide resolution and be changed by the child expression's
/// themselves.
#[derive(Debug)]
pub(super) struct ParentStateBase {
    pub(super) parent_sym_id: SymbolId,
    pub(super) state: ParentState,
}

impl ParentStateBase {
    pub(super) fn new(parent_sym_id: SymbolId, state: ParentState) -> Self {
        Self {
            parent_sym_id,
            state,
        }
    }
}

// -- HELPERS --
/// State of parent expression intended guide resolution and be changed by the child expression's
/// themselves
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum ParentState {
    /// Parent has no resolved type and value.
    Unresolved,
    ///
    Resolved {
        has_resolved_ty: bool,
        has_const_val: bool,
    },
    ///
    Notified {
        has_resolved_ty: bool,
        has_const_val: bool,
    },
    Error,
}

/// Helper struct for transporting parent-related data
#[derive(Debug)]
pub(super) struct ParentInfo {
    /// The parent's `SymbolId` that is stored as pending
    pub pending_sym_id: SymbolId,
    pub has_resolved_ty: bool,
    pub has_const_val: bool,
}

impl ParentInfo {
    pub(super) fn new(
        pending_sym_id: SymbolId,
        has_resolved_ty: bool,
        has_const_val: bool,
    ) -> ParentInfo {
        ParentInfo {
            pending_sym_id,
            has_resolved_ty,
            has_const_val,
        }
    }
}
