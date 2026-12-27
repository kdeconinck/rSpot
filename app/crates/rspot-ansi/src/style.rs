// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Composable ANSI text styling and raw-text fallback formatting.
use super::Color;

/// Composable ANSI style combining colors and text attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Style {
    fg: Option<Color>,
    bg: Option<Color>,
    bold: bool,
    dim: bool,
    underline: bool,
}

impl Style {
    /// Creates an empty plain style with no colors or attributes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the foreground color.
    pub fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);

        self
    }

    /// Sets the background color.
    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);

        self
    }

    /// Enables bold text.
    pub fn bold(mut self) -> Self {
        self.bold = true;

        self
    }

    /// Enables dimmed text.
    pub fn dim(mut self) -> Self {
        self.dim = true;

        self
    }

    /// Enables underlined text.
    pub fn underline(mut self) -> Self {
        self.underline = true;

        self
    }

    /// Wraps `text` in ANSI escape sequences when `enabled` is `true` and the style is non-empty.
    pub fn paint(self, text: &str, enabled: bool) -> String {
        if !enabled || self.is_plain() {
            return text.to_string();
        }

        let codes = self.sgr_codes();

        format!("\x1b[{codes}m{text}\x1b[0m")
    }

    fn is_plain(self) -> bool {
        self.fg.is_none() && self.bg.is_none() && !self.bold && !self.dim && !self.underline
    }

    fn sgr_codes(self) -> String {
        let mut codes = Vec::new();

        if self.bold {
            codes.push("1".to_string());
        }

        if self.dim {
            codes.push("2".to_string());
        }

        if self.underline {
            codes.push("4".to_string());
        }

        if let Some(color) = self.fg {
            codes.push(color.fg_code().to_string());
        }

        if let Some(color) = self.bg {
            codes.push(color.bg_code().to_string());
        }

        codes.join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::Style;
    use crate::Color;

    #[test]
    fn paint_disabled_returns_raw_text() {
        // Arrange.
        let style = Style::new().fg(Color::Red).bold();

        // Act.
        let output = style.paint("error", false);

        // Assert.
        assert_eq!(output, "error");
    }

    #[test]
    fn paint_plain_style_when_enabled_returns_raw_text() {
        // Arrange.
        let style = Style::new();

        // Act.
        let output = style.paint("plain", true);

        // Assert.
        assert_eq!(output, "plain");
    }

    #[test]
    fn paint_foreground_color_wraps_with_sgr_code() {
        // Arrange.
        let style = Style::new().fg(Color::Green);

        // Act.
        let output = style.paint("ok", true);

        // Assert.
        assert_eq!(output, "\x1b[32mok\x1b[0m");
    }

    #[test]
    fn paint_background_color_wraps_with_sgr_code() {
        // Arrange.
        let style = Style::new().bg(Color::Blue);

        // Act.
        let output = style.paint("hi", true);

        // Assert.
        assert_eq!(output, "\x1b[44mhi\x1b[0m");
    }

    #[test]
    fn paint_combined_attributes_joins_codes_with_semicolons() {
        // Arrange.
        let style = Style::new().bold().dim().underline().fg(Color::Red).bg(Color::Yellow);

        // Act.
        let output = style.paint("warn", true);

        // Assert.
        assert_eq!(output, "\x1b[1;2;4;31;43mwarn\x1b[0m");
    }
}
