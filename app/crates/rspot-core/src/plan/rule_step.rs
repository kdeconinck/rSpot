// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered matching step inside a [`ForbidRule`](super::ForbidRule).
use crate::TokenId;

/// Single step in a lowered [`ForbidRule`](super::ForbidRule) pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleStep {
    /// Matches a specific registered token identifier.
    Token(TokenId),

    /// Matches a balanced delimiter pair (`parens`, `braces`, `brackets`) over flat tokens.
    Delim {
        /// Token ID of the opening delimiter (`"("`, `"{"`, or `"["`).
        open: TokenId,

        /// Token ID of the closing delimiter (`")"`, `"}"`, or `"]"`).
        close: TokenId,
    },

    /// Flatly skips zero or more tokens and unknown text up to the next anchor token.
    Skip,

    /// Matches a sequence of steps in order.
    Seq(Vec<RuleStep>),

    /// Matches one of several alternative branches (`a | b`), backtracking on failure.
    Alt(Vec<RuleStep>),

    /// Matches `inner` zero or one time (`?`).
    Optional(Box<RuleStep>),

    /// Matches `inner` zero or more times (`*`).
    ZeroOrMore(Box<RuleStep>),

    /// Repeated pattern item matching one or more times (`+`).
    OneOrMore(Box<RuleStep>),

    /// Invokes a named reusable pattern stored at this index in [`SourcePlan::patterns`](super::SourcePlan).
    Pattern(usize),

    /// Captures the byte span matched by `inner` under `name`.
    Capture {
        /// Capture binding name.
        name: String,

        /// Inner step whose matched span is recorded.
        inner: Box<RuleStep>,
    },
}
