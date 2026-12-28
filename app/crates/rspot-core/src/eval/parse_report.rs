// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Combined token stream and rule match trees returned by [`parse_source`](super::parse_source).
use super::RuleMatch;
use crate::TokenStream;

/// Inspection report containing both the lexed token stream and all matched rule trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseReport {
    /// Token stream and unknown spans produced for the target file.
    pub stream: TokenStream,

    /// Matched rule trees sorted by starting byte offset.
    pub matches: Vec<RuleMatch>,
}
