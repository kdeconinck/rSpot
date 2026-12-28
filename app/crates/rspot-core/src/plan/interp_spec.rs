// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered interpolated-string specification inside a [`SourcePlan`](super::SourcePlan).
use super::StringEscape;

/// Interpolated string whose literal segments are skipped while expression holes are lexed normally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterpSpec {
    /// Opening prefix starting the interpolated string (e.g. `$\"` or `` ` ``).
    pub prefix: String,

    /// Closing delimiter ending the interpolated string (e.g. `\"` or `` ` ``).
    pub end: String,

    /// Delimiter opening an expression hole (e.g. `{` or `${`).
    pub expr_open: String,

    /// Opening delimiter paired with `expr_close` for nested balance tracking.
    pub nest_open: char,

    /// Closing delimiter ending an expression hole (e.g. `}`).
    pub expr_close: char,

    /// Escape sequence rule inside literal segments.
    pub escape: StringEscape,
}
