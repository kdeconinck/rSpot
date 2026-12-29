// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! SARIF source regions with optional exact text and one surrounding line on each side.
use rspot_core::{SourceFile, Span};

use crate::machine_output::json::{object, string};

/// Encodes a source region using Unicode columns and, optionally, the exact source slice.
pub(super) fn source_region(file: &SourceFile, span: Span, show_snippet: bool) -> String {
    let start = file.position(span.start);
    let end = file.position(span.end);
    let mut fields = vec![
        ("startLine", start.line.to_string()),
        ("startColumn", start.column.to_string()),
        ("endLine", end.line.to_string()),
        ("endColumn", end.column.to_string()),
    ];

    if show_snippet {
        fields.push(("snippet", object(&[("text", string(span.slice(file.text())))])));
    }

    object(&fields)
}

/// Encodes context only when it is a proper superset of the diagnostic region.
pub(super) fn context_region(file: &SourceFile, span: Span) -> Option<String> {
    let text = file.text();
    let start = span.start as usize;
    let end = span.end as usize;
    let first_line = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let from = first_line
        .checked_sub(1)
        .map_or(0, |previous| text[..previous].rfind('\n').map_or(0, |index| index + 1));
    // The last included byte may be inside a UTF-8 character, so search for newlines as bytes.
    let last = if end > start { end - 1 } else { end };
    let line_end = next_line(text.as_bytes(), last);
    let to = next_line(text.as_bytes(), line_end);
    (from < start || to > end).then(|| source_region(file, Span::new(from as u32, to as u32), true))
}

fn next_line(text: &[u8], start: usize) -> usize {
    text[start..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(text.len(), |index| start + index + 1)
}
