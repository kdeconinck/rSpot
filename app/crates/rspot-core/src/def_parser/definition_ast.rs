// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Top-level AST for a complete `.rspot` definition file.

use super::{SourceAst, TestAst};

/// Parsed representation of a `.rspot` file containing a `source` block and optional `test` blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionAst {
    /// Parsed `source` block.
    pub source: SourceAst,

    /// Inline single-file `test` blocks declared after the source.
    pub tests: Vec<TestAst>,
}
