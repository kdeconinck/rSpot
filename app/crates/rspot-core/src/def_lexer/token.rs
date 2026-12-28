// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token record emitted while lexing `.rspot` definition files.
use super::DefTokenKind;
use crate::Span;

/// Single token lexed from a `.rspot` definition file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefToken {
    /// Category of the token.
    pub kind: DefTokenKind,

    /// Byte-offset span of the token in the definition text.
    pub span: Span,
}

impl DefToken {
    /// Creates a new definition token with the given kind and span.
    pub fn new(kind: DefTokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}
