// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured diagnostic record emitted by analysis rules.
use super::Severity;
use crate::{SourceId, Span, Symbol};

/// Source location attached to a [`Diagnostic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagnosticLocation {
    /// Source file containing the finding.
    pub source: SourceId,

    /// Byte-offset span of the finding within `source`.
    pub span: Span,
}

/// A finding reported by a rule, optionally anchored to a source span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Interned identifier of the rule that emitted this diagnostic.
    pub rule_id: Symbol,

    /// Severity level of the diagnostic.
    pub severity: Severity,

    /// Source file and byte span for file-scoped findings, or `None` for repository-level findings.
    pub location: Option<DiagnosticLocation>,

    /// Human-readable diagnostic message.
    pub message: String,

    /// Optional explanation describing why the rule fired or how to fix it.
    pub why: Option<String>,
}
