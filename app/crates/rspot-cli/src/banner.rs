// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Startup banner rendering for the `rspot` CLI.

use rspot_ansi::{Color, Style};
use rspot_output::Table;

const ASCII_ART: &str = concat!(
    " ___            _\n",
    "/ __|_ __  ___ | |_\n",
    "\\__ \\ '_ \\/ _ \\|  _|\n",
    "|___/ .__/\\___/ \\__|\n",
    "    |_|",
);

const AUTHOR: &str = "Kevin De Coninck <kevin.dconinck@gmail.com>";
const REPOSITORY: &str = "https://github.com/kdeconinck/rSpot";
const TAGLINE: &str = "Any language. Your rules.";

/// Renders the startup banner with optional ANSI styling.
pub fn format_banner(version: &str, color: bool) -> String {
    let art = Style::new().bold().fg(Color::Cyan).paint(ASCII_ART, color);
    let label_style = Style::new().fg(Color::BrightBlack);
    let link_style = Style::new().fg(Color::BrightCyan);
    let tagline = Style::new().bold().paint(TAGLINE, color);

    let mut meta = Table::new().column_gap(1);

    if color {
        let rail = label_style.paint("│", true);

        meta.row([format!("  {rail}"), label_style.paint("Version:   ", true), version.to_string()]);
        meta.row([format!("  {rail}"), label_style.paint("Author:    ", true), AUTHOR.to_string()]);
        meta.row([
            format!("  {rail}"),
            label_style.paint("Repository:", true),
            link_style.paint(REPOSITORY, true),
        ]);
    } else {
        meta.row([label_style.paint("    Version:   ", false), version.to_string()]);
        meta.row([label_style.paint("    Author:    ", false), AUTHOR.to_string()]);
        meta.row([
            label_style.paint("    Repository:", false),
            link_style.paint(REPOSITORY, false),
        ]);
    }

    format!("{art}\n\n{}\n\n{tagline}", meta.render())
}

#[cfg(test)]
mod tests {
    use super::format_banner;

    #[test]
    fn format_banner_without_color_contains_ascii_art() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, false);

        // Assert.
        assert!(output.contains("/ __|_ __  ___ | |_"));
    }

    #[test]
    fn format_banner_without_color_includes_version() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, false);

        // Assert.
        assert!(output.contains("Version:    0.1.0"));
    }

    #[test]
    fn format_banner_without_color_includes_repository() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, false);

        // Assert.
        assert!(output.contains("https://github.com/kdeconinck/rSpot"));
    }

    #[test]
    fn format_banner_without_color_includes_tagline() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, false);

        // Assert.
        assert!(output.ends_with("Any language. Your rules."));
    }

    #[test]
    fn format_banner_without_color_emits_no_ansi_codes() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, false);

        // Assert.
        assert!(!output.contains("\x1b["));
    }

    #[test]
    fn format_banner_with_color_emits_ansi_codes() {
        // Arrange.
        let version = "0.1.0";

        // Act.
        let output = format_banner(version, true);

        // Assert.
        assert!(output.contains("\x1b["));
    }
}
