// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `source` block in a `.rspot` definition.
use super::{
    CommentSpecAst, FactDeclAst, FactRuleAst, InterpSpecAst, LiteralAst, PatternDeclAst, RuleAst, StringSpecAst,
    TokenDeclAst, UniqueRuleAst,
};

use crate::Span;

/// Parsed representation of a `source <name> from <target> [excluding "<glob>", ...] { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAst {
    /// Declared source block name.
    pub name: String,

    /// Span covering the source block name.
    pub name_span: Span,

    /// Optional named file set referenced by `from <SetName>`.
    pub file_set: Option<LiteralAst>,

    /// Unescaped glob patterns selecting target files.
    pub includes: Vec<String>,

    /// Unescaped glob patterns excluding target files.
    pub excludes: Vec<String>,

    /// Bundled language presets expanded into this source block, in declaration order.
    pub presets: Vec<String>,

    /// Comment markers skipped during target lexing.
    pub comments: Vec<CommentSpecAst>,

    /// Comment markers kept visible as whole-comment `doc_comment` tokens (`ignore comments ... except ...`).
    pub comment_exceptions: Vec<CommentSpecAst>,

    /// String delimiters skipped during target lexing.
    pub strings: Vec<StringSpecAst>,

    /// Interpolated string exceptions whose expression holes are lexed normally.
    pub interpolations: Vec<InterpSpecAst>,

    /// Custom `token <name> = <expr>` declarations.
    pub token_decls: Vec<TokenDeclAst>,

    /// Reusable `pattern <name> = <expr>` declarations.
    pub pattern_decls: Vec<PatternDeclAst>,

    /// Fact extraction declarations (`fact <Name> match <pattern>`).
    pub fact_decls: Vec<FactDeclAst>,

    /// Pattern-based `forbid` rules declared inside the source block.
    pub rules: Vec<RuleAst>,

    /// Fact-based `for each` rules declared inside the source block.
    pub fact_rules: Vec<FactRuleAst>,

    /// Cross-file `unique <Fact> by (...)` rules declared inside the source block.
    pub unique_rules: Vec<UniqueRuleAst>,
}
