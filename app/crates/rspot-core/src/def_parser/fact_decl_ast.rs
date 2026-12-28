// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `fact <Name> match <pattern>` declaration.
use super::PatternItemAst;
use crate::Span;

/// Fact extraction rule declared inside a `source` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactDeclAst {
    /// Declared fact type name.
    pub name: String,

    /// Span covering the fact name in the definition file.
    pub name_span: Span,

    /// Pattern matched to extract each fact instance.
    pub pattern: Vec<PatternItemAst>,
}
