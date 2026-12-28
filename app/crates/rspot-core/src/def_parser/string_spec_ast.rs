// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a string specification inside `ignore strings`.
use super::LiteralAst;

/// String literal syntax declared inside an `ignore strings` directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringSpecAst {
    /// Opening delimiter text and definition span.
    pub start: LiteralAst,

    /// Optional closing delimiter text when different from `start` (e.g. `@"`..`"`).
    pub end: Option<LiteralAst>,
}
