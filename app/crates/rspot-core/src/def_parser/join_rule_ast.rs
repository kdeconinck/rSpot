// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for cross-file and cross-source join rules.
use super::{ExprAst, LiteralAst};
use crate::{Severity, Span};

/// Polarity of a join rule between left and right fact sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    /// Emits a diagnostic when a left fact has NO matching right fact (`require ... matching`).
    Require,

    /// Emits a diagnostic when a left fact HAS a matching right fact (`forbid ... matching`).
    Forbid,
}

/// Relation matched between left and right fact sets in a join rule or `unless` exemption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinRelation {
    /// Matches right facts with equal composite key values (`matching Source.Fact on (keys)`).
    Matching,

    /// Matches right facts in the same file whose span contains the left fact's span (`within Source.Fact`).
    Within,

    /// Matches right facts in the same file starting at or after the left fact ends (`before Source.Fact`).
    Before,

    /// Matches right facts in the same file ending at or before the left fact starts (`after Source.Fact`).
    After,

    /// Matches right facts in the same file whose line range overlaps the left fact's (`same line as Source.Fact`).
    SameLine,

    /// Matches right facts on the immediately preceding or following line (`adjacent to Source.Fact`).
    Adjacent,
}

/// Qualified reference to a fact inside a source block (`Source.Fact`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactRefAst {
    /// Declared source block name.
    pub source_name: String,

    /// Declared fact name within that source block.
    pub fact_name: String,

    /// Span covering the qualified reference.
    pub span: Span,
}

/// An `unless` clause that exempts a left fact from a join rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinExemptionAst {
    /// `unless <expr>`: exempt left facts for which the condition over their fields holds.
    Condition(ExprAst),

    /// `unless <relation> Source.Fact [on (keys)]`: exempt left facts matched by a key or positional relation.
    Related {
        /// Key-equality or positional relation tested against `fact`.
        relation: JoinRelation,

        /// Fact whose presence exempts the left fact.
        fact: FactRefAst,

        /// Composite key field names and spans (empty for positional relations).
        on: Vec<LiteralAst>,
    },
}

/// Cross-file or cross-source join rule declared at the top level of a `.rspot` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRuleAst {
    /// Severity level emitted for each violation.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Whether matching right facts are required or forbidden.
    pub kind: JoinKind,

    /// Left-hand fact reference iterated by the join.
    pub left: FactRefAst,

    /// Right-hand fact reference matched by key or position.
    pub right: FactRefAst,

    /// Composite join key field names and spans (empty for positional relations).
    pub on: Vec<LiteralAst>,

    /// Key-equality or positional relation used to match left and right facts.
    pub relation: JoinRelation,

    /// `unless` clauses; a left fact satisfying any of them is skipped.
    pub exemptions: Vec<JoinExemptionAst>,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
