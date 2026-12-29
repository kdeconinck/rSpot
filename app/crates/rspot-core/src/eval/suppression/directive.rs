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
            let text = after_dash.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        let (target, next) = parse_single_target(rest)?;
        targets.push(target);
        rest = next;

        if let Some(after_colon) = rest.strip_prefix(':') {
            let text = after_colon.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        let after_ws = rest.trim_start_matches([' ', '\t']);

        if after_ws.is_empty() {
            break;
        }

        if let Some(after_dash) = after_ws.strip_prefix("--") {
            let text = after_dash.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        if let Some(after_comma) = after_ws.strip_prefix(',') {
            rest = after_comma;
            continue;
        }

        if after_ws.len() == rest.len() {
            break;
        }

        if peek_is_target(after_ws) {
            rest = after_ws;
            continue;
        }

        break;
    }

    if targets.is_empty() {
        return None;
    }

    Some((targets, reason))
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
