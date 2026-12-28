// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `token <name> = <expr>` declaration inside a `source` block.
use super::TokenExprAst;
use crate::Span;

/// Custom token definition declared inside a `source` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDeclAst {
    /// Declared token name.
    pub name: String,

    /// Span covering the token name.
    pub name_span: Span,

    /// Parsed token matching expression.
    pub expr: TokenExprAst,
}
