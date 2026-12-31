// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Text rendering for `rspot analyze` findings, suppressed items, and summaries.
use std::collections::BTreeMap;
use std::time::Duration;

use rspot_ansi::{Color, Style};
use rspot_cmd::CommandIo;
use rspot_core::{Diagnostic, Interner, Severity, SourceTable, SuppressedDiagnostic};
use rspot_output::Table;

use super::GroupBy;
use crate::snippet::format_snippet;

#[derive(Clone, Copy)]
pub(super) struct FindingOptions {
    pub(super) color: bool,
    pub(super) show_snippets: bool,
}

pub(super) struct SeverityCounts {
    pub(super) errors: usize,
    pub(super) warnings: usize,
    pub(super) info: usize,
}

#[derive(Clone, Copy, Default)]
pub(super) struct SummaryNotes {
    pub(super) suppressed: usize,
    pub(super) baselined: usize,
}

pub(super) fn count_severities(diagnostics: &[Diagnostic]) -> SeverityCounts {
    let mut counts = SeverityCounts {
        errors: 0,
        warnings: 0,
        info: 0,
    };

    for diagnostic in diagnostics {
        match diagnostic.severity {
            Severity::Error => counts.errors += 1,
            Severity::Warn => counts.warnings += 1,
            Severity::Info => counts.info += 1,
        }
    }

    counts
}

pub(super) fn render_suppressed(
    entries: &[SuppressedDiagnostic],
    sources: &SourceTable,
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut table = Table::new().column_gap(2).headers([
        header.paint("RULE", color),
        header.paint("LOCATION", color),
        header.paint("REASON", color),
    ]);

    for entry in entries {
        let Some(loc) = entry.diagnostic.location else {
            continue;
        };

        let file = sources.get(loc.source);
        let pos = file.position(loc.span.start);
        let rule = interner.resolve(entry.diagnostic.rule_id).to_string();
        let location = format!("{}@{}:{}", file.path(), pos.line, pos.column);
        let reason = entry
            .suppression
            .reason
            .clone()
            .unwrap_or_else(|| format!("spot:ignore at line {}", entry.suppression.line));

        table.row([rule, location, dim.paint(&reason, color)]);
    }

    let _ = writeln!(
        io.stdout,
        "\n{}\n{}",
        header.paint("Suppressed findings", color),
        table.render()
    );
}

pub(super) struct TextReport<'a> {
    pub(super) diagnostics: &'a [Diagnostic],
    pub(super) sources: &'a SourceTable,
    pub(super) interner: &'a Interner,
    pub(super) counts: &'a SeverityCounts,
    pub(super) notes: SummaryNotes,
    pub(super) elapsed: Duration,
    pub(super) group_by: GroupBy,
    pub(super) options: FindingOptions,
}

pub(super) fn render_output(report: &TextReport<'_>, io: &mut CommandIo<'_>) {
    if !report.diagnostics.is_empty() {
        let rendered = match report.group_by {
            GroupBy::File => {
                format_grouped_by_file(report.diagnostics, report.sources, report.interner, report.options)
            }
            GroupBy::Diagnostic => {
                format_grouped_by_diagnostic(report.diagnostics, report.sources, report.interner, report.options)
            }
        };

        let _ = writeln!(io.stdout, "{rendered}\n");
    }

    let _ = writeln!(
        io.stdout,
        "{}",
        format_summary(
            report.sources.len(),
            report.counts,
            report.notes,
            report.elapsed,
            report.options.color
        )
    );
}

struct RenderEnv<'a> {
    sources: &'a SourceTable,
    interner: &'a Interner,
    options: FindingOptions,
}

pub(super) fn format_grouped_by_file(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: FindingOptions,
) -> String {
    let mut groups: BTreeMap<&str, Vec<&Diagnostic>> = BTreeMap::new();

    for diagnostic in diagnostics {
        let path = diagnostic
            .location
            .map_or("Repository", |loc| sources.get(loc.source).path());

        groups.entry(path).or_default().push(diagnostic);
    }

    let env = RenderEnv {
        sources,
        interner,
        options,
    };

    let sections: Vec<String> = groups
        .into_iter()
        .map(|(path, findings)| format_file_group(path, &findings, &env))
        .collect();

    sections.join("\n\n")
}

fn format_file_group(path: &str, findings: &[&Diagnostic], env: &RenderEnv<'_>) -> String {
    let color = env.options.color;
    let detail_style = Style::new().fg(Color::BrightBlack);
    let path_style = Style::new().bold();
    let header = format!(
        "{} {}",
        path_style.paint(path, color),
        detail_style.paint(&format!("({})", findings.len()), color)
    );

    if color {
        return format_colored_file_group(format!("  {header}"), findings, env, detail_style);
    }

    let mut table = Table::new().column_gap(1);

    for diagnostic in findings {
        table.row(format_file_row(diagnostic, env, detail_style));
    }

    format!(
        "{header}\n\n{}",
        indent_lines(&format_findings(&table, findings, env.sources, env.options), "  ")
    )
}

fn format_colored_file_group(header: String, findings: &[&Diagnostic], env: &RenderEnv<'_>, dim: Style) -> String {
    let loc_texts: Vec<String> = findings
        .iter()
        .map(|d| {
            d.location.map_or_else(String::new, |loc| {
                let pos = env.sources.get(loc.source).position(loc.span.start);

                format!("{}:{}", pos.line, pos.column)
            })
        })
        .collect();
    let loc_width = loc_texts.iter().map(String::len).max().unwrap_or(0);
    let rule_width = findings
        .iter()
        .map(|d| env.interner.resolve(d.rule_id).len())
        .max()
        .unwrap_or(0);
    let loc_gap = if loc_width > 0 { loc_width + 2 } else { 0 };
    let msg_pad = " ".repeat(4 + loc_gap + 2 + rule_width + 2);
    let mut entries = Vec::with_capacity(findings.len());

    for (diagnostic, loc_text) in findings.iter().zip(&loc_texts) {
        entries.push(format_colored_file_entry(
            diagnostic,
            loc_text,
            FileEntryLayout {
                loc_width,
                rule_width,
                msg_pad: &msg_pad,
            },
            env,
            dim,
        ));
    }

    format!("{header}\n\n{}", entries.join("\n\n"))
}

struct FileEntryLayout<'a> {
    loc_width: usize,
    rule_width: usize,
    msg_pad: &'a str,
}

fn format_colored_file_entry(
    diagnostic: &Diagnostic,
    loc_text: &str,
    layout: FileEntryLayout<'_>,
    env: &RenderEnv<'_>,
    dim: Style,
) -> String {
    let badge = severity_style(diagnostic.severity).paint(severity_symbol(diagnostic.severity), true);
    let raw_rule = env.interner.resolve(diagnostic.rule_id);
    let rule_cell = format!(
        "{}{}",
        Style::new().bold().paint(raw_rule, true),
        " ".repeat(layout.rule_width.saturating_sub(raw_rule.len()))
    );
    let loc_prefix = if layout.loc_width > 0 {
        let padded = format!("{loc_text:<width$}", width = layout.loc_width);

        format!("{}  ", dim.paint(&padded, true))
    } else {
        String::new()
    };
    let styled_msg = format_indented_message(&diagnostic.message, layout.msg_pad);
    let mut block = format!("    {loc_prefix}{badge} {rule_cell}  {styled_msg}");

    if let Some(why) = &diagnostic.why {
        block.push('\n');
        block.push_str(&format!("{}{}", layout.msg_pad, dim.paint(why, true)));
    }

    if env.options.show_snippets
        && let Some(loc) = diagnostic.location
    {
        let mut copy = (*diagnostic).clone();
        copy.why = None;

        let snippet = format_snippet(&copy, env.sources.get(loc.source), true);

        block.push_str(&format!("\n\n{}", indent_lines(&snippet, layout.msg_pad)));
    }

    block
}

fn format_indented_message(message: &str, pad: &str) -> String {
    let msg_style = Style::new().fg(Color::White);

    message
        .split('\n')
        .enumerate()
        .map(|(idx, line)| {
            let styled = msg_style.paint(line, true);

            if idx == 0 { styled } else { format!("{pad}{styled}") }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_file_row(diagnostic: &Diagnostic, env: &RenderEnv<'_>, detail_style: Style) -> [String; 5] {
    let color = env.options.color;
    let badge = if color {
        severity_style(diagnostic.severity).paint(severity_symbol(diagnostic.severity), true)
    } else {
        severity_style(diagnostic.severity).paint(&format!("[{}]", diagnostic.severity), false)
    };
    let location = diagnostic.location.map_or_else(String::new, |loc| {
        let pos = env.sources.get(loc.source).position(loc.span.start);
        let text = format!("{}:{}", pos.line, pos.column);

        detail_style.paint(&text, color)
    });
    let raw_rule = env.interner.resolve(diagnostic.rule_id);
    let rule = Style::new().bold().paint(raw_rule, color);
    let sep = if color {
        detail_style.paint("·", true)
    } else {
        detail_style.paint("-", false)
    };
    let message = if color {
        diagnostic.message.clone()
    } else {
        detail_style.paint(&diagnostic.message, false)
    };

    [badge, location, rule, sep, message]
}

pub(super) fn format_grouped_by_diagnostic(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: FindingOptions,
) -> String {
    let mut groups: BTreeMap<(u8, &str, Severity), Vec<&Diagnostic>> = BTreeMap::new();

    for diagnostic in diagnostics {
        let rule = interner.resolve(diagnostic.rule_id);
        let key = (severity_rank(diagnostic.severity), rule, diagnostic.severity);

        groups.entry(key).or_default().push(diagnostic);
    }

    let sections: Vec<String> = groups
        .into_iter()
        .map(|((_, rule, severity), findings)| {
            let group = DiagnosticGroupHeader { rule, severity };

            format_diagnostic_group(group, &findings, sources, options)
        })
        .collect();

    sections.join("\n\n")
}

struct DiagnosticGroupHeader<'a> {
    rule: &'a str,
    severity: Severity,
}

fn format_diagnostic_group(
    group: DiagnosticGroupHeader<'_>,
    findings: &[&Diagnostic],
    sources: &SourceTable,
    options: FindingOptions,
) -> String {
    let color = options.color;
    let detail_style = Style::new().fg(Color::BrightBlack);
    let badge = if color {
        severity_style(group.severity).paint(severity_symbol(group.severity), true)
    } else {
        severity_style(group.severity).paint(&format!("[{}]", group.severity), false)
    };
    let header = format!(
        "{badge} {} {}",
        Style::new().bold().paint(group.rule, color),
        detail_style.paint(&format!("({})", findings.len()), color)
    );

    if color {
        return format_colored_diagnostic_group(format!("  {header}"), findings, sources, options, detail_style);
    }

    let mut table = Table::new().column_gap(1);

    for diagnostic in findings {
        table.row(format_diagnostic_row(diagnostic, sources, detail_style, false));
    }

    format!(
        "{header}\n\n{}",
        indent_lines(&format_findings(&table, findings, sources, options), "  ")
    )
}

fn format_colored_diagnostic_group(
    header: String,
    findings: &[&Diagnostic],
    sources: &SourceTable,
    options: FindingOptions,
    dim: Style,
) -> String {
    let first_msg = &findings[0].message;
    let first_why = &findings[0].why;
    let shared = findings
        .iter()
        .all(|item| &item.message == first_msg && &item.why == first_why);
    let mut blocks = vec![header];

    if shared {
        let mut desc = format!("    {}", Style::new().fg(Color::White).paint(first_msg, true));

        if let Some(why) = first_why {
            desc.push('\n');
            desc.push_str(&format!("    {}", dim.paint(why, true)));
        }

        blocks.push(desc);
    }

    let mut list = Vec::with_capacity(findings.len());

    for diagnostic in findings {
        let loc_text = diagnostic.location.map_or_else(
            || "Repository".to_string(),
            |loc| {
                let file = sources.get(loc.source);
                let pos = file.position(loc.span.start);

                format!("{}:{}:{}", file.path(), pos.line, pos.column)
            },
        );
        let styled_loc = dim.paint(&loc_text, true);
        let mut row = if shared {
            format!("      {styled_loc}")
        } else {
            format!("      {styled_loc}  {}  {}", dim.paint("·", true), diagnostic.message)
        };

        if options.show_snippets
            && let Some(loc) = diagnostic.location
        {
            let mut copy = (*diagnostic).clone();

            if shared {
                copy.why = None;
            }

            let snippet = format_snippet(&copy, sources.get(loc.source), true);

            row.push_str(&format!("\n\n{}\n", indent_lines(&snippet, "        ")));
        }

        list.push(row);
    }

    blocks.push(list.join("\n").trim_end().to_string());

    blocks.join("\n\n")
}

fn format_diagnostic_row(
    diagnostic: &Diagnostic,
    sources: &SourceTable,
    detail_style: Style,
    color: bool,
) -> [String; 3] {
    let location = diagnostic.location.map_or_else(
        || "Repository".to_string(),
        |loc| {
            let file = sources.get(loc.source);
            let pos = file.position(loc.span.start);
            let text = format!("{}@{}:{}", file.path(), pos.line, pos.column);

            if color {
                Style::new().fg(Color::BrightCyan).paint(&text, true)
            } else {
                text
            }
        },
    );

    let sep = if color {
        detail_style.paint("·", true)
    } else {
        detail_style.paint("-", false)
    };
    let message = if color {
        Style::new().fg(Color::BrightWhite).paint(&diagnostic.message, true)
    } else {
        detail_style.paint(&diagnostic.message, false)
    };

    [location, sep, message]
}

fn format_findings(table: &Table, items: &[&Diagnostic], sources: &SourceTable, options: FindingOptions) -> String {
    let rendered = table.render();

    if !options.show_snippets {
        return rendered;
    }

    let mut rows = rendered.split('\n');
    let mut blocks = Vec::new();

    for diagnostic in items {
        let heading = rows
            .by_ref()
            .take(diagnostic.message.split('\n').count())
            .collect::<Vec<_>>()
            .join("\n");

        let Some(location) = diagnostic.location else {
            blocks.push(heading);

            continue;
        };

        let snippet = format_snippet(diagnostic, sources.get(location.source), options.color);
        let pad = if options.color { "   " } else { "  " };

        blocks.push(format!("{heading}\n\n{}", indent_lines(&snippet, pad)));
    }

    blocks.join("\n\n")
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warn => 1,
        Severity::Info => 2,
    }
}

fn indent_lines(text: &str, prefix: &str) -> String {
    let mut output = String::with_capacity(text.len());

    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            output.push('\n');
        }

        if !line.is_empty() {
            output.push_str(prefix);
            output.push_str(line);
        }
    }

    output
}

pub(super) fn format_summary(
    file_count: usize,
    counts: &SeverityCounts,
    notes: SummaryNotes,
    elapsed: Duration,
    color: bool,
) -> String {
    let errors = format_count(counts.errors, "error(s)", Severity::Error, color);
    let warnings = format_count(counts.warnings, "warning(s)", Severity::Warn, color);
    let info = format_count(counts.info, "info", Severity::Info, color);
    let mut parts = Vec::new();

    if notes.suppressed > 0 {
        parts.push(format!("{} suppressed", notes.suppressed));
    }

    if notes.baselined > 0 {
        parts.push(format!("{} baselined", notes.baselined));
    }

    let note = if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    };

    let summary = format!(
        "Analyzed {file_count} file(s): {errors}, {warnings}, {info}{note} - Analysis took {:.3} seconds.",
        elapsed.as_secs_f64()
    );

    if color {
        let dim = Style::new().fg(Color::BrightBlack);
        let rule = dim.paint("────────────────────────────────────────────────────────────", true);
        let dot = dim.paint("·", true);
        let title = if counts.errors > 0 {
            format!(
                "{} {}",
                Style::new().bold().fg(Color::Red).paint("×", true),
                Style::new().bold().paint("Summary", true)
            )
        } else if counts.warnings > 0 {
            format!(
                "{} {}",
                Style::new().bold().fg(Color::Yellow).paint("▲", true),
                Style::new().bold().paint("Summary", true)
            )
        } else {
            format!(
                "{} {}",
                Style::new().bold().fg(Color::Green).paint("✓", true),
                Style::new().bold().fg(Color::Green).paint("All clear", true)
            )
        };
        let files = format!("{file_count} file(s)");
        let time = dim.paint(&format!("{:.3}s", elapsed.as_secs_f64()), true);
        let extras = if parts.is_empty() {
            String::new()
        } else {
            format!(" {dot} {}", dim.paint(&parts.join(", "), true))
        };

        format!("{rule}\n{title}  {errors} {dot} {warnings} {dot} {info} {dot} {files}{extras} {dot} {time}")
    } else {
        summary
    }
}

fn severity_symbol(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "×",
        Severity::Warn => "▲",
        Severity::Info => "ℹ",
    }
}

fn format_count(count: usize, label: &str, severity: Severity, color: bool) -> String {
    let text = format!("{count} {label}");

    if count > 0 {
        severity_style(severity).paint(&text, color)
    } else {
        Style::new().fg(Color::BrightBlack).paint(&text, color)
    }
}

fn severity_style(severity: Severity) -> Style {
    match severity {
        Severity::Error => Style::new().bold().fg(Color::Red),
        Severity::Warn => Style::new().bold().fg(Color::Yellow),
        Severity::Info => Style::new().fg(Color::Cyan),
    }
}
