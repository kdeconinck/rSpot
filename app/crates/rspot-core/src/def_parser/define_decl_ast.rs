// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! AST type for top-level `define` named expression declarations.
use super::{ExprAst, LiteralAst};
use crate::Span;

/// Top-level named expression declaration (`define name(params...) = body`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefineDeclAst {
    /// Declared name of the expression helper.
    pub name: String,

    /// Span covering the declared name identifier in the definition file.
    pub name_span: Span,

    /// Formal parameter names and their spans, in declaration order.
    pub params: Vec<LiteralAst>,

    /// Expression body substituted at each call site.
    pub body: ExprAst,
}
