// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Scoped inner pattern matcher executed inside an outer rule's matched delimiters.
use super::{RuleStep, TokenDef};

/// Inner sub-pattern scanned inside a matched rule's delimiter group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerMatch {
    /// Lowered inner pattern steps.
    pub steps: Vec<RuleStep>,

    /// Token definitions local to this inner pattern (isolated from `SourcePlan::tokens`).
    pub tokens: Vec<TokenDef>,

    /// Reusable pattern bodies local to this inner pattern (indexed by [`RuleStep::Pattern`]).
    pub patterns: Vec<RuleStep>,
}
