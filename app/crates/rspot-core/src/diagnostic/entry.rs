// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured diagnostic record emitted by analysis rules.
use super::Severity;
use crate::{SourceId, Span, Symbol};

/// A finding reported against a source span by a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Interned identifier of the rule that emitted this diagnostic.
    pub rule_id: Symbol,

    /// Severity level of the diagnostic.
    pub severity: Severity,

    /// Source file containing the finding.
    pub source: SourceId,

    /// Byte-offset span of the finding within `source`.
    pub span: Span,

    /// Human-readable diagnostic message.
    pub message: String,

    /// Optional explanation describing why the rule fired or how to fix it.
    pub why: Option<String>,
}
