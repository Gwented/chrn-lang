use chrn_utils::{
    id_types::InternedIdUTF8, source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};

use crate::{
    lexer::notations::{FloatNotation, IntegerNotation},
    parser::ast::ast_concepts::{AbstractMemberAccess, BinaryOp, Unary},
};

/// Ast created expr
/// Makes no guarantee of values contained being in a valid sequence or not, only that there is
/// valid expr composition.
/// For example, an array could have `[1, "2", '3']`.
#[derive(Debug)]
pub enum AstExpr {
    /// Variable name
    Var(InternedIdUTF8),
    /// Static access operation, e.g., `first::second::third::`
    StaticAccess(Vec<SpannedContainer<PathSegment>>),
    Bool(bool),
    Integer(InternedIdUTF8, IntegerNotation),
    Float(InternedIdUTF8, FloatNotation),
    Str(InternedIdUTF8),
    /// `self` is a runtime supplied value
    Self_,
    /// Character type such as 'c'
    Char(char),
    /// Call operation, e.g., `call(x, y)`
    Call {
        caller: Box<SpannedContainer<AstExpr>>,
        args: Vec<SpannedContainer<AstExpr>>,
    },
    /// Method call operation, e.g., `thing.method(x, y)`
    MethodCall {
        receiver: Box<SpannedContainer<AstExpr>>,
        method: InternedIdUTF8,
        method_span: SourceSpan,
        args: Vec<SpannedContainer<AstExpr>>,
    },
    // maybe rename MemberAccessField for distinction?
    /// Member access operation using '.', e.g., `thing.member`
    MemberAccess(AbstractMemberAccess),
    /// Indexing operation, e.g., `array[i]`
    Index {
        base: Box<SpannedContainer<AstExpr>>,
        idx_expr: Box<SpannedContainer<AstExpr>>,
        /// Spans over only `[2]` in `array[2]`
        bracket_span: SourceSpan,
    },
    /// Unary operation
    Unary(Unary),
    /// Binary operation
    BinaryExpr {
        lhs: Box<SpannedContainer<AstExpr>>,
        op: BinaryOp,
        rhs: Box<SpannedContainer<AstExpr>>,
    },
    /// Array of elements, e.g., `[1, 2, 3 ,4]`
    Array(ArrayExpr),
    /// Tuple of expressions, e.g., `(1, "two")`
    Tuple(Vec<SpannedContainer<AstExpr>>),
}

#[derive(Debug)]
pub(crate) struct CallExpr {
    pub(crate) name_id: InternedIdUTF8,
    pub(crate) spanned_expr: Vec<SpannedContainer<AstExpr>>,
}

impl CallExpr {
    pub(crate) fn new(
        name_id: InternedIdUTF8,
        spanned_expr: Vec<SpannedContainer<AstExpr>>,
    ) -> CallExpr {
        CallExpr {
            name_id,
            spanned_expr,
        }
    }
}

#[derive(Debug)]
pub struct ArrayExpr {
    pub elements: Vec<SpannedContainer<AstExpr>>,
}

impl ArrayExpr {
    pub fn new(elements: Vec<SpannedContainer<AstExpr>>) -> ArrayExpr {
        ArrayExpr { elements }
    }
}

#[derive(Debug)]
pub enum TypeExpr {
    Var(InternedIdUTF8),
    Path(Vec<SpannedContainer<PathSegment>>),
    Generic(AbstractGeneric),
}

//TODO: Do we give this `Expr`? It's supposed to be a generic thing that could have anything in
//between so?
#[derive(Debug)]
pub enum PathSegment {
    Ident(InternedIdUTF8),
    Generic(AbstractGeneric),
}

// impl PathSegment {
//     pub fn as_type_expr_ref(&self) -> TypeExpr {
//         match self {
//             PathSegment::Ident(interned_id) => &TypeExpr::Var(*interned_id),
//             PathSegment::Generic(generic) => TypeExpr::Generic(&generic),
//         }
//     }
// }

#[derive(Debug)]
pub struct AbstractGeneric {
    pub base: InternedIdUTF8,
    // Change to tuple or something alike since max 2?
    pub inputs: Vec<SpannedContainer<TypeExpr>>,
}

impl AbstractGeneric {
    pub fn new(base: InternedIdUTF8, inputs: Vec<SpannedContainer<TypeExpr>>) -> AbstractGeneric {
        AbstractGeneric { base, inputs }
    }
}
