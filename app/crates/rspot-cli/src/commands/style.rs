// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared ANSI styling helpers for uniform CLI output across subcommands.
use rspot_ansi::{Color, Style};
use rspot_core::Severity;

const SUMMARY_RULE: &str = "────────────────────────────────────────────────────────────";

/// Returns the compact terminal symbol representing a diagnostic or rule severity.
pub(super) fn severity_symbol(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "×",
        Severity::Warn => "▲",
        Severity::Info => "ℹ",
    }
}

/// Returns the terminal style representing a diagnostic or rule severity.
pub(super) fn severity_style(severity: Severity) -> Style {
    match severity {
        Severity::Error => Style::new().bold().fg(Color::Red),
        Severity::Warn => Style::new().bold().fg(Color::Yellow),
        Severity::Info => Style::new().fg(Color::Cyan),
    }
}

/// Formats a count and label colored by severity when non-zero, or dimmed when zero.
pub(super) fn format_severity_count(count: usize, label: &str, severity: Severity, color: bool) -> String {
    let text = format!("{count} {label}");

    if count > 0 {
        severity_style(severity).paint(&text, color)
    } else {
        Style::new().fg(Color::BrightBlack).paint(&text, color)
    }
}

/// Renders the shared summary line with middle-dot-separated items.
pub(super) fn format_summary_line(title: &str, items: &[String]) -> String {
    let dim = Style::new().fg(Color::BrightBlack);
    let dot = format!(" {} ", dim.paint("·", true));

    format!("{title}  {}", items.join(&dot))
}

/// Renders the shared dimmed hairline divider and middle-dot-separated summary footer.
pub(super) fn format_summary_footer(title: &str, items: &[String]) -> String {
    let dim = Style::new().fg(Color::BrightBlack);
    let rule = dim.paint(SUMMARY_RULE, true);

    format!("{rule}\n{}", format_summary_line(title, items))
}
