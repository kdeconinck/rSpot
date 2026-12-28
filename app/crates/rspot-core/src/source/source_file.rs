// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Loaded source file with a lazily initialized line map and normalized path metadata.
use std::sync::OnceLock;

use super::SourceId;
use crate::Span;
use crate::line_map::{LineCol, LineMap};

/// Loaded source file paired with a lazily initialized [`LineMap`].
#[derive(Debug)]
pub struct SourceFile {
    id: SourceId,
    path: String,
    text: String,
    line_map: OnceLock<LineMap>,
}

impl SourceFile {
    pub(crate) fn new(id: SourceId, path: String, text: String) -> Self {
        let path = normalize_path(path);

        Self {
            id,
            path,
            text,
            line_map: OnceLock::new(),
        }
    }

    /// Returns the handle assigned to this file.
    pub fn id(&self) -> SourceId {
        self.id
    }

    /// Returns the normalized forward-slash path of this file.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Returns the full source text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Resolves a byte offset within this file to a 1-based line number.
    pub fn line_at(&self, offset: u32) -> u32 {
        let line_map = self.line_map.get_or_init(|| LineMap::new(&self.text));

        line_map.line_at(offset)
    }

    /// Resolves the 1-based inclusive ending line number of a half-open `span`.
    pub fn end_line(&self, span: Span) -> u32 {
        let offset = span.end.saturating_sub(1).max(span.start);

        self.line_at(offset)
    }

    /// Resolves a byte offset within this file to a 1-based [`LineCol`].
    pub fn position(&self, offset: u32) -> LineCol {
        let line_map = self.line_map.get_or_init(|| LineMap::new(&self.text));

        line_map.position(&self.text, offset)
    }

    /// Returns the directory portion of the path, or an empty string if the file is at root.
    pub fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(dir, _)| dir)
    }

    /// Returns the file name without its parent directory.
    pub fn name(&self) -> &str {
        self.path.rsplit_once('/').map_or(self.path.as_str(), |(_, name)| name)
    }

    /// Returns the file extension without the leading dot, or an empty string if none exists.
    pub fn ext(&self) -> &str {
        match self.name().rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => ext,
            _ => "",
        }
    }
}

fn normalize_path(path: String) -> String {
    path.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::SourceFile;
    use crate::{LineCol, SourceId};

    fn make_file(path: &str, text: &str) -> SourceFile {
        SourceFile::new(SourceId(0), path.to_string(), text.to_string())
    }

    #[test]
    fn path_windows_separators_normalizes_to_forward_slashes() {
        // Arrange.
        let file = make_file("src\\app\\main.rs", "");

        // Act.
        let path = file.path();

        // Assert.
        assert_eq!(path, "src/app/main.rs");
    }

    #[test]
    fn end_line_multiline_span_returns_inclusive_last_line() {
        // Arrange.
        let file = make_file("a.txt", "a\nb\nc");

        // Act.
        let end_line = file.end_line(crate::Span::new(0, 3));

        // Assert.
        assert_eq!(end_line, 2);
    }

    #[test]
    fn end_line_span_ending_with_newline_stays_on_previous_line() {
        // Arrange.
        let file = make_file("a.txt", "a\nb");

        // Act.
        let end_line = file.end_line(crate::Span::new(0, 2));

        // Assert.
        assert_eq!(end_line, 1);
    }

    #[test]
    fn position_multiline_file_returns_line_and_column() {
        // Arrange.
        let file = make_file("a.txt", "ab\ncd");

        // Act.
        let pos = file.position(3);

        // Assert.
        assert_eq!(pos, LineCol { line: 2, column: 1 });
    }

    #[test]
    fn dir_nested_path_returns_parent_directory() {
        // Arrange.
        let file = make_file("src/core/span.rs", "");

        // Act.
        let dir = file.dir();

        // Assert.
        assert_eq!(dir, "src/core");
    }

    #[test]
    fn dir_root_file_returns_empty_string() {
        // Arrange.
        let file = make_file("main.rs", "");

        // Act.
        let dir = file.dir();

        // Assert.
        assert_eq!(dir, "");
    }

    #[test]
    fn name_nested_path_returns_file_name() {
        // Arrange.
        let file = make_file("src/core/span.rs", "");

        // Act.
        let name = file.name();

        // Assert.
        assert_eq!(name, "span.rs");
    }

    #[test]
    fn name_root_file_returns_file_name() {
        // Arrange.
        let file = make_file("main.rs", "");

        // Act.
        let name = file.name();

        // Assert.
        assert_eq!(name, "main.rs");
    }

    #[test]
    fn ext_regular_file_returns_extension() {
        // Arrange.
        let file = make_file("src/archive.tar.gz", "");

        // Act.
        let ext = file.ext();

        // Assert.
        assert_eq!(ext, "gz");
    }

    #[test]
    fn ext_dotfile_returns_empty_string() {
        // Arrange.
        let file = make_file(".gitignore", "");

        // Act.
        let ext = file.ext();

        // Assert.
        assert_eq!(ext, "");
    }

    #[test]
    fn ext_file_without_dot_returns_empty_string() {
        // Arrange.
        let file = make_file("src/Makefile", "");

        // Act.
        let ext = file.ext();

        // Assert.
        assert_eq!(ext, "");
    }
}
