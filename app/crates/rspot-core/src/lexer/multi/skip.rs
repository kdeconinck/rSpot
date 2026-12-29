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

pub(crate) fn find_longest_comment_exception<'a>(
    source: &str,
    cursor: usize,
    exceptions: &'a [CommentSpec],
) -> Option<&'a CommentSpec> {
    let rest = &source[cursor..];
    let mut best: Option<&'a CommentSpec> = None;

    for spec in exceptions {
        let marker = spec.start_marker();

        if !marker.is_empty()
            && rest.starts_with(marker)
            && best.is_none_or(|current| marker.len() > current.start_marker().len())
        {
            best = Some(spec);
        }
    }

    best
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
        SkipMatch::Interp(spec) => apply_interp_skip(source, cursor, spec, stack),
    }
}

fn apply_interp_skip<'a>(source: &str, cursor: usize, spec: &'a InterpSpec, stack: &mut Vec<InterpFrame<'a>>) -> usize {
    let (next_cursor, entered_hole) = scan_interp_segment(source, cursor + spec.prefix.len(), spec);

    if entered_hole {
        stack.push(InterpFrame { spec, depth: 0 });
    }

    next_cursor
}

fn scan_interp_segment(source: &str, start: usize, spec: &InterpSpec) -> (usize, bool) {
    let mut pos = start;

    while pos < source.len() {
        let rest = &source[pos..];

        if spec.escape == StringEscape::Backslash && rest.starts_with('\\') {
            pos = step_backslash_escape(source, pos);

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

fn step_backslash_escape(source: &str, pos: usize) -> usize {
    let after_slash = pos + '\\'.len_utf8();

    source[after_slash..]
        .chars()
        .next()
        .map_or(after_slash, |escaped| after_slash + escaped.len_utf8())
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

    let mut scanner = CommentScanner {
        source,
        interp_stack: Vec::new(),
        comments: Vec::new(),
    };

    let mut cursor = 0;

    while cursor < source.len() {
        if let Some(skip) = find_longest_skip(source, cursor, ignore) {
            cursor = scanner.consume_skip(cursor, skip);

            continue;
        }

        if let Some(next_cursor) = try_step_interp(source, cursor, &mut scanner.interp_stack) {
            cursor = next_cursor;

            continue;
        }

        let ch = source[cursor..].chars().next().expect("cursor < source.len()");

        cursor += ch.len_utf8();
    }

    scanner.comments
}

struct CommentScanner<'a> {
    source: &'a str,
    interp_stack: Vec<InterpFrame<'a>>,
    comments: Vec<CommentSpan>,
}

impl<'a> CommentScanner<'a> {
    fn consume_skip(&mut self, cursor: usize, skip: SkipMatch<'a>) -> usize {
        if let SkipMatch::Comment(spec) = skip {
            let span = skip_comment_span(self.source, cursor, spec);

            self.comments.push(span);

            return span.outer_end;
        }

        apply_skip(self.source, cursor, skip, &mut self.interp_stack)
    }
}

pub(crate) fn skip_comment(source: &str, cursor: usize, spec: &CommentSpec) -> usize {
    skip_comment_span(source, cursor, spec).outer_end
}

pub(super) fn skip_comment_span(source: &str, cursor: usize, spec: &CommentSpec) -> CommentSpan {
    match spec {
        CommentSpec::Line { prefix } => skip_line_comment_span(source, cursor, prefix),
        CommentSpec::Block { start, end } => skip_block_comment_span(source, cursor, start, end),
    }
}

fn skip_line_comment_span(source: &str, cursor: usize, prefix: &str) -> CommentSpan {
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

fn skip_block_comment_span(source: &str, cursor: usize, start: &str, end: &str) -> CommentSpan {
    let body_start = cursor + start.len();
    let Some(rel) = source[body_start..].find(end) else {
        return CommentSpan {
            outer_start: cursor,
            outer_end: source.len(),
            body_start,
            body_end: source.len(),
        };
    };

    let body_end = body_start + rel;

    CommentSpan {
        outer_start: cursor,
        outer_end: body_end + end.len(),
        body_start,
        body_end,
    }
}

pub(super) fn skip_string(source: &str, cursor: usize, spec: &StringSpec) -> usize {
    let bytes = source.as_bytes();
    let end_first = spec.end.as_bytes().first().copied();
    let mut pos = cursor + spec.start.len();

    while pos < bytes.len() {
        let cur = bytes[pos];

        if spec.escape == StringEscape::Backslash && cur == b'\\' {
            pos = step_escaped_byte(source, pos);

            continue;
        }

        let at_end = end_first.is_none_or(|first| cur == first) && source[pos..].starts_with(&spec.end);

        if !at_end {
            pos += step_utf8(source, pos, cur);

            continue;
        }

        let Some(finished) = step_string_end(source, pos, spec) else {
            pos += spec.end.len() * 2;

            continue;
        };

        return finished;
    }

    source.len()
}

fn step_escaped_byte(source: &str, pos: usize) -> usize {
    let next = pos + 1;

    if next < source.len() {
        next + step_utf8(source, next, source.as_bytes()[next])
    } else {
        next
    }
}

fn step_string_end(source: &str, pos: usize, spec: &StringSpec) -> Option<usize> {
    let after = pos + spec.end.len();

    if spec.escape == StringEscape::DoubledEnd && source[after..].starts_with(&spec.end) {
        return None;
    }

    Some(after)
}
