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
        let file_type = entry.file_type()?;

        // Skip symlinks so traversal cannot escape `root` or enter directory cycles.
        if file_type.is_symlink() {
            continue;
        }

        let path = entry.path();

        if file_type.is_dir() {
            walk_dir(root, &path, suffix, results)?;
            continue;
        }

        if file_type.is_file() && matches_suffix(root, &path, suffix) {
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

    #[cfg(unix)]
    mod symlink_tests {
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::super::collect_files_by_suffix;

        static COUNTER: AtomicUsize = AtomicUsize::new(0);

        struct TempDir {
            path: PathBuf,
        }

        impl TempDir {
            fn new(name: &str) -> Self {
                let id = COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("rspot_files_{name}_{}_{id}", std::process::id()));
                fs::create_dir_all(&path).unwrap();

                Self { path }
            }
        }

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.path);
            }
        }

        #[test]
        fn collect_files_by_suffix_skips_symlinked_directory() {
            // Arrange.
            let root = TempDir::new("link_dir_root");
            let outside = TempDir::new("link_dir_outside");
            fs::write(root.path.join("inside.txt"), "ok").unwrap();
            fs::write(outside.path.join("outside.txt"), "escaped").unwrap();
            symlink(&outside.path, root.path.join("linked")).unwrap();

            // Act.
            let found = collect_files_by_suffix(&root.path, ".txt").unwrap();

            // Assert.
            assert_eq!(found, vec![root.path.join("inside.txt")]);
        }

        #[test]
        fn collect_files_by_suffix_skips_symlinked_file() {
            // Arrange.
            let root = TempDir::new("link_file_root");
            let outside = TempDir::new("link_file_outside");
            let outside_file = outside.path.join("outside.txt");
            fs::write(root.path.join("inside.txt"), "ok").unwrap();
            fs::write(&outside_file, "escaped").unwrap();
            symlink(&outside_file, root.path.join("linked.txt")).unwrap();

            // Act.
            let found = collect_files_by_suffix(&root.path, ".txt").unwrap();

            // Assert.
            assert_eq!(found, vec![root.path.join("inside.txt")]);
        }
    }
}
