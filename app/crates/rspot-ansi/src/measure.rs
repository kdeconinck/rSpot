// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! ANSI escape-sequence stripping and visible character width calculation.
use std::iter::Peekable;
use std::str::Chars;

/// Removes ANSI CSI escape sequences (such as color codes) from `input`.
pub fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            skip_csi_sequence(&mut chars);

            continue;
        }

        output.push(ch);
    }

    output
}

/// Returns the number of visible characters in `input`, ignoring ANSI escape sequences.
pub fn visible_width(input: &str) -> usize {
    let mut width = 0;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            skip_csi_sequence(&mut chars);

            continue;
        }

        width += 1;
    }

    width
}

// Consumes '[' and all CSI parameter/intermediate bytes through the final byte (0x40..=0x7e).
fn skip_csi_sequence(chars: &mut Peekable<Chars<'_>>) {
    let _ = chars.next();

    for ch in chars.by_ref() {
        if ('\x40'..='\x7e').contains(&ch) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{strip_ansi, visible_width};

    #[test]
    fn strip_ansi_plain_text_returns_unchanged() {
        // Arrange.
        let input = "hello world";

        // Act.
        let stripped = strip_ansi(input);

        // Assert.
        assert_eq!(stripped, "hello world");
    }

    #[test]
    fn strip_ansi_styled_text_removes_escape_codes() {
        // Arrange.
        let input = "\x1b[31merror\x1b[0m";

        // Act.
        let stripped = strip_ansi(input);

        // Assert.
        assert_eq!(stripped, "error");
    }

    #[test]
    fn strip_ansi_nested_sequences_removes_all_codes() {
        // Arrange.
        let input = "\x1b[1m\x1b[33mwarn\x1b[0m: \x1b[4mfile\x1b[0m";

        // Act.
        let stripped = strip_ansi(input);

        // Assert.
        assert_eq!(stripped, "warn: file");
    }

    #[test]
    fn strip_ansi_utf8_text_preserves_characters() {
        // Arrange.
        let input = "\x1b[32mcafé ✓\x1b[0m";

        // Act.
        let stripped = strip_ansi(input);

        // Assert.
        assert_eq!(stripped, "café ✓");
    }

    #[test]
    fn strip_ansi_unclosed_sequence_stops_at_end() {
        // Arrange.
        let input = "ok\x1b[31";

        // Act.
        let stripped = strip_ansi(input);

        // Assert.
        assert_eq!(stripped, "ok");
    }

    #[test]
    fn visible_width_plain_text_returns_char_count() {
        // Arrange.
        let input = "hello";

        // Act.
        let width = visible_width(input);

        // Assert.
        assert_eq!(width, 5);
    }

    #[test]
    fn visible_width_styled_text_ignores_escape_codes() {
        // Arrange.
        let input = "\x1b[1;31merror\x1b[0m";

        // Act.
        let width = visible_width(input);

        // Assert.
        assert_eq!(width, 5);
    }

    #[test]
    fn visible_width_nested_sequences_ignores_all_codes() {
        // Arrange.
        let input = "\x1b[1m\x1b[33mwarn\x1b[0m: \x1b[4mfile\x1b[0m";

        // Act.
        let width = visible_width(input);

        // Assert.
        assert_eq!(width, 10);
    }

    #[test]
    fn visible_width_utf8_text_counts_characters() {
        // Arrange.
        let input = "\x1b[32mcafé\x1b[0m";

        // Act.
        let width = visible_width(input);

        // Assert.
        assert_eq!(width, 4);
    }

    #[test]
    fn visible_width_empty_string_returns_zero() {
        // Arrange.
        let input = "";

        // Act.
        let width = visible_width(input);

        // Assert.
        assert_eq!(width, 0);
    }
}
