// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST types for inline multi-file `test` blocks.
use super::TestExpectAst;
use crate::Span;

/// Single virtual file declared inside a multi-file `test` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestFileAst {
    /// Virtual relative path matched against `source` globs.
    pub path: String,

    /// Span covering the file path string literal.
    pub path_span: Span,

    /// Dedented file contents.
    pub input: String,
}

/// Parsed representation of a `test "name" { file "..." = """..."""; expect ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiTestAst {
    /// Human-readable test name.
    pub name: String,

    /// Virtual files included in the in-memory test workspace.
    pub files: Vec<TestFileAst>,

    /// Expected outcome assertion across all matching sources and joins.
    pub expect: TestExpectAst,
}
