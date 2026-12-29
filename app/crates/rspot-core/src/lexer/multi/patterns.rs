// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Longest-match token pattern scanners.
use super::skip::{InterpFrame, apply_skip, find_longest_comment_exception, find_longest_skip, try_step_interp};
use super::{ByteSet, TokenDispatch, build_skip_starts, step_utf8};
use crate::{CommentSpec, IgnoreRules, TokenDef, TokenPattern};

#[derive(Clone, Copy)]
pub(super) struct PatternScan<'a> {
    pub(super) source: &'a str,
    pub(super) cursor: usize,
    pub(super) ignore: IgnoreRules<'a>,
    pub(super) skip_starts: ByteSet,
}

pub(super) fn find_longest_match_dispatch<'a>(
    scan: PatternScan<'_>,
    cur: u8,
    tokens: &'a [TokenDef],
    dispatch: &TokenDispatch,
) -> Option<(&'a TokenDef, usize)> {
    match dispatch {
        TokenDispatch::Small(table) => find_longest_small(table[cur as usize], scan, tokens),
        TokenDispatch::Large(starts) => find_longest_large(starts, cur, scan, tokens),
    }
}

fn find_longest_small<'a>(
    mut mask: u64,
    scan: PatternScan<'_>,
    tokens: &'a [TokenDef],
) -> Option<(&'a TokenDef, usize)> {
    let mut best = None;

    while mask != 0 {
        let idx = mask.trailing_zeros() as usize;

        mask &= mask - 1;
        update_best(&mut best, &tokens[idx], scan);
    }

    best
}

fn find_longest_large<'a>(
    starts: &ByteSet,
    cur: u8,
    scan: PatternScan<'_>,
    tokens: &'a [TokenDef],
) -> Option<(&'a TokenDef, usize)> {
    if !starts.contains(cur) {
        return None;
    }

    let mut best = None;

    for def in tokens {
        update_best(&mut best, def, scan);
    }

    best
}

fn update_best<'a>(best: &mut Option<(&'a TokenDef, usize)>, def: &'a TokenDef, scan: PatternScan<'_>) {
    let Some(len) = match_pattern_len_with_skips(scan, &def.pattern) else {
        return;
    };

    if is_better_match(*best, def, len) {
        *best = Some((def, len));
    }
}

#[inline]
fn is_better_match(best: Option<(&TokenDef, usize)>, candidate: &TokenDef, len: usize) -> bool {
    // On equal length, exact literals beat built-in token classes (e.g. `"if"` beats `ident`).
    match best {
        None => true,
        Some((_, best_len)) if len > best_len => true,
        Some((prev, best_len)) if len == best_len => candidate.pattern.is_literal() && !prev.pattern.is_literal(),
        _ => false,
    }
}

pub(crate) fn match_pattern_len(
    source: &str,
    cursor: usize,
    pattern: &TokenPattern,
    ignore: IgnoreRules<'_>,
) -> Option<usize> {
    let scan = PatternScan {
        source,
        cursor,
        ignore,
        skip_starts: build_skip_starts(ignore),
    };

    match_pattern_len_with_skips(scan, pattern)
}

fn match_pattern_len_with_skips(scan: PatternScan<'_>, pattern: &TokenPattern) -> Option<usize> {
    match pattern {
        TokenPattern::Literal(lit) => matches_literal(scan.source, scan.cursor, lit).then_some(lit.len()),
        TokenPattern::Ident => match_ident_len(scan.source, scan.cursor),
        TokenPattern::Int => match_int_len(scan.source, scan.cursor),
        TokenPattern::Str => match_str_len(scan.source, scan.cursor),
        TokenPattern::DocComment => match_doc_comment_len(scan.source, scan.cursor, scan.ignore.comment_exceptions),
        TokenPattern::Newline => match_newline_len(scan.source, scan.cursor),
        TokenPattern::Parens => match_paired_len(scan, b'(', b')'),
        TokenPattern::Braces => match_paired_len(scan, b'{', b'}'),
        TokenPattern::Brackets => match_paired_len(scan, b'[', b']'),
        TokenPattern::Custom(expr) => expr.match_prefix(&scan.source[scan.cursor..]),
    }
}

fn match_paired_len(scan: PatternScan<'_>, open: u8, close: u8) -> Option<usize> {
    let bytes = scan.source.as_bytes();

    if bytes.get(scan.cursor) != Some(&open) {
        return None;
    }

    let mut pos = scan.cursor + 1;
    let mut depth = 1usize;
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();

    while pos < bytes.len() {
        let cur = bytes[pos];

        if scan.skip_starts.contains(cur)
            && let Some(skip) = find_longest_skip(scan.source, pos, scan.ignore)
        {
            pos = apply_skip(scan.source, pos, skip, &mut interp_stack);

            continue;
        }

        if !interp_stack.is_empty()
            && let Some(next_pos) = try_step_interp(scan.source, pos, &mut interp_stack)
        {
            pos = next_pos;

            continue;
        }

        if cur == open {
            depth += 1;
        } else if cur == close {
            depth -= 1;
        }

        if depth == 0 {
            return Some(pos + 1 - scan.cursor);
        }

        pos += step_utf8(scan.source, pos, cur);
    }

    None
}

fn match_ident_len(source: &str, cursor: usize) -> Option<usize> {
    let bytes = source.as_bytes();

    if cursor > 0 && is_ident_byte(bytes[cursor - 1]) {
        return None;
    }

    let first = *bytes.get(cursor)?;

    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }

    let rest = &bytes[cursor..];
    let mut len = 1;

    while len < rest.len() && is_ident_byte(rest[len]) {
        len += 1;
    }

    Some(len)
}

fn match_int_len(source: &str, cursor: usize) -> Option<usize> {
    let bytes = source.as_bytes();

    if cursor > 0 && bytes[cursor - 1].is_ascii_digit() {
        return None;
    }

    let rest = &bytes[cursor..];
    let mut len = 0;

    while len < rest.len() && rest[len].is_ascii_digit() {
        len += 1;
    }

    (len > 0).then_some(len)
}

fn match_str_len(source: &str, cursor: usize) -> Option<usize> {
    let rest = &source[cursor..];
    let bytes = rest.as_bytes();

    if bytes.first() != Some(&b'"') {
        return None;
    }

    let mut pos = 1;

    while pos < bytes.len() {
        let cur = bytes[pos];

        if cur == b'\\' {
            pos = step_str_escape(rest, pos)?;

            continue;
        }

        if cur == b'"' {
            return Some(pos + 1);
        }

        if cur == b'\n' {
            return None;
        }

        pos += step_utf8(rest, pos, cur);
    }

    None
}

fn step_str_escape(rest: &str, pos: usize) -> Option<usize> {
    let bytes = rest.as_bytes();
    let next = pos + 1;

    if next >= bytes.len() {
        return Some(next);
    }

    if bytes[next] == b'\n' {
        return None;
    }

    Some(next + step_utf8(rest, next, bytes[next]))
}

fn match_doc_comment_len(source: &str, cursor: usize, exceptions: &[CommentSpec]) -> Option<usize> {
    let spec = find_longest_comment_exception(source, cursor, exceptions)?;
    let rest = &source.as_bytes()[cursor..];

    match spec {
        CommentSpec::Line { .. } => {
            let len = rest
                .iter()
                .position(|&byte| byte == b'\n' || byte == b'\r')
                .unwrap_or(rest.len());

            Some(len)
        }
        CommentSpec::Block { start, end } => {
            let after_start = start.len();
            let close_offset = source[cursor + after_start..].find(end.as_str());
            let len = close_offset
                .map(|offset| after_start + offset + end.len())
                .unwrap_or(rest.len());

            Some(len)
        }
    }
}

fn match_newline_len(source: &str, cursor: usize) -> Option<usize> {
    let rest = &source.as_bytes()[cursor..];

    if rest.starts_with(b"\r\n") {
        Some(2)
    } else if rest.first() == Some(&b'\n') {
        Some(1)
    } else {
        None
    }
}

// Alphanumeric literals must start and end on non-identifier boundaries so keywords never split identifiers.
fn matches_literal(source: &str, cursor: usize, literal: &str) -> bool {
    let bytes = source.as_bytes();
    let lit = literal.as_bytes();

    if lit.is_empty() || !bytes[cursor..].starts_with(lit) {
        return false;
    }

    if is_ident_byte(lit[0]) && cursor > 0 && is_ident_byte(bytes[cursor - 1]) {
        return false;
    }

    let end = cursor + lit.len();

    !(is_ident_byte(lit[lit.len() - 1]) && end < bytes.len() && is_ident_byte(bytes[end]))
}

#[inline]
fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
