use chrn_utils::{
    id_types::{AstId, ExprId, FreeExprId, SymbolId, TypeId, ValueId, ValueInfoId},
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};

use crate::{
    lookup::scopes::scopes_concepts::ScopeType,
    parser::ast::ast_concepts::{BinaryOp, UnaryOp},
    script_compiler::ScriptCompiler,
    semantic::hir::hir_symbols::SymbolOrigin,
};

// Entire arena for a single new concept that lets you do something you can already
// do
/// AstExpr that was unnamed HIR
#[derive(Debug)]
pub struct FreeExprHir {
    pub self_id: FreeExprId,
    /// If `None` after `TypeResolver` then it's resolution failed
    pub sp_expr_id_opt: SpannedContainer<Option<ExprId>>,
    //err span purposes
    /// `AstId` of `self`
    pub ast_id: Option<AstId>,
    pub sym_origin: SymbolOrigin,
    pub scope_origin: ScopeType,
}

impl FreeExprHir {
    pub const fn new(
        self_id: FreeExprId,
        sp_expr_id_opt: SpannedContainer<Option<ExprId>>,
        ast_id: Option<AstId>,
        sym_origin: SymbolOrigin,
        scope_origin: ScopeType,
    ) -> Self {
        Self {
            self_id,
            sp_expr_id_opt,
            ast_id,
            sym_origin,
            scope_origin,
        }
    }
}

// Maybe this should be a member?
#[derive(Debug)]
pub struct Param {
    pub sym_id: SymbolId,
    //FIX: More like "FieldId"
    //
    pub type_id: TypeId,
    // Should become SpanId maybe.
    pub ast_id: AstId,
}

impl Param {
    pub fn new(sym_id: SymbolId, type_id: TypeId, ast_id: AstId) -> Param {
        Param {
            sym_id,
            type_id,
            ast_id,
        }
    }
}

//TODO: Maybe for arrays, route to `self` so that we aren't cloning an array with data we already have.
//Possibly put in exprhir the self part, where inputs has the source of truth.
#[derive(Debug)]
pub struct ResolvedExpr {
    /// Type of expr
    pub type_id: TypeId,
    /// `ExprHir` of `self`
    pub expr_hir: ExprHir,
    /// What other exprs this expr is dependent on
    pub inputs: Vec<ExprId>,
    /// Whether or not there is a symbol higher upon the tree of exprs.
    /// A user MUST be set for dependency tracking to work at all.
    ///
    /// User -> User -> None
    pub user: Option<ExprId>,
    pub meta: ResolvedExprMetadata,
    /// Value metadata associated with `Self`, if any.
    pub val_info_id: ValueInfoId,
}

impl ResolvedExpr {
    pub fn new(
        type_id: TypeId,
        expr_hir: ExprHir,
        val_info_id: ValueInfoId,
        meta: ResolvedExprMetadata,
        inputs: Vec<ExprId>,
    ) -> ResolvedExpr {
        ResolvedExpr {
            type_id,
            expr_hir,
            inputs,
            meta,
            user: None,
            val_info_id,
        }
    }

    pub fn const_val_id(&self, compiler: &ScriptCompiler) -> Option<ValueId> {
        compiler.val_infos[self.val_info_id].const_val_id
    }
}

#[derive(Debug)]
pub enum ResolvedExprMetadata {
    User(UserResolvedExprMetadata),
    Generated,
}

impl ResolvedExprMetadata {
    pub fn expect_user(&self) -> &UserResolvedExprMetadata {
        match self {
            ResolvedExprMetadata::User(meta) => meta,
            ResolvedExprMetadata::Generated => {
                panic!("Expected `ResolvedExprMetadata::User`, found `{self:?}`")
            }
        }
    }
}

#[derive(Debug)]
pub struct UserResolvedExprMetadata {
    pub span: SourceSpan,
}

impl UserResolvedExprMetadata {
    pub fn new(span: SourceSpan) -> Self {
        Self { span }
    }
}

/// HIR version of `AstExpr`
/// Makes no implication of if the held `ExprId` or `ValueInfoId` contain a const value or not.
#[derive(Debug, Clone)]
pub enum ExprHir {
    // I believe this is literal?
    /// Literal
    LiteralVal(ValueInfoId),
    /// Variable name
    Var(SymbolId),
    // MemberAccess(),
    /// Call operation, e.g., `call(x, y)`
    Call { caller: ExprId, args: Vec<ExprId> },
    /// Unary operation
    Unary { op: UnaryOp, operand: ExprId },
    /// Spans over only `[2]` in `array[2]`
    Index {
        base: ExprId,
        idx: ExprId,
        bracket_span: SourceSpan,
    },
    /// Binary operation
    BinaryExpr {
        lhs: ExprId,
        op: BinaryOp,
        rhs: ExprId,
    },
    // TODO: Decide if ExprHir or inputs should be the owner of this in `ResolvedExpr`
    /// Array of elements, e.g., `[1, 2, 3 ,4]`
    Array(Vec<ExprId>),
    /// Tuple of elements, e.g., `(1, true)`
    Tuple(Vec<ExprId>),
}
