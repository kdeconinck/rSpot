// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Grouped comment and string skip rules passed to the target lexer.
use crate::{CommentSpec, StringSpec};

/// Collections of comment and string syntaxes skipped during target lexing.
#[derive(Debug, Clone, Copy, Default)]
pub struct IgnoreRules<'a> {
    /// Comment syntaxes skipped with no emitted tokens.
    pub comments: &'a [CommentSpec],

    /// String literal syntaxes skipped with no emitted tokens.
    pub strings: &'a [StringSpec],
}
