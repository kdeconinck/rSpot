// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a reusable `pattern <name> = <expr>` declaration.
use super::PatternItemAst;
use crate::Span;

/// Named reusable pattern declared at top level or inside a `source` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternDeclAst {
    /// Declared pattern name.
    pub name: String,

    /// Span covering the pattern name.
    pub name_span: Span,

    /// Parsed pattern body expression.
    pub body: PatternItemAst,
}
