// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `source` block in a `.rspot` definition.
use super::{CommentSpecAst, InterpSpecAst, PatternDeclAst, RuleAst, StringSpecAst, TokenDeclAst};
use crate::Span;

/// Parsed representation of a `source <name> from "<glob>", ... [excluding "<glob>", ...] { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAst {
    /// Declared source block name.
    pub name: String,

    /// Span covering the source block name.
    pub name_span: Span,

    /// Unescaped glob patterns selecting target files.
    pub includes: Vec<String>,

    /// Unescaped glob patterns excluding target files.
    pub excludes: Vec<String>,

    /// Comment markers skipped during target lexing.
    pub comments: Vec<CommentSpecAst>,

    /// String delimiters skipped during target lexing.
    pub strings: Vec<StringSpecAst>,

    /// Interpolated string exceptions whose expression holes are lexed normally.
    pub interpolations: Vec<InterpSpecAst>,

    /// Custom `token <name> = <expr>` declarations.
    pub token_decls: Vec<TokenDeclAst>,

    /// Reusable `pattern <name> = <expr>` declarations.
    pub pattern_decls: Vec<PatternDeclAst>,

    /// Rules declared inside the source block.
    pub rules: Vec<RuleAst>,
}
