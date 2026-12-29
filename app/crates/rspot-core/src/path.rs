// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Purely textual path resolution and normalization relative to a base directory.

/// Resolves `target` against `base` using forward slashes without accessing the filesystem.
///
/// Absolute paths (`/x`, `C:\x`, `\\server\share\x`) and URLs (`https://...`) ignore `base` and never
/// become relative. Relative paths that escape past the root preserve their leading `..` segments.
/// Character casing is preserved.
pub fn resolve_path(target: &str, base: &str) -> String {
    if is_url(target) {
        return target.to_string();
    }

    let (target_prefix, target_rest) = split_prefix(target);
    if target_prefix.is_absolute() {
        return normalize_with_prefix(target_prefix, &["", target_rest]);
    }

    let (base_prefix, base_rest) = split_prefix(base);
    normalize_with_prefix(base_prefix, &[base_rest, target_rest])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathPrefix {
    Relative,
    Root,
    Unc,
    Drive(char),
}

impl PathPrefix {
    fn is_absolute(self) -> bool {
        !matches!(self, Self::Relative)
    }

    fn format_into(self, out: &mut String) {
        match self {
            Self::Relative => {}
            Self::Root => out.push('/'),
            Self::Unc => out.push_str("//"),
            Self::Drive(letter) => {
                out.push(letter);
                out.push_str(":/");
            }
        }
    }
}

fn is_url(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };

    first.is_ascii_alphabetic() && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
}

fn split_prefix(input: &str) -> (PathPrefix, &str) {
    let bytes = input.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\') {
        return (PathPrefix::Drive(bytes[0] as char), &input[3..]);
    }

    if let Some(rest) = input.strip_prefix("\\\\") {
        return (PathPrefix::Unc, rest);
    }

    if let Some(rest) = input.strip_prefix('/').or_else(|| input.strip_prefix('\\')) {
        return (PathPrefix::Root, rest);
    }

    (PathPrefix::Relative, input)
}

fn normalize_with_prefix(prefix: PathPrefix, parts: &[&str]) -> String {
    let absolute = prefix.is_absolute();
    let mut segments: Vec<&str> = Vec::new();

    for part in parts {
        for segment in part.split(['/', '\\']) {
            push_path_segment(&mut segments, segment, absolute);
        }
    }

    let mut out = String::new();
    prefix.format_into(&mut out);
    out.push_str(&segments.join("/"));
    out
}

fn push_path_segment<'a>(segments: &mut Vec<&'a str>, segment: &'a str, absolute: bool) {
    if segment.is_empty() || segment == "." {
        return;
    }
    if segment != ".." {
        segments.push(segment);
        return;
    }
    if segments.last().is_some_and(|&last| last != "..") {
        segments.pop();
    } else if !absolute {
        segments.push("..");
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_path;

    #[test]
    fn resolve_path_parent_segment_joins_against_base_dir() {
        // Arrange.
        let target = "../mods/m.t";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "x/mods/m.t");
    }

    #[test]
    fn resolve_path_root_file_empty_base_keeps_relative_path() {
        // Arrange.
        let target = "./mods/m.t";
        let base = "";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "mods/m.t");
    }

    #[test]
    fn resolve_path_escaping_root_preserves_leading_parent_segments() {
        // Arrange.
        let target = "../../../mods/m.t";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "../mods/m.t");
    }

    #[test]
    fn resolve_path_backslashes_dot_and_repeated_separators_normalizes() {
        // Arrange.
        let target = ".\\\\sub//a/../b\\c.t";
        let base = "x\\\\y//.";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "x/y/sub/b/c.t");
    }

    #[test]
    fn resolve_path_preserves_casing() {
        // Arrange.
        let target = "../Modules/App.T";
        let base = "Src/Core";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "Src/Modules/App.T");
    }

    #[test]
    fn resolve_path_absolute_unix_path_ignores_base_and_clamps_root() {
        // Arrange.
        let target = "/../../etc//hosts";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "/etc/hosts");
    }

    #[test]
    fn resolve_path_windows_drive_path_ignores_base_and_clamps_root() {
        // Arrange.
        let target = r"C:\a\..\..\b\file.txt";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "C:/b/file.txt");
    }

    #[test]
    fn resolve_path_unc_path_ignores_base() {
        // Arrange.
        let target = r"\\Server\Share\a\..\b.txt";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "//Server/Share/b.txt");
    }

    #[test]
    fn resolve_path_url_is_returned_unchanged() {
        // Arrange.
        let target = "https://example.com/a/../b";
        let base = "x/y";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "https://example.com/a/../b");
    }

    #[test]
    fn resolve_path_relative_target_against_absolute_base_stays_absolute() {
        // Arrange.
        let target = "../../../m.t";
        let base = "/a/b";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "/m.t");
    }

    #[test]
    fn resolve_path_empty_target_and_base_returns_empty() {
        // Arrange.
        let target = ".";
        let base = "";

        // Act.
        let resolved = resolve_path(target, base);

        // Assert.
        assert_eq!(resolved, "");
    }
}
