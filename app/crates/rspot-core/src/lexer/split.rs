// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Depth-aware splitter for balanced delimiter groups (`(...)`, `{...}`, `[...]`).
use super::multi::{InterpFrame, SkipMatch, apply_skip, find_longest_skip, try_step_interp};
use crate::IgnoreRules;

/// Removes one pair of matching outer delimiters (`()`, `{}`, or `[]`) when present.
pub(crate) fn strip_outer_delimiters(text: &str) -> &str {
    let mut chars = text.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return text;
    };

    if matches!((first, last), ('(', ')') | ('{', '}') | ('[', ']')) {
        &text[first.len_utf8()..text.len() - last.len_utf8()]
    } else {
        text
    }
}

/// Splits `text` on top-level occurrences of `sep`, ignoring nested groups, comments, and strings.
pub fn split_top_level<'a>(text: &'a str, sep: &str, ignore: IgnoreRules<'_>) -> Vec<&'a str> {
    if sep.is_empty() {
        return Vec::new();
    }

    let inner = strip_outer_delimiters(text);
    let mut items = Vec::new();
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();
    let mut depth = 0usize;
    let mut seg_start = 0;
    let mut cursor = 0;

    while cursor < inner.len() {
        if let Some(skip) = find_longest_skip(inner, cursor, ignore) {
            cursor = apply_skip(inner, cursor, skip, &mut interp_stack);
            continue;
        }

        if let Some(next_cursor) = try_step_interp(inner, cursor, &mut interp_stack) {
            cursor = next_cursor;
            continue;
        }

        if depth == 0 && inner[cursor..].starts_with(sep) {
            push_trimmed_segment(&mut items, &inner[seg_start..cursor], ignore);
            cursor += sep.len();
            seg_start = cursor;
            continue;
        }

        let ch = inner[cursor..].chars().next().expect("cursor < inner.len()");
        update_depth(&mut depth, ch);
        cursor += ch.len_utf8();
    }

    push_trimmed_segment(&mut items, &inner[seg_start..inner.len()], ignore);

    items
}

fn update_depth(depth: &mut usize, ch: char) {
    match ch {
        '(' | '{' | '[' => *depth += 1,
        ')' | '}' | ']' => *depth = depth.saturating_sub(1),
        _ => {}
    }
}

/// Trims leading and trailing whitespace and ignored comments while preserving strings intact.
fn push_trimmed_segment<'a>(items: &mut Vec<&'a str>, segment: &'a str, ignore: IgnoreRules<'_>) {
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();
    let mut cursor = 0;
    let mut first_start = None;
    let mut last_end = 0;

    while cursor < segment.len() {
        if let Some(skip) = find_longest_skip(segment, cursor, ignore) {
            let is_comment = matches!(skip, SkipMatch::Comment(_));
            let next_cursor = apply_skip(segment, cursor, skip, &mut interp_stack);

            if !is_comment {
                first_start.get_or_insert(cursor);
                last_end = next_cursor;
            }

            cursor = next_cursor;
            continue;
        }

        if let Some(next_cursor) = try_step_interp(segment, cursor, &mut interp_stack) {
            first_start.get_or_insert(cursor);
            last_end = next_cursor;
            cursor = next_cursor;
            continue;
        }

        let ch = segment[cursor..].chars().next().expect("cursor < segment.len()");
        let next_cursor = cursor + ch.len_utf8();

        if !ch.is_whitespace() {
            first_start.get_or_insert(cursor);
            last_end = next_cursor;
        }

        cursor = next_cursor;
    }

    if let Some(start) = first_start {
        items.push(&segment[start..last_end]);
    }
}

#[cfg(test)]
mod tests {
    use super::split_top_level;
    use crate::{CommentSpec, IgnoreRules, InterpSpec, StringEscape, StringSpec};

    fn ignore_all<'a>(
        comments: &'a [CommentSpec],
        strings: &'a [StringSpec],
        interpolations: &'a [InterpSpec],
    ) -> IgnoreRules<'a> {
        IgnoreRules {
            comments,
            strings,
            interpolations,
        }
    }

    #[test]
    fn split_top_level_empty_braces_returns_no_items() {
        // Arrange.
        let text = "{  }";

        // Act.
        let items = split_top_level(text, ";", IgnoreRules::default());

        // Assert.
        assert!(items.is_empty());
    }

    #[test]
    fn split_top_level_comment_only_braces_returns_no_items() {
        // Arrange.
        let comments = [CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        }];
        let text = "{ /* empty */ }";

        // Act.
        let items = split_top_level(text, ";", ignore_all(&comments, &[], &[]));

        // Assert.
        assert!(items.is_empty());
    }

    #[test]
    fn split_top_level_nested_delimiters_are_not_split() {
        // Arrange.
        let text = "(a, f(b, c), [d, e], {g, h}, i)";

        // Act.
        let items = split_top_level(text, ",", IgnoreRules::default());

        // Assert.
        assert_eq!(items, vec!["a", "f(b, c)", "[d, e]", "{g, h}", "i"]);
    }

    #[test]
    fn split_top_level_trailing_separator_does_not_add_empty_item() {
        // Arrange.
        let text = "{ a = 1; b = 2; }";

        // Act.
        let items = split_top_level(text, ";", IgnoreRules::default());

        // Assert.
        assert_eq!(items, vec!["a = 1", "b = 2"]);
    }

    #[test]
    fn split_top_level_separator_in_comment_and_string_is_ignored() {
        // Arrange.
        let comments = [
            CommentSpec::Line {
                prefix: "//".to_string(),
            },
            CommentSpec::Block {
                start: "/*".to_string(),
                end: "*/".to_string(),
            },
        ];
        let strings = [StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: StringEscape::Backslash,
        }];
        let text = "{\n  a = \"x;y\"; // ; note\n  /* ; */ b = 2;\n}";

        // Act.
        let items = split_top_level(text, ";", ignore_all(&comments, &strings, &[]));

        // Assert.
        assert_eq!(items, vec!["a = \"x;y\"", "b = 2"]);
    }

    #[test]
    fn split_top_level_newline_trims_trailing_comments() {
        // Arrange.
        let comments = [
            CommentSpec::Line {
                prefix: "//".to_string(),
            },
            CommentSpec::Block {
                start: "/*".to_string(),
                end: "*/".to_string(),
            },
        ];
        let strings = [StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: StringEscape::Backslash,
        }];
        let text = "{\n  a = \"http://x\"; // ok\n  b = 2 /* missing */\n}";

        // Act.
        let items = split_top_level(text, "\n", ignore_all(&comments, &strings, &[]));

        // Assert.
        assert_eq!(items, vec!["a = \"http://x\";", "b = 2"]);
    }

    #[test]
    fn split_top_level_newline_keeps_multiline_nested_block_as_one_item() {
        // Arrange.
        let text = "{\n  if (x) {\n    a;\n    b;\n  }\n  return a;\n}";

        // Act.
        let items = split_top_level(text, "\n", IgnoreRules::default());

        // Assert.
        assert_eq!(items, vec!["if (x) {\n    a;\n    b;\n  }", "return a;"]);
    }

    #[test]
    fn split_top_level_interpolated_string_keeps_separator_inside_hole_safe() {
        // Arrange.
        let strings = [StringSpec {
            start: "`".to_string(),
            end: "`".to_string(),
            escape: StringEscape::Backslash,
        }];
        let interps = [InterpSpec {
            prefix: "`".to_string(),
            end: "`".to_string(),
            expr_open: "${".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: StringEscape::Backslash,
        }];
        let text = "{ a = `x;${f(1, 2)}`; b = 2; }";

        // Act.
        let items = split_top_level(text, ";", ignore_all(&[], &strings, &interps));

        // Assert.
        assert_eq!(items, vec!["a = `x;${f(1, 2)}`", "b = 2"]);
    }
}
