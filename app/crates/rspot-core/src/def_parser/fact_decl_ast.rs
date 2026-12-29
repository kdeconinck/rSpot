// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `fact <Name> (match <pattern> | per file) [{ <field> = <expr> }]` declaration.
use super::{ExprAst, PatternItemAst};
use crate::Span;

/// Derived field computed from a fact's captured fields (`name = expr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedFieldAst {
    /// Derived field name.
    pub name: String,

    /// Span covering the field name in the definition file.
    pub name_span: Span,

    /// Expression computing the field value.
    pub expr: ExprAst,
}

/// Fact extraction rule declared inside a `source` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactDeclAst {
    /// Declared fact type name.
    pub name: String,

    /// Span covering the fact name in the definition file.
    pub name_span: Span,

    /// When `true`, emits exactly one fact per matching file at line 1 with span `0..0`.
    pub per_file: bool,

    /// Pattern matched to extract each fact instance (empty when `per_file` is `true`).
    pub pattern: Vec<PatternItemAst>,

    /// Optional nested pattern scanned inside the last balanced group matched by `pattern`.
    ///
    /// When present, one fact is extracted per inner match.
    pub inner_match: Option<Vec<PatternItemAst>>,

    /// Optional derived fields computed on each extracted instance.
    pub computed: Vec<ComputedFieldAst>,
}
