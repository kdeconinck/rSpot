// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for an interpolated-string exception inside `ignore strings ... except`.
use super::LiteralAst;

/// Interpolated string rule declared inside `ignore strings ... except "<prefix>".."<expr_open>"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterpSpecAst {
    /// Opening prefix starting the interpolated string (e.g. `$\"` or `` ` ``).
    pub prefix: LiteralAst,

    /// Delimiter opening an expression hole inside the string (e.g. `{` or `${`).
    pub expr_open: LiteralAst,
}
