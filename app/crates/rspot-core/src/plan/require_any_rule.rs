// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered IR for top-level `require any <Source>.<Fact>` rules.
use super::MessageTemplate;
use crate::{Severity, Symbol};

/// Compiled repository-level rule ensuring at least one instance of `source.fact` exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireAnyRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Severity emitted when no matching fact instances exist.
    pub severity: Severity,

    /// Target source name (or derived source namespace).
    pub source: String,

    /// Target fact name within `source`.
    pub fact: String,

    /// Compiled static message template (only escaped literal braces allowed).
    pub message: MessageTemplate,

    /// Optional compiled static explanation template.
    pub why: Option<MessageTemplate>,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}
