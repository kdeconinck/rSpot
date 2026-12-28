// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! SARIF 2.1.0 results with Unicode columns and URI-encoded source-relative paths.
use std::fmt::Write;

use rspot_core::{Diagnostic, Interner, SourceTable};

use super::json::{array, object, string};
use super::level;

/// Renders diagnostics as one SARIF run with locations relative to the analyzed directory.
pub fn format_sarif(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> String {
    let driver = object(&[("name", string("rSpot")), ("version", string(rspot_core::version()))]);
    let run = object(&[
        ("tool", object(&[("driver", driver)])),
        ("columnKind", string("unicodeCodePoints")),
        (
            "results",
            array(diagnostics.iter().map(|d| result(d, sources, interner))),
        ),
    ]);
    object(&[
        ("$schema", string("https://json.schemastore.org/sarif-2.1.0.json")),
        ("version", string("2.1.0")),
        ("runs", array(std::iter::once(run))),
    ])
}

fn result(diagnostic: &Diagnostic, sources: &SourceTable, interner: &Interner) -> String {
    let file = sources.get(diagnostic.source);
    let start = file.position(diagnostic.span.start);
    let end = file.position(diagnostic.span.end);
    let region = object(&[
        ("startLine", start.line.to_string()),
        ("startColumn", start.column.to_string()),
        ("endLine", end.line.to_string()),
        ("endColumn", end.column.to_string()),
    ]);
    let location = object(&[(
        "physicalLocation",
        object(&[
            ("artifactLocation", object(&[("uri", string(&path_uri(file.path())))])),
            ("region", region),
        ]),
    )]);
    let mut fields = vec![
        ("ruleId", string(interner.resolve(diagnostic.rule_id))),
        ("level", string(level(diagnostic.severity))),
        ("message", object(&[("text", string(&diagnostic.message))])),
        ("locations", array(std::iter::once(location))),
    ];
    if let Some(why) = &diagnostic.why {
        fields.push(("properties", object(&[("why", string(why))])));
    }
    object(&fields)
}

fn path_uri(path: &str) -> String {
    let mut uri = String::new();
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(byte as char),
            _ => write!(uri, "%{byte:02X}").unwrap(),
        }
    }
    uri
}
