// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `where` filter expression AST and evaluator entry points.
mod eval;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use super::{DerivedKeyPair, MessageTemplate, RuleStep, TokenDef};
use crate::eval::CrossFactCache;
use crate::split_top_level;
use crate::{CmpOp, FactInstance, IgnoreRules, JoinRelation, QuantifierKind, Span, StringMethod};

pub use eval::apply_string_method;
use eval::{
    PatternSearch, QuantifyPatternSpec, QuantifySpec, contains_target_text, eval_capture, eval_compare, eval_concat,
    eval_contains, eval_count, eval_in, eval_item, eval_quantify, eval_quantify_pattern, eval_sub, template_values,
};

/// Cross-fact lookup context passed when evaluating `exists`, `count`, or `lookup` expressions.
#[derive(Clone, Copy)]
pub struct CrossFactCtx<'a> {
    /// All extracted and derived facts grouped by source name.
    pub facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,

    /// Source name owning the fact currently being evaluated.
    pub current_source: &'a str,

    /// Fact currently being evaluated (used for positional matching and self-exclusion).
    pub current_fact: &'a FactInstance,

    /// Lazy lookup cache valid for the current immutable snapshot of `facts_by_source`.
    pub(crate) cache: &'a CrossFactCache,
}

/// Compiled cross-fact relation query evaluated against [`CrossFactCtx::facts_by_source`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossFactQuery {
    /// Key-equality or positional relation tested against the target fact set.
    pub relation: JoinRelation,

    /// Target source name.
    pub source: String,

    /// Target fact name within `source`.
    pub fact: String,

    /// Equality key pairs `(self_field, target_field)` for `matching ... on (...)`.
    pub on: Vec<DerivedKeyPair>,

    /// Source span covering the target `Source.Fact` reference in the definition file.
    pub span: Span,
}

/// Context passed when evaluating [`WhereExpr`] predicates against a rule match.
#[derive(Clone, Copy)]
pub struct EvalCtx<'a> {
    /// Bound capture spans from the current rule match.
    pub captures: &'a BTreeMap<String, Span>,

    /// Optional pre-evaluated field values (used by chained computed fields on facts).
    pub values: Option<&'a BTreeMap<String, Value>>,

    /// Source file text backing all capture spans.
    pub source: &'a str,

    /// Comment/string skip rules applied inside scoped `contains` checks.
    pub ignore: IgnoreRules<'a>,

    /// Reusable named patterns available inside scoped `contains` checks.
    pub patterns: &'a [RuleStep],

    /// Optional cross-fact context for `exists`, `count`, and `lookup` relation expressions.
    pub cross_facts: Option<CrossFactCtx<'a>>,
}

/// Runtime value produced when evaluating a [`WhereExpr`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Text value (either a string literal or raw captured slice).
    Str(String),

    /// Raw text captured from an `int` token: compares/calculates numerically while preserving exact text.
    IntText(String),

    /// Signed 64-bit integer value.
    Int(i64),

    /// Boolean value.
    Bool(bool),
}

impl Value {
    pub(super) fn into_bool(self) -> Result<bool, String> {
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

    /// Set membership (`value [not] in (a, b, ...)`).
    In {
        /// Value tested for membership.
        value: Box<WhereExpr>,

        /// Candidate expressions, compared with `==` in order.
        items: Vec<WhereExpr>,

        /// `true` for `not in`, `false` for `in`.
        negated: bool,
    },

    /// Short-circuit logical AND (`lhs && rhs`).
    And(Box<WhereExpr>, Box<WhereExpr>),

    /// Short-circuit logical OR (`lhs || rhs`).
    Or(Box<WhereExpr>, Box<WhereExpr>),

    /// Built-in string method invocation (`receiver.method(arg?)`).
    Call {
        /// Receiver expression producing the target string.
        receiver: Box<WhereExpr>,

        /// Built-in string helper method.
        method: StringMethod,

        /// Argument expressions, in call order.
        args: Vec<WhereExpr>,
    },

    /// Scoped sub-pattern check over a captured balanced group (`target [does not] contain (...)`).
    Contains {
        /// Capture binding name whose matched text is searched.
        target: String,

        /// Lowered sub-pattern steps searched inside the captured text.
        steps: Vec<RuleStep>,

        /// Token definitions local to the sub-pattern (kept separate from `SourcePlan::tokens`).
        tokens: Vec<TokenDef>,

        /// Reusable pattern bodies local to the sub-pattern (indexed by [`RuleStep::Pattern`]).
        patterns: Vec<RuleStep>,

        /// `true` for `does not contain`, `false` for `contains`.
        negated: bool,
    },

    /// Count of non-overlapping sub-pattern matches inside a captured value (`count(target, ...)`).
    Count {
        /// Capture binding name whose matched text is searched.
        target: String,

        /// Lowered sub-pattern steps counted inside the captured text.
        steps: Vec<RuleStep>,

        /// Token definitions local to the sub-pattern (kept separate from `SourcePlan::tokens`).
        tokens: Vec<TokenDef>,

        /// Reusable pattern bodies local to the sub-pattern (indexed by [`RuleStep::Pattern`]).
        patterns: Vec<RuleStep>,
    },

    /// Quantifier over top-level items inside a balanced delimiter group.
    Quantify {
        /// Quantifier mode (`all`, `any`, or `none`).
        kind: QuantifierKind,

        /// Loop variable bound to each item's trimmed text.
        var: String,

        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Top-level separator string.
        separator: String,

        /// Predicate evaluated for each top-level item.
        predicate: Box<WhereExpr>,
    },

    /// Quantifier over non-overlapping sub-pattern matches inside a capture or field.
    QuantifyPattern {
        /// Quantifier mode (`all`, `any`, or `none`).
        kind: QuantifierKind,

        /// Loop variable bound to each matched slice (with named captures as `var.<cap>`).
        var: String,

        /// Capture or field name whose text is scanned.
        target: String,

        /// Lowered sub-pattern steps matched inside `target`.
        steps: Vec<RuleStep>,

        /// Token definitions local to the sub-pattern.
        tokens: Vec<TokenDef>,

        /// Reusable pattern bodies local to the sub-pattern.
        patterns: Vec<RuleStep>,

        /// Predicate evaluated for each match.
        predicate: Box<WhereExpr>,
    },

    /// Top-level item at `index` inside a balanced delimiter group.
    Item {
        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Top-level separator string.
        separator: String,

        /// 0-based index expression (negative counts from the end).
        index: Box<WhereExpr>,
    },

    /// Count of non-empty top-level items inside a balanced delimiter group.
    ItemCount {
        /// Capture or field name supplying the balanced group text.
        target: String,

        /// Top-level separator string.
        separator: String,
    },

    /// Returns `true` when the target text contains a comment matching the source's `ignore comments` rules.
    HasComment {
        /// Capture or field name whose text is scanned for comments.
        target: String,
    },

    /// Cross-fact existence check (`exists <relation> Source.Fact [on (...)]`).
    ExistsFact {
        /// Relation and target fact query.
        query: CrossFactQuery,
    },

    /// Cross-fact match count (`count(<relation> Source.Fact [on (...)])`).
    CountFact {
        /// Relation and target fact query.
        query: CrossFactQuery,
    },

    /// Cross-fact integer sum (`sum(<relation> Source.Fact [on (...)], field)`).
    SumFact {
        /// Relation and target fact query.
        query: CrossFactQuery,

        /// Dotted integer field name summed across matching target facts.
        field: String,

        /// Span covering the field name in the definition file.
        field_span: Span,
    },

    /// Cross-fact field lookup (`lookup(<relation> Source.Fact [on (...)], field)`).
    LookupFact {
        /// Relation and target fact query.
        query: CrossFactQuery,

        /// Dotted field name read from the first matching target fact.
        field: String,

        /// Span covering the field name in the definition file.
        field_span: Span,
    },

    /// String concatenation or checked integer addition (`lhs + rhs`).
    Concat(Box<WhereExpr>, Box<WhereExpr>),

    /// Checked integer subtraction (`lhs - rhs`).
    Sub(Box<WhereExpr>, Box<WhereExpr>),

    /// Formatted string template (`format("{a}/{b}")`).
    Format(MessageTemplate),

    /// Bounded recursive hole substitution backed by a target fact lookup.
    Resolve {
        /// Expression producing the input text to expand.
        text: Box<WhereExpr>,

        /// Target fact lookup and delimiter configuration.
        query: ResolveQuery,
    },
}

/// Compiled configuration for `resolve(text, matching Source.Fact on (key), value[, open, close])`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveQuery {
    /// Target source name.
    pub source: String,

    /// Target fact name within `source`.
    pub fact: String,

    /// Dotted key field on `target` matched against each hole name.
    pub key: String,

    /// Span covering the key field name in the definition file.
    pub key_span: Span,

    /// Dotted value field on `target` substituted for matched holes.
    pub value: String,

    /// Span covering the value field name in the definition file.
    pub value_span: Span,

    /// Opening delimiter string (defaults to `"{"`).
    pub open: String,

    /// Closing delimiter string (defaults to `"}"`).
    pub close: String,

    /// Source span covering the target `Source.Fact` reference in the definition file.
    pub span: Span,
}

impl WhereExpr {
    /// Collects capture/field names read by this expression; returns `false` if references are dynamic.
    pub(crate) fn collect_referenced_captures(&self, out: &mut BTreeSet<String>) -> bool {
        match self {
            Self::String(_) | Self::Int(_) | Self::Bool(_) => true,
            Self::Capture(name) => {
                out.insert(name.clone());

                true
            }
            Self::Not(inner) => inner.collect_referenced_captures(out),
            Self::Compare { left, right, .. }
            | Self::And(left, right)
            | Self::Or(left, right)
            | Self::Concat(left, right)
            | Self::Sub(left, right) => left.collect_referenced_captures(out) && right.collect_referenced_captures(out),
            Self::In { value, items, .. } => {
                value.collect_referenced_captures(out) && items.iter().all(|item| item.collect_referenced_captures(out))
            }
            Self::Call { receiver, args, .. } => {
                receiver.collect_referenced_captures(out) && args.iter().all(|arg| arg.collect_referenced_captures(out))
            }
            Self::Contains { target, .. }
            | Self::Count { target, .. }
            | Self::ItemCount { target, .. }
            | Self::HasComment { target } => {
                out.insert(target.clone());

                true
            }
            Self::Quantify { target, predicate, .. } | Self::QuantifyPattern { target, predicate, .. } => {
                out.insert(target.clone());

                predicate.collect_referenced_captures(out)
            }
            Self::Item { target, index, .. } => {
                out.insert(target.clone());

                index.collect_referenced_captures(out)
            }
            Self::Resolve { text, .. } => text.collect_referenced_captures(out),
            Self::ExistsFact { .. }
            | Self::CountFact { .. }
            | Self::SumFact { .. }
            | Self::LookupFact { .. }
            | Self::Format(_) => false,
        }
    }

    /// Collects local field names needed in `ctx.values` for deferred cross-fact computed fields.
    ///
    /// Cross-fact query nodes (`exists`, `count`, `sum`, `lookup`) fall back to `current_fact` directly,
    /// so they do not require pre-populating `ctx.values`.
    pub(crate) fn collect_deferred_value_refs(&self, out: &mut BTreeSet<String>) -> bool {
        match self {
            Self::String(_)
            | Self::Int(_)
            | Self::Bool(_)
            | Self::ExistsFact { .. }
            | Self::CountFact { .. }
            | Self::SumFact { .. }
            | Self::LookupFact { .. } => true,
            Self::Capture(name) => {
                out.insert(name.clone());

                true
            }
            Self::Not(inner) => inner.collect_deferred_value_refs(out),
            Self::Compare { left, right, .. }
            | Self::And(left, right)
            | Self::Or(left, right)
            | Self::Concat(left, right)
            | Self::Sub(left, right) => left.collect_deferred_value_refs(out) && right.collect_deferred_value_refs(out),
            Self::In { value, items, .. } => {
                value.collect_deferred_value_refs(out) && items.iter().all(|item| item.collect_deferred_value_refs(out))
            }
            Self::Call { receiver, args, .. } => {
                receiver.collect_deferred_value_refs(out) && args.iter().all(|arg| arg.collect_deferred_value_refs(out))
            }
            Self::Resolve { text, .. } => text.collect_deferred_value_refs(out),
            Self::Contains { .. }
            | Self::Count { .. }
            | Self::Quantify { .. }
            | Self::QuantifyPattern { .. }
            | Self::Item { .. }
            | Self::ItemCount { .. }
            | Self::HasComment { .. }
            | Self::Format(_) => false,
        }
    }

    /// Evaluates this expression as a boolean predicate, returning `false` on type errors.
    pub fn matches(&self, captures: &BTreeMap<String, Span>, source: &str) -> bool {
        self.matches_with(EvalCtx {
            captures,
            values: None,
            source,
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: None,
        })
    }

    /// Evaluates this expression as a boolean predicate with skip rules and named patterns.
    pub fn matches_with(&self, ctx: EvalCtx<'_>) -> bool {
        self.try_matches_with(ctx).unwrap_or(false)
    }

    /// Evaluates this expression as a boolean predicate, returning an error on invalid evaluation.
    pub fn try_matches_with(&self, ctx: EvalCtx<'_>) -> Result<bool, String> {
        self.eval_with(ctx)?.into_bool()
    }

    /// Evaluates this expression with short-circuiting, returning an error on invalid coercions.
    pub fn eval(&self, captures: &BTreeMap<String, Span>, source: &str) -> Result<Value, String> {
        self.eval_with(EvalCtx {
            captures,
            values: None,
            source,
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: None,
        })
    }

    /// Evaluates this expression using full [`EvalCtx`], supporting scoped `contains` checks.
    pub fn eval_with(&self, ctx: EvalCtx<'_>) -> Result<Value, String> {
        match self {
            Self::String(text) => Ok(Value::Str(text.clone())),
            Self::Int(num) => Ok(Value::Int(*num)),
            Self::Bool(flag) => Ok(Value::Bool(*flag)),
            Self::Capture(name) => eval_capture(name, ctx),
            Self::Not(inner) => Ok(Value::Bool(!inner.eval_with(ctx)?.into_bool()?)),
            Self::Compare { op, left, right } => {
                eval_compare(*op, left.eval_with(ctx)?, right.eval_with(ctx)?).map(Value::Bool)
            }
            Self::In { value, items, negated } => eval_in(value, items, *negated, ctx),
            Self::And(left, right) => eval_and(left, right, ctx),
            Self::Or(left, right) => eval_or(left, right, ctx),
            Self::Call { receiver, method, args } => eval_call(receiver, *method, args, ctx),
            Self::Contains {
                target,
                steps,
                tokens,
                patterns,
                negated,
            } => eval_contains(
                PatternSearch {
                    target,
                    steps,
                    tokens,
                    patterns,
                },
                *negated,
                ctx,
            ),
            Self::Count {
                target,
                steps,
                tokens,
                patterns,
            } => eval_count(
                PatternSearch {
                    target,
                    steps,
                    tokens,
                    patterns,
                },
                ctx,
            ),
            Self::Quantify {
                kind,
                var,
                target,
                separator,
                predicate,
            } => eval_quantify(
                QuantifySpec {
                    kind: *kind,
                    var,
                    target,
                    separator,
                    predicate,
                },
                ctx,
            ),
            Self::QuantifyPattern {
                kind,
                var,
                target,
                steps,
                tokens,
                patterns,
                predicate,
            } => eval_quantify_pattern(
                QuantifyPatternSpec {
                    kind: *kind,
                    var,
                    target,
                    steps,
                    tokens,
                    patterns,
                    predicate,
                },
                ctx,
            ),
            Self::Item {
                target,
                separator,
                index,
            } => eval_item(target, separator, index, ctx),
            Self::ItemCount { target, separator } => eval_item_count(target, separator, ctx),
            Self::HasComment { target } => eval_has_comment(target, ctx),
            Self::ExistsFact { query } => crate::eval::eval_cross_fact_exists(query, &ctx),
            Self::CountFact { query } => crate::eval::eval_cross_fact_count(query, &ctx),
            Self::SumFact { query, field, .. } => crate::eval::eval_cross_fact_sum(query, field, &ctx),
            Self::LookupFact { query, field, .. } => crate::eval::eval_cross_fact_lookup(query, field, &ctx),
            Self::Concat(left, right) => eval_concat(left.eval_with(ctx)?, right.eval_with(ctx)?),
            Self::Sub(left, right) => eval_sub(left.eval_with(ctx)?, right.eval_with(ctx)?),
            Self::Format(template) => template.try_render_values(&template_values(&ctx)).map(Value::Str),
            Self::Resolve { text, query } => eval_resolve_expr(text, query, ctx),
        }
    }
}

fn eval_and(left: &WhereExpr, right: &WhereExpr, ctx: EvalCtx<'_>) -> Result<Value, String> {
    if !left.eval_with(ctx)?.into_bool()? {
        return Ok(Value::Bool(false));
    }

    right.eval_with(ctx)?.into_bool().map(Value::Bool)
}

fn eval_or(left: &WhereExpr, right: &WhereExpr, ctx: EvalCtx<'_>) -> Result<Value, String> {
    if left.eval_with(ctx)?.into_bool()? {
        return Ok(Value::Bool(true));
    }

    right.eval_with(ctx)?.into_bool().map(Value::Bool)
}

fn eval_call(
    receiver: &WhereExpr,
    method: StringMethod,
    args: &[WhereExpr],
    ctx: EvalCtx<'_>,
) -> Result<Value, String> {
    let target = match receiver.eval_with(ctx)? {
        Value::Str(text) | Value::IntText(text) => text,
        other => return Err(format!("string method receiver must be a string, got '{other:?}'")),
    };

    let values = args
        .iter()
        .map(|expr| expr.eval_with(ctx))
        .collect::<Result<Vec<_>, _>>()?;

    apply_string_method(method, &target, &values)
}

fn eval_item_count(target: &str, separator: &str, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, target)?;
    let count = split_top_level(&text, separator, ctx.ignore).len() as i64;

    Ok(Value::Int(count))
}

fn eval_has_comment(target: &str, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, target)?;
    let found = !crate::lexer::scan_comments(&text, ctx.ignore).is_empty();

    Ok(Value::Bool(found))
}

fn eval_resolve_expr(text: &WhereExpr, query: &ResolveQuery, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let input = match text.eval_with(ctx)? {
        Value::Str(s) | Value::IntText(s) => s,
        other => return Err(format!("resolve requires a string expression, got '{other:?}'")),
    };

    crate::eval::eval_resolve(&input, query, &ctx)
}
