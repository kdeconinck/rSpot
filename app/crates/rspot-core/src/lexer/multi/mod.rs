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

pub(crate) use patterns::match_pattern_len;
use patterns::{PatternScan, find_longest_match_dispatch};
pub(crate) use skip::{
    CommentSpan, InterpFrame, SkipMatch, apply_skip, find_longest_comment_exception, find_longest_skip, scan_comments,
    skip_comment, try_step_interp,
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
    skipped: Option<&mut Vec<SkippedSpan>>,
) -> TokenStream {
    let mut state = LexState {
        source,
        tokens,
        ignore,
        skip_starts: build_skip_starts(ignore),
        dispatch: TokenDispatch::new(tokens, ignore.comment_exceptions),
        has_str_token: tokens.iter().any(|def| def.pattern == TokenPattern::Str),
        has_doc_comment_token: tokens.iter().any(|def| def.pattern == TokenPattern::DocComment),
        stream: TokenStream::new(),
        interp_stack: Vec::new(),
        cursor: 0,
        unknown_start: 0,
        skipped,
    };

    while state.cursor < source.len() {
        state.step();
    }

    push_unknown_if_non_empty(&mut state.stream, state.unknown_start, source.len());

    state.stream
}

struct LexState<'a, 's> {
    source: &'a str,
    tokens: &'a [TokenDef],
    ignore: IgnoreRules<'a>,
    skip_starts: ByteSet,
    dispatch: TokenDispatch,
    has_str_token: bool,
    has_doc_comment_token: bool,
    stream: TokenStream,
    interp_stack: Vec<InterpFrame<'a>>,
    cursor: usize,
    unknown_start: usize,
    skipped: Option<&'s mut Vec<SkippedSpan>>,
}

impl LexState<'_, '_> {
    fn step(&mut self) {
        let cur = self.source.as_bytes()[self.cursor];

        if self.skip_starts.contains(cur)
            && let Some((kind, next_cursor)) = self.try_apply_skip()
        {
            self.finish_skip(kind, next_cursor);

            return;
        }

        if !self.interp_stack.is_empty()
            && let Some(next_cursor) = try_step_interp(self.source, self.cursor, &mut self.interp_stack)
        {
            self.finish_skip(SkippedKind::Interpolation, next_cursor);

            return;
        }

        let scan = PatternScan {
            source: self.source,
            cursor: self.cursor,
            ignore: self.ignore,
            skip_starts: self.skip_starts,
        };

        if let Some((matched, match_len)) = find_longest_match_dispatch(scan, cur, self.tokens, &self.dispatch) {
            let match_end = self.cursor + match_len;

            push_unknown_if_non_empty(&mut self.stream, self.unknown_start, self.cursor);

            self.stream
                .push_token(Token::new(matched.id, span_from_usize(self.cursor, match_end)));

            self.cursor = match_end;
            self.unknown_start = match_end;

            return;
        }

        self.cursor += step_utf8(self.source, self.cursor, cur);
    }

    fn try_apply_skip(&mut self) -> Option<(SkippedKind, usize)> {
        let skip = find_longest_skip(self.source, self.cursor, self.ignore)?;
        let allow_str_token =
            self.has_str_token && matches!(skip, SkipMatch::String(spec) if spec.start == "\"" && spec.end == "\"");
        let allow_doc_comment = self.has_doc_comment_token
            && matches!(skip, SkipMatch::Comment(_))
            && find_longest_comment_exception(self.source, self.cursor, self.ignore.comment_exceptions).is_some();

        if allow_str_token || allow_doc_comment {
            return None;
        }

        let kind = skip.skipped_kind();
        let next_cursor = apply_skip(self.source, self.cursor, skip, &mut self.interp_stack);

        Some((kind, next_cursor))
    }

    fn finish_skip(&mut self, kind: SkippedKind, next_cursor: usize) {
        push_unknown_if_non_empty(&mut self.stream, self.unknown_start, self.cursor);
        record_skipped(&mut self.skipped, kind, self.cursor, next_cursor);

        self.cursor = next_cursor;
        self.unknown_start = next_cursor;
    }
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
    pub(super) fn new(tokens: &[TokenDef], comment_exceptions: &[CommentSpec]) -> Self {
        if tokens.len() <= 64 {
            build_small_dispatch(tokens, comment_exceptions)
        } else {
            build_large_dispatch(tokens, comment_exceptions)
        }
    }
}

fn build_small_dispatch(tokens: &[TokenDef], comment_exceptions: &[CommentSpec]) -> TokenDispatch {
    let mut table = [0u64; 256];

    for (idx, def) in tokens.iter().enumerate() {
        let bit = 1u64 << idx;

        for_each_first_byte(&def.pattern, comment_exceptions, |byte| {
            table[byte as usize] |= bit;
        });
    }

    TokenDispatch::Small(table)
}

fn build_large_dispatch(tokens: &[TokenDef], comment_exceptions: &[CommentSpec]) -> TokenDispatch {
    let mut starts = ByteSet::EMPTY;

    for def in tokens {
        for_each_first_byte(&def.pattern, comment_exceptions, |byte| starts.insert(byte));
    }

    TokenDispatch::Large(starts)
}

fn for_each_first_byte(pattern: &TokenPattern, comment_exceptions: &[CommentSpec], mut add: impl FnMut(u8)) {
    match pattern {
        TokenPattern::Literal(lit) => add_slice_first_byte(lit.as_bytes(), &mut add),
        TokenPattern::Ident => add_ident_bytes(&mut add),
        TokenPattern::Int => add_byte_range(b'0', b'9', &mut add),
        TokenPattern::Str => add(b'"'),
        TokenPattern::DocComment => {
            for spec in comment_exceptions {
                add_slice_first_byte(spec.start_marker().as_bytes(), &mut add);
            }
        }
        TokenPattern::Newline => {
            add(b'\n');
            add(b'\r');
        }
        TokenPattern::Parens => add(b'('),
        TokenPattern::Braces => add(b'{'),
        TokenPattern::Brackets => add(b'['),
        TokenPattern::Custom(_) => add_byte_range(0, 255, &mut add),
    }
}

fn add_slice_first_byte(bytes: &[u8], add: &mut impl FnMut(u8)) {
    if let Some(&first) = bytes.first() {
        add(first);
    }
}

fn add_ident_bytes(add: &mut impl FnMut(u8)) {
    add_byte_range(b'a', b'z', add);
    add_byte_range(b'A', b'Z', add);
    add(b'_');
}

fn add_byte_range(start: u8, end: u8, add: &mut impl FnMut(u8)) {
    for byte in start..=end {
        add(byte);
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
