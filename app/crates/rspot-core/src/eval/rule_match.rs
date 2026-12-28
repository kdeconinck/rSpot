// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Detailed match tree emitted by [`parse_source`](super::parse_source).
use std::collections::BTreeMap;

use super::MatchedStep;
use crate::{Severity, Span, Symbol};

/// Structured match tree produced for a single rule occurrence in a target file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleMatch {
    /// Interned identifier of the matched rule.
    pub rule_id: Symbol,

    /// Severity configured on the matched rule.
    pub severity: Severity,

    /// Span covering the full match from first token to last token.
    pub span: Span,

    /// Ordered segments describing each matched token and skipped span.
    pub steps: Vec<MatchedStep>,

    /// Named captures bound during the match, mapping capture name to matched byte span.
    pub captures: BTreeMap<String, Span>,
}
