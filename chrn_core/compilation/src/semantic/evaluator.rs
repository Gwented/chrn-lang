use chrn_utils::{
    id_types::TypeId, intern::Intern, source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};

use crate::{
    parser::ast::ast_concepts::{BinaryOp, UnaryOp},
    chrn_compiler::ChrnCompiler,
    semantic::{
        arbitraries::{ArbitraryFloatKind, NumericIntError},
        hir::hir_concepts::TypeKind,
        preset_reporter::preset_err::{MathError, NumericLimitSpans, PresetErr},
        values::{CONST_VALUE_EXPECTED, Value, ValueKind},
    },
};

/// Return type of `apply_unary_op_with_limit`
#[derive(Debug)]
pub enum UnaryOpResult {
    Output(Value),
    Invalid,
    NumericLimitExceeded,
}

impl UnaryOpResult {
    /// Expects `Self` to be `UnaryOpResult::NumericLimitExceeded`
    pub(crate) fn to_numeric_limit_exceeded(
        &self,
        operand_span: SourceSpan,
        max_bits: u32,
    ) -> PresetErr {
        debug_assert!(matches!(self, Self::NumericLimitExceeded));
        let spans = NumericLimitSpans::Unary(operand_span);
        PresetErr::NumericLimitExceeded { spans, max_bits }
    }

    /// Expects `Self` to be `UnaryOpResult::Invalid`
    pub(crate) fn to_unary_op_mismatch(
        &self,
        sp_operand: SpannedContainer<ValueKind>,
        operand_ty_id: TypeId,
        op: UnaryOp,
    ) -> MathError {
        debug_assert!(matches!(self, Self::Invalid));
        MathError::UnaryOpMismatch {
            sp_operand,
            operand_ty_id,
            op,
        }
    }
}

/// Return type of `apply_binary_op_with_limit`
#[derive(Debug)]
pub enum BinaryOpResult {
    Output(Value),
    Invalid,
    DivideByZero,
    InvalidShift,
    NumericLimitExceeded,
}

impl BinaryOpResult {
    /// Expects `Self` to be `BinaryOpResult::DivideByZero`
    pub(crate) fn to_divide_by_zero(
        &self,
        lhs_span: SourceSpan,
        rhs_span: SourceSpan,
    ) -> MathError {
        debug_assert!(matches!(self, Self::DivideByZero));
        MathError::DivideByZero { lhs_span, rhs_span }
    }

    /// Expects `Self` to be `BinaryOpResult::InvalidShift`
    pub(crate) fn to_invalid_shift(&self, lhs_span: SourceSpan, rhs_span: SourceSpan) -> MathError {
        debug_assert!(matches!(self, Self::InvalidShift));
        MathError::InvalidShift { lhs_span, rhs_span }
    }

    /// Expects `Self` to be `BinaryOpResult::NumericLimitExceeded`
    pub(crate) fn to_numeric_limit_exceeded(
        &self,
        lhs_span: SourceSpan,
        rhs_span: SourceSpan,
        max_bits: u32,
    ) -> PresetErr {
        debug_assert!(matches!(self, Self::NumericLimitExceeded));
        let spans = NumericLimitSpans::Binary { lhs_span, rhs_span };
        PresetErr::NumericLimitExceeded { spans, max_bits }
    }

    /// Expects `Self` to be `BinaryOpResult::Invalid`
    pub(crate) fn to_binary_op_mismatch(
        &self,
        sp_lhs: SpannedContainer<TypeKind>,
        lhs_ty_id: TypeId,
        sp_rhs: SpannedContainer<TypeKind>,
        rhs_ty_id: TypeId,
        op: BinaryOp,
    ) -> MathError {
        debug_assert!(matches!(self, Self::Invalid));
        MathError::BinaryOpMismatch {
            sp_lhs,
            lhs_ty_id,
            sp_rhs,
            rhs_ty_id,
            op,
        }
    }
}

fn value_fits_numeric_limit(val: &Value, max_numeric_bits: u64) -> bool {
    match val {
        Value::ArbitraryInt(v) => v.fits_numeric_bits(max_numeric_bits),
        Value::ArbitraryFloat(v) => v.fits_numeric_bits(max_numeric_bits),
        _ => true,
    }
}

// Is this the type checker's?
/// Evaluates if the given unary operation is possible given language rules
pub fn is_compatible_unary(op: UnaryOp, operand: &Value) -> bool {
    match op {
        UnaryOp::Not => match operand {
            Value::Bool(_) => true,
            Value::ArbitraryInt(_)
            | Value::ArbitraryFloat(_)
            | Value::Char(_)
            | Value::Tuple(_)
            | Value::InternedStr(_)
            | Value::RuntimeStr(_)
            | Value::Func(_)
            | Value::List(_)
            | Value::Nil => false,
        },
        UnaryOp::Negate => match operand {
            Value::ArbitraryInt(_) | Value::ArbitraryFloat(_) => true,
            _ => false,
        },
        UnaryOp::BitNot => match operand {
            Value::ArbitraryInt(_) => true,
            _ => false,
        },
    }
}

/// Evaluates if the given binary operation is possible given language rules
pub fn is_compatible_binary(lhs: &Value, op: BinaryOp, rhs: &Value) -> bool {
    match op {
        BinaryOp::Add => matches!(
            (lhs, rhs),
            (Value::ArbitraryInt(_), Value::ArbitraryInt(_))
                | (Value::ArbitraryFloat(_), Value::ArbitraryFloat(_))
                | (Value::InternedStr(_), Value::InternedStr(_))
        ),
        BinaryOp::Sub | BinaryOp::Mult | BinaryOp::Div | BinaryOp::Mod => matches!(
            (lhs, rhs),
            (Value::ArbitraryInt(_), Value::ArbitraryInt(_))
                | (Value::ArbitraryFloat(_), Value::ArbitraryFloat(_))
        ),
        BinaryOp::Greater | BinaryOp::Less | BinaryOp::GreaterOrEq | BinaryOp::LessOrEq => {
            matches!(
                (lhs, rhs),
                (Value::ArbitraryInt(_), Value::ArbitraryInt(_))
                    | (Value::ArbitraryFloat(_), Value::ArbitraryFloat(_))
                    | (Value::Char(_), Value::Char(_))
                    | (Value::InternedStr(_), Value::InternedStr(_))
            )
        }
        BinaryOp::And | BinaryOp::Or => matches!((lhs, rhs), (Value::Bool(_), Value::Bool(_))),
        BinaryOp::EqTo | BinaryOp::NotEq => matches!(
            (lhs, rhs),
            (Value::ArbitraryInt(_), Value::ArbitraryInt(_))
                | (Value::ArbitraryFloat(_), Value::ArbitraryFloat(_))
                | (Value::Bool(_), Value::Bool(_))
                | (Value::Char(_), Value::Char(_))
                | (Value::InternedStr(_), Value::InternedStr(_))
                | (Value::List(_), Value::List(_))
                | (Value::Tuple(_), Value::Tuple(_))
        ),
        BinaryOp::BitOr | BinaryOp::BitAnd => matches!(
            (lhs, rhs),
            (Value::ArbitraryInt(_), Value::ArbitraryInt(_)) | (Value::Bool(_), Value::Bool(_))
        ),
        BinaryOp::BitRightShift | BinaryOp::BitLeftShift | BinaryOp::BitXor => {
            matches!((lhs, rhs), (Value::ArbitraryInt(_), Value::ArbitraryInt(_)))
        }
    }
}

pub fn apply_unary_op(op: UnaryOp, operand: &Value) -> UnaryOpResult {
    apply_unary_op_with_limit(op, operand, crate::DEFAULT_MAX_NUMERIC_BITS as u64)
}

pub fn apply_unary_op_with_limit(
    op: UnaryOp,
    operand: &Value,
    max_numeric_bits: u64,
) -> UnaryOpResult {
    if !value_fits_numeric_limit(operand, max_numeric_bits) {
        return UnaryOpResult::NumericLimitExceeded;
    }

    let res = match op {
        UnaryOp::Not => match operand {
            Value::Bool(v) => Some(Value::Bool(!v)),
            _ => None,
        },
        UnaryOp::Negate => match operand {
            Value::ArbitraryInt(kind) => Some(Value::ArbitraryInt(-kind)),
            // WARN: Suspicious
            Value::ArbitraryFloat(v) => Some(Value::ArbitraryFloat(-v)),
            _ => None,
        },
        UnaryOp::BitNot => match operand {
            Value::ArbitraryInt(v) => Some(Value::ArbitraryInt(!v)),
            _ => None,
        },
    };

    match res {
        Some(val) if !value_fits_numeric_limit(&val, max_numeric_bits) => {
            UnaryOpResult::NumericLimitExceeded
        }
        Some(val) => UnaryOpResult::Output(val),
        None => UnaryOpResult::Invalid,
    }
}

/// Applies a binary operation to constant operands.
pub fn apply_binary_op(
    compiler: &ChrnCompiler,
    lhs: &Value,
    op: BinaryOp,
    rhs: &Value,
    interner: &mut Intern,
) -> BinaryOpResult {
    apply_binary_op_with_limit(
        compiler,
        lhs,
        op,
        rhs,
        interner,
        (crate::DEFAULT_MAX_NUMERIC_BITS) as u64,
    )
}

//TODO: Consider `ControlFlow` if applicable here
/// Checks for validity regarding `==` and `!=` operators.
/// `Ok(bool)` implies `BinaryOpResult::Output()` but just in an already destructured type.
fn apply_eq_or_neq(
    compiler: &ChrnCompiler,
    lhs: &Value,
    rhs: &Value,
    max_numeric_bits: u64,
) -> Result<bool, BinaryOpResult> {
    if !value_fits_numeric_limit(lhs, max_numeric_bits)
        || !value_fits_numeric_limit(rhs, max_numeric_bits)
    {
        return Err(BinaryOpResult::NumericLimitExceeded);
    }

    let is_eq = match (lhs, rhs) {
        (Value::ArbitraryInt(lhs), Value::ArbitraryInt(rhs)) => lhs == rhs,
        (Value::ArbitraryFloat(lhs), Value::ArbitraryFloat(rhs)) => lhs == rhs,
        (Value::Bool(lhs), Value::Bool(rhs)) => lhs == rhs,
        (Value::Char(lhs), Value::Char(rhs)) => lhs == rhs,
        (Value::InternedStr(lhs), Value::InternedStr(rhs)) => lhs == rhs,
        (Value::Tuple(lhs_ids), Value::Tuple(rhs_ids))
        | (Value::List(lhs_ids), Value::List(rhs_ids)) => {
            if lhs_ids.len() != rhs_ids.len() {
                return Ok(false);
            }

            let mut is_eq = true;
            for (&lhs_val_info_id, &rhs_val_info_id) in lhs_ids.iter().zip(rhs_ids) {
                let lhs_val_info = &compiler.val_infos[lhs_val_info_id];
                let rhs_val_info = &compiler.val_infos[rhs_val_info_id];
                let lhs_val_id = lhs_val_info.const_val_id.expect(CONST_VALUE_EXPECTED);
                let rhs_val_id = rhs_val_info.const_val_id.expect(CONST_VALUE_EXPECTED);
                let lhs_val = &compiler.vals[lhs_val_id];
                let rhs_val = &compiler.vals[rhs_val_id];

                // Doesn't break on false because if we had `(2, "hi") == (5, 'b')`, breaking at
                // the 2 and 5 mismatch would mean we report it as not equal, rather than as an type
                // error.
                is_eq &= apply_eq_or_neq(compiler, lhs_val, rhs_val, max_numeric_bits)?;
            }
            is_eq
        }
        _ => return Err(BinaryOpResult::Invalid),
    };
    Ok(is_eq)
}

pub fn apply_binary_op_with_limit(
    compiler: &ChrnCompiler,
    lhs: &Value,
    op: BinaryOp,
    rhs: &Value,
    interner: &mut Intern,
    max_numeric_bits: u64,
) -> BinaryOpResult {
    if !value_fits_numeric_limit(lhs, max_numeric_bits)
        || !value_fits_numeric_limit(rhs, max_numeric_bits)
    {
        return BinaryOpResult::NumericLimitExceeded;
    }
    // Checks if bits(a * b) >= bits(a) + bits(b) - 1, so rejects before
    // creating a potentially large BigInt. Zeros excluded since always valid.
    if let (BinaryOp::Mult, Value::ArbitraryInt(lhs), Value::ArbitraryInt(rhs)) = (op, lhs, rhs)
        && !lhs.is_zero()
        && !rhs.is_zero()
        && lhs.numeric_bits() + rhs.numeric_bits() - 1 > max_numeric_bits
    {
        return BinaryOpResult::NumericLimitExceeded;
    }

    let res = match op {
        BinaryOp::Add => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::ArbitraryInt(lhs_inner + rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => {
                    Some(Value::ArbitraryFloat(lhs_inner + rhs_inner))
                }
                _ => None,
            },
            Value::InternedStr(lhs_inner) => match rhs {
                Value::InternedStr(rhs_inner) => {
                    let l_str = interner.extract_utf8_str(*lhs_inner);
                    let r_str = interner.extract_utf8_str(*rhs_inner);
                    let new_str = l_str.to_string() + r_str;
                    let new_interned_id = interner.intern_str(&new_str);
                    Some(Value::InternedStr(new_interned_id))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Sub => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::ArbitraryInt(lhs_inner - rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => {
                    Some(Value::ArbitraryFloat(lhs_inner - rhs_inner))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Mult => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::ArbitraryInt(lhs_inner * rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => {
                    Some(Value::ArbitraryFloat(lhs_inner * rhs_inner))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Div => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => {
                    if rhs_inner.is_zero() {
                        return BinaryOpResult::DivideByZero;
                    }

                    Some(Value::ArbitraryInt(lhs_inner / rhs_inner))
                }
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => {
                    if rhs_inner.is_zero() {
                        return BinaryOpResult::DivideByZero;
                    }

                    Some(Value::ArbitraryFloat(lhs_inner / rhs_inner))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Greater => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::Bool(lhs_inner > rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => Some(Value::Bool(lhs_inner > rhs_inner)),
                _ => None,
            },
            Value::Char(lhs_inner) => match rhs {
                Value::Char(rhs_inner) => Some(Value::Bool(lhs_inner > rhs_inner)),
                _ => None,
            },
            Value::InternedStr(lhs_inner) => match rhs {
                Value::InternedStr(rhs_inner) => {
                    let l_str = interner.extract_utf8_str(*lhs_inner);
                    let r_str = interner.extract_utf8_str(*rhs_inner);
                    Some(Value::Bool(l_str > r_str))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Less => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::Bool(lhs_inner < rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => Some(Value::Bool(lhs_inner < rhs_inner)),
                _ => None,
            },
            Value::Char(lhs_inner) => match rhs {
                Value::Char(rhs_inner) => Some(Value::Bool(lhs_inner < rhs_inner)),
                _ => None,
            },
            Value::InternedStr(lhs_inner) => match rhs {
                Value::InternedStr(rhs_inner) => {
                    let l_str = interner.extract_utf8_str(*lhs_inner);
                    let r_str = interner.extract_utf8_str(*rhs_inner);
                    Some(Value::Bool(l_str < r_str))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::GreaterOrEq => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::Bool(lhs_inner >= rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => Some(Value::Bool(lhs_inner >= rhs_inner)),
                _ => None,
            },
            Value::Char(lhs_inner) => match rhs {
                Value::Char(rhs_inner) => Some(Value::Bool(lhs_inner >= rhs_inner)),
                _ => None,
            },
            Value::InternedStr(lhs_inner) => match rhs {
                Value::InternedStr(rhs_inner) => {
                    let l_str = interner.extract_utf8_str(*lhs_inner);
                    let r_str = interner.extract_utf8_str(*rhs_inner);
                    Some(Value::Bool(l_str >= r_str))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::LessOrEq => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::Bool(lhs_inner <= rhs_inner)),
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => Some(Value::Bool(lhs_inner <= rhs_inner)),
                _ => None,
            },
            Value::Char(lhs_inner) => match rhs {
                Value::Char(rhs_inner) => Some(Value::Bool(lhs_inner <= rhs_inner)),
                _ => None,
            },
            Value::InternedStr(lhs_inner) => match rhs {
                Value::InternedStr(rhs_inner) => {
                    let l_str = interner.extract_utf8_str(*lhs_inner);
                    let r_str = interner.extract_utf8_str(*rhs_inner);
                    Some(Value::Bool(l_str <= r_str))
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Mod => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => {
                    if rhs_inner.is_zero() {
                        return BinaryOpResult::DivideByZero;
                    }

                    Some(Value::ArbitraryInt(lhs_inner % rhs_inner))
                }
                _ => None,
            },
            Value::ArbitraryFloat(lhs_inner) => match rhs {
                Value::ArbitraryFloat(rhs_inner) => {
                    if rhs_inner.is_zero() {
                        // Preserve IEEE `f64` remainder semantics (`5.5 % 0.0`
                        // is `NaN`). `DBig` has no NaN representation and
                        // panics when the result would be NaN, so route
                        // zero-divisor cases through `f64`.
                        Some(Value::ArbitraryFloat(ArbitraryFloatKind::F64(
                            lhs_inner.to_f64() % rhs_inner.to_f64(),
                        )))
                    } else {
                        Some(Value::ArbitraryFloat(lhs_inner % rhs_inner))
                    }
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::And => match lhs {
            Value::Bool(lhs_inner) => match rhs {
                Value::Bool(rhs_inner) => Some(Value::Bool(*lhs_inner && *rhs_inner)),
                _ => None,
            },
            _ => None,
        },
        BinaryOp::Or => match lhs {
            Value::Bool(lhs_inner) => match rhs {
                Value::Bool(rhs_inner) => Some(Value::Bool(*lhs_inner || *rhs_inner)),
                _ => None,
            },
            _ => None,
        },
        BinaryOp::EqTo | BinaryOp::NotEq => {
            let is_eq = match apply_eq_or_neq(compiler, lhs, rhs, max_numeric_bits) {
                Ok(eq) => eq,
                Err(res) => return res,
            };
            Some(Value::Bool(is_eq == (op == BinaryOp::EqTo)))
        }
        BinaryOp::BitOr => match (lhs, rhs) {
            (Value::ArbitraryInt(lhs), Value::ArbitraryInt(rhs)) => {
                Some(Value::ArbitraryInt(lhs | rhs))
            }
            (Value::Bool(lhs), Value::Bool(rhs)) => Some(Value::Bool(lhs | rhs)),
            _ => None,
        },
        BinaryOp::BitAnd => match (lhs, rhs) {
            (Value::ArbitraryInt(lhs), Value::ArbitraryInt(rhs)) => {
                Some(Value::ArbitraryInt(lhs & rhs))
            }
            (Value::Bool(lhs), Value::Bool(rhs)) => Some(Value::Bool(lhs & rhs)),
            _ => None,
        },
        BinaryOp::BitRightShift => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => {
                    match lhs_inner.checked_shr_with_limit(rhs_inner, max_numeric_bits) {
                        Ok(val) => Some(Value::ArbitraryInt(val)),
                        Err(NumericIntError::InvalidShift) => {
                            return BinaryOpResult::InvalidShift;
                        }
                        Err(NumericIntError::LimitExceeded) => {
                            return BinaryOpResult::NumericLimitExceeded;
                        }
                    }
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::BitLeftShift => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => {
                    match lhs_inner.checked_shl_with_limit(rhs_inner, max_numeric_bits) {
                        Ok(val) => Some(Value::ArbitraryInt(val)),
                        Err(NumericIntError::InvalidShift) => {
                            return BinaryOpResult::InvalidShift;
                        }
                        Err(NumericIntError::LimitExceeded) => {
                            return BinaryOpResult::NumericLimitExceeded;
                        }
                    }
                }
                _ => None,
            },
            _ => None,
        },
        BinaryOp::BitXor => match lhs {
            Value::ArbitraryInt(lhs_inner) => match rhs {
                Value::ArbitraryInt(rhs_inner) => Some(Value::ArbitraryInt(lhs_inner ^ rhs_inner)),
                _ => None,
            },
            _ => None,
        },
    };

    match res {
        Some(val) if !value_fits_numeric_limit(&val, max_numeric_bits) => {
            BinaryOpResult::NumericLimitExceeded
        }
        Some(val) => BinaryOpResult::Output(val),
        None => BinaryOpResult::Invalid,
    }
}
