// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered execution plan for a single `source` block.
use super::{CommentSpec, FactDef, FactRule, ForbidRule, InterpSpec, RuleStep, StringSpec, TokenDef, UniqueRule};
use crate::{Symbol, glob_excludes_subtree, glob_match, glob_may_match_dir};

/// Inspectable execution plan produced by lowering a [`SourceAst`](crate::SourceAst).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePlan {
    /// Interned source block name.
    pub name: Symbol,

    /// Optional named file set expanded into `includes` and `excludes`.
    pub file_set: Option<String>,

    /// Include globs selecting target files for this source.
    pub includes: Vec<String>,

    /// Exclude globs filtering out target files for this source.
    pub excludes: Vec<String>,

    /// Bundled language presets expanded into this source block, in declaration order.
    pub presets: Vec<String>,

    /// Comment syntax skipped during target lexing.
    pub comments: Vec<CommentSpec>,

    /// Comment syntax kept visible as whole-comment `doc_comment` tokens (`ignore comments ... except ...`).
    pub comment_exceptions: Vec<CommentSpec>,

    /// String literal syntax skipped during target lexing.
    pub strings: Vec<StringSpec>,

    /// Interpolated string exceptions whose expression holes remain visible to rules.
    pub interpolations: Vec<InterpSpec>,

    /// Deduplicated token definitions to scan in target files.
    pub tokens: Vec<TokenDef>,

    /// Reusable pattern bodies indexed by [`RuleStep::Pattern`].
    pub patterns: Vec<RuleStep>,

    /// Compiled fact extractors declared inside this source block.
    pub facts: Vec<FactDef>,

    /// Lowered pattern-based rules evaluated against the token stream.
    pub rules: Vec<ForbidRule>,

    /// Lowered fact-based `for each` rules evaluated against extracted facts.
    pub fact_rules: Vec<FactRule>,

    /// Cross-file `unique <Fact> by (...)` rules checked across all extracted facts.
    pub unique_rules: Vec<UniqueRule>,
}

impl SourcePlan {
    /// Returns `true` if `path` matches at least one include glob and no exclude glob.
    pub fn matches_path(&self, path: &str) -> bool {
        self.includes.iter().any(|pattern| glob_match(pattern, path))
            && !self.excludes.iter().any(|pattern| glob_match(pattern, path))
    }

    /// Returns `true` if some file strictly inside `dir` could match this plan.
    pub fn may_match_dir(&self, dir: &str) -> bool {
        self.includes.iter().any(|pattern| glob_may_match_dir(pattern, dir))
            && !self.excludes.iter().any(|pattern| glob_excludes_subtree(pattern, dir))
    }

    /// Returns `true` if any fact in this source declares cross-fact computed fields.
    pub fn has_cross_computed(&self) -> bool {
        self.facts.iter().any(FactDef::has_cross_computed)
    }
}
