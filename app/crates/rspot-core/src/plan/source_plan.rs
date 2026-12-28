// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered execution plan for a single `source` block.
use super::{ForbidRule, TokenDef};
use crate::Symbol;

/// Inspectable execution plan produced by lowering a [`SourceAst`](crate::SourceAst).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePlan {
    /// Interned source block name.
    pub name: Symbol,

    /// File glob selecting target files for this source.
    pub glob: String,

    /// Deduplicated token definitions to scan in target files.
    pub tokens: Vec<TokenDef>,

    /// Lowered rules evaluated against the token stream.
    pub rules: Vec<ForbidRule>,
}
