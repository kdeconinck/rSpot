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
    let template = include_str!("dashboard.html")
        .replace("{{style}}", include_str!("dashboard.css"))
        .replace("{{snippets}}", include_str!("snippets.mjs"))
        .replace("{{model}}", include_str!("model.mjs"))
        .replace("{{app}}", include_str!("dashboard.mjs"))
        .replace("{{icon}}", ICON)
        .replace("{{favicon}}", &favicon_data_uri());
    // Replace data last so user-controlled text cannot become a template directive or a closing script tag.
    template.replace("{{data}}", &script_data(&data))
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
