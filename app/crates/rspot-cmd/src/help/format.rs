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
    let style = HelpStyle::new(color);
    let path = style.paint_heading(&command_path.join(" "));
    let mut sections = vec![
        format!("{path} - {}", command.summary),
        format_usage(command, command_path, color),
    ];

    if !command.subcommands.is_empty() {
        sections.push(format_commands(command, style));
    }

    if !command.args.is_empty() {
        sections.push(format_args(&command.args, style));
    }

    sections.push(format_flags(&command.flags, style));

    sections.join("\n\n")
}

#[derive(Clone, Copy)]
struct HelpStyle {
    heading: Style,
    entry: Style,
    color: bool,
}

impl HelpStyle {
    fn new(color: bool) -> Self {
        Self {
            heading: Style::new().bold().fg(Color::Cyan),
            entry: Style::new().fg(Color::Green),
            color,
        }
    }

    fn paint_heading(self, text: &str) -> String {
        self.heading.paint(text, self.color)
    }

    fn paint_entry(self, text: &str) -> String {
        self.entry.paint(text, self.color)
    }

    fn section(self, title: &str, body: &str) -> String {
        let lines: Vec<&str> = body.lines().collect();

        render_indented(&self.paint_heading(title), &lines, 2)
    }
}

/// Renders the single-line `Usage: ...` string for `command` at `command_path`.
pub fn format_usage(command: &CommandSpec, command_path: &[&str], color: bool) -> String {
    let heading = Style::new().bold().fg(Color::Cyan);
    let mut output = format!("{} {}", heading.paint("Usage:", color), command_path.join(" "));

    if !command.subcommands.is_empty() {
        output.push_str(" <COMMAND>");
    } else {
        output.push_str(" [OPTIONS]");

        for arg in &command.args {
            output.push(' ');

            if arg.required {
                output.push('<');
                output.push_str(arg.name);
                output.push('>');
            } else {
                output.push('[');
                output.push_str(arg.name);
                output.push(']');
            }
        }
    }

    output
}

fn format_arg_placeholder(arg: &ArgSpec) -> String {
    if arg.required {
        format!("<{}>", arg.name)
    } else {
        format!("[{}]", arg.name)
    }
}

fn format_commands(command: &CommandSpec, style: HelpStyle) -> String {
    let mut table = Table::new();

    for sub in &command.subcommands {
        table.row([style.paint_entry(sub.name), sub.summary.to_string()]);
    }

    style.section("Commands:", &table.render())
}

fn format_args(args: &[ArgSpec], style: HelpStyle) -> String {
    let mut table = Table::new();

    for arg in args {
        table.row([style.paint_entry(&format_arg_placeholder(arg)), arg.summary.to_string()]);
    }

    style.section("Arguments:", &table.render())
}

fn format_flags(flags: &[FlagSpec], style: HelpStyle) -> String {
    let mut table = Table::new();

    for flag in flags {
        table.row([style.paint_entry(&format_flag_label(flag)), flag.summary.to_string()]);
    }

    table.row([style.paint_entry("-h, --help"), "Show help.".to_string()]);

    style.section("Options:", &table.render())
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
