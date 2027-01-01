use chrn_utils::{
    PROVEN_INVARIANT,
    id_types::{InternedIdUTF8, ModuleId, SymbolId, TypeId, ValueId},
    source_utils::{source_diagnostic::SourceDiagnosticBuilder, source_span::SourceSpan},
    utils::containers::SpannedContainer,
};
use lang::{chrn_classified::ChrnClassified, types::boundaries::TypeBoundaryFlags};

use crate::{
    lookup::scopes::scopes_concepts::AssociatedScopeKind,
    parser::ast::ast_concepts::{BinaryOp, UnaryOp},
    resolvers::typechecker::typechecker_concepts::{ExpectedKind, ExpectedKindType},
    semantic::{
        hir::{
            hir_concepts::TypeKind,
            hir_directives::{
                Directive, DirectivePreprocessSchemaKind, DirectiveUnparameterized,
                directive_preprocess_args::DirectivePreprocessConstraintErrorKind,
            },
            hir_symbols::{
                BuiltinFuncKind, SymbolKindFlat,
                hir_funcs::{FuncArgTypeConstraint, HigherFuncArgConstraint},
            },
        },
        values::ValueKind,
    },
};

/// Preset diagnostics from an operation that can produce different numbers of errors.
#[derive(Debug)]
pub enum PresetErrReturn {
    None,
    One(PresetErr),
    Many(Vec<PresetErr>),
}

impl From<PresetErr> for PresetErrReturn {
    fn from(preset_err: PresetErr) -> Self {
        Self::One(preset_err)
    }
}

impl From<Vec<PresetErr>> for PresetErrReturn {
    fn from(mut preset_errs: Vec<PresetErr>) -> Self {
        match preset_errs.len() {
            0 => Self::None,
            1 => Self::One(preset_errs.pop().expect(PROVEN_INVARIANT)),
            _ => Self::Many(preset_errs),
        }
    }
}

#[derive(Debug)]
pub enum PresetErr {
    /// Intended so that diagnostics can be made inline and still align with the same type
    General(SourceDiagnosticBuilder),
    /// Constraint, found type(builtin or user), spans
    Lookup(LookupError),
    Directive(DirectiveError),
    SymbolMismatch {
        expected_kind: SymbolKindFlat,
        sp_found_sym_id: SpannedContainer<SymbolId>,
    },
    // Not with `LookupError` because this originated from `typechecker.rs`
    // Maybe make that a category :)
    TypeMismatch {
        expected_kind: ExpectedKindType,
        sp_found_ty_id: SpannedContainer<TypeId>,
    },
    Index(IndexError),
    FuncConstraintMismatch {
        constraint: FuncArgTypeConstraint,
        classified_ty: ChrnClassified,
        spans: Vec<SourceSpan>,
    },
    // maybe have this be general at some point
    // CallError?
    ArgCountMismatch {
        expected: u32,
        found: u32,
        span: SourceSpan,
    },
    /// Spanned unknown identifier that was expeceted to be a directive
    UnknownDirective(SpannedContainer<InternedIdUTF8>),
    // TypecheckFailed {
    //     invalid_ty: SpannedContainer<TypeId>,
    // },
    /// Constraint, amount of incorrect params found, spans
    DirectiveCountMismatch {
        constraint: FuncArgTypeConstraint,
        count: u32,
        spans: Vec<SourceSpan>,
    },
    /// Constraint, Incorrect type found, spans
    TypeBoundaryMismatch {
        given_constraints: TypeBoundaryFlags,
        found_ty: ChrnClassified,
        spans: Vec<SourceSpan>,
    },
    Func(FuncError),
    /// Duplicate identiiers were found
    DuplicateIdents {
        /// Original identifier
        sp_original: SpannedContainer<InternedIdUTF8>,
        /// Duplicate identifier
        sp_dup: SpannedContainer<InternedIdUTF8>,
        /// What the duplicate actually was.
        /// If it were a field, then "field", variant then "variant", etc.
        classification: ChrnClassified,
    },
    /// Currently inferred constraints, Conflicting other constraints, spans
    TypeBoundaryBoundConflict {
        inferred: TypeBoundaryFlags,
        conflicting: TypeBoundaryFlags,
        spans: Vec<SourceSpan>,
    },
    /// Spanned Directive failed at, Error Symbol span
    UnsupportedDirective {
        sp_directive: SpannedContainer<Directive>,
        classified_direct: ChrnClassified,
        sym_span: SourceSpan,
    },
    /// SpannedArg,
    // Interesting name
    VagueDirective(SpannedContainer<DirectiveUnparameterized>),
    // CircularRef
    // Change this
    /// Occurs when an argument is applied to a type, that recursively holds itself inside of
    /// itself
    ///
    /// (Parent declaration span, Spanned directive failed at, Type span failed at)
    //TODO: Combine
    CircularDirective {
        sp_classified_parent: SpannedContainer<ChrnClassified>,
        // Actual parent name
        // SpannedContainer<InternedIdUTF8>,
        sp_directive: SpannedContainer<DirectiveUnparameterized>,
        err_ty_span: SourceSpan,
    },
    /// SpannedInterned number, type overflown
    //WARN: Should rename this to something else.
    NumericParseError {
        sp_num: SpannedContainer<InternedIdUTF8>,
        classified_ty: ChrnClassified,
    },
    /// A literal or constant computation exceeded the configured numeric limit.
    NumericLimitExceeded {
        spans: NumericLimitSpans,
        max_bits: u32,
    },
    //TODO: Maybe option name id?
    UndefinedMember(SourceSpan),
    Math(MathError),
    // Schema(*const u8),
}

#[derive(Debug)]
pub enum NumericLimitSpans {
    Unary(SourceSpan),
    Binary {
        lhs_span: SourceSpan,
        rhs_span: SourceSpan,
    },
}

// #[derive(Debug)]
// pub enum SchemaError {
//     BoundaryMismatch {
//         sp_err_boundaries: SpannedContainer<TypeBoundaryFlags>,
//         required_boundaries: TypeBoundaryFlags,
//     },
// }

#[derive(Debug)]
pub enum IndexError {
    /// The base would be the `thing` in `thing[0]`.
    /// An invalid one is something like `char` or `ArbitaryFloat` attempting to be indexed.
    InvalidBase(SpannedContainer<TypeId>),
    /// The type used for the index operation is not an integer
    NonInteger(SpannedContainer<TypeId>),
    /// The type used to index is an integer but is not compatible due to either being above
    /// `usize::MAX` or being less than 0.
    InvalidIndex(SpannedContainer<ValueId>),
    /// Index is positive and outside of the indexed structure's `len`
    OutOfBounds {
        sp_idx_val_id: SpannedContainer<ValueId>,
        base_span: SourceSpan,
        len: usize,
    },
}

impl From<IndexError> for PresetErr {
    fn from(err: IndexError) -> Self {
        Self::Index(err)
    }
}

#[derive(Debug)]
pub enum MathError {
    /// Incompatible binary operation, e.g., `2 + "hi"`
    BinaryOpMismatch {
        sp_lhs: SpannedContainer<TypeKind>,
        lhs_ty_id: TypeId,
        sp_rhs: SpannedContainer<TypeKind>,
        rhs_ty_id: TypeId,
        op: BinaryOp,
    },
    /// Incompatible unary operation, e.g., `-"hi"`
    UnaryOpMismatch {
        sp_operand: SpannedContainer<TypeKind>,
        operand_ty_id: TypeId,
        op: UnaryOp,
    },
    /// lhs / rhs where rhs = 0
    DivideByZero {
        lhs_span: SourceSpan,
        rhs_span: SourceSpan,
    },
    /// Shift amount is negative, exceeds `u32`, or exceeds the compiler shift limit
    InvalidShift {
        lhs_span: SourceSpan,
        rhs_span: SourceSpan,
    },
}

// MemberLookupError, SymbolLookupError?
#[derive(Debug)]
pub enum LookupError {
    /// Search context was given an identifier and scope, but the identifier does not exist in the
    /// given scope.
    SymbolNotFound {
        sp_invalid_name_id: SpannedContainer<InternedIdUTF8>,
        scope_searched: AssociatedScopeKind,
    },
    /// Search context was expecting a type but found a non-type
    NotAType {
        invalid_sym_id: SymbolId,
        sp_invalid_name_id: SpannedContainer<InternedIdUTF8>,
        scope_found_in: AssociatedScopeKind,
    },
    /// Found a symbol that's private and from a different scope or module
    PrivateSymbolAccess {
        sp_found_sym_id: SpannedContainer<SymbolId>,
    },
    /// Search context found a type, but it isn't accessible from `current_mod_id`
    PrivateTypeAccess {
        sp_found_ty_id: SpannedContainer<TypeId>,
        found_sym_id: SymbolId,
        current_mod_id: ModuleId,
    },
    /// Spanned Type that is impossible to member access
    ImpossibleTypeMemberAccess(SpannedContainer<ChrnClassified>),
    /// Spanned type's identifier which has no members, Identifier of member looked up
    MemberNotFound {
        searched_ty_id: TypeId,
        sp_searched_type_name_id: SpannedContainer<InternedIdUTF8>,
        /// Member looked up but not found
        not_found_name_id: InternedIdUTF8,
    },
    /// Spanned Formatted Symbol
    /// (Symbol with no members is `Formatted` because it's a language level symbol construct, not a
    /// possibly user defined structure)
    InvalidSymbolMemberAccess(SpannedContainer<ChrnClassified>),
}

#[derive(Debug)]
pub enum DirectiveError {
    ParameterMismatch {
        /// Directive schema
        direct_schema_kind: DirectivePreprocessSchemaKind,
        arg_idx: usize,
        constraint_err: DirectivePreprocessConstraintErrorKind,
        // expected_arg_idx: usize,
        // expected_constraint_idx: usize,
        /// Rejected value
        sp_found_val_kind: SpannedContainer<ValueKind>,
    },
}

#[derive(Debug)]
pub enum FuncError {
    FailedHigherConstraint {
        func_kind: BuiltinFuncKind,
        failed_constraint: HigherFuncArgConstraint,
        args_span: SourceSpan,
    },
}

#[derive(Debug)]
pub enum FuncConstraints {
    /// Constraint, found type, function kind, spans
    FuncConstraintMismatch {
        constraint: FuncArgTypeConstraint,
        classified_ty: ChrnClassified,
        func_kind: BuiltinFuncKind,
        spans: Vec<SourceSpan>,
    },
    /// Constraint, function type, amount of incorrect params found, spans
    ArgCountMismatch {
        constraint: FuncArgTypeConstraint,
        func_kind: BuiltinFuncKind,
        count: u32,
        spans: Vec<SourceSpan>,
    },
}

impl From<DirectiveError> for PresetErr {
    fn from(direct_err: DirectiveError) -> Self {
        PresetErr::Directive(direct_err)
    }
}

impl From<MathError> for PresetErr {
    fn from(math_err: MathError) -> Self {
        PresetErr::Math(math_err)
    }
}

impl From<FuncError> for PresetErr {
    fn from(func_err: FuncError) -> Self {
        PresetErr::Func(func_err)
    }
}

impl From<LookupError> for PresetErr {
    fn from(lookup_err: LookupError) -> Self {
        PresetErr::Lookup(lookup_err)
    }
}
