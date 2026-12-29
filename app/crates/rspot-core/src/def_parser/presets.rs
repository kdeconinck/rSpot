// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Expands bundled language definitions into ordinary source declarations.
use super::{CommentSpecAst, DefParseError, PatternItemAst, SourceAst, parse_definition};
use crate::Span;

/// Parses a bundled preset and relocates its declarations to the requesting directive.
pub(super) fn expand(name: &str, span: Span) -> Result<SourceAst, DefParseError> {
    let definition = match name {
        "json" => include_str!("../../presets/json.rspot"),
        "csharp" => include_str!("../../presets/csharp.rspot"),
        "python" => include_str!("../../presets/python.rspot"),
        _ => return Err(DefParseError::new(format!("unknown language preset '{name}'"), span)),
    };

    let mut ast = parse_definition(definition).map_err(|error| DefParseError::new(error.message, span))?;

    relocate(&mut ast, span);

    Ok(ast)
}

// Expansion errors must point at the user's directive, never offsets inside a bundled file.
fn relocate(ast: &mut SourceAst, span: Span) {
    ast.name_span = span;

    for comment in &mut ast.comments {
        relocate_comment(comment, span);
    }

    for string in &mut ast.strings {
        string.start.span = span;

        if let Some(end) = &mut string.end {
            end.span = span;
        }
    }

    for interpolation in &mut ast.interpolations {
        interpolation.prefix.span = span;
        interpolation.expr_open.span = span;
    }

    for pattern in &mut ast.pattern_decls {
        pattern.name_span = span;
        relocate_pattern(&mut pattern.body, span);
    }
}

fn relocate_comment(comment: &mut CommentSpecAst, span: Span) {
    match comment {
        CommentSpecAst::Line { prefix } => prefix.span = span,
        CommentSpecAst::Block { start, end } => {
            start.span = span;
            end.span = span;
        }
    }
}

fn relocate_pattern(item: &mut PatternItemAst, location: Span) {
    match item {
        PatternItemAst::Literal(literal) => literal.span = location,
        PatternItemAst::Builtin { span, .. }
        | PatternItemAst::Named { span, .. }
        | PatternItemAst::Ellipsis { span } => *span = location,
        PatternItemAst::Seq(items) | PatternItemAst::Alt(items) => {
            items.iter_mut().for_each(|item| relocate_pattern(item, location));
        }
        PatternItemAst::Optional(inner) | PatternItemAst::ZeroOrMore(inner) | PatternItemAst::OneOrMore(inner) => {
            relocate_pattern(inner, location)
        }
        PatternItemAst::Capture { name_span, inner, .. } => {
            *name_span = location;
            relocate_pattern(inner, location);
        }
        PatternItemAst::Lookahead { inner, span, .. } | PatternItemAst::Lookbehind { inner, span, .. } => {
            *span = location;
            relocate_pattern(inner, location);
        }
    }
}
