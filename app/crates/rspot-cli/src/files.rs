// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Recursive directory walking helpers for CLI commands.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Recursively collects files under `root` whose normalized relative path satisfies `predicate`.
/// Skips the root analysis cache directory and all symbolic links.
pub fn collect_files_matching(root: &Path, predicate: impl Fn(&str) -> bool) -> io::Result<Vec<PathBuf>> {
    let mut results = Vec::new();
    walk_dir(root, root, &predicate, &mut results)?;
    results.sort();

    Ok(results)
}

fn walk_dir(
    root: &Path,
    current: &Path,
    predicate: &dyn Fn(&str) -> bool,
    results: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        if current == root && entry.file_name() == ".spot-cache" {
            continue;
        }
        let file_type = entry.file_type()?;

        // Skip symlinks so traversal cannot escape `root` or enter directory cycles.
        if file_type.is_symlink() {
            continue;
        }

        let path = entry.path();

        if file_type.is_dir() {
            walk_dir(root, &path, predicate, results)?;
            continue;
        }

        if file_type.is_file() && predicate(&relative_normalized(root, &path)) {
            results.push(path);
        }
    }

    Ok(())
}

fn relative_normalized(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);

    relative.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    mod symlink_tests {
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::super::collect_files_matching;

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
        fn collect_files_matching_skips_symlinked_directory() {
            // Arrange.
            let root = TempDir::new("link_dir_root");
            let outside = TempDir::new("link_dir_outside");
            fs::write(root.path.join("inside.txt"), "ok").unwrap();
            fs::write(outside.path.join("outside.txt"), "escaped").unwrap();
            symlink(&outside.path, root.path.join("linked")).unwrap();

            // Act.
            let found = collect_files_matching(&root.path, |path| path.ends_with(".txt")).unwrap();

            // Assert.
            assert_eq!(found, vec![root.path.join("inside.txt")]);
        }

        #[test]
        fn collect_files_matching_skips_symlinked_file() {
            // Arrange.
            let root = TempDir::new("link_file_root");
            let outside = TempDir::new("link_file_outside");
            let outside_file = outside.path.join("outside.txt");
            fs::write(root.path.join("inside.txt"), "ok").unwrap();
            fs::write(&outside_file, "escaped").unwrap();
            symlink(&outside_file, root.path.join("linked.txt")).unwrap();

            // Act.
            let found = collect_files_matching(&root.path, |path| path.ends_with(".txt")).unwrap();

            // Assert.
            assert_eq!(found, vec![root.path.join("inside.txt")]);
        }
    }
}
