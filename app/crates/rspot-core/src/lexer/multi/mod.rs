// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Multi-token target source lexer and dispatch tables.
mod patterns;
mod skip;
#[cfg(test)]
mod tests;

use crate::{CommentSpec, IgnoreRules, Span, Token, TokenDef, TokenPattern, TokenStream};

use patterns::find_longest_match_dispatch;
pub(crate) use patterns::match_pattern_len;
pub(crate) use skip::{
    CommentSpan, InterpFrame, SkipMatch, apply_skip, find_longest_skip, scan_comments, skip_comment, try_step_interp,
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
    let skip_starts = build_skip_starts(ignore);
    let dispatch = TokenDispatch::new(tokens);
    let bytes = source.as_bytes();
    let mut cursor = 0;
    let mut unknown_start = 0;

    while cursor < bytes.len() {
        let cur = bytes[cursor];

        if skip_starts.contains(cur)
            && let Some((kind, next_cursor)) = try_apply_skip(source, cursor, ignore, has_str_token, &mut interp_stack)
        {
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            record_skipped(&mut skipped, kind, cursor, next_cursor);
            cursor = next_cursor;
            unknown_start = cursor;
            continue;
        }

        if !interp_stack.is_empty()
            && let Some(next_cursor) = try_step_interp(source, cursor, &mut interp_stack)
        {
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            record_skipped(&mut skipped, SkippedKind::Interpolation, cursor, next_cursor);
            cursor = next_cursor;
            unknown_start = cursor;
            continue;
        }

        if let Some((matched, match_len)) =
            find_longest_match_dispatch(source, cursor, cur, tokens, &dispatch, ignore, skip_starts)
        {
            let match_end = cursor + match_len;
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            stream.push_token(Token::new(matched.id, span_from_usize(cursor, match_end)));
            cursor = match_end;
            unknown_start = cursor;
            continue;
        }

        cursor += step_utf8(source, cursor, cur);
    }

    push_unknown_if_non_empty(&mut stream, unknown_start, source.len());

    stream
}

fn try_apply_skip<'a>(
    source: &str,
    cursor: usize,
    ignore: IgnoreRules<'a>,
    has_str_token: bool,
    interp_stack: &mut Vec<InterpFrame<'a>>,
) -> Option<(SkippedKind, usize)> {
    let skip = find_longest_skip(source, cursor, ignore)?;
    let allow_str_token =
        has_str_token && matches!(skip, SkipMatch::String(spec) if spec.start == "\"" && spec.end == "\"");
    if allow_str_token {
        return None;
    }

    let kind = skip.skipped_kind();
    let next_cursor = apply_skip(source, cursor, skip, interp_stack);
    Some((kind, next_cursor))
}

fn record_skipped(skipped: &mut Option<&mut Vec<SkippedSpan>>, kind: SkippedKind, start: usize, end: usize) {
    if let Some(out) = skipped.as_deref_mut()
        && end > start
    {
        out.push(SkippedSpan {
            kind,
            span: span_from_usize(start, end),
        });
    }
}

/// Compact 256-bit stack bitmap used to reject non-starting bytes in O(1).
#[derive(Clone, Copy)]
pub(super) struct ByteSet([u64; 4]);

impl ByteSet {
    const EMPTY: Self = Self([0; 4]);

    pub(super) fn insert(&mut self, byte: u8) {
        self.0[(byte >> 6) as usize] |= 1u64 << (byte & 63);
    }

    #[inline]
    pub(super) fn contains(&self, byte: u8) -> bool {
        (self.0[(byte >> 6) as usize] & (1u64 << (byte & 63))) != 0
    }
}

/// First-byte candidate filter keeping small token tables in a stack bitmask array.
pub(super) enum TokenDispatch {
    Small([u64; 256]),
    Large(ByteSet),
}

impl TokenDispatch {
    pub(super) fn new(tokens: &[TokenDef]) -> Self {
        if tokens.len() <= 64 {
            let mut table = [0u64; 256];
            for (idx, def) in tokens.iter().enumerate() {
                let bit = 1u64 << idx;
                for_each_first_byte(&def.pattern, |byte| {
                    table[byte as usize] |= bit;
                });
            }
            Self::Small(table)
        } else {
            let mut starts = ByteSet::EMPTY;
            for def in tokens {
                for_each_first_byte(&def.pattern, |byte| starts.insert(byte));
            }
            Self::Large(starts)
        }
    }
}

fn for_each_first_byte(pattern: &TokenPattern, mut add: impl FnMut(u8)) {
    match pattern {
        TokenPattern::Literal(lit) => {
            if let Some(&first) = lit.as_bytes().first() {
                add(first);
            }
        }
        TokenPattern::Ident => {
            for byte in b'a'..=b'z' {
                add(byte);
            }
            for byte in b'A'..=b'Z' {
                add(byte);
            }
            add(b'_');
        }
        TokenPattern::Int => {
            for byte in b'0'..=b'9' {
                add(byte);
            }
        }
        TokenPattern::Str => add(b'"'),
        TokenPattern::Newline => {
            add(b'\n');
            add(b'\r');
        }
        TokenPattern::Parens => add(b'('),
        TokenPattern::Braces => add(b'{'),
        TokenPattern::Brackets => add(b'['),
        TokenPattern::Custom(_) => {
            for byte in 0u8..=255 {
                add(byte);
            }
        }
    }
}

pub(super) fn build_skip_starts(ignore: IgnoreRules<'_>) -> ByteSet {
    let mut starts = ByteSet::EMPTY;

    for spec in ignore.comments {
        if let Some(&first) = spec.start_marker().as_bytes().first() {
            starts.insert(first);
        }
    }

    for spec in ignore.strings {
        if let Some(&first) = spec.start.as_bytes().first() {
            starts.insert(first);
        }
    }

    for spec in ignore.interpolations {
        if let Some(&first) = spec.prefix.as_bytes().first() {
            starts.insert(first);
        }
    }

    starts
}

#[inline]
pub(super) fn step_utf8(source: &str, cursor: usize, byte: u8) -> usize {
    if byte < 0x80 {
        1
    } else {
        source[cursor..]
            .chars()
            .next()
            .expect("cursor < source.len()")
            .len_utf8()
    }
}

pub(super) fn push_unknown_if_non_empty(stream: &mut TokenStream, start: usize, end: usize) {
    if start < end {
        stream.push_unknown(span_from_usize(start, end));
    }
}

pub(super) fn span_from_usize(start: usize, end: usize) -> Span {
    let start_u32 = u32::try_from(start).expect("source file exceeds 4 GiB");
    let end_u32 = u32::try_from(end).expect("source file exceeds 4 GiB");

    Span::new(start_u32, end_u32)
}
