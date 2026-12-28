// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Recursive directory walking helpers for CLI commands.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Recursively collects files under `root` whose normalized relative path ends with `suffix`.
pub fn collect_files_by_suffix(root: &Path, suffix: &str) -> io::Result<Vec<PathBuf>> {
    let mut results = Vec::new();
    walk_dir(root, root, suffix, &mut results)?;
    results.sort();

    Ok(results)
}

/// Extracts a simple trailing extension/suffix (such as `.txt`) from a glob pattern.
pub fn suffix_from_glob(glob: &str) -> &str {
    match glob.rsplit_once('*') {
        Some((_, tail)) => tail,
        None => glob,
    }
}

fn walk_dir(root: &Path, current: &Path, suffix: &str, results: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            walk_dir(root, &path, suffix, results)?;
            continue;
        }

        if path.is_file() && matches_suffix(root, &path, suffix) {
            results.push(path);
        }
    }

    Ok(())
}

fn matches_suffix(root: &Path, path: &Path, suffix: &str) -> bool {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let normalized = relative.to_string_lossy().replace('\\', "/");

    normalized.ends_with(suffix)
}

#[cfg(test)]
mod tests {
    use super::suffix_from_glob;

    #[test]
    fn suffix_from_glob_double_star_extension_returns_dot_extension() {
        // Arrange.
        let glob = "**/*.txt";

        // Act.
        let suffix = suffix_from_glob(glob);

        // Assert.
        assert_eq!(suffix, ".txt");
    }

    #[test]
    fn suffix_from_glob_single_star_extension_returns_dot_extension() {
        // Arrange.
        let glob = "*.rs";

        // Act.
        let suffix = suffix_from_glob(glob);

        // Assert.
        assert_eq!(suffix, ".rs");
    }

    #[test]
    fn suffix_from_glob_literal_name_returns_full_pattern() {
        // Arrange.
        let glob = "notes.txt";

        // Act.
        let suffix = suffix_from_glob(glob);

        // Assert.
        assert_eq!(suffix, "notes.txt");
    }
}
