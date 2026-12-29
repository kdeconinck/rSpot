// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Comment, string, and interpolation skip scanners.
use super::{SkippedKind, step_utf8};
use crate::{CommentSpec, IgnoreRules, InterpSpec, StringEscape, StringSpec};

pub(crate) struct InterpFrame<'a> {
    spec: &'a InterpSpec,
    depth: usize,
}

pub(crate) fn try_step_interp(source: &str, cursor: usize, stack: &mut Vec<InterpFrame<'_>>) -> Option<usize> {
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

pub(crate) enum SkipMatch<'a> {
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

    pub(super) fn skipped_kind(&self) -> SkippedKind {
        match self {
            Self::Comment(_) => SkippedKind::Comment,
            Self::String(_) => SkippedKind::String,
            Self::Interp(_) => SkippedKind::Interpolation,
        }
    }
}

pub(crate) fn find_longest_skip<'a>(source: &str, cursor: usize, ignore: IgnoreRules<'a>) -> Option<SkipMatch<'a>> {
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

pub(crate) fn apply_skip<'a>(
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

pub(super) fn skip_comment_span(source: &str, cursor: usize, spec: &CommentSpec) -> CommentSpan {
    match spec {
        CommentSpec::Line { prefix } => {
            let body_start = cursor + prefix.len();
            let bytes = source.as_bytes();
            let mut pos = body_start;

            // Stop before the line break so line terminators remain intact for downstream rules.
            while pos < bytes.len() && bytes[pos] != b'\n' && bytes[pos] != b'\r' {
                pos += 1;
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

pub(super) fn skip_string(source: &str, cursor: usize, spec: &StringSpec) -> usize {
    let bytes = source.as_bytes();
    let end_first = spec.end.as_bytes().first().copied();
    let mut pos = cursor + spec.start.len();

    while pos < bytes.len() {
        let cur = bytes[pos];

        match spec.escape {
            StringEscape::Backslash if cur == b'\\' => {
                pos += 1;

                if pos < bytes.len() {
                    pos += step_utf8(source, pos, bytes[pos]);
                }

                continue;
            }
            StringEscape::DoubledEnd
                if end_first.is_none_or(|first| cur == first) && source[pos..].starts_with(&spec.end) =>
            {
                let after = pos + spec.end.len();

                if source[after..].starts_with(&spec.end) {
                    pos = after + spec.end.len();
                    continue;
                }

                return after;
            }
            _ if end_first.is_none_or(|first| cur == first) && source[pos..].starts_with(&spec.end) => {
                return pos + spec.end.len();
            }
            _ => {
                pos += step_utf8(source, pos, cur);
            }
        }
    }

    source.len()
}
