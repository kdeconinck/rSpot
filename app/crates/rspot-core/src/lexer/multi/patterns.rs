// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Longest-match token pattern scanners.
use super::skip::{InterpFrame, apply_skip, find_longest_skip, try_step_interp};
use super::{ByteSet, TokenDispatch, build_skip_starts, step_utf8};
use crate::{IgnoreRules, TokenDef, TokenPattern};

pub(super) fn find_longest_match_dispatch<'a>(
    source: &str,
    cursor: usize,
    cur: u8,
    tokens: &'a [TokenDef],
    dispatch: &TokenDispatch,
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) -> Option<(&'a TokenDef, usize)> {
    match dispatch {
        TokenDispatch::Small(table) => {
            find_longest_small(table[cur as usize], source, cursor, tokens, ignore, skip_starts)
        }
        TokenDispatch::Large(starts) => find_longest_large(starts, cur, source, cursor, tokens, ignore, skip_starts),
    }
}

fn find_longest_small<'a>(
    mut mask: u64,
    source: &str,
    cursor: usize,
    tokens: &'a [TokenDef],
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) -> Option<(&'a TokenDef, usize)> {
    let mut best = None;
    while mask != 0 {
        let idx = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        update_best(&mut best, &tokens[idx], source, cursor, ignore, skip_starts);
    }
    best
}

fn find_longest_large<'a>(
    starts: &ByteSet,
    cur: u8,
    source: &str,
    cursor: usize,
    tokens: &'a [TokenDef],
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) -> Option<(&'a TokenDef, usize)> {
    if !starts.contains(cur) {
        return None;
    }
    let mut best = None;
    for def in tokens {
        update_best(&mut best, def, source, cursor, ignore, skip_starts);
    }
    best
}

fn update_best<'a>(
    best: &mut Option<(&'a TokenDef, usize)>,
    def: &'a TokenDef,
    source: &str,
    cursor: usize,
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) {
    let Some(len) = match_pattern_len_with_skips(source, cursor, &def.pattern, ignore, skip_starts) else {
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
    match_pattern_len_with_skips(source, cursor, pattern, ignore, build_skip_starts(ignore))
}

fn match_pattern_len_with_skips(
    source: &str,
    cursor: usize,
    pattern: &TokenPattern,
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) -> Option<usize> {
    match pattern {
        TokenPattern::Literal(lit) => matches_literal(source, cursor, lit).then_some(lit.len()),
        TokenPattern::Ident => match_ident_len(source, cursor),
        TokenPattern::Int => match_int_len(source, cursor),
        TokenPattern::Str => match_str_len(source, cursor),
        TokenPattern::Newline => match_newline_len(source, cursor),
        TokenPattern::Parens => match_paired_len(source, cursor, b'(', b')', ignore, skip_starts),
        TokenPattern::Braces => match_paired_len(source, cursor, b'{', b'}', ignore, skip_starts),
        TokenPattern::Brackets => match_paired_len(source, cursor, b'[', b']', ignore, skip_starts),
        TokenPattern::Custom(expr) => expr.match_prefix(&source[cursor..]),
    }
}

fn match_paired_len(
    source: &str,
    cursor: usize,
    open: u8,
    close: u8,
    ignore: IgnoreRules<'_>,
    skip_starts: ByteSet,
) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(cursor) != Some(&open) {
        return None;
    }

    let mut pos = cursor + 1;
    let mut depth = 1usize;
    let mut interp_stack: Vec<InterpFrame<'_>> = Vec::new();

    while pos < bytes.len() {
        let cur = bytes[pos];

        if skip_starts.contains(cur)
            && let Some(skip) = find_longest_skip(source, pos, ignore)
        {
            pos = apply_skip(source, pos, skip, &mut interp_stack);
            continue;
        }

        if !interp_stack.is_empty()
            && let Some(next_pos) = try_step_interp(source, pos, &mut interp_stack)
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
            return Some(pos + 1 - cursor);
        }

        pos += step_utf8(source, pos, cur);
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
