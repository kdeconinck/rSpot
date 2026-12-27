// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Byte-offset span type for zero-copy source ranges.

/// Half-open byte-offset range (`start..end`) within a source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// Inclusive start byte offset.
    pub start: u32,

    /// Exclusive end byte offset.
    pub end: u32,
}

impl Span {
    /// Creates a new span after verifying that `start <= end`.
    pub fn new(start: u32, end: u32) -> Self {
        assert!(start <= end, "span start ({start}) exceeds end ({end})");

        Self { start, end }
    }

    /// Returns the length of the span in bytes.
    pub fn len(self) -> usize {
        (self.end - self.start) as usize
    }

    /// Returns `true` if the span covers zero bytes.
    pub fn is_empty(self) -> bool {
        self.start == self.end
    }

    /// Returns the substring covered by this span within `source`.
    pub fn slice(self, source: &str) -> &str {
        &source[self.start as usize..self.end as usize]
    }

    /// Returns the smallest span covering both `self` and `other`.
    pub fn merge(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Span;

    #[test]
    fn new_valid_range_sets_bounds() {
        // Arrange.
        let start = 2;
        let end = 7;

        // Act.
        let span = Span::new(start, end);

        // Assert.
        assert_eq!((span.start, span.end), (2, 7));
    }

    #[test]
    fn new_empty_range_sets_equal_bounds() {
        // Arrange.
        let offset = 4;

        // Act.
        let span = Span::new(offset, offset);

        // Assert.
        assert_eq!((span.start, span.end), (4, 4));
    }

    #[test]
    #[should_panic(expected = "span start (5) exceeds end (3)")]
    fn new_start_greater_than_end_panics() {
        // Arrange.
        let start = 5;
        let end = 3;

        // Act.
        let _ = Span::new(start, end);

        // Assert.
    }

    #[test]
    fn len_non_empty_span_returns_byte_count() {
        // Arrange.
        let span = Span::new(3, 9);

        // Act.
        let length = span.len();

        // Assert.
        assert_eq!(length, 6);
    }

    #[test]
    fn len_empty_span_returns_zero() {
        // Arrange.
        let span = Span::new(4, 4);

        // Act.
        let length = span.len();

        // Assert.
        assert_eq!(length, 0);
    }

    #[test]
    fn is_empty_equal_bounds_returns_true() {
        // Arrange.
        let span = Span::new(4, 4);

        // Act.
        let empty = span.is_empty();

        // Assert.
        assert!(empty);
    }

    #[test]
    fn is_empty_non_empty_span_returns_false() {
        // Arrange.
        let span = Span::new(4, 5);

        // Act.
        let empty = span.is_empty();

        // Assert.
        assert!(!empty);
    }

    #[test]
    fn slice_valid_span_returns_substring() {
        // Arrange.
        let source = "hello world";
        let span = Span::new(6, 11);

        // Act.
        let text = span.slice(source);

        // Assert.
        assert_eq!(text, "world");
    }

    #[test]
    fn slice_empty_span_returns_empty_string() {
        // Arrange.
        let source = "hello";
        let span = Span::new(2, 2);

        // Act.
        let text = span.slice(source);

        // Assert.
        assert_eq!(text, "");
    }

    #[test]
    fn merge_adjacent_spans_returns_combined_range() {
        // Arrange.
        let first = Span::new(0, 5);
        let second = Span::new(5, 9);

        // Act.
        let merged = first.merge(second);

        // Assert.
        assert_eq!(merged, Span::new(0, 9));
    }

    #[test]
    fn merge_reversed_spans_returns_outer_bounds() {
        // Arrange.
        let first = Span::new(6, 10);
        let second = Span::new(2, 5);

        // Act.
        let merged = first.merge(second);

        // Assert.
        assert_eq!(merged, Span::new(2, 10));
    }

    #[test]
    fn merge_overlapping_spans_returns_outer_bounds() {
        // Arrange.
        let first = Span::new(2, 7);
        let second = Span::new(5, 9);

        // Act.
        let merged = first.merge(second);

        // Assert.
        assert_eq!(merged, Span::new(2, 9));
    }
}
