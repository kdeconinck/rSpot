// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a comment specification inside `ignore comments`.
use super::LiteralAst;

/// Comment syntax declared inside an `ignore comments` directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentSpecAst {
    /// Line comment running from `prefix` to the next line break or EOF.
    Line {
        /// Opening marker text and definition span.
        prefix: LiteralAst,
    },

    /// Block comment running from `start` through `end` (or EOF).
    Block {
        /// Opening marker text and definition span.
        start: LiteralAst,

        /// Closing marker text and definition span.
        end: LiteralAst,
    },
}
