// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Formats aligned, optionally colored help text for a [`CommandSpec`].
use rspot_ansi::{Color, Style};
use rspot_output::{Table, render_indented};

use crate::{ArgSpec, CommandSpec, FlagKind, FlagSpec};

/// Renders help text for `command` at `command_path`, applying ANSI colors when `color` is `true`.
pub fn format_help(command: &CommandSpec, command_path: &[&str], color: bool) -> String {
    let heading_style = Style::new().bold().fg(Color::Cyan);
    let item_style = Style::new().fg(Color::Green);
    let mut sections = vec![
        format_header(command, command_path, heading_style, color),
        format_usage(command, command_path, color),
    ];

    if !command.subcommands.is_empty() {
        sections.push(format_commands(command, heading_style, item_style, color));
    }

    if !command.args.is_empty() {
        sections.push(format_args(&command.args, heading_style, item_style, color));
    }

    sections.push(format_flags(&command.flags, heading_style, item_style, color));
    sections.join("\n\n")
}

fn format_header(command: &CommandSpec, command_path: &[&str], heading: Style, color: bool) -> String {
    let path = heading.paint(&command_path.join(" "), color);

    format!("{path} - {}", command.summary)
}

/// Renders the single-line `Usage: ...` string for `command` at `command_path`.
pub fn format_usage(command: &CommandSpec, command_path: &[&str], color: bool) -> String {
    let heading = Style::new().bold().fg(Color::Cyan);
    let mut parts = vec![command_path.join(" ")];

    if !command.subcommands.is_empty() {
        parts.push("<COMMAND>".to_string());
    } else {
        parts.push("[OPTIONS]".to_string());

        for arg in &command.args {
            parts.push(format_arg_placeholder(arg));
        }
    }

    format!("{} {}", heading.paint("Usage:", color), parts.join(" "))
}

fn format_arg_placeholder(arg: &ArgSpec) -> String {
    if arg.required {
        format!("<{}>", arg.name)
    } else {
        format!("[{}]", arg.name)
    }
}

fn format_commands(command: &CommandSpec, heading: Style, item: Style, color: bool) -> String {
    let mut table = Table::new();

    for sub in &command.subcommands {
        table.row([item.paint(sub.name, color), sub.summary.to_string()]);
    }

    render_section("Commands:", &table.render(), heading, color)
}

fn format_args(args: &[ArgSpec], heading: Style, item: Style, color: bool) -> String {
    let mut table = Table::new();

    for arg in args {
        table.row([item.paint(&format_arg_placeholder(arg), color), arg.summary.to_string()]);
    }

    render_section("Arguments:", &table.render(), heading, color)
}

fn format_flags(flags: &[FlagSpec], heading: Style, item: Style, color: bool) -> String {
    let mut table = Table::new();

    for flag in flags {
        table.row([item.paint(&format_flag_label(flag), color), flag.summary.to_string()]);
    }

    table.row([item.paint("-h, --help", color), "Show help.".to_string()]);

    render_section("Options:", &table.render(), heading, color)
}

fn format_flag_label(flag: &FlagSpec) -> String {
    let prefix = match flag.short {
        Some(short) => format!("-{short}, --{}", flag.long),
        None => format!("    --{}", flag.long),
    };

    match flag.kind {
        FlagKind::Bool => prefix,
        FlagKind::Value => format!("{prefix} <VALUE>"),
    }
}

fn render_section(title: &str, body: &str, heading: Style, color: bool) -> String {
    let lines: Vec<&str> = body.lines().collect();

    render_indented(&heading.paint(title, color), &lines, 2)
}

#[cfg(test)]
mod tests {
    use super::format_help;
    use crate::{ArgSpec, CommandSpec, FlagSpec};

    fn sample_root() -> CommandSpec {
        let analyze = CommandSpec::new("analyze", "Analyze files.")
            .arg(ArgSpec::required("def", "Definition file."))
            .arg(ArgSpec::optional("dir", "Target directory."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color.").short('n'))
            .flag(FlagSpec::option("format", "Output format."));

        CommandSpec::new("rspot", "Static analyzer.").subcommand(analyze)
    }

    #[test]
    fn format_help_root_lists_subcommands_aligned() {
        // Arrange.
        let root = sample_root();

        // Act.
        let output = format_help(&root, &["rspot"], false);

        // Assert.
        assert!(output.contains("Commands:\n  analyze  Analyze files."));
    }

    #[test]
    fn format_help_subcommand_renders_usage_line() {
        // Arrange.
        let root = sample_root();
        let analyze = root.find_subcommand("analyze").unwrap();

        // Act.
        let output = format_help(analyze, &["rspot", "analyze"], false);

        // Assert.
        assert!(output.contains("Usage: rspot analyze [OPTIONS] <def> [dir]"));
    }

    #[test]
    fn format_help_subcommand_renders_arguments_section() {
        // Arrange.
        let root = sample_root();
        let analyze = root.find_subcommand("analyze").unwrap();

        // Act.
        let output = format_help(analyze, &["rspot", "analyze"], false);

        // Assert.
        assert!(output.contains("Arguments:\n  <def>  Definition file.\n  [dir]  Target directory."));
    }

    #[test]
    fn format_help_subcommand_renders_options_and_help_flag() {
        // Arrange.
        let root = sample_root();
        let analyze = root.find_subcommand("analyze").unwrap();

        // Act.
        let output = format_help(analyze, &["rspot", "analyze"], false);

        // Assert.
        assert!(output.contains(concat!(
            "Options:\n",
            "  -n, --no-color        Disable ANSI color.\n",
            "      --format <VALUE>  Output format.\n",
            "  -h, --help            Show help.",
        )));
    }

    #[test]
    fn format_help_with_color_enabled_emits_ansi_codes() {
        // Arrange.
        let root = sample_root();

        // Act.
        let output = format_help(&root, &["rspot"], true);

        // Assert.
        assert!(output.contains("\x1b["));
    }
}
