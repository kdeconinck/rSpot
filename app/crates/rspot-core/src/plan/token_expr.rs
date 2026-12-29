// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered character-class expression for custom `token` definitions.

/// Executable pattern expression compiled from a `token <name> = <expr>` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenExpr {
    /// Matches a single exact character.
    Char(char),

    /// Matches an inclusive character range (`start..=end`).
    Range {
        /// Inclusive lower bound character.
        start: char,

        /// Inclusive upper bound character.
        end: char,
    },

    /// Matches an exact literal string.
    Literal(String),

    /// Matches any single character NOT matching `inner`.
    Negated(Box<TokenExpr>),

    /// Matches every child expression in order.
    Seq(Vec<TokenExpr>),

    /// Matches one of several alternative expressions.
    Alt(Vec<TokenExpr>),

    /// Matches `inner` zero or one time (`?`).
    Optional(Box<TokenExpr>),

    /// Matches `inner` zero or more times (`*`).
    ZeroOrMore(Box<TokenExpr>),

    /// Matches `inner` one or more times (`+`).
    OneOrMore(Box<TokenExpr>),
}

impl TokenExpr {
    /// Matches this expression at the start of `text`, returning the longest matched byte length.
    pub fn match_prefix(&self, text: &str) -> Option<usize> {
        let mut best = None;

        collect_matches(text, self, &mut |len| {
            if best.is_none_or(|current| len > current) {
                best = Some(len);
            }
        });

        best
    }

    /// Returns `true` if the single character `ch` matches this character class expression.
    pub fn matches_char(&self, ch: char) -> bool {
        match self {
            Self::Char(expected) => ch == *expected,
            Self::Range { start, end } => ch >= *start && ch <= *end,
            Self::Alt(items) => items.iter().any(|item| item.matches_char(ch)),
            Self::Negated(inner) => !inner.matches_char(ch),
            _ => false,
        }
    }
}

fn collect_matches(text: &str, expr: &TokenExpr, emit: &mut dyn FnMut(usize)) {
    match expr {
        TokenExpr::Char(expected) => emit_char_match(text, |ch| ch == *expected, emit),
        TokenExpr::Range { start, end } => emit_char_match(text, |ch| ch >= *start && ch <= *end, emit),
        TokenExpr::Literal(lit) if text.starts_with(lit) => emit(lit.len()),
        TokenExpr::Literal(_) => {}

        TokenExpr::Negated(inner) => emit_char_match(text, |ch| !inner.matches_char(ch), emit),
        TokenExpr::Alt(items) => items.iter().for_each(|item| collect_matches(text, item, emit)),
        TokenExpr::Seq(items) => match_seq(text, 0, items, emit),
        TokenExpr::Optional(inner) => {
            collect_matches(text, inner, emit);
            emit(0);
        }
        TokenExpr::ZeroOrMore(inner) => {
            emit(0);
            match_repeat(text, 0, inner, emit);
        }
        TokenExpr::OneOrMore(inner) => match_repeat(text, 0, inner, emit),
    }
}

fn emit_char_match(text: &str, predicate: impl FnOnce(char) -> bool, emit: &mut dyn FnMut(usize)) {
    let Some(ch) = text.chars().next() else {
        return;
    };

    if predicate(ch) {
        emit(ch.len_utf8());
    }
}

fn match_seq(text: &str, offset: usize, items: &[TokenExpr], emit: &mut dyn FnMut(usize)) {
    let Some((first, rest)) = items.split_first() else {
        emit(offset);

        return;
    };

    let mut ends = Vec::new();

    collect_matches(&text[offset..], first, &mut |len| {
        let end = offset + len;

        if !ends.contains(&end) {
            ends.push(end);
        }
    });

    for end in ends {
        match_seq(text, end, rest, emit);
    }
}

fn match_repeat(text: &str, start: usize, inner: &TokenExpr, emit: &mut dyn FnMut(usize)) {
    // Iterative expansion avoids stack overflows on long lines matching `(~'\n')*`.
    let mut expander = RepeatExpander {
        text,
        inner,
        frontier: vec![start],
        seen: vec![start],
    };

    while let Some(offset) = expander.frontier.pop() {
        expander.expand_from(offset, emit);
    }
}

struct RepeatExpander<'a> {
    text: &'a str,
    inner: &'a TokenExpr,
    frontier: Vec<usize>,
    seen: Vec<usize>,
}

impl RepeatExpander<'_> {
    fn expand_from(&mut self, offset: usize, emit: &mut dyn FnMut(usize)) {
        collect_matches(&self.text[offset..], self.inner, &mut |len| {
            // Guard against zero-length iterations so nullable inner expressions terminate.
            if len == 0 {
                return;
            }

            let end = offset + len;

            if !self.seen.contains(&end) {
                self.seen.push(end);
                self.frontier.push(end);

                emit(end);
            }
        });
    }
}
