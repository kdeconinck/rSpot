// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Single-pass multi-literal target lexer with longest-match priority.

use crate::{
    CommentSpec, IgnoreRules, InterpSpec, Span, StringEscape, StringSpec, Token, TokenDef, TokenPattern, TokenStream,
};

/// Scans `source` once against `tokens`, preferring the longest matching literal at each position.
pub fn lex_literals(source: &str, tokens: &[TokenDef]) -> TokenStream {
    lex_literals_ignoring(source, tokens, IgnoreRules::default())
}

/// Scans `source` once against `tokens`, skipping ranges matched by `comments` with no emitted tokens.
pub fn lex_literals_with_comments(source: &str, tokens: &[TokenDef], comments: &[CommentSpec]) -> TokenStream {
    lex_literals_ignoring(
        source,
        tokens,
        IgnoreRules {
            comments,
            ..IgnoreRules::default()
        },
    )
}

/// Category of source text skipped due to an `ignore` directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkippedKind {
    /// Text skipped by `ignore comments`.
    Comment,

    /// Text skipped by `ignore strings`.
    String,

    /// Literal text skipped by `ignore strings ... except` outside expression holes.
    Interpolation,
}

/// Byte span of source text skipped by an `ignore` directive during lexing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedSpan {
    /// Category of ignore rule that skipped this span.
    pub kind: SkippedKind,

    /// Byte range covering the skipped text.
    pub span: Span,
}

/// Scans `source` once against `tokens`, skipping comment and string ranges defined in `ignore`.
pub fn lex_literals_ignoring(source: &str, tokens: &[TokenDef], ignore: IgnoreRules<'_>) -> TokenStream {
    lex_inner(source, tokens, ignore, None)
}

/// Scans `source` once against `tokens`, returning both the active token stream and skipped ignore spans.
pub fn lex_literals_with_skipped(
    source: &str,
    tokens: &[TokenDef],
    ignore: IgnoreRules<'_>,
) -> (TokenStream, Vec<SkippedSpan>) {
    let mut skipped = Vec::new();
    let stream = lex_inner(source, tokens, ignore, Some(&mut skipped));

    (stream, skipped)
}

fn lex_inner(
    source: &str,
    tokens: &[TokenDef],
    ignore: IgnoreRules<'_>,
    mut skipped: Option<&mut Vec<SkippedSpan>>,
) -> TokenStream {
    let mut stream = TokenStream::new();
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();
    let has_str_token = tokens.iter().any(|def| def.pattern == TokenPattern::Str);
    let mut cursor = 0;
    let mut unknown_start = 0;

    while cursor < source.len() {
        if let Some(skip) = find_longest_skip(source, cursor, ignore) {
            let allow_str_token = has_str_token
                && matches!(
                    skip,
                    SkipMatch::String(spec) if spec.start == "\"" && spec.end == "\""
                );

            if !allow_str_token {
                push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
                let kind = skip.skipped_kind();
                let next_cursor = apply_skip(source, cursor, skip, &mut interp_stack);
                if let Some(out) = skipped.as_deref_mut()
                    && next_cursor > cursor
                {
                    out.push(SkippedSpan {
                        kind,
                        span: span_from_usize(cursor, next_cursor),
                    });
                }
                cursor = next_cursor;
                unknown_start = cursor;
                continue;
            }
        }

        if let Some(next_cursor) = try_step_interp(source, cursor, &mut interp_stack) {
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            if let Some(out) = skipped.as_deref_mut()
                && next_cursor > cursor
            {
                out.push(SkippedSpan {
                    kind: SkippedKind::Interpolation,
                    span: span_from_usize(cursor, next_cursor),
                });
            }
            cursor = next_cursor;
            unknown_start = cursor;
            continue;
        }

        if let Some((matched, match_len)) = find_longest_match(source, cursor, tokens, ignore) {
            let match_end = cursor + match_len;
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            stream.push_token(Token::new(matched.id, span_from_usize(cursor, match_end)));
            cursor = match_end;
            unknown_start = cursor;
            continue;
        }

        let ch = source[cursor..].chars().next().expect("cursor < source.len()");
        cursor += ch.len_utf8();
    }

    push_unknown_if_non_empty(&mut stream, unknown_start, source.len());

    stream
}

pub(super) struct InterpFrame<'a> {
    spec: &'a InterpSpec,
    depth: usize,
}

pub(super) fn try_step_interp(source: &str, cursor: usize, stack: &mut Vec<InterpFrame<'_>>) -> Option<usize> {
    let frame = stack.last_mut()?;
    let ch = source[cursor..].chars().next()?;

    if ch == frame.spec.expr_close {
        if frame.depth > 0 {
            frame.depth -= 1;
            return None;
        }

        let spec = frame.spec;
        let (next_cursor, entered_hole) = scan_interp_segment(source, cursor + ch.len_utf8(), spec);

        if !entered_hole {
            let _ = stack.pop();
        }

        return Some(next_cursor);
    }

    if ch == frame.spec.nest_open {
        frame.depth += 1;
    }

    None
}

pub(super) enum SkipMatch<'a> {
    Comment(&'a CommentSpec),
    String(&'a StringSpec),
    Interp(&'a InterpSpec),
}

impl SkipMatch<'_> {
    fn start_marker(&self) -> &str {
        match self {
            Self::Comment(spec) => spec.start_marker(),
            Self::String(spec) => &spec.start,
            Self::Interp(spec) => &spec.prefix,
        }
    }

    fn skipped_kind(&self) -> SkippedKind {
        match self {
            Self::Comment(_) => SkippedKind::Comment,
            Self::String(_) => SkippedKind::String,
            Self::Interp(_) => SkippedKind::Interpolation,
        }
    }
}

pub(super) fn find_longest_skip<'a>(source: &str, cursor: usize, ignore: IgnoreRules<'a>) -> Option<SkipMatch<'a>> {
    let rest = &source[cursor..];
    let mut best: Option<SkipMatch<'a>> = None;

    for spec in ignore.comments {
        let marker = spec.start_marker();

        if !marker.is_empty() && rest.starts_with(marker) && is_longer(&best, marker.len()) {
            best = Some(SkipMatch::Comment(spec));
        }
    }

    for spec in ignore.strings {
        let marker = spec.start.as_str();

        if !marker.is_empty() && rest.starts_with(marker) && is_longer(&best, marker.len()) {
            best = Some(SkipMatch::String(spec));
        }
    }

    // Check interpolations with `>=` so `except "`".."${"` beats a plain ``"`"`` string rule.
    for spec in ignore.interpolations {
        let marker = spec.prefix.as_str();

        if !marker.is_empty() && rest.starts_with(marker) && is_longer_or_equal(&best, marker.len()) {
            best = Some(SkipMatch::Interp(spec));
        }
    }

    best
}

fn is_longer(best: &Option<SkipMatch<'_>>, candidate_len: usize) -> bool {
    best.as_ref()
        .is_none_or(|current| candidate_len > current.start_marker().len())
}

fn is_longer_or_equal(best: &Option<SkipMatch<'_>>, candidate_len: usize) -> bool {
    best.as_ref()
        .is_none_or(|current| candidate_len >= current.start_marker().len())
}

pub(super) fn apply_skip<'a>(
    source: &str,
    cursor: usize,
    skip: SkipMatch<'a>,
    stack: &mut Vec<InterpFrame<'a>>,
) -> usize {
    match skip {
        SkipMatch::Comment(spec) => skip_comment(source, cursor, spec),
        SkipMatch::String(spec) => skip_string(source, cursor, spec),
        SkipMatch::Interp(spec) => {
            let (next_cursor, entered_hole) = scan_interp_segment(source, cursor + spec.prefix.len(), spec);

            if entered_hole {
                stack.push(InterpFrame { spec, depth: 0 });
            }

            next_cursor
        }
    }
}

fn scan_interp_segment(source: &str, start: usize, spec: &InterpSpec) -> (usize, bool) {
    let mut pos = start;

    while pos < source.len() {
        let rest = &source[pos..];

        if spec.escape == StringEscape::Backslash && rest.starts_with('\\') {
            pos += '\\'.len_utf8();

            if let Some(escaped) = source[pos..].chars().next() {
                pos += escaped.len_utf8();
            }

            continue;
        }

        // In `{`-interpolated strings (e.g. C# `$"..."`), `{{` escapes a literal brace.
        if spec.expr_open == "{" && rest.starts_with("{{") {
            pos += 2;
            continue;
        }

        if rest.starts_with(&spec.expr_open) {
            return (pos + spec.expr_open.len(), true);
        }

        if rest.starts_with(&spec.end) {
            return (pos + spec.end.len(), false);
        }

        let ch = rest.chars().next().expect("pos < source.len()");
        pos += ch.len_utf8();
    }

    (source.len(), false)
}

/// Byte-offset boundaries for a scanned comment and its inner body (excluding delimiters).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommentSpan {
    pub(crate) outer_start: usize,
    pub(crate) outer_end: usize,
    pub(crate) body_start: usize,
    pub(crate) body_end: usize,
}

/// Scans `source` for comments declared in `ignore`, skipping strings while inspecting interpolation holes.
pub(crate) fn scan_comments(source: &str, ignore: IgnoreRules<'_>) -> Vec<CommentSpan> {
    if ignore.comments.is_empty() {
        return Vec::new();
    }

    let mut comments = Vec::new();
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();
    let mut cursor = 0;

    while cursor < source.len() {
        if let Some(skip) = find_longest_skip(source, cursor, ignore) {
            if let SkipMatch::Comment(spec) = skip {
                let span = skip_comment_span(source, cursor, spec);
                cursor = span.outer_end;
                comments.push(span);
                continue;
            }

            cursor = apply_skip(source, cursor, skip, &mut interp_stack);
            continue;
        }

        if let Some(next_cursor) = try_step_interp(source, cursor, &mut interp_stack) {
            cursor = next_cursor;
            continue;
        }

        let ch = source[cursor..].chars().next().expect("cursor < source.len()");
        cursor += ch.len_utf8();
    }

    comments
}

pub(crate) fn skip_comment(source: &str, cursor: usize, spec: &CommentSpec) -> usize {
    skip_comment_span(source, cursor, spec).outer_end
}

fn skip_comment_span(source: &str, cursor: usize, spec: &CommentSpec) -> CommentSpan {
    match spec {
        CommentSpec::Line { prefix } => {
            let body_start = cursor + prefix.len();
            let mut pos = body_start;

            // Stop before the line break so line terminators remain intact for downstream rules.
            while pos < source.len() {
                let ch = source[pos..].chars().next().expect("pos < source.len()");

                if ch == '\n' || ch == '\r' {
                    break;
                }

                pos += ch.len_utf8();
            }

            CommentSpan {
                outer_start: cursor,
                outer_end: pos,
                body_start,
                body_end: pos,
            }
        }
        CommentSpec::Block { start, end } => {
            let body_start = cursor + start.len();

            match source[body_start..].find(end) {
                Some(rel) => {
                    let body_end = body_start + rel;

                    CommentSpan {
                        outer_start: cursor,
                        outer_end: body_end + end.len(),
                        body_start,
                        body_end,
                    }
                }
                None => CommentSpan {
                    outer_start: cursor,
                    outer_end: source.len(),
                    body_start,
                    body_end: source.len(),
                },
            }
        }
    }
}

fn skip_string(source: &str, cursor: usize, spec: &StringSpec) -> usize {
    let mut pos = cursor + spec.start.len();

    while pos < source.len() {
        let rest = &source[pos..];

        match spec.escape {
            StringEscape::Backslash if rest.starts_with('\\') => {
                pos += '\\'.len_utf8();

                if let Some(escaped) = source[pos..].chars().next() {
                    pos += escaped.len_utf8();
                }

                continue;
            }
            StringEscape::DoubledEnd if rest.starts_with(&spec.end) => {
                let after = pos + spec.end.len();

                if source[after..].starts_with(&spec.end) {
                    pos = after + spec.end.len();
                    continue;
                }

                return after;
            }
            _ if rest.starts_with(&spec.end) => {
                return pos + spec.end.len();
            }
            _ => {
                let ch = rest.chars().next().expect("pos < source.len()");
                pos += ch.len_utf8();
            }
        }
    }

    source.len()
}

fn find_longest_match<'a>(
    source: &str,
    cursor: usize,
    tokens: &'a [TokenDef],
    ignore: IgnoreRules<'_>,
) -> Option<(&'a TokenDef, usize)> {
    let mut best: Option<(&TokenDef, usize)> = None;

    for def in tokens {
        let Some(len) = match_pattern_len(source, cursor, &def.pattern, ignore) else {
            continue;
        };

        // On equal length, exact literals beat built-in token classes (e.g. `"if"` beats `ident`).
        let is_better = match best {
            None => true,
            Some((_, best_len)) if len > best_len => true,
            Some((prev, best_len)) if len == best_len => def.pattern.is_literal() && !prev.pattern.is_literal(),
            _ => false,
        };

        if is_better {
            best = Some((def, len));
        }
    }

    best
}

pub(crate) fn match_pattern_len(
    source: &str,
    cursor: usize,
    pattern: &TokenPattern,
    ignore: IgnoreRules<'_>,
) -> Option<usize> {
    match pattern {
        TokenPattern::Literal(lit) => matches_literal(source, cursor, lit).then_some(lit.len()),
        TokenPattern::Ident => match_ident_len(source, cursor),
        TokenPattern::Int => match_int_len(source, cursor),
        TokenPattern::Str => match_str_len(source, cursor),
        TokenPattern::Newline => match_newline_len(source, cursor),
        TokenPattern::Parens => match_paired_len(source, cursor, '(', ')', ignore),
        TokenPattern::Braces => match_paired_len(source, cursor, '{', '}', ignore),
        TokenPattern::Brackets => match_paired_len(source, cursor, '[', ']', ignore),
        TokenPattern::Custom(expr) => expr.match_prefix(&source[cursor..]),
    }
}

fn match_paired_len(source: &str, cursor: usize, open: char, close: char, ignore: IgnoreRules<'_>) -> Option<usize> {
    let first = source[cursor..].chars().next()?;

    if first != open {
        return None;
    }

    let mut pos = cursor + first.len_utf8();
    let mut depth = 1usize;
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();

    while pos < source.len() {
        if let Some(skip) = find_longest_skip(source, pos, ignore) {
            pos = apply_skip(source, pos, skip, &mut interp_stack);
            continue;
        }

        if let Some(next_pos) = try_step_interp(source, pos, &mut interp_stack) {
            pos = next_pos;
            continue;
        }

        let ch = source[pos..].chars().next().expect("pos < source.len()");

        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;

            if depth == 0 {
                return Some(pos + ch.len_utf8() - cursor);
            }
        }

        pos += ch.len_utf8();
    }

    None
}

fn match_ident_len(source: &str, cursor: usize) -> Option<usize> {
    if source[..cursor].chars().next_back().is_some_and(is_ident_char) {
        return None;
    }

    let rest = &source[cursor..];
    let first = rest.chars().next()?;

    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }

    let mut len = first.len_utf8();

    for ch in rest[len..].chars() {
        if !is_ident_char(ch) {
            break;
        }

        len += ch.len_utf8();
    }

    Some(len)
}

fn match_int_len(source: &str, cursor: usize) -> Option<usize> {
    if source[..cursor]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_ascii_digit())
    {
        return None;
    }

    let rest = &source[cursor..];
    let mut len = 0;

    for ch in rest.chars() {
        if !ch.is_ascii_digit() {
            break;
        }

        len += ch.len_utf8();
    }

    (len > 0).then_some(len)
}

fn match_str_len(source: &str, cursor: usize) -> Option<usize> {
    let rest = &source[cursor..];

    if !rest.starts_with('"') {
        return None;
    }

    let mut pos = 1;

    while pos < rest.len() {
        let ch = rest[pos..].chars().next().expect("pos < rest.len()");

        if ch == '\\' {
            pos += 1;

            if let Some(escaped) = rest[pos..].chars().next() {
                if escaped == '\n' {
                    return None;
                }

                pos += escaped.len_utf8();
            }

            continue;
        }

        if ch == '"' {
            return Some(pos + 1);
        }

        if ch == '\n' {
            return None;
        }

        pos += ch.len_utf8();
    }

    None
}

fn match_newline_len(source: &str, cursor: usize) -> Option<usize> {
    let rest = &source[cursor..];

    if rest.starts_with("\r\n") {
        Some(2)
    } else if rest.starts_with('\n') {
        Some(1)
    } else {
        None
    }
}

// Alphanumeric literals must start and end on non-identifier boundaries so keywords never split identifiers.
fn matches_literal(source: &str, cursor: usize, literal: &str) -> bool {
    if literal.is_empty() || !source[cursor..].starts_with(literal) {
        return false;
    }

    let first_is_word = literal.chars().next().is_some_and(is_ident_char);
    let last_is_word = literal.chars().next_back().is_some_and(is_ident_char);

    if first_is_word && source[..cursor].chars().next_back().is_some_and(is_ident_char) {
        return false;
    }

    let end = cursor + literal.len();

    !(last_is_word && source[end..].chars().next().is_some_and(is_ident_char))
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn push_unknown_if_non_empty(stream: &mut TokenStream, start: usize, end: usize) {
    if start < end {
        stream.push_unknown(span_from_usize(start, end));
    }
}

fn span_from_usize(start: usize, end: usize) -> Span {
    let start_u32 = u32::try_from(start).expect("source file exceeds 4 GiB");
    let end_u32 = u32::try_from(end).expect("source file exceeds 4 GiB");

    Span::new(start_u32, end_u32)
}

#[cfg(test)]
mod tests {
    use super::lex_literals;
    use crate::{Span, Token, TokenDef, TokenId};

    fn def(id: u32, literal: &str) -> TokenDef {
        TokenDef::literal(TokenId(id), literal)
    }

    #[test]
    fn lex_literals_empty_source_produces_empty_stream() {
        // Arrange.
        let tokens = [def(0, "==")];

        // Act.
        let stream = lex_literals("", &tokens);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_empty_token_list_records_whole_source_as_unknown() {
        // Arrange.
        let source = "hello";

        // Act.
        let stream = lex_literals(source, &[]);

        // Assert.
        assert_eq!(stream.unknown_spans(), &[Span::new(0, 5)]);
    }

    #[test]
    fn lex_literals_overlapping_equals_prefers_double_equals() {
        // Arrange.
        let tokens = [def(0, "="), def(1, "==")];

        // Act.
        let stream = lex_literals("==", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 2))]);
    }

    #[test]
    fn lex_literals_overlapping_equals_still_matches_single_equals() {
        // Arrange.
        let tokens = [def(0, "="), def(1, "==")];

        // Act.
        let stream = lex_literals("a=b", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 2))]);
    }

    #[test]
    fn lex_literals_overlapping_colon_prefers_define_operator() {
        // Arrange.
        let tokens = [def(0, ":"), def(1, ":=")];

        // Act.
        let stream = lex_literals(":=:", &tokens);

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(1), Span::new(0, 2)),
                Token::new(TokenId(0), Span::new(2, 3)),
            ]
        );
    }

    #[test]
    fn lex_literals_multiple_literals_emits_tokens_in_source_order() {
        // Arrange.
        let tokens = [def(0, "TODO"), def(1, "FIXME")];

        // Act.
        let stream = lex_literals("FIXME then TODO", &tokens);

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(1), Span::new(0, 5)),
                Token::new(TokenId(0), Span::new(11, 15)),
            ]
        );
    }

    #[test]
    fn lex_literals_multibyte_utf8_advances_safely_over_unknown_text() {
        // Arrange.
        let tokens = [def(0, "TODO")];

        // Act.
        let stream = lex_literals("café TODO", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 10))]);
    }

    #[test]
    fn lex_literals_keyword_does_not_match_prefix_of_identifier() {
        // Arrange.
        let tokens = [def(0, "if")];

        // Act.
        let stream = lex_literals("iff", &tokens);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_keyword_does_not_match_suffix_of_identifier() {
        // Arrange.
        let tokens = [def(0, "if")];

        // Act.
        let stream = lex_literals("elif", &tokens);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_keyword_matches_between_punctuation() {
        // Arrange.
        let tokens = [def(0, "if")];

        // Act.
        let stream = lex_literals("foo.if(x)", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(4, 6))]);
    }

    #[test]
    fn lex_literals_keyword_type_does_not_split_typedef() {
        // Arrange.
        let tokens = [def(0, "type")];

        // Act.
        let stream = lex_literals("typedef type", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
    }

    #[test]
    fn lex_literals_symbol_matches_adjacent_to_identifiers() {
        // Arrange.
        let tokens = [def(0, ":=")];

        // Act.
        let stream = lex_literals("x:=y", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 3))]);
    }

    #[test]
    fn lex_literals_with_comments_skips_line_comment_until_newline() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Line {
            prefix: "//".to_string(),
        }];

        // Act.
        let stream = super::lex_literals_with_comments("// TODO\nTODO", &tokens, &comments);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
    }

    #[test]
    fn lex_literals_with_comments_skips_line_comment_at_eof_without_newline() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Line {
            prefix: "#".to_string(),
        }];

        // Act.
        let stream = super::lex_literals_with_comments("# TODO", &tokens, &comments);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_with_comments_skips_block_comment_range() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        }];

        // Act.
        let stream = super::lex_literals_with_comments("/* TODO\nTODO */ TODO", &tokens, &comments);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(16, 20))]);
    }

    #[test]
    fn lex_literals_with_comments_unterminated_block_comment_skips_to_eof() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        }];

        // Act.
        let stream = super::lex_literals_with_comments("/* TODO", &tokens, &comments);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_with_comments_line_marker_inside_block_comment_is_ignored() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [
            crate::CommentSpec::Line {
                prefix: "//".to_string(),
            },
            crate::CommentSpec::Block {
                start: "/*".to_string(),
                end: "*/".to_string(),
            },
        ];

        // Act.
        let stream = super::lex_literals_with_comments("/* // TODO */ TODO", &tokens, &comments);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(14, 18))]);
    }

    #[test]
    fn lex_literals_with_comments_block_marker_inside_line_comment_does_not_open_block() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [
            crate::CommentSpec::Line {
                prefix: "//".to_string(),
            },
            crate::CommentSpec::Block {
                start: "/*".to_string(),
                end: "*/".to_string(),
            },
        ];

        // Act.
        let stream = super::lex_literals_with_comments("// /*\nTODO", &tokens, &comments);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 10))]);
    }

    #[test]
    fn lex_literals_with_comments_prefers_comment_over_shorter_token() {
        // Arrange.
        let tokens = [def(0, "/")];
        let comments = [crate::CommentSpec::Line {
            prefix: "//".to_string(),
        }];

        // Act.
        let stream = super::lex_literals_with_comments("// not slashes", &tokens, &comments);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_ignoring_skips_escaped_quote_inside_double_quoted_string() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring(r#""say \"TODO\"" TODO"#, &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(15, 19))]);
    }

    #[test]
    fn lex_literals_ignoring_escaped_backslash_does_not_escape_closing_quote() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring(r#""path\\" TODO"#, &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(9, 13))]);
    }

    #[test]
    fn lex_literals_ignoring_skips_multiline_verbatim_string_with_doubled_quotes() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "@\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::DoubledEnd,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring("@\"line1\n\"\"TODO\"\"\nline2\" TODO", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(24, 28))]);
    }

    #[test]
    fn lex_literals_ignoring_verbatim_string_treats_backslash_as_literal() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "@\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::DoubledEnd,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring(r#"@"C:\dir\" TODO"#, &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(11, 15))]);
    }

    #[test]
    fn lex_literals_ignoring_skips_backtick_string_with_literal_backslash() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "`".to_string(),
            end: "`".to_string(),
            escape: crate::StringEscape::None,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring("`TODO \\` TODO", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(9, 13))]);
    }

    #[test]
    fn lex_literals_ignoring_comment_marker_inside_string_is_ignored() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Line {
            prefix: "//".to_string(),
        }];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &comments,
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring("\"http://example\" TODO", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(17, 21))]);
    }

    #[test]
    fn lex_literals_ignoring_string_marker_inside_comment_is_ignored() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let comments = [crate::CommentSpec::Line {
            prefix: "//".to_string(),
        }];
        let strings = [crate::StringSpec {
            start: "'".to_string(),
            end: "'".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &comments,
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring("// don't skip\nTODO", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(14, 18))]);
    }

    #[test]
    fn lex_literals_ignoring_interpolated_string_exposes_expression_hole() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let interpolations = [crate::InterpSpec {
            prefix: "$\"".to_string(),
            end: "\"".to_string(),
            expr_open: "{".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &interpolations,
        };

        // Act.
        let stream = super::lex_literals_ignoring("$\"TODO {TODO} TODO\"", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
    }

    #[test]
    fn lex_literals_ignoring_escaped_braces_in_interpolated_string_are_skipped() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let interpolations = [crate::InterpSpec {
            prefix: "$\"".to_string(),
            end: "\"".to_string(),
            expr_open: "{".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            interpolations: &interpolations,
            ..crate::IgnoreRules::default()
        };

        // Act.
        let stream = super::lex_literals_ignoring("$\"{{TODO}}\"", &tokens, ignore);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_ignoring_template_literal_overrides_plain_backtick_rule() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let strings = [crate::StringSpec {
            start: "`".to_string(),
            end: "`".to_string(),
            escape: crate::StringEscape::None,
        }];
        let interpolations = [crate::InterpSpec {
            prefix: "`".to_string(),
            end: "`".to_string(),
            expr_open: "${".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &[],
            strings: &strings,
            interpolations: &interpolations,
        };

        // Act.
        let stream = super::lex_literals_ignoring("`TODO ${TODO} TODO`", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
    }

    #[test]
    fn lex_literals_ignoring_nested_braces_inside_hole_keep_tail_ignored() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let interpolations = [crate::InterpSpec {
            prefix: "$\"".to_string(),
            end: "\"".to_string(),
            expr_open: "{".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            interpolations: &interpolations,
            ..crate::IgnoreRules::default()
        };

        // Act.
        let stream = super::lex_literals_ignoring("$\"{new { x = 1 }} TODO\"", &tokens, ignore);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_ignoring_nested_interpolated_string_tracks_both_levels() {
        // Arrange.
        let tokens = [def(0, "TODO")];
        let interpolations = [crate::InterpSpec {
            prefix: "$\"".to_string(),
            end: "\"".to_string(),
            expr_open: "{".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            interpolations: &interpolations,
            ..crate::IgnoreRules::default()
        };

        // Act.
        let stream = super::lex_literals_ignoring("$\"a {$\"TODO {TODO} TODO\"} TODO\"", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(13, 17))]);
    }

    #[test]
    fn lex_literals_builtin_ident_matches_identifier_span() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Ident,
        }];

        // Act.
        let stream = lex_literals("  _foo123 ", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(2, 9))]);
    }

    #[test]
    fn lex_literals_builtin_ident_loses_tie_to_keyword_literal() {
        // Arrange.
        let tokens = [
            TokenDef {
                id: TokenId(0),
                pattern: crate::TokenPattern::Ident,
            },
            def(1, "if"),
        ];

        // Act.
        let stream = lex_literals("if", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 2))]);
    }

    #[test]
    fn lex_literals_builtin_ident_beats_shorter_keyword_prefix() {
        // Arrange.
        let tokens = [
            TokenDef {
                id: TokenId(0),
                pattern: crate::TokenPattern::Ident,
            },
            def(1, "if"),
        ];

        // Act.
        let stream = lex_literals("iff", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(0, 3))]);
    }

    #[test]
    fn lex_literals_builtin_int_matches_digit_run() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Int,
        }];

        // Act.
        let stream = lex_literals("x = 420;", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(4, 7))]);
    }

    #[test]
    fn lex_literals_builtin_str_matches_quoted_string_with_escapes() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Str,
        }];

        // Act.
        let stream = lex_literals(r#"msg = "hi \"there\"""#, &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 20))]);
    }

    #[test]
    fn lex_literals_builtin_newline_matches_crlf_and_lf() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Newline,
        }];

        // Act.
        let stream = lex_literals("a\r\nb\nc", &tokens);

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(0), Span::new(1, 3)),
                Token::new(TokenId(0), Span::new(4, 5)),
            ]
        );
    }

    #[test]
    fn lex_literals_custom_char_range_matches_hex_literal() {
        // Arrange.
        let expr = crate::TokenExpr::OneOrMore(Box::new(crate::TokenExpr::Alt(vec![
            crate::TokenExpr::Range { start: '0', end: '9' },
            crate::TokenExpr::Range { start: 'a', end: 'f' },
        ])));
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Custom(expr),
        }];

        // Act.
        let stream = lex_literals("  1a9f! ", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(2, 6))]);
    }

    #[test]
    fn lex_literals_custom_negated_char_class_stops_at_excluded_char() {
        // Arrange.
        let expr = crate::TokenExpr::Seq(vec![
            crate::TokenExpr::Char('#'),
            crate::TokenExpr::ZeroOrMore(Box::new(crate::TokenExpr::Negated(Box::new(crate::TokenExpr::Char(
                '\n',
            ))))),
        ]);
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Custom(expr),
        }];

        // Act.
        let stream = lex_literals("# note\nnext", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(0, 6))]);
    }

    #[test]
    fn lex_literals_custom_optional_prefix_matches_with_and_without_sign() {
        // Arrange.
        let expr = crate::TokenExpr::Seq(vec![
            crate::TokenExpr::Optional(Box::new(crate::TokenExpr::Char('-'))),
            crate::TokenExpr::OneOrMore(Box::new(crate::TokenExpr::Range { start: '0', end: '9' })),
        ]);
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Custom(expr),
        }];

        // Act.
        let stream = lex_literals("-7 42", &tokens);

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(0), Span::new(0, 2)),
                Token::new(TokenId(0), Span::new(3, 5)),
            ]
        );
    }

    #[test]
    fn lex_literals_paired_parens_matches_nested_group() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Parens,
        }];

        // Act.
        let stream = lex_literals("foo(a, (b + c))", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(3, 15))]);
    }

    #[test]
    fn lex_literals_paired_braces_matches_empty_group() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Braces,
        }];

        // Act.
        let stream = lex_literals("if x {}", &tokens);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(5, 7))]);
    }

    #[test]
    fn lex_literals_paired_brackets_returns_empty_when_unclosed() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Brackets,
        }];

        // Act.
        let stream = lex_literals("arr[0", &tokens);

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literals_ignoring_paired_parens_ignores_delimiters_in_comments_and_strings() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Parens,
        }];
        let comments = [crate::CommentSpec::Line {
            prefix: "//".to_string(),
        }];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            comments: &comments,
            strings: &strings,
            interpolations: &[],
        };

        // Act.
        let stream = super::lex_literals_ignoring("f(\")\", // )\n x)", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 15))]);
    }

    #[test]
    fn lex_literals_ignoring_paired_parens_tracks_interpolated_strings() {
        // Arrange.
        let tokens = [TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Parens,
        }];
        let interpolations = [crate::InterpSpec {
            prefix: "$\"".to_string(),
            end: "\"".to_string(),
            expr_open: "{".to_string(),
            nest_open: '{',
            expr_close: '}',
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            interpolations: &interpolations,
            ..crate::IgnoreRules::default()
        };

        // Act.
        let stream = super::lex_literals_ignoring("f($\") {g(1)}\")", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 14))]);
    }

    #[test]
    fn lex_literals_ignoring_str_token_still_matches_when_strings_ignored() {
        // Arrange.
        let tokens = [
            def(0, "TODO"),
            TokenDef {
                id: TokenId(1),
                pattern: crate::TokenPattern::Str,
            },
        ];
        let strings = [crate::StringSpec {
            start: "\"".to_string(),
            end: "\"".to_string(),
            escape: crate::StringEscape::Backslash,
        }];
        let ignore = crate::IgnoreRules {
            strings: &strings,
            ..crate::IgnoreRules::default()
        };

        // Act.
        let stream = super::lex_literals_ignoring("\"TODO\"", &tokens, ignore);

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 6))]);
    }
}
