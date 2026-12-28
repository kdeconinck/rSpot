// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Line-start index for resolving byte offsets to 1-based line and column positions.

/// 1-based line and column position within a source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineCol {
    /// 1-based line number.
    pub line: u32,

    /// 1-based column number measured in UTF-8 characters.
    pub column: u32,
}

/// Maps byte offsets in a source text to 1-based [`LineCol`] positions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMap {
    line_starts: Vec<u32>,
}

impl LineMap {
    /// Builds a line map by recording the starting byte offset of every line in `source`.
    pub fn new(source: &str) -> Self {
        let mut line_starts = vec![0];

        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                let next_start = u32::try_from(index + 1).expect("source file exceeds 4 GiB");

                line_starts.push(next_start);
            }
        }

        Self { line_starts }
    }

    /// Returns the number of lines indexed by this map.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Resolves a byte `offset` to a 1-based line number without scanning UTF-8 columns.
    ///
    /// Offsets beyond the source length clamp to the last line.
    pub fn line_at(&self, offset: u32) -> u32 {
        // line_starts[0] is always 0, so partition_point returns at least 1.
        let line_index = self.line_starts.partition_point(|&start| start <= offset) - 1;

        (line_index + 1) as u32
    }

    /// Resolves a byte `offset` within `source` to a 1-based [`LineCol`].
    ///
    /// Offsets beyond `source.len()` are clamped to EOF.
    pub fn position(&self, source: &str, offset: u32) -> LineCol {
        let clamped = (offset as usize).min(source.len());
        let clamped_u32 = u32::try_from(clamped).expect("source file exceeds 4 GiB");

        // line_starts[0] is always 0, so partition_point returns at least 1.
        let line_index = self.line_starts.partition_point(|&start| start <= clamped_u32) - 1;
        let line_start = self.line_starts[line_index] as usize;
        let column = source[line_start..clamped].chars().count() + 1;

        LineCol {
            line: (line_index + 1) as u32,
            column: u32::try_from(column).expect("column exceeds u32::MAX"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LineCol, LineMap};

    #[test]
    fn line_count_empty_source_returns_one() {
        // Arrange.
        let map = LineMap::new("");

        // Act.
        let count = map.line_count();

        // Assert.
        assert_eq!(count, 1);
    }

    #[test]
    fn line_count_lf_source_returns_line_total() {
        // Arrange.
        let map = LineMap::new("a\nb\nc");

        // Act.
        let count = map.line_count();

        // Assert.
        assert_eq!(count, 3);
    }

    #[test]
    fn line_count_crlf_source_returns_line_total() {
        // Arrange.
        let map = LineMap::new("a\r\nb\r\nc");

        // Act.
        let count = map.line_count();

        // Assert.
        assert_eq!(count, 3);
    }

    #[test]
    fn line_at_multiline_offset_returns_one_based_line() {
        // Arrange.
        let map = LineMap::new("a\né\nc");

        // Act.
        let line = map.line_at(3);

        // Assert.
        assert_eq!(line, 2);
    }

    #[test]
    fn position_empty_source_returns_first_line_and_column() {
        // Arrange.
        let source = "";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 0);

        // Assert.
        assert_eq!(pos, LineCol { line: 1, column: 1 });
    }

    #[test]
    fn position_start_of_second_lf_line_returns_line_two_column_one() {
        // Arrange.
        let source = "ab\ncd";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 3);

        // Assert.
        assert_eq!(pos, LineCol { line: 2, column: 1 });
    }

    #[test]
    fn position_start_of_second_crlf_line_returns_line_two_column_one() {
        // Arrange.
        let source = "ab\r\ncd";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 4);

        // Assert.
        assert_eq!(pos, LineCol { line: 2, column: 1 });
    }

    #[test]
    fn position_eof_after_trailing_newline_returns_next_line_start() {
        // Arrange.
        let source = "ab\n";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 3);

        // Assert.
        assert_eq!(pos, LineCol { line: 2, column: 1 });
    }

    #[test]
    fn position_eof_without_newline_returns_end_column() {
        // Arrange.
        let source = "ab\ncd";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 5);

        // Assert.
        assert_eq!(pos, LineCol { line: 2, column: 3 });
    }

    #[test]
    fn position_past_eof_clamps_to_eof() {
        // Arrange.
        let source = "abc";
        let map = LineMap::new(source);

        // Act.
        let pos = map.position(source, 99);

        // Assert.
        assert_eq!(pos, LineCol { line: 1, column: 4 });
    }

    #[test]
    fn position_after_multibyte_utf8_counts_characters_for_column() {
        // Arrange.
        let source = "héllo";
        let map = LineMap::new(source);

        // Act.
        // 'h' (1 byte) + 'é' (2 bytes) = byte offset 3 for first 'l'.
        let pos = map.position(source, 3);

        // Assert.
        assert_eq!(pos, LineCol { line: 1, column: 3 });
    }
}
