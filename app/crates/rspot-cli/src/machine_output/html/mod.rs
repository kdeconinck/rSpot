// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Offline dashboard packaging with safely embedded SARIF and inline browser assets.
use std::fmt::Write;

use rspot_core::{Diagnostic, Interner, SourceTable};

use super::{ReportOptions, format_sarif};

const ICON: &str = include_str!("../../../../../playground/favicon.svg");

/// Renders a standalone HTML dashboard whose findings can be merged with local SARIF reports.
pub fn format_html(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: ReportOptions<'_>,
) -> String {
    let sarif = format_sarif(diagnostics, sources, interner, options);
    let data = format!(r#"[{{"name":"rSpot analysis","sarif":{sarif}}}]"#);
    let bundles = options.playground_bundles.unwrap_or(r#"{"rules":{},"blobs":[]}"#);
    let template = include_str!("dashboard.html")
        .replace("{{style}}", include_str!("dashboard.css"))
        .replace("{{snippets}}", include_str!("snippets.mjs"))
        .replace("{{model}}", include_str!("model.mjs"))
        .replace("{{zip}}", include_str!("zip.mjs"))
        .replace("{{app}}", include_str!("dashboard.mjs"))
        .replace("{{icon}}", ICON)
        .replace("{{favicon}}", &favicon_data_uri());
    // Replace data payloads in one pass so user-controlled text cannot inject template directives or script tags.
    replace_payloads(&template, &script_data(&data), &script_data(bundles))
}

fn replace_payloads(template: &str, data: &str, bundles: &str) -> String {
    let mut output = String::with_capacity(template.len() + data.len() + bundles.len());
    let mut rest = template;

    while let Some(pos) = rest.find("{{") {
        output.push_str(&rest[..pos]);
        let after = &rest[pos..];

        if let Some(tail) = after.strip_prefix("{{data}}") {
            output.push_str(data);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{bundles}}") {
            output.push_str(bundles);
            rest = tail;
        } else {
            output.push_str("{{");
            rest = &after[2..];
        }
    }

    output.push_str(rest);

    output
}

fn favicon_data_uri() -> String {
    let mut uri = String::from("data:image/svg+xml,");

    for byte in ICON.bytes() {
        write!(uri, "%{byte:02X}").unwrap();
    }

    uri
}

fn script_data(value: &str) -> String {
    value
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
