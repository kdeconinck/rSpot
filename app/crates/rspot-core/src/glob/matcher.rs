// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Backtrack-free glob matcher supporting `**`, `*`, and `?` over normalized `/` paths.

/// Pre-normalized, pre-split glob pattern for allocation-free matching during directory traversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledGlob {
    segments: Vec<GlobSegment>,
    /// Length of `segments` before trailing `**` segments when at least one trailing `**` exists.
    subtree_prefix_len: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GlobSegment {
    DoubleStar,
    Literal(String),
    Pattern(Vec<char>),
}

impl CompiledGlob {
    /// Compiles `pattern` once after normalizing path separators to `/`.
    pub fn new(pattern: &str) -> Self {
        let normalized = normalize(pattern);
        let segments: Vec<GlobSegment> = split_segments(&normalized)
            .into_iter()
            .map(|segment| {
                if segment == "**" {
                    GlobSegment::DoubleStar
                } else if segment.contains(['*', '?']) {
                    GlobSegment::Pattern(segment.chars().collect())
                } else {
                    GlobSegment::Literal(segment.to_string())
                }
            })
            .collect();

        let mut trimmed = segments.len();
        while trimmed > 0 && segments[trimmed - 1] == GlobSegment::DoubleStar {
            trimmed -= 1;
        }
        let subtree_prefix_len = (trimmed < segments.len()).then_some(trimmed);

        Self {
            segments,
            subtree_prefix_len,
        }
    }

    /// Returns `true` if the pre-split normalized `path` segments match this glob.
    pub fn matches_segments(&self, path: &[&str]) -> bool {
        match_compiled_segments(&self.segments, EntryPath { dir: path, leaf: None })
    }

    /// Returns `true` if `dir` followed by `entry` matches this glob without allocating.
    pub fn matches_entry(&self, dir: &[&str], entry: &str) -> bool {
        match_compiled_segments(&self.segments, EntryPath { dir, leaf: Some(entry) })
    }

    /// Returns `true` if this glob could match some file strictly inside `dir`.
    pub fn may_match_dir_segments(&self, dir: &[&str]) -> bool {
        may_match_compiled_dir_segments(&self.segments, EntryPath { dir, leaf: None })
    }

    /// Returns `true` if this glob could match some file strictly inside `dir/entry`.
    pub fn may_match_dir_entry(&self, dir: &[&str], entry: &str) -> bool {
        may_match_compiled_dir_segments(&self.segments, EntryPath { dir, leaf: Some(entry) })
    }

    /// Returns `true` if this glob provably matches every file strictly inside `dir`.
    pub fn excludes_subtree_segments(&self, dir: &[&str]) -> bool {
        self.excludes_subtree_path(EntryPath { dir, leaf: None })
    }

    /// Returns `true` if this glob provably matches every file strictly inside `dir/entry`.
    pub fn excludes_subtree_entry(&self, dir: &[&str], entry: &str) -> bool {
        self.excludes_subtree_path(EntryPath { dir, leaf: Some(entry) })
    }

    fn excludes_subtree_path(&self, path: EntryPath<'_>) -> bool {
        let Some(trimmed) = self.subtree_prefix_len else {
            return false;
        };
        if trimmed == 0 {
            return true;
        }

        let prefix = &self.segments[..trimmed];
        (1..=path.len()).any(|end| match_compiled_segments(prefix, path.take(end)))
    }
}

#[derive(Clone, Copy)]
struct EntryPath<'a> {
    dir: &'a [&'a str],
    leaf: Option<&'a str>,
}

impl<'a> EntryPath<'a> {
    fn len(self) -> usize {
        self.dir.len() + usize::from(self.leaf.is_some())
    }

    fn get(self, idx: usize) -> Option<&'a str> {
        if idx < self.dir.len() {
            Some(self.dir[idx])
        } else if idx == self.dir.len() {
            self.leaf
        } else {
            None
        }
    }

    fn take(self, len: usize) -> Self {
        if len <= self.dir.len() {
            Self {
                dir: &self.dir[..len],
                leaf: None,
            }
        } else {
            self
        }
    }
}

/// Returns `true` if `path` matches glob `pattern` after normalizing separators to `/`.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern_norm = normalize(pattern);
    let path_norm = normalize(path);
    let pat_segments: Vec<&str> = split_segments(&pattern_norm);
    let path_segments: Vec<&str> = split_segments(&path_norm);

    match_segments(&pat_segments, &path_segments)
}

/// Returns `true` if `pattern` could match some file strictly inside `dir`.
pub fn glob_may_match_dir(pattern: &str, dir: &str) -> bool {
    let pattern_norm = normalize(pattern);
    let dir_norm = normalize(dir);
    let pat_segments: Vec<&str> = split_segments(&pattern_norm);
    let dir_segments: Vec<&str> = split_segments(&dir_norm);

    may_match_dir_segments(&pat_segments, &dir_segments)
}

/// Returns `true` if `pattern` provably matches every file strictly inside `dir`.
pub fn glob_excludes_subtree(pattern: &str, dir: &str) -> bool {
    let pattern_norm = normalize(pattern);
    let pat_segments: Vec<&str> = split_segments(&pattern_norm);
    let mut trimmed = pat_segments.len();
    while trimmed > 0 && pat_segments[trimmed - 1] == "**" {
        trimmed -= 1;
    }
    if trimmed == pat_segments.len() {
        return false;
    }
    if trimmed == 0 {
        return true;
    }

    let dir_norm = normalize(dir);
    let dir_segments: Vec<&str> = split_segments(&dir_norm);
    let prefix = &pat_segments[..trimmed];

    (1..=dir_segments.len()).any(|end| match_segments(prefix, &dir_segments[..end]))
}

/// Returns `true` if the whole of `text` matches `pattern`, where `*` matches any characters (including `/`) and
/// `?` matches exactly one character.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    match_segment(pattern, text)
}

fn normalize(value: &str) -> String {
    let slashes = value.replace('\\', "/");

    slashes.strip_prefix("./").unwrap_or(&slashes).to_string()
}

fn split_segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|segment| !segment.is_empty()).collect()
}

// Iterative two-pointer match over path segments so `**` never causes exponential backtracking.
fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    let mut pat_idx = 0;
    let mut path_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;

    while path_idx < path.len() {
        if let Some(&pat) = pattern.get(pat_idx) {
            if pat == "**" {
                star_idx = Some(pat_idx);
                star_match_idx = path_idx;
                pat_idx += 1;

                continue;
            }

            if match_segment(pat, path[path_idx]) {
                pat_idx += 1;
                path_idx += 1;

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += 1;
            path_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    while pattern.get(pat_idx) == Some(&"**") {
        pat_idx += 1;
    }

    pat_idx == pattern.len()
}

// Conservative prefix match for directory pruning: once `dir` is consumed, any active `**` or
// remaining pattern segment means a deeper descendant could still match.
fn may_match_dir_segments(pattern: &[&str], dir: &[&str]) -> bool {
    let mut pat_idx = 0;
    let mut dir_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;

    while dir_idx < dir.len() {
        if let Some(&pat) = pattern.get(pat_idx) {
            if pat == "**" {
                star_idx = Some(pat_idx);
                star_match_idx = dir_idx;
                pat_idx += 1;

                continue;
            }

            if match_segment(pat, dir[dir_idx]) {
                pat_idx += 1;
                dir_idx += 1;

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += 1;
            dir_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    star_idx.is_some() || pat_idx < pattern.len()
}

fn match_compiled_segments(pattern: &[GlobSegment], path: EntryPath<'_>) -> bool {
    let mut pat_idx = 0;
    let mut path_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;
    let path_len = path.len();

    while path_idx < path_len {
        let seg = path.get(path_idx).expect("path_idx < path_len");
        if let Some(pat) = pattern.get(pat_idx) {
            if matches!(pat, GlobSegment::DoubleStar) {
                star_idx = Some(pat_idx);
                star_match_idx = path_idx;
                pat_idx += 1;

                continue;
            }

            if pat.matches(seg) {
                pat_idx += 1;
                path_idx += 1;

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += 1;
            path_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    while matches!(pattern.get(pat_idx), Some(GlobSegment::DoubleStar)) {
        pat_idx += 1;
    }

    pat_idx == pattern.len()
}

fn may_match_compiled_dir_segments(pattern: &[GlobSegment], dir: EntryPath<'_>) -> bool {
    let mut pat_idx = 0;
    let mut dir_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;
    let dir_len = dir.len();

    while dir_idx < dir_len {
        let seg = dir.get(dir_idx).expect("dir_idx < dir_len");
        if let Some(pat) = pattern.get(pat_idx) {
            if matches!(pat, GlobSegment::DoubleStar) {
                star_idx = Some(pat_idx);
                star_match_idx = dir_idx;
                pat_idx += 1;

                continue;
            }

            if pat.matches(seg) {
                pat_idx += 1;
                dir_idx += 1;

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += 1;
            dir_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    star_idx.is_some() || pat_idx < pattern.len()
}

impl GlobSegment {
    fn matches(&self, text: &str) -> bool {
        match self {
            Self::DoubleStar => true,
            Self::Literal(literal) => text == literal,
            Self::Pattern(chars) => match_pattern_str(chars, text),
        }
    }
}

fn next_char_at(text: &str, idx: usize) -> char {
    let byte = text.as_bytes()[idx];
    if byte < 0x80 {
        byte as char
    } else {
        text[idx..].chars().next().expect("idx is on a UTF-8 boundary")
    }
}

// Allocation-free two-pointer wildcard match directly over UTF-8 byte offsets.
fn match_pattern_str(pat: &[char], text: &str) -> bool {
    let mut pat_idx = 0;
    let mut text_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;

    while text_idx < text.len() {
        let ch = next_char_at(text, text_idx);
        if let Some(&p) = pat.get(pat_idx) {
            if p == '*' {
                star_idx = Some(pat_idx);
                star_match_idx = text_idx;
                pat_idx += 1;

                continue;
            }

            if p == '?' || p == ch {
                pat_idx += 1;
                text_idx += ch.len_utf8();

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += next_char_at(text, star_match_idx).len_utf8();
            text_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    while pat.get(pat_idx) == Some(&'*') {
        pat_idx += 1;
    }

    pat_idx == pat.len()
}

// Iterative two-pointer match within a single path segment for `*` and `?`.
fn match_segment(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let mut pat_idx = 0;
    let mut char_idx = 0;
    let mut star_idx: Option<usize> = None;
    let mut star_match_idx = 0;

    while char_idx < chars.len() {
        if let Some(&p) = pat.get(pat_idx) {
            if p == '*' {
                star_idx = Some(pat_idx);
                star_match_idx = char_idx;
                pat_idx += 1;

                continue;
            }

            if p == '?' || p == chars[char_idx] {
                pat_idx += 1;
                char_idx += 1;

                continue;
            }
        }

        if let Some(saved_star) = star_idx {
            star_match_idx += 1;
            char_idx = star_match_idx;
            pat_idx = saved_star + 1;

            continue;
        }

        return false;
    }

    while pat.get(pat_idx) == Some(&'*') {
        pat_idx += 1;
    }

    pat_idx == pat.len()
}

#[cfg(test)]
mod tests {
    use super::{CompiledGlob, glob_excludes_subtree, glob_match, glob_may_match_dir, wildcard_match};

    #[test]
    fn glob_match_exact_root_file_returns_true() {
        // Arrange.
        let pattern = "notes.txt";

        // Act.
        let matched = glob_match(pattern, "notes.txt");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_single_star_does_not_cross_directory() {
        // Arrange.
        let pattern = "*.txt";

        // Act.
        let matched = glob_match(pattern, "dir/notes.txt");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_match_double_star_extension_matches_root_file() {
        // Arrange.
        let pattern = "**/*.txt";

        // Act.
        let matched = glob_match(pattern, "notes.txt");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_double_star_extension_matches_nested_file() {
        // Arrange.
        let pattern = "**/*.txt";

        // Act.
        let matched = glob_match(pattern, "a/b/c/notes.txt");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_double_star_extension_rejects_other_extension() {
        // Arrange.
        let pattern = "**/*.txt";

        // Act.
        let matched = glob_match(pattern, "a/b/notes.md");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_match_interior_double_star_matches_zero_directories() {
        // Arrange.
        let pattern = "src/**/main.rs";

        // Act.
        let matched = glob_match(pattern, "src/main.rs");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_interior_double_star_matches_multiple_directories() {
        // Arrange.
        let pattern = "src/**/main.rs";

        // Act.
        let matched = glob_match(pattern, "src/a/b/main.rs");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_surrounding_double_star_matches_nested_segment() {
        // Arrange.
        let pattern = "**/bin/**";

        // Act.
        let matched = glob_match(pattern, "app/bin/debug/out.exe");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_question_mark_matches_single_char() {
        // Arrange.
        let pattern = "file?.txt";

        // Act.
        let matched = glob_match(pattern, "file1.txt");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_question_mark_rejects_multiple_chars() {
        // Arrange.
        let pattern = "file?.txt";

        // Act.
        let matched = glob_match(pattern, "file12.txt");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_match_windows_separators_normalize_to_forward_slashes() {
        // Arrange.
        let pattern = "src\\**\\*.rs";

        // Act.
        let matched = glob_match(pattern, "src\\core\\span.rs");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_match_trailing_double_star_matches_empty_remainder() {
        // Arrange.
        let pattern = "src/**";

        // Act.
        let matched = glob_match(pattern, "src");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn wildcard_match_star_spans_path_separators() {
        // Arrange.
        let pattern = "/api/*";

        // Act.
        let matched = wildcard_match(pattern, "/api/a/b");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn wildcard_match_question_mark_rejects_missing_character() {
        // Arrange.
        let pattern = "a?c";

        // Act.
        let matched = wildcard_match(pattern, "ac");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_may_match_dir_literal_prefix_accepts_matching_subdir() {
        // Arrange.
        let pattern = "src/**/*.rs";

        // Act.
        let matched = glob_may_match_dir(pattern, "src");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_may_match_dir_literal_prefix_rejects_sibling_subdir() {
        // Arrange.
        let pattern = "src/**/*.rs";

        // Act.
        let matched = glob_may_match_dir(pattern, "docs");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_may_match_dir_root_only_glob_rejects_subdirectory() {
        // Arrange.
        let pattern = "*.txt";

        // Act.
        let matched = glob_may_match_dir(pattern, "sub");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_may_match_dir_exact_depth_matching_dirname_rejects_descendants() {
        // Arrange.
        let pattern = "src/*.rs";

        // Act.
        let matched = glob_may_match_dir(pattern, "src/dir.rs");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn glob_may_match_dir_double_star_accepts_nested_dir() {
        // Arrange.
        let pattern = "a/**/b";

        // Act.
        let matched = glob_may_match_dir(pattern, "a/b");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn glob_excludes_subtree_trailing_double_star_matches_directory() {
        // Arrange.
        let pattern = "**/node_modules/**";

        // Act.
        let excluded = glob_excludes_subtree(pattern, "apps/web/node_modules");

        // Assert.
        assert!(excluded);
    }

    #[test]
    fn glob_excludes_subtree_trailing_double_star_matches_nested_descendant() {
        // Arrange.
        let pattern = "**/node_modules/**";

        // Act.
        let excluded = glob_excludes_subtree(pattern, "apps/web/node_modules/pkg");

        // Assert.
        assert!(excluded);
    }

    #[test]
    fn glob_excludes_subtree_single_star_returns_false() {
        // Arrange.
        let pattern = "dist/*";

        // Act.
        let excluded = glob_excludes_subtree(pattern, "dist");

        // Assert.
        assert!(!excluded);
    }

    #[test]
    fn glob_excludes_subtree_bare_double_star_excludes_every_dir() {
        // Arrange.
        let pattern = "**";

        // Act.
        let excluded = glob_excludes_subtree(pattern, "anything");

        // Assert.
        assert!(excluded);
    }

    #[test]
    fn compiled_glob_matches_segments_handles_unicode_and_wildcards() {
        // Arrange.
        let glob = CompiledGlob::new("src/**/café_*.rs");

        // Act.
        let matched = glob.matches_segments(&["src", "a", "b", "café_1.rs"]);

        // Assert.
        assert!(matched);
    }

    #[test]
    fn compiled_glob_may_match_dir_segments_rejects_unrelated_prefix() {
        // Arrange.
        let glob = CompiledGlob::new("grafx-backend/**/*.cs");

        // Act.
        let matched = glob.may_match_dir_segments(&["other-repo"]);

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn compiled_glob_excludes_subtree_segments_matches_nested_dir() {
        // Arrange.
        let glob = CompiledGlob::new("**/node_modules/**");

        // Act.
        let excluded = glob.excludes_subtree_segments(&["web", "node_modules", "pkg"]);

        // Assert.
        assert!(excluded);
    }
}
