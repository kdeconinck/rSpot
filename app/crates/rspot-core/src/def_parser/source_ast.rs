// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `source` block in a `.rspot` definition.
use super::RuleAst;
use crate::Span;

/// Parsed representation of a `source <name> from "<glob>" { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAst {
    /// Declared source block name.
    pub name: String,

    /// Span covering the source block name.
    pub name_span: Span,

    /// Unescaped glob pattern selecting target files.
    pub glob: String,

    /// Rules declared inside the source block.
    pub rules: Vec<RuleAst>,
}
