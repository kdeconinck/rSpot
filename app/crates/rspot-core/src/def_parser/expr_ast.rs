// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST types for `where` filter expressions.
use super::PatternItemAst;
use crate::Span;

/// Comparison operator supported inside `where` expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    /// Equality (`==`).
    Eq,

    /// Inequality (`!=`).
    NotEq,

    /// Less than (`<`).
    Lt,

    /// Less than or equal (`<=`).
    LtEq,

    /// Greater than (`>`).
    Gt,

    /// Greater than or equal (`>=`).
    GtEq,
}

/// Built-in string helper method callable in `where` clauses and templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringMethod {
    /// Strips matching outer quotes (`"..."`, `'...'`, or `` `...` ``).
    Unquote,

    /// Trims leading and trailing Unicode whitespace.
    Trim,

    /// Converts text to lowercase.
    Lower,

    /// Returns `true` when text begins with the given prefix.
    StartsWith,

    /// Returns `true` when text ends with the given suffix.
    EndsWith,

    /// Removes every whitespace character, so `a . b` and `a.b` compare equal.
    Compact,

    /// Returns the text before the first occurrence of the separator (the whole text when absent).
    First,

    /// Returns the text after the last occurrence of the separator (the whole text when absent).
    Last,

    /// Returns the number of separator-delimited parts as an integer.
    Parts,
}

impl StringMethod {
    /// Resolves a helper name to its method and whether it requires one argument.
    pub fn from_name(name: &str) -> Option<(Self, bool)> {
        match name {
            "unquote" => Some((Self::Unquote, false)),
            "trim" => Some((Self::Trim, false)),
            "lower" => Some((Self::Lower, false)),
            "startsWith" => Some((Self::StartsWith, true)),
            "endsWith" => Some((Self::EndsWith, true)),
            "compact" => Some((Self::Compact, false)),
            "first" => Some((Self::First, true)),
            "last" => Some((Self::Last, true)),
            "parts" => Some((Self::Parts, true)),
            _ => None,
        }
    }
}

/// Parsed boolean or comparison expression used inside a rule's `where` clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprAst {
    /// String literal value.
    String(String),

    /// Integer literal value.
    Int(i64),

    /// Boolean literal value (`true` or `false`).
    Bool(bool),

    /// Reference to a named capture bound by the rule's pattern.
    Capture {
        /// Capture binding name.
        name: String,

        /// Span covering the identifier in the definition file.
        span: Span,
    },

    /// Logical negation (`!expr`).
    Not(Box<ExprAst>),

    /// Binary comparison (`lhs op rhs`).
    Compare {
        /// Comparison operator.
        op: CmpOp,

        /// Left-hand operand.
        left: Box<ExprAst>,

        /// Right-hand operand.
        right: Box<ExprAst>,
    },

    /// Short-circuit logical AND (`lhs && rhs`).
    And(Box<ExprAst>, Box<ExprAst>),

    /// Short-circuit logical OR (`lhs || rhs`).
    Or(Box<ExprAst>, Box<ExprAst>),

    /// Built-in string method invocation (`receiver.method(arg?)`).
    Call {
        /// Receiver expression producing the target string.
        receiver: Box<ExprAst>,

        /// Built-in string helper method.
        method: StringMethod,

        /// Optional single argument expression (for `startsWith` / `endsWith`).
        arg: Option<Box<ExprAst>>,

        /// Span covering the method name in the definition file.
        span: Span,
    },

    /// Scoped sub-pattern check over a captured group (`capture [does not] contain (...)`).
    Contains {
        /// Capture binding name whose matched text is searched.
        target: String,

        /// Span covering the capture identifier in the definition file.
        target_span: Span,

        /// Sub-pattern searched inside the captured text.
        pattern: Vec<PatternItemAst>,

        /// `true` for `does not contain`, `false` for `contains`.
        negated: bool,
    },
}
