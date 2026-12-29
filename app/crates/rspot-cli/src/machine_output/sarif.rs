// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! SARIF 2.1.0 results with Unicode columns and URI-encoded source-relative paths.
mod context;

use std::fmt::Write;

use rspot_core::{Diagnostic, Interner, SourceTable};

use super::json::{array, object, string};
use super::{ReportOptions, level};
use context::{context_region, source_region};

/// Renders diagnostics as one SARIF run with locations relative to the analyzed directory.
pub fn format_sarif(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: ReportOptions,
) -> String {
    let driver = object(&[("name", string("rSpot")), ("version", string(rspot_core::version()))]);
    let run = object(&[
        ("tool", object(&[("driver", driver)])),
        ("columnKind", string("unicodeCodePoints")),
        (
            "results",
            array(diagnostics.iter().map(|d| result(d, sources, interner, options))),
        ),
    ]);
    object(&[
        ("$schema", string("https://json.schemastore.org/sarif-2.1.0.json")),
        ("version", string("2.1.0")),
        ("runs", array(std::iter::once(run))),
    ])
}

fn result(diagnostic: &Diagnostic, sources: &SourceTable, interner: &Interner, options: ReportOptions) -> String {
    let mut fields = vec![
        ("ruleId", string(interner.resolve(diagnostic.rule_id))),
        ("level", string(level(diagnostic.severity))),
        ("message", object(&[("text", string(&diagnostic.message))])),
    ];
    if let Some(loc) = diagnostic.location {
        let file = sources.get(loc.source);
        let mut physical = vec![
            ("artifactLocation", object(&[("uri", string(&path_uri(file.path())))])),
            ("region", source_region(file, loc.span, options.show_snippets)),
        ];
        if options.show_snippets
            && let Some(context) = context_region(file, loc.span)
        {
            physical.push(("contextRegion", context));
        }
        let location = object(&[("physicalLocation", object(&physical))]);
        fields.push(("locations", array(std::iter::once(location))));
    }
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
