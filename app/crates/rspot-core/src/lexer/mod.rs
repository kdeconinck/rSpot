// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Target source lexing utilities.
mod ignore_rules;
mod literal;
mod multi;
mod split;

pub use ignore_rules::IgnoreRules;
pub use literal::lex_literal;
pub(crate) use multi::{CommentSpan, match_pattern_len, scan_comments, skip_comment};
pub use multi::{
    SkippedKind, SkippedSpan, lex_literals, lex_literals_ignoring, lex_literals_with_comments,
    lex_literals_with_skipped,
};

pub use split::split_top_level;
pub(crate) use split::strip_outer_delimiters;
