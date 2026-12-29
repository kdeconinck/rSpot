// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser for inline `spot:ignore` comment directives.
use super::SuppressionTarget;

const DIRECTIVE: &str = "spot:ignore";

pub(super) fn parse_directives(line: &str) -> Vec<(Vec<SuppressionTarget>, Option<String>)> {
    let mut results = Vec::new();
    let mut search_from = 0;

    while let Some(rel) = line[search_from..].find(DIRECTIVE) {
        let start = search_from + rel;
        let preceded_ok = start == 0 || line[..start].chars().next_back().is_some_and(|ch| !is_ident_char(ch));
        let after = start + DIRECTIVE.len();

        search_from = after;

        if !preceded_ok {
            continue;
        }

        let rest = &line[after..];
        let trimmed = rest.trim_start_matches([' ', '\t']);

        // Require horizontal whitespace between `spot:ignore` and its first target.
        if trimmed.len() == rest.len() {
            continue;
        }

        if let Some(parsed) = parse_target_list(trimmed) {
            results.push(parsed);
        }
    }

    results
}

fn parse_target_list(input: &str) -> Option<(Vec<SuppressionTarget>, Option<String>)> {
    let mut rest = input;
    let mut targets = Vec::new();
    let mut reason = None;

    loop {
        rest = rest.trim_start_matches([' ', '\t']);

        if rest.is_empty() {
            break;
        }

        if let Some(after_dash) = rest.strip_prefix("--") {
            reason = trim_non_empty(after_dash);

            break;
        }

        let (target, next) = parse_single_target(rest)?;

        targets.push(target);
        match advance_after_target(next) {
            TargetStep::Continue(next_rest) => rest = next_rest,
            TargetStep::Stop(found_reason) => {
                reason = found_reason;

                break;
            }
        }
    }

    (!targets.is_empty()).then_some((targets, reason))
}

enum TargetStep<'a> {
    Continue(&'a str),
    Stop(Option<String>),
}

fn advance_after_target(rest: &str) -> TargetStep<'_> {
    if let Some(after_colon) = rest.strip_prefix(':') {
        return TargetStep::Stop(trim_non_empty(after_colon));
    }

    let after_ws = rest.trim_start_matches([' ', '\t']);

    if after_ws.is_empty() {
        return TargetStep::Stop(None);
    }

    if let Some(after_dash) = after_ws.strip_prefix("--") {
        return TargetStep::Stop(trim_non_empty(after_dash));
    }

    if let Some(after_comma) = after_ws.strip_prefix(',') {
        return TargetStep::Continue(after_comma);
    }

    if after_ws.len() != rest.len() && peek_is_target(after_ws) {
        return TargetStep::Continue(after_ws);
    }

    TargetStep::Stop(None)
}

fn trim_non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim_matches([' ', '\t']);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn parse_single_target(input: &str) -> Option<(SuppressionTarget, &str)> {
    if let Some(rest) = input.strip_prefix('*') {
        return Some((SuppressionTarget::All, rest));
    }

    let mut chars = input.char_indices();
    let (_, first) = chars.next()?;

    if !is_ident_start(first) {
        return None;
    }

    let mut end = first.len_utf8();

    for (idx, ch) in chars {
        if is_ident_char(ch) {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }

    Some((SuppressionTarget::Rule(input[..end].to_string()), &input[end..]))
}

fn peek_is_target(input: &str) -> bool {
    parse_single_target(input).is_some()
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}
