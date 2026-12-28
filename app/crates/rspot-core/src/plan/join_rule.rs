// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered cross-file / cross-source join rule.
use super::MessageTemplate;
use crate::{JoinKind, Severity, Symbol};

/// Compiled join rule executed after all referenced sources finish extracting facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted for each violation.
    pub severity: Severity,

    /// Whether matching right facts are required or forbidden.
    pub kind: JoinKind,

    /// Left-hand source block name.
    pub left_source: String,

    /// Left-hand fact name.
    pub left_fact: String,

    /// Right-hand source block name.
    pub right_source: String,

    /// Right-hand fact name.
    pub right_fact: String,

    /// Field names forming the composite join key (empty for `within` joins).
    pub on: Vec<String>,

    /// `true` when a left fact matches a right fact in the same file whose span contains it.
    pub within: bool,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,
}
