// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Backtrack-free glob matcher supporting `**`, `*`, and `?` over normalized `/` paths.

/// Returns `true` if `path` matches glob `pattern` after normalizing separators to `/`.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern_norm = normalize(pattern);
    let path_norm = normalize(path);
    let pat_segments: Vec<&str> = split_segments(&pattern_norm);
    let path_segments: Vec<&str> = split_segments(&path_norm);

    match_segments(&pat_segments, &path_segments)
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
    use super::{glob_match, wildcard_match};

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
}
