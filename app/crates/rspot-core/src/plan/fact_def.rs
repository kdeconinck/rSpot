// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered fact extractor definition inside a [`SourcePlan`](super::SourcePlan).
use super::{InnerMatch, RuleStep, WhereExpr};

/// Derived field evaluated on each extracted fact instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedField {
    /// Derived field name.
    pub name: String,

    /// Expression computing the field value.
    pub expr: WhereExpr,
}

/// Compiled fact extractor produced from a [`FactDeclAst`](crate::FactDeclAst).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactDef {
    /// Declared fact type name.
    pub name: String,

    /// When `true`, emits exactly one fact per matching file at line 1 with span `0..0`.
    pub per_file: bool,

    /// Lowered pattern steps matched against the source token stream (empty when `per_file` is `true`).
    pub steps: Vec<RuleStep>,

    /// Optional nested pattern scanned inside the last balanced group; yields one fact per inner match.
    pub inner_match: Option<InnerMatch>,

    /// Capture names guaranteed to be present as fields on every extracted instance.
    pub fields: Vec<String>,

    /// Derived fields computed in declaration order after captures are extracted.
    pub computed: Vec<ComputedField>,

    /// Derived fields that read other facts (or depend on earlier deferred fields),
    /// evaluated after all sources finish extraction.
    pub deferred_computed: Vec<ComputedField>,
}

impl FactDef {
    /// Returns `true` if this fact declares any cross-fact computed fields.
    pub fn has_cross_computed(&self) -> bool {
        !self.deferred_computed.is_empty()
    }
}
