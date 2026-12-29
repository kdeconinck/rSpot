// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Grouped comment, string, and interpolation skip rules passed to the target lexer.
use crate::{CommentSpec, InterpSpec, StringSpec};

/// Collections of comment, string, and interpolated-string syntaxes skipped during target lexing.
#[derive(Debug, Clone, Copy, Default)]
pub struct IgnoreRules<'a> {
    /// Comment syntaxes skipped with no emitted tokens.
    pub comments: &'a [CommentSpec],

    /// Comment syntaxes kept visible as whole-comment `doc_comment` tokens when referenced.
    pub comment_exceptions: &'a [CommentSpec],

    /// String literal syntaxes skipped with no emitted tokens.
    pub strings: &'a [StringSpec],

    /// Interpolated string syntaxes whose literal parts are skipped and holes are lexed normally.
    pub interpolations: &'a [InterpSpec],
}
