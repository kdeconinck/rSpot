// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Normalized forward-slash glob pattern matching.
mod matcher;

pub use matcher::{CompiledGlob, glob_excludes_subtree, glob_match, glob_may_match_dir, wildcard_match};
