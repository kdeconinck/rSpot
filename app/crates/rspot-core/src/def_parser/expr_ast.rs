// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST types for `where` filter expressions.
use super::{DerivedKeyPairAst, FactRefAst, JoinRelation, LiteralAst, PatternItemAst};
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

    /// Returns `true` when the text contains the given substring.
    Includes,

    /// Returns the number of characters as an integer.
    Length,

    /// Replaces every occurrence of the first argument with the second.
    Replace,

    /// Returns `true` when the whole text matches a wildcard pattern (`*` any characters, `?` one character).
    Matches,

    /// Returns the separator-delimited part at an index (negative counts from the end, empty if out of range).
    Part,

    /// Resolves a relative path against a base directory using forward slashes without filesystem access.
    ResolvePath,

    /// Prepends the given prefix to every non-empty line, leaving blank lines empty.
    Indent,
}

impl StringMethod {
    /// Resolves a helper name to its method and the number of arguments it requires.
    pub fn from_name(name: &str) -> Option<(Self, usize)> {
        match name {
            "unquote" => Some((Self::Unquote, 0)),
            "trim" => Some((Self::Trim, 0)),
            "lower" => Some((Self::Lower, 0)),
            "startsWith" => Some((Self::StartsWith, 1)),
            "endsWith" => Some((Self::EndsWith, 1)),
            "compact" => Some((Self::Compact, 0)),
            "first" => Some((Self::First, 1)),
            "last" => Some((Self::Last, 1)),
            "parts" => Some((Self::Parts, 1)),
            "part" => Some((Self::Part, 2)),
            "includes" => Some((Self::Includes, 1)),
            "length" => Some((Self::Length, 0)),
            "replace" => Some((Self::Replace, 2)),
            "matches" => Some((Self::Matches, 1)),
            "resolvePath" => Some((Self::ResolvePath, 1)),
            "indent" => Some((Self::Indent, 1)),
            _ => None,
        }
    }

    /// Returns the source-language name of this string helper.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unquote => "unquote",
            Self::Trim => "trim",
            Self::Lower => "lower",
            Self::StartsWith => "startsWith",
            Self::EndsWith => "endsWith",
            Self::Compact => "compact",
            Self::First => "first",
            Self::Last => "last",
            Self::Parts => "parts",
            Self::Part => "part",
            Self::Includes => "includes",
            Self::Length => "length",
            Self::Replace => "replace",
            Self::Matches => "matches",
            Self::ResolvePath => "resolvePath",
            Self::Indent => "indent",
        }
    }
}

/// Quantifier over depth-0 items inside a balanced delimiter group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantifierKind {
    /// Holds when the predicate succeeds for every top-level item (`all`).
    All,

    /// Holds when the predicate succeeds for at least one top-level item (`any`).
    Any,

    /// Holds when the predicate succeeds for no top-level item (`none`).
    None,
}

/// Relation query targeting another `Source.Fact` inside an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossFactQueryAst {
    /// Key-equality or positional relation tested against `target`.
    pub relation: JoinRelation,

    /// Qualified target fact reference (`Source.Fact`).
    pub target: FactRefAst,

    /// Equality key pairs for `matching ... on (...)` (empty for positional relations).
    pub on: Vec<DerivedKeyPairAst>,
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

    /// Set membership (`value [not] in (a, b, ...)`).
    In {
        /// Value tested for membership.
        value: Box<ExprAst>,

        /// Candidate expressions, compared with `==` in order.
        items: Vec<ExprAst>,

        /// `true` for `not in`, `false` for `in`.
        negated: bool,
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

        /// Argument expressions, in call order.
        args: Vec<ExprAst>,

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

    /// Count of non-overlapping sub-pattern matches inside a capture (`count(capture, pattern)`).
    Count {
        /// Capture binding name whose matched text is searched.
        target: String,

        /// Span covering the capture identifier in the definition file.
        target_span: Span,

        /// Sub-pattern counted inside the captured text.
        pattern: Vec<PatternItemAst>,
    },

    /// Count of facts in the current group (`count()` or `count(Source.Fact)`).
    GroupCount {
        /// Target fact reference matched on group keys, or `None` for the grouped fact itself.
        fact: Option<FactRefAst>,

        /// Span covering `count` in the definition file.
        span: Span,
    },

    /// Sum of an integer field across facts in the current group (`sum(field)`).
    GroupSum {
        /// Dotted field name summed on each grouped target fact.
        field: LiteralAst,

        /// Span covering `sum` in the definition file.
        span: Span,
    },

    /// Quantifier over top-level items inside a balanced group
    /// (`all|any|none var in target by "sep" (predicate)`).
    Quantify {
        /// Quantifier mode (`all`, `any`, or `none`).
        kind: QuantifierKind,

        /// Loop variable bound to each item's trimmed text.
        var: String,

        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Span covering the target identifier in the definition file.
        target_span: Span,

        /// Top-level separator literal.
        separator: String,

        /// Span covering the separator literal in the definition file.
        separator_span: Span,

        /// Predicate evaluated for each top-level item.
        predicate: Box<ExprAst>,
    },

    /// Quantifier over non-overlapping pattern matches inside a capture or field
    /// (`all|any|none var in target matching (pattern) (predicate)`).
    QuantifyPattern {
        /// Quantifier mode (`all`, `any`, or `none`).
        kind: QuantifierKind,

        /// Loop variable bound to each matched slice (with named captures as `var.<cap>`).
        var: String,

        /// Capture or field name whose text is scanned for pattern matches.
        target: String,

        /// Span covering the target identifier in the definition file.
        target_span: Span,

        /// Sub-pattern matched non-overlappingly inside `target`.
        pattern: Vec<PatternItemAst>,

        /// Span covering the sub-pattern in the definition file.
        pattern_span: Span,

        /// Predicate evaluated for each match.
        predicate: Box<ExprAst>,
    },

    /// Top-level item inside a balanced group (`item(target, "sep", index)`).
    Item {
        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Span covering the target identifier in the definition file.
        target_span: Span,

        /// Top-level separator literal.
        separator: String,

        /// Span covering the separator literal in the definition file.
        separator_span: Span,

        /// 0-based index expression (negative counts from the end).
        index: Box<ExprAst>,
    },

    /// Count of non-empty top-level items inside a balanced group (`item_count(target, "sep")`).
    ItemCount {
        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Span covering the target identifier in the definition file.
        target_span: Span,

        /// Top-level separator literal.
        separator: String,

        /// Span covering the separator literal in the definition file.
        separator_span: Span,
    },

    /// Comment check over a capture or field using the source's `ignore comments` rules (`has_comment(target)`).
    HasComment {
        /// Capture or field name whose text is scanned for comments.
        target: String,

        /// Span covering the target identifier in the definition file.
        target_span: Span,
    },

    /// Cross-fact existence check (`exists <relation> Source.Fact [on (...)]`).
    ExistsFact {
        /// Relation and target fact query.
        query: CrossFactQueryAst,
    },

    /// Cross-fact match count (`count(<relation> Source.Fact [on (...)])`).
    CountFact {
        /// Relation and target fact query.
        query: CrossFactQueryAst,
    },

    /// String concatenation or integer addition (`lhs + rhs`).
    Concat(Box<ExprAst>, Box<ExprAst>),

    /// Integer subtraction (`lhs - rhs`).
    Sub(Box<ExprAst>, Box<ExprAst>),

    /// Formatted string template (`format("{a}/{b}")`), using `message` template syntax.
    Format {
        /// Raw template string literal.
        template: LiteralAst,
    },

    /// Bounded recursive hole substitution backed by a target fact lookup
    /// (`resolve(text, matching Source.Fact on (key), value[, open, close])`).
    Resolve {
        /// Expression producing the input text to expand.
        text: Box<ExprAst>,

        /// Qualified target fact reference (`Source.Fact`).
        target: FactRefAst,

        /// Dotted key field on `target` matched against each hole name.
        key: LiteralAst,

        /// Dotted value field on `target` substituted for matched holes.
        value: LiteralAst,

        /// Optional opening delimiter (defaults to `"{"`).
        open: Option<LiteralAst>,

        /// Optional closing delimiter (defaults to `"}"`).
        close: Option<LiteralAst>,
    },

    /// Cross-fact integer sum (`sum(<relation> Source.Fact [on (...)], field)`).
    SumFact {
        /// Relation and target fact query.
        query: CrossFactQueryAst,

        /// Dotted integer field name summed across matching target facts.
        field: LiteralAst,
    },

    /// Cross-fact field lookup (`lookup(<relation> Source.Fact [on (...)], field)`).
    LookupFact {
        /// Relation and target fact query.
        query: CrossFactQueryAst,

        /// Dotted field name read from the first matching target fact.
        field: LiteralAst,
    },

    /// Call to a user-defined named expression (`name(arg1, ...)`).
    CallDefine {
        /// Declared name of the `define` helper being invoked.
        name: String,

        /// Span covering the callee identifier in the definition file.
        span: Span,

        /// Argument expressions passed to the definition, in call order.
        args: Vec<ExprAst>,
    },
}
