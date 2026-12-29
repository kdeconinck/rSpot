// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parallel recursive directory walking helpers with zero-allocation entry predicates.
use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::thread;

/// Maximum worker threads spawned for parallel directory traversal.
const MAX_WALK_WORKERS: usize = 8;

#[cfg(test)]
/// Recursively collects files under `root` whose normalized relative path satisfies `predicate`.
/// Skips the root analysis cache directory and all symbolic links.
pub fn collect_files_matching(root: &Path, predicate: impl Fn(&str) -> bool + Sync) -> io::Result<Vec<PathBuf>> {
    collect_files_matching_entries(
        root,
        |_, _| true,
        |dir, leaf| {
            let mut joined = String::new();

            for segment in dir {
                joined.push_str(segment);
                joined.push('/');
            }

            joined.push_str(leaf);

            predicate(&joined)
        },
    )
}

/// Recursively collects matching files using `(parent_segments, entry_name)`, pruning excluded directories.
/// Skips the root analysis cache directory and all symbolic links.
pub fn collect_files_matching_entries(
    root: &Path,
    include_dir: impl Fn(&[&str], &str) -> bool + Sync,
    include_file: impl Fn(&[&str], &str) -> bool + Sync,
) -> io::Result<Vec<PathBuf>> {
    let mut initial_dirs = Vec::new();
    let mut results = Vec::new();

    scan_dir(
        true,
        root,
        &[],
        &include_dir,
        &include_file,
        &mut initial_dirs,
        &mut results,
    )?;

    if initial_dirs.len() <= 1 {
        walk_sequential(initial_dirs, &include_dir, &include_file, &mut results)?;
        results.sort();

        return Ok(results);
    }

    let worker_count = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, MAX_WALK_WORKERS)
        .min(initial_dirs.len());

    let queue = WorkQueue::new(initial_dirs);

    let (worker_files, first_err) = run_parallel_walk(&queue, worker_count, &include_dir, &include_file);

    if let Some(err) = first_err {
        return Err(err);
    }

    for batch in worker_files {
        results.extend(batch);
    }

    results.sort();

    Ok(results)
}

fn walk_sequential(
    mut stack: Vec<DirTask>,
    include_dir: &dyn Fn(&[&str], &str) -> bool,
    include_file: &dyn Fn(&[&str], &str) -> bool,
    results: &mut Vec<PathBuf>,
) -> io::Result<()> {
    while let Some(task) = stack.pop() {
        let refs: Vec<&str> = task.segments.iter().map(String::as_str).collect();

        scan_dir(false, &task.path, &refs, include_dir, include_file, &mut stack, results)?;
    }

    Ok(())
}

struct DirTask {
    path: PathBuf,
    segments: Vec<String>,
}

struct QueueState {
    pending: VecDeque<DirTask>,
    active: usize,
    error: Option<io::Error>,
}

struct WorkQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
}

impl WorkQueue {
    fn new(initial: Vec<DirTask>) -> Self {
        Self {
            state: Mutex::new(QueueState {
                pending: VecDeque::from(initial),
                active: 0,
                error: None,
            }),
            ready: Condvar::new(),
        }
    }

    fn pop(&self) -> Option<DirTask> {
        let mut state = self.state.lock().expect("walk queue lock poisoned");

        loop {
            if state.error.is_some() {
                return None;
            }

            if let Some(task) = state.pending.pop_front() {
                state.active += 1;

                return Some(task);
            }

            if state.active == 0 {
                return None;
            }

            state = self.ready.wait(state).expect("walk queue lock poisoned");
        }
    }

    fn finish_task(&self, discovered: Vec<DirTask>, error: Option<io::Error>) {
        let mut state = self.state.lock().expect("walk queue lock poisoned");

        state.active -= 1;

        if let Some(err) = error {
            if state.error.is_none() {
                state.error = Some(err);
            }

            state.pending.clear();

            self.ready.notify_all();

            return;
        }

        if !discovered.is_empty() {
            state.pending.extend(discovered);

            self.ready.notify_all();
        } else if state.pending.is_empty() && state.active == 0 {
            self.ready.notify_all();
        }
    }
}

fn run_parallel_walk(
    queue: &WorkQueue,
    workers: usize,
    include_dir: &(dyn Fn(&[&str], &str) -> bool + Sync),
    include_file: &(dyn Fn(&[&str], &str) -> bool + Sync),
) -> (Vec<Vec<PathBuf>>, Option<io::Error>) {
    let mut files = Vec::with_capacity(workers);

    thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| run_walk_worker(queue, include_dir, include_file)))
            .collect();

        for handle in handles {
            files.push(handle.join().expect("directory walker panicked"));
        }
    });

    let err = queue.state.lock().expect("walk queue lock poisoned").error.take();
    (files, err)
}

fn run_walk_worker(
    queue: &WorkQueue,
    include_dir: &(dyn Fn(&[&str], &str) -> bool + Sync),
    include_file: &(dyn Fn(&[&str], &str) -> bool + Sync),
) -> Vec<PathBuf> {
    let mut local_files = Vec::new();
    let mut local_dirs = Vec::new();

    while let Some(task) = queue.pop() {
        local_dirs.clear();
        let refs: Vec<&str> = task.segments.iter().map(String::as_str).collect();
        let err = scan_dir(
            false,
            &task.path,
            &refs,
            include_dir,
            include_file,
            &mut local_dirs,
            &mut local_files,
        )
        .err();

        let next = if err.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut local_dirs)
        };

        queue.finish_task(next, err);
    }

    local_files
}

fn scan_dir(
    is_root: bool,
    current: &Path,
    parent_segments: &[&str],
    include_dir: &dyn Fn(&[&str], &str) -> bool,
    include_file: &dyn Fn(&[&str], &str) -> bool,
    out_dirs: &mut Vec<DirTask>,
    out_files: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;

        process_dir_entry(
            is_root,
            entry,
            parent_segments,
            include_dir,
            include_file,
            out_dirs,
            out_files,
        )?;
    }

    Ok(())
}

fn process_dir_entry(
    is_root: bool,
    entry: fs::DirEntry,
    parent_segments: &[&str],
    include_dir: &dyn Fn(&[&str], &str) -> bool,
    include_file: &dyn Fn(&[&str], &str) -> bool,
    out_dirs: &mut Vec<DirTask>,
    out_files: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let file_name = entry.file_name();

    if is_root && file_name == ".spot-cache" {
        return Ok(());
    }

    let file_type = entry.file_type()?;
    // Skip symlinks so traversal cannot escape `root` or enter directory cycles.
    if file_type.is_symlink() {
        return Ok(());
    }

    let name_cow = file_name.to_string_lossy();
    let name = name_cow.as_ref();

    if file_type.is_dir() {
        if include_dir(parent_segments, name) {
            let mut next_segments = Vec::with_capacity(parent_segments.len() + 1);

            next_segments.extend(parent_segments.iter().map(|s| (*s).to_string()));
            next_segments.push(name.to_string());
            out_dirs.push(DirTask {
                path: entry.path(),
                segments: next_segments,
            });
        }

        return Ok(());
    }

    if file_type.is_file() && include_file(parent_segments, name) {
        out_files.push(entry.path());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    mod symlink_tests {
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::super::{collect_files_matching, collect_files_matching_entries};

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

        #[test]
        fn collect_files_matching_entries_skips_excluded_directory() {
            // Arrange.
            let root = TempDir::new("pruned_dir");

            fs::create_dir_all(root.path.join("src")).unwrap();
            fs::create_dir_all(root.path.join("ignored/nested")).unwrap();
            fs::write(root.path.join("src/keep.txt"), "ok").unwrap();
            fs::write(root.path.join("ignored/nested/skip.txt"), "skip").unwrap();

            // Act.
            let found = collect_files_matching_entries(
                &root.path,
                |dir, leaf| !(dir.is_empty() && leaf == "ignored"),
                |_, leaf| leaf.ends_with(".txt"),
            )
            .unwrap();

            // Assert.
            assert_eq!(found, vec![root.path.join("src/keep.txt")]);
        }

        #[test]
        fn collect_files_matching_entries_parallel_returns_sorted_paths() {
            // Arrange.
            let root = TempDir::new("parallel_walk");

            for dir in ["a", "b", "c", "d"] {
                fs::create_dir_all(root.path.join(dir)).unwrap();
                fs::write(root.path.join(dir).join("file.txt"), "ok").unwrap();
            }

            // Act.
            let found = collect_files_matching_entries(&root.path, |_, _| true, |_, leaf| leaf == "file.txt").unwrap();

            // Assert.
            assert_eq!(
                found,
                vec![
                    root.path.join("a/file.txt"),
                    root.path.join("b/file.txt"),
                    root.path.join("c/file.txt"),
                    root.path.join("d/file.txt"),
                ]
            );
        }
    }
}
