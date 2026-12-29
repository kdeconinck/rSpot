// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! AST type for top-level `files` named file set declarations.
use crate::Span;

/// Top-level named file set declaration (`files Name = "<glob>", ... [excluding "<glob>", ...]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSetDeclAst {
    /// Declared name of the file set.
    pub name: String,

    /// Span covering the declared name identifier in the definition file.
    pub name_span: Span,

    /// Unescaped glob patterns selecting target files.
    pub includes: Vec<String>,

    /// Unescaped glob patterns excluding target files.
    pub excludes: Vec<String>,
}
