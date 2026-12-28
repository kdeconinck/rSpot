// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered fact extractor definition inside a [`SourcePlan`](super::SourcePlan).
use super::RuleStep;

/// Compiled fact extractor produced from a [`FactDeclAst`](crate::FactDeclAst).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactDef {
    /// Declared fact type name.
    pub name: String,

    /// Lowered pattern steps matched against the source token stream.
    pub steps: Vec<RuleStep>,

    /// Capture names guaranteed to be present as fields on every extracted instance.
    pub fields: Vec<String>,
}
