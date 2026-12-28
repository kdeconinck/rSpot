// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `where` filter expression and evaluator over captured values.
use std::collections::BTreeMap;

use crate::{CmpOp, Span};

/// Runtime value produced when evaluating a [`WhereExpr`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Text value (either a string literal or raw captured slice).
    Str(String),

    /// Signed 64-bit integer value.
    Int(i64),

    /// Boolean value.
    Bool(bool),
}

impl Value {
    fn into_bool(self) -> Result<bool, String> {
        match self {
            Self::Bool(flag) => Ok(flag),
            other => Err(format!("expected boolean value, got '{other:?}'")),
        }
    }
}

/// Compiled `where` predicate evaluated against a rule match's captures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhereExpr {
    /// String literal value.
    String(String),

    /// Integer literal value.
    Int(i64),

    /// Boolean literal value.
    Bool(bool),

    /// Capture binding name resolved to its matched slice.
    Capture(String),

    /// Logical negation (`!expr`).
    Not(Box<WhereExpr>),

    /// Binary comparison (`lhs op rhs`).
    Compare {
        /// Comparison operator.
        op: CmpOp,

        /// Left-hand operand.
        left: Box<WhereExpr>,

        /// Right-hand operand.
        right: Box<WhereExpr>,
    },

    /// Short-circuit logical AND (`lhs && rhs`).
    And(Box<WhereExpr>, Box<WhereExpr>),

    /// Short-circuit logical OR (`lhs || rhs`).
    Or(Box<WhereExpr>, Box<WhereExpr>),
}

impl WhereExpr {
    /// Evaluates this expression as a boolean predicate, returning `false` on type errors.
    pub fn matches(&self, captures: &BTreeMap<String, Span>, source: &str) -> bool {
        self.eval(captures, source).and_then(Value::into_bool).unwrap_or(false)
    }

    /// Evaluates this expression with short-circuiting, returning an error on invalid coercions.
    pub fn eval(&self, captures: &BTreeMap<String, Span>, source: &str) -> Result<Value, String> {
        match self {
            Self::String(text) => Ok(Value::Str(text.clone())),
            Self::Int(num) => Ok(Value::Int(*num)),
            Self::Bool(flag) => Ok(Value::Bool(*flag)),
            Self::Capture(name) => captures
                .get(name)
                .map(|span| Value::Str(span.slice(source).to_string()))
                .ok_or_else(|| format!("unbound capture '{name}'")),
            Self::Not(inner) => Ok(Value::Bool(!inner.eval(captures, source)?.into_bool()?)),
            Self::Compare { op, left, right } => {
                let lhs = left.eval(captures, source)?;
                let rhs = right.eval(captures, source)?;

                eval_compare(*op, lhs, rhs).map(Value::Bool)
            }
            Self::And(left, right) => {
                if !left.eval(captures, source)?.into_bool()? {
                    return Ok(Value::Bool(false));
                }

                right.eval(captures, source)?.into_bool().map(Value::Bool)
            }
            Self::Or(left, right) => {
                if left.eval(captures, source)?.into_bool()? {
                    return Ok(Value::Bool(true));
                }

                right.eval(captures, source)?.into_bool().map(Value::Bool)
            }
        }
    }
}

fn eval_compare(op: CmpOp, lhs: Value, rhs: Value) -> Result<bool, String> {
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => Ok(apply_ord(op, a.cmp(&b))),
        (Value::Str(a), Value::Int(b)) => {
            let parsed = a
                .parse::<i64>()
                .map_err(|_| format!("cannot compare '{a}' as integer"))?;

            Ok(apply_ord(op, parsed.cmp(&b)))
        }
        (Value::Int(a), Value::Str(b)) => {
            let parsed = b
                .parse::<i64>()
                .map_err(|_| format!("cannot compare '{b}' as integer"))?;

            Ok(apply_ord(op, a.cmp(&parsed)))
        }
        (Value::Bool(a), Value::Bool(b)) => match op {
            CmpOp::Eq => Ok(a == b),
            CmpOp::NotEq => Ok(a != b),
            _ => Err("ordering operators cannot be applied to booleans".to_string()),
        },
        (Value::Str(a), Value::Bool(b)) => {
            let parsed = a
                .parse::<bool>()
                .map_err(|_| format!("cannot compare '{a}' as boolean"))?;

            eval_compare(op, Value::Bool(parsed), Value::Bool(b))
        }
        (Value::Bool(a), Value::Str(b)) => {
            let parsed = b
                .parse::<bool>()
                .map_err(|_| format!("cannot compare '{b}' as boolean"))?;

            eval_compare(op, Value::Bool(a), Value::Bool(parsed))
        }
        (Value::Str(a), Value::Str(b)) => Ok(apply_ord(op, a.cmp(&b))),
        (left, right) => Err(format!("cannot compare '{left:?}' with '{right:?}'")),
    }
}

fn apply_ord(op: CmpOp, ord: std::cmp::Ordering) -> bool {
    match op {
        CmpOp::Eq => ord.is_eq(),
        CmpOp::NotEq => ord.is_ne(),
        CmpOp::Lt => ord.is_lt(),
        CmpOp::LtEq => ord.is_le(),
        CmpOp::Gt => ord.is_gt(),
        CmpOp::GtEq => ord.is_ge(),
    }
}
