// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `where` filter expression and evaluator over captured values.
use std::collections::{BTreeMap, BTreeSet};

use super::{DerivedKeyPair, MessageTemplate, RuleStep, TokenDef};
use crate::eval::CrossFactCache;
use crate::lexer::strip_outer_delimiters;
use crate::split_top_level;
use crate::{
    CmpOp, FactInstance, IgnoreRules, JoinRelation, QuantifierKind, Span, StringMethod, lex_literals_ignoring,
    resolve_path, wildcard_match,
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
            | Self::Sub(left, right) => {
                left.collect_referenced_captures(out) && right.collect_referenced_captures(out)
            }
            Self::In { value, items, .. } => {
                value.collect_referenced_captures(out)
                    && items.iter().all(|item| item.collect_referenced_captures(out))
            }
            Self::Call { receiver, args, .. } => {
                receiver.collect_referenced_captures(out)
                    && args.iter().all(|arg| arg.collect_referenced_captures(out))
            }
            Self::Contains { target, .. }
            | Self::Count { target, .. }
            | Self::ItemCount { target, .. } => {
                out.insert(target.clone());
                true
            }
            Self::Quantify { target, predicate, .. } => {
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
            | Self::Sub(left, right) => {
                left.collect_deferred_value_refs(out) && right.collect_deferred_value_refs(out)
            }
            Self::In { value, items, .. } => {
                value.collect_deferred_value_refs(out)
                    && items.iter().all(|item| item.collect_deferred_value_refs(out))
            }
            Self::Call { receiver, args, .. } => {
                receiver.collect_deferred_value_refs(out)
                    && args.iter().all(|arg| arg.collect_deferred_value_refs(out))
            }
            Self::Resolve { text, .. } => text.collect_deferred_value_refs(out),
            Self::Contains { .. }
            | Self::Count { .. }
            | Self::Quantify { .. }
            | Self::Item { .. }
            | Self::ItemCount { .. }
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
            Self::Capture(name) => {
                if let Some(val) = ctx.values.and_then(|map| map.get(name)) {
                    return Ok(val.clone());
                }

                ctx.captures
                    .get(name)
                    .map(|span| Value::Str(span.slice(ctx.source).to_string()))
                    .ok_or_else(|| format!("unbound capture '{name}'"))
            }
            Self::Not(inner) => Ok(Value::Bool(!inner.eval_with(ctx)?.into_bool()?)),
            Self::Compare { op, left, right } => {
                let lhs = left.eval_with(ctx)?;
                let rhs = right.eval_with(ctx)?;

                eval_compare(*op, lhs, rhs).map(Value::Bool)
            }
            Self::In { value, items, negated } => {
                let needle = value.eval_with(ctx)?;
                let mut found = false;

                for item in items {
                    if eval_compare(CmpOp::Eq, needle.clone(), item.eval_with(ctx)?)? {
                        found = true;

                        break;
                    }
                }

                Ok(Value::Bool(found != *negated))
            }
            Self::And(left, right) => {
                if !left.eval_with(ctx)?.into_bool()? {
                    return Ok(Value::Bool(false));
                }

                right.eval_with(ctx)?.into_bool().map(Value::Bool)
            }
            Self::Or(left, right) => {
                if left.eval_with(ctx)?.into_bool()? {
                    return Ok(Value::Bool(true));
                }

                right.eval_with(ctx)?.into_bool().map(Value::Bool)
            }
            Self::Call { receiver, method, args } => {
                let target = match receiver.eval_with(ctx)? {
                    Value::Str(text) | Value::IntText(text) => text,
                    other => return Err(format!("string method receiver must be a string, got '{other:?}'")),
                };
                let values = args
                    .iter()
                    .map(|expr| expr.eval_with(ctx))
                    .collect::<Result<Vec<_>, _>>()?;

                apply_string_method(*method, &target, &values)
            }
            Self::Contains {
                target,
                steps,
                tokens,
                patterns,
                negated,
            } => {
                let text = contains_target_text(&ctx, target)?;
                let inner = strip_outer_delimiters(&text);
                let stream = lex_literals_ignoring(inner, tokens, ctx.ignore);
                let found = (0..stream.len()).any(|start| {
                    let match_ctx = crate::eval::MatchCtx {
                        tokens: stream.tokens(),
                        token_defs: tokens,
                        patterns,
                        ignore: ctx.ignore,
                        source: inner,
                    };

                    crate::eval::match_from(match_ctx, start, steps).is_some_and(|state| state.tok_idx > start)
                });

                Ok(Value::Bool(if *negated { !found } else { found }))
            }
            Self::Count {
                target,
                steps,
                tokens,
                patterns,
            } => {
                let text = contains_target_text(&ctx, target)?;
                let inner = strip_outer_delimiters(&text);
                let stream = lex_literals_ignoring(inner, tokens, ctx.ignore);
                let match_ctx = crate::eval::MatchCtx {
                    tokens: stream.tokens(),
                    token_defs: tokens,
                    patterns,
                    ignore: ctx.ignore,
                    source: inner,
                };
                let mut count = 0i64;
                let mut idx = 0;

                while idx < stream.len() {
                    if let Some(state) = crate::eval::match_from(match_ctx, idx, steps)
                        && state.tok_idx > idx
                    {
                        count += 1;
                        idx = state.tok_idx;
                        continue;
                    }

                    idx += 1;
                }

                Ok(Value::Int(count))
            }
            Self::Quantify {
                kind,
                var,
                target,
                separator,
                predicate,
            } => {
                let text = contains_target_text(&ctx, target)?;
                let items = split_top_level(&text, separator, ctx.ignore);
                let mut scoped_values = ctx.values.cloned().unwrap_or_default();

                for item in items {
                    scoped_values.insert(var.clone(), Value::Str(item.to_string()));
                    let item_ctx = EvalCtx {
                        captures: ctx.captures,
                        values: Some(&scoped_values),
                        source: ctx.source,
                        ignore: ctx.ignore,
                        patterns: ctx.patterns,
                        cross_facts: ctx.cross_facts,
                    };
                    let matched = predicate.eval_with(item_ctx)?.into_bool()?;

                    match kind {
                        QuantifierKind::All if !matched => return Ok(Value::Bool(false)),
                        QuantifierKind::Any if matched => return Ok(Value::Bool(true)),
                        QuantifierKind::None if matched => return Ok(Value::Bool(false)),
                        _ => {}
                    }
                }

                Ok(Value::Bool(!matches!(kind, QuantifierKind::Any)))
            }
            Self::Item {
                target,
                separator,
                index,
            } => {
                let text = contains_target_text(&ctx, target)?;
                let idx = match index.eval_with(ctx)? {
                    Value::Int(num) => num,
                    Value::IntText(raw) => parse_int_value(&raw)?,
                    other => return Err(format!("item requires an integer index, got '{other:?}'")),
                };
                let items = split_top_level(&text, separator, ctx.ignore);
                let resolved = if idx < 0 { idx + items.len() as i64 } else { idx };
                let item = usize::try_from(resolved).ok().and_then(|pos| items.get(pos)).copied();

                Ok(Value::Str(item.unwrap_or_default().to_string()))
            }
            Self::ItemCount { target, separator } => {
                let text = contains_target_text(&ctx, target)?;
                let count = split_top_level(&text, separator, ctx.ignore).len() as i64;

                Ok(Value::Int(count))
            }
            Self::ExistsFact { query } => crate::eval::eval_cross_fact_exists(query, &ctx),
            Self::CountFact { query } => crate::eval::eval_cross_fact_count(query, &ctx),
            Self::SumFact { query, field, .. } => crate::eval::eval_cross_fact_sum(query, field, &ctx),
            Self::LookupFact { query, field, .. } => crate::eval::eval_cross_fact_lookup(query, field, &ctx),
            Self::Concat(left, right) => match (left.eval_with(ctx)?, right.eval_with(ctx)?) {
                (Value::Str(lhs), Value::Str(rhs))
                | (Value::IntText(lhs), Value::Str(rhs))
                | (Value::Str(lhs), Value::IntText(rhs)) => Ok(Value::Str(format!("{lhs}{rhs}"))),
                (Value::Int(lhs), Value::Int(rhs)) => checked_add(lhs, rhs),
                (Value::IntText(lhs), Value::Int(rhs)) => checked_add(parse_int_value(&lhs)?, rhs),
                (Value::Int(lhs), Value::IntText(rhs)) => checked_add(lhs, parse_int_value(&rhs)?),
                (Value::IntText(lhs), Value::IntText(rhs)) => {
                    checked_add(parse_int_value(&lhs)?, parse_int_value(&rhs)?)
                }
                (lhs, rhs) => Err(format!("cannot apply '+' to '{lhs:?}' and '{rhs:?}'")),
            },
            Self::Sub(left, right) => match (left.eval_with(ctx)?, right.eval_with(ctx)?) {
                (Value::Int(lhs), Value::Int(rhs)) => checked_sub(lhs, rhs),
                (Value::IntText(lhs), Value::Int(rhs)) => checked_sub(parse_int_value(&lhs)?, rhs),
                (Value::Int(lhs), Value::IntText(rhs)) => checked_sub(lhs, parse_int_value(&rhs)?),
                (Value::IntText(lhs), Value::IntText(rhs)) => {
                    checked_sub(parse_int_value(&lhs)?, parse_int_value(&rhs)?)
                }
                (lhs, rhs) => Err(format!("cannot apply '-' to '{lhs:?}' and '{rhs:?}'")),
            },
            Self::Format(template) => {
                let values = template_values(&ctx);
                template.try_render_values(&values).map(Value::Str)
            }
            Self::Resolve { text, query } => {
                let input = match text.eval_with(ctx)? {
                    Value::Str(s) | Value::IntText(s) => s,
                    other => return Err(format!("resolve requires a string expression, got '{other:?}'")),
                };
                crate::eval::eval_resolve(&input, query, &ctx)
            }
        }
    }
}

/// Applies a built-in string helper method to `text`.
pub fn apply_string_method(method: StringMethod, text: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        StringMethod::Unquote => Ok(Value::Str(unquote_text(text).to_string())),
        StringMethod::Trim => Ok(Value::Str(text.trim().to_string())),
        StringMethod::Lower => Ok(Value::Str(text.to_lowercase())),
        StringMethod::StartsWith => Ok(Value::Bool(text.starts_with(str_arg(args, 0, "startsWith")?))),
        StringMethod::EndsWith => Ok(Value::Bool(text.ends_with(str_arg(args, 0, "endsWith")?))),
        StringMethod::Compact => Ok(Value::Str(text.chars().filter(|ch| !ch.is_whitespace()).collect())),
        StringMethod::First => {
            let sep = separator(args, "first")?;
            Ok(Value::Str(
                text.split_once(sep).map_or(text, |(head, _)| head).to_string(),
            ))
        }
        StringMethod::Last => {
            let sep = separator(args, "last")?;
            Ok(Value::Str(
                text.rsplit_once(sep).map_or(text, |(_, tail)| tail).to_string(),
            ))
        }
        StringMethod::Parts => Ok(Value::Int(text.split(separator(args, "parts")?).count() as i64)),
        StringMethod::Includes => Ok(Value::Bool(text.contains(str_arg(args, 0, "includes")?))),
        StringMethod::Length => Ok(Value::Int(text.chars().count() as i64)),
        StringMethod::Replace => replace_all(text, str_arg(args, 0, "replace")?, str_arg(args, 1, "replace")?),
        StringMethod::Matches => Ok(Value::Bool(wildcard_match(str_arg(args, 0, "matches")?, text))),
        StringMethod::Part => part_at(text, separator(args, "part")?, int_arg(args, 1, "part")?),
        StringMethod::ResolvePath => Ok(Value::Str(resolve_path(text, str_arg(args, 0, "resolvePath")?))),
    }
}

fn template_values(ctx: &EvalCtx<'_>) -> BTreeMap<String, Value> {
    let mut values: BTreeMap<String, Value> = ctx
        .captures
        .iter()
        .map(|(k, span)| (k.clone(), Value::Str(span.slice(ctx.source).to_string())))
        .collect();

    if let Some(pre) = ctx.values {
        for (k, v) in pre {
            values.insert(k.clone(), v.clone());
        }
    }

    values
}

/// Resolves the text searched by `contains`: a rule capture, or a fact field value in `for each` rules.
fn contains_target_text(ctx: &EvalCtx<'_>, target: &str) -> Result<String, String> {
    if let Some(span) = ctx.captures.get(target) {
        return Ok(span.slice(ctx.source).to_string());
    }

    match ctx.values.and_then(|values| values.get(target)) {
        Some(Value::Str(text) | Value::IntText(text)) => Ok(text.clone()),
        _ => Err(format!("unbound capture '{target}'")),
    }
}

fn replace_all(text: &str, from: &str, to: &str) -> Result<Value, String> {
    if from.is_empty() {
        return Err("replace requires a non-empty text to replace".to_string());
    }

    Ok(Value::Str(text.replace(from, to)))
}

fn part_at(text: &str, sep: &str, index: i64) -> Result<Value, String> {
    let parts: Vec<&str> = text.split(sep).collect();
    let resolved = if index < 0 { index + parts.len() as i64 } else { index };
    let part = usize::try_from(resolved).ok().and_then(|idx| parts.get(idx)).copied();

    Ok(Value::Str(part.unwrap_or_default().to_string()))
}

fn str_arg<'a>(args: &'a [Value], index: usize, method: &str) -> Result<&'a str, String> {
    match args.get(index) {
        Some(Value::Str(text) | Value::IntText(text)) => Ok(text),
        other => Err(format!("{method} requires a string argument, got '{other:?}'")),
    }
}

fn int_arg(args: &[Value], index: usize, method: &str) -> Result<i64, String> {
    match args.get(index) {
        Some(Value::Int(num)) => Ok(*num),
        Some(Value::IntText(raw)) => parse_int_value(raw),
        other => Err(format!("{method} requires an integer argument, got '{other:?}'")),
    }
}

fn separator<'a>(args: &'a [Value], method: &str) -> Result<&'a str, String> {
    match str_arg(args, 0, method)? {
        "" => Err(format!("{method} requires a non-empty separator argument")),
        sep => Ok(sep),
    }
}

fn unquote_text(text: &str) -> &str {
    let mut chars = text.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return text;
    };

    if first == last && matches!(first, '"' | '\'' | '`') {
        &text[first.len_utf8()..text.len() - last.len_utf8()]
    } else {
        text
    }
}

fn parse_int_value(raw: &str) -> Result<i64, String> {
    raw.parse::<i64>()
        .map_err(|_| format!("integer overflow parsing '{raw}' as i64"))
}

fn checked_add(lhs: i64, rhs: i64) -> Result<Value, String> {
    lhs.checked_add(rhs)
        .map(Value::Int)
        .ok_or_else(|| format!("integer overflow in '{lhs} + {rhs}'"))
}

fn checked_sub(lhs: i64, rhs: i64) -> Result<Value, String> {
    lhs.checked_sub(rhs)
        .map(Value::Int)
        .ok_or_else(|| format!("integer overflow in '{lhs} - {rhs}'"))
}

fn eval_compare(op: CmpOp, lhs: Value, rhs: Value) -> Result<bool, String> {
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => Ok(apply_ord(op, a.cmp(&b))),
        (Value::IntText(a), Value::IntText(b)) => {
            if matches!(op, CmpOp::Eq | CmpOp::NotEq) {
                Ok(apply_ord(op, a.cmp(&b)))
            } else {
                Ok(apply_ord(op, parse_int_value(&a)?.cmp(&parse_int_value(&b)?)))
            }
        }
        (Value::Str(a) | Value::IntText(a), Value::Int(b)) => {
            let parsed = a
                .parse::<i64>()
                .map_err(|_| format!("cannot compare '{a}' as integer"))?;

            Ok(apply_ord(op, parsed.cmp(&b)))
        }
        (Value::Int(a), Value::Str(b) | Value::IntText(b)) => {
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
        (Value::Str(a) | Value::IntText(a), Value::Bool(b)) => {
            let parsed = a
                .parse::<bool>()
                .map_err(|_| format!("cannot compare '{a}' as boolean"))?;

            eval_compare(op, Value::Bool(parsed), Value::Bool(b))
        }
        (Value::Bool(a), Value::Str(b) | Value::IntText(b)) => {
            let parsed = b
                .parse::<bool>()
                .map_err(|_| format!("cannot compare '{b}' as boolean"))?;

            eval_compare(op, Value::Bool(a), Value::Bool(parsed))
        }
        (Value::Str(a) | Value::IntText(a), Value::Str(b) | Value::IntText(b)) => Ok(apply_ord(op, a.cmp(&b))),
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    use super::{EvalCtx, Value};
    use crate::plan::lower::{LowerCtx, lower_expr};
    use crate::{IgnoreRules, Interner, SourceTable, evaluate_queries, extract_facts, lower_query_rules};
    use crate::{lower_source, parse_definition, parse_definition_file};

    fn eval_where(expr_text: &str, values: &[(&str, Value)]) -> Result<Value, String> {
        let def = format!(
            r#"
source s from "*.s" {{
  fact F match "x" {{
    out = {expr_text}
  }}
}}
"#
        );
        let parsed = parse_definition(&def).unwrap();
        let allowed: BTreeSet<String> = values.iter().map(|(k, _)| (*k).to_string()).collect();
        let tokens = HashMap::new();
        let patterns = HashMap::new();
        let lower_ctx = LowerCtx {
            custom_tokens: &tokens,
            pattern_indices: &patterns,
            pattern_decls: &[],
        };
        let lowered = lower_expr(&parsed.fact_decls[0].computed[0].expr, &allowed, &lower_ctx).unwrap();
        let value_map: BTreeMap<String, Value> = values.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
        let captures = BTreeMap::new();

        lowered.eval_with(EvalCtx {
            captures: &captures,
            values: Some(&value_map),
            source: "",
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: None,
        })
    }

    #[test]
    fn eval_with_plus_and_minus_on_integers_returns_int() {
        // Arrange.
        let values = [("a", Value::Int(10))];

        // Act.
        let added = eval_where("a + 5", &values).unwrap();
        let subtracted = eval_where("a - 3", &values).unwrap();

        // Assert.
        assert_eq!((added, subtracted), (Value::Int(15), Value::Int(7)));
    }

    #[test]
    fn eval_with_plus_on_strings_still_concatenates() {
        // Arrange.
        let values = [("a", Value::Str("foo".to_string()))];

        // Act.
        let result = eval_where(r#"a + "bar""#, &values).unwrap();

        // Assert.
        assert_eq!(result, Value::Str("foobar".to_string()));
    }

    #[test]
    fn eval_with_mixed_or_string_minus_returns_error() {
        // Arrange.
        let values = [("s", Value::Str("a".to_string())), ("n", Value::Int(1))];

        // Act.
        let str_plus_int = eval_where("s + n", &values);
        let int_plus_str = eval_where("n + s", &values);
        let str_minus_str = eval_where("s - s", &values);
        let int_minus_str = eval_where("n - s", &values);

        // Assert.
        assert!(str_plus_int.is_err());
        assert!(int_plus_str.is_err());
        assert!(str_minus_str.is_err());
        assert!(int_minus_str.is_err());
    }

    #[test]
    fn eval_with_plus_and_minus_are_left_associative() {
        // Arrange.
        let values = [];

        // Act.
        let subs = eval_where("10 - 3 - 2", &values).unwrap();
        let mixed = eval_where("10 - 3 + 1", &values).unwrap();

        // Assert.
        assert_eq!((subs, mixed), (Value::Int(5), Value::Int(8)));
    }

    #[test]
    fn eval_with_negative_literals_and_spacing_variants_evaluate_correctly() {
        // Arrange.
        let values = [("a", Value::Int(10))];

        // Act.
        let neg = eval_where("-1", &values).unwrap();
        let spaced = eval_where("a - 1", &values).unwrap();
        let left_space = eval_where("a -1", &values).unwrap();
        let tight = eval_where("a-1", &values).unwrap();
        let double_neg = eval_where("a - -1", &values).unwrap();

        // Assert.
        assert_eq!(
            (neg, spaced, left_space, tight, double_neg),
            (
                Value::Int(-1),
                Value::Int(9),
                Value::Int(9),
                Value::Int(9),
                Value::Int(11)
            )
        );
    }

    #[test]
    fn eval_with_checked_overflow_returns_error() {
        // Arrange.
        let values = [("max", Value::Int(i64::MAX)), ("min", Value::Int(i64::MIN))];

        // Act.
        let add_overflow = eval_where("max + 1", &values);
        let sub_overflow = eval_where("min - 1", &values);

        // Assert.
        assert!(add_overflow.unwrap_err().contains("integer overflow"));
        assert!(sub_overflow.unwrap_err().contains("integer overflow"));
    }

    #[test]
    fn eval_with_line_span_subtraction_in_top_level_for_each_filters_long_blocks() {
        // Arrange.
        let def = r#"
source Code from "*.code" {
  fact Block match "fn" name:ident braces
}
warn LONG_BLOCK
  for each r in Code.Block
  where r.end_line - r.line > 2
  message "Block '{r.name}' spans too many lines."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &[plan.clone()], &[], &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.code", "fn short {\n}\nfn long {\n  a\n  b\n}\n");
        let facts = BTreeMap::from([("Code".to_string(), extract_facts(&plan, sources.get(id)).unwrap())]);

        // Act.
        let diagnostics = evaluate_queries(&queries, &facts).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "Block 'long' spans too many lines.");
    }
}
