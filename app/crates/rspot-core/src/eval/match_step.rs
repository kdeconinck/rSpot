// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Detailed matched or skipped segment produced during rule pattern evaluation.
use crate::{Span, TokenId};

/// Single segment matched by a rule step when inspecting parse trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchedStep {
    /// Matched a registered target token.
    Token {
        /// Identifier of the matched token definition.
        token_id: TokenId,

        /// Byte span covered by the matched token.
        span: Span,
    },

    /// Flatly skipped span produced by a `...` wildcard step.
    Skipped {
        /// Number of recognized tokens skipped inside this range.
        token_count: usize,

        /// Byte span covering the skipped region between anchor tokens.
        span: Span,
    },
}
