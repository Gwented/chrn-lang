use chrn_utils::{
    id_types::{AstId, ExprId, FreeExprId, SymbolId, TypeId, ValueId, ValueInfoId},
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};

use crate::{
    chrn_compiler::ChrnCompiler,
    lookup::scopes::scopes_concepts::ScopeType,
    parser::ast::ast_concepts::{BinaryOp, UnaryOp},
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
    pub ty_id: TypeId,
    // Should become SpanId maybe.
    pub ast_id: AstId,
}

impl Param {
    pub fn new(sym_id: SymbolId, ty_id: TypeId, ast_id: AstId) -> Param {
        Param {
            sym_id,
            ty_id,
            ast_id,
        }
    }
}

//TODO: Maybe for arrays, route to `self` so that we aren't cloning an array with data we already have.
//Possibly put in exprhir the self part, where inputs has the source of truth.
#[derive(Debug)]
pub struct ResolvedExpr {
    /// Type of expr
    pub ty_id: TypeId,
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
        ty_id: TypeId,
        expr_hir: ExprHir,
        val_info_id: ValueInfoId,
        meta: ResolvedExprMetadata,
        inputs: Vec<ExprId>,
    ) -> ResolvedExpr {
        ResolvedExpr {
            ty_id,
            expr_hir,
            inputs,
            meta,
            user: None,
            val_info_id,
        }
    }

    pub fn const_val_id(&self, compiler: &ChrnCompiler) -> Option<ValueId> {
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
    // Remove `ValueInfoId`? Already stored with `ResolvedExpr`
    /// Literal
    LiteralVal(ValueInfoId),
    /// Variable name
    Var(SymbolId),
    // MemberAccess(),
    /// Call operation, e.g., `call(x, y)`
    Call { caller: ExprId, args: Vec<ExprId> },
    /// Unary operation
    Unary { op: UnaryOp, operand: ExprId },
    Index {
        base: ExprId,
        idx: ExprId,
        /// Spans over only `[2]` in `array[2]`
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
    /// `self`
    Self_,
}

pub(crate) enum DescendTreeReturn {
    One(ExprId),
    Many(Vec<ExprId>),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum DescendTreeDepth {
    Depth(u32),
    Fully,
}

impl ExprHir {
    // Maybe don't do this
    /// Goes down tree to the extent `depth_opt` requests and returns all relevant expr ids.
    /// For example, `2 + 3 + 4` will will return 3 expr ids since 2,3 and 4 represent the bottom of
    /// the tree respectively.
    pub(crate) fn descend_tree(
        compiler: &ChrnCompiler,
        expr_id: ExprId,
        depth_opt: DescendTreeDepth,
        depth: u32,
    ) -> DescendTreeReturn {
        let expr = &compiler.exprs[expr_id];

        match &expr.expr_hir {
            ExprHir::Array(_)
            | ExprHir::Tuple(_)
            | ExprHir::LiteralVal(_)
            | ExprHir::Self_
            // Maybe?
            | ExprHir::Call { .. }
            // Maybe?
            | ExprHir::Index { .. }
            | ExprHir::Var(_) => {
                return DescendTreeReturn::One(expr_id);
            }
            ExprHir::Unary { operand, .. } => {
                dbg!(&compiler.exprs[*operand], depth);
                Self::descend_tree(compiler, *operand, depth_opt, depth + 1)
            },
            ExprHir::BinaryExpr { lhs, rhs, .. } => {
                let l = Self::descend_tree(compiler, *lhs, depth_opt, depth + 1);
                let r = Self::descend_tree(compiler, *rhs, depth_opt, depth + 1);
                let mut many = Vec::with_capacity(2);
                match l {
                    DescendTreeReturn::One(expr_id) => many.push(expr_id),
                    DescendTreeReturn::Many(mut expr_ids) => many.append(&mut expr_ids),
                }
                match r {
                    DescendTreeReturn::One(expr_id) => many.push(expr_id),
                    DescendTreeReturn::Many(mut expr_ids) => many.append(&mut expr_ids),
                }
                DescendTreeReturn::Many(many)
            }
        }
    }

    /// Returns `true` if `Self` == `ExprHir::Self_`
    pub fn is_self(&self) -> bool {
        match self {
            ExprHir::Self_ => true,
            _ => false,
        }
    }
}
