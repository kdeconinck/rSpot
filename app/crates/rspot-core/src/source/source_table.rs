// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Arena-style collection owning all loaded [`SourceFile`] instances.
use super::{SourceFile, SourceId};

/// Owns all loaded [`SourceFile`] instances indexed by [`SourceId`].
#[derive(Debug, Default)]
pub struct SourceTable {
    files: Vec<SourceFile>,
}

impl SourceTable {
    /// Creates an empty source table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a source file, normalizes its path separators, and returns its [`SourceId`].
    pub fn add(&mut self, path: impl Into<String>, text: impl Into<String>) -> SourceId {
        let id = SourceId(u32::try_from(self.files.len()).expect("source table exceeds u32::MAX"));
        let file = SourceFile::new(id, path.into(), text.into());

        self.files.push(file);

        id
    }

    /// Returns the [`SourceFile`] associated with `id`.
    pub fn get(&self, id: SourceId) -> &SourceFile {
        &self.files[id.0 as usize]
    }

    /// Returns the number of files in the table.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Returns `true` if no files have been added.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Iterates over all stored files in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::{SourceFile, SourceId, SourceTable};

    fn table_with_file(path: &str, text: &str) -> (SourceTable, SourceId) {
        let mut table = SourceTable::new();
        let id = table.add(path, text);

        (table, id)
    }

    #[test]
    fn add_first_file_returns_id_zero() {
        // Arrange.
        let mut table = SourceTable::new();

        // Act.
        let id = table.add("src/main.rs", "fn main() {}");

        // Assert.
        assert_eq!(id, SourceId(0));
    }

    #[test]
    fn get_added_file_returns_stored_text() {
        // Arrange.
        let (table, id) = table_with_file("a.txt", "hello");

        // Act.
        let text = table.get(id).text();

        // Assert.
        assert_eq!(text, "hello");
    }

    #[test]
    fn len_after_two_additions_returns_two() {
        // Arrange.
        let mut table = SourceTable::new();

        table.add("a.txt", "a");
        table.add("b.txt", "b");

        // Act.
        let count = table.len();

        // Assert.
        assert_eq!(count, 2);
    }

    #[test]
    fn is_empty_new_table_returns_true() {
        // Arrange.
        let table = SourceTable::new();

        // Act.
        let empty = table.is_empty();

        // Assert.
        assert!(empty);
    }

    #[test]
    fn is_empty_non_empty_table_returns_false() {
        // Arrange.
        let (table, _) = table_with_file("a.txt", "a");

        // Act.
        let empty = table.is_empty();

        // Assert.
        assert!(!empty);
    }

    #[test]
    fn iter_multiple_files_preserves_insertion_order() {
        // Arrange.
        let mut table = SourceTable::new();

        table.add("first.txt", "1");
        table.add("second.txt", "2");

        // Act.
        let paths: Vec<&str> = table.iter().map(SourceFile::path).collect();

        // Assert.
        assert_eq!(paths, vec!["first.txt", "second.txt"]);
    }
}
