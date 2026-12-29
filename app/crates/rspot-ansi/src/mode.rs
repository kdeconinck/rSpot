// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Terminal ANSI output mode and TTY/`NO_COLOR` detection.
use std::io::IsTerminal;

/// Controls whether ANSI escape codes are emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AnsiMode {
    /// Emit ANSI codes only when stdout is a TTY and `NO_COLOR` is unset or empty.
    #[default]
    Auto,

    /// Always emit ANSI codes.
    Always,

    /// Never emit ANSI codes.
    Never,
}

impl AnsiMode {
    /// Evaluates whether ANSI codes are enabled for the current process stdout.
    pub fn is_enabled(self) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Auto => {
                let is_tty = std::io::stdout().is_terminal();
                let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());

                self.resolve(is_tty, no_color)
            }
        }
    }

    /// Evaluates whether ANSI codes should be emitted given explicit terminal flags.
    pub fn resolve(self, is_tty: bool, no_color: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Auto => is_tty && !no_color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AnsiMode;

    #[test]
    fn is_enabled_always_returns_true() {
        // Arrange.
        let mode = AnsiMode::Always;

        // Act.
        let enabled = mode.is_enabled();

        // Assert.
        assert!(enabled);
    }

    #[test]
    fn is_enabled_never_returns_false() {
        // Arrange.
        let mode = AnsiMode::Never;

        // Act.
        let enabled = mode.is_enabled();

        // Assert.
        assert!(!enabled);
    }

    #[test]
    fn resolve_always_returns_true_without_tty() {
        // Arrange.
        let mode = AnsiMode::Always;

        // Act.
        let enabled = mode.resolve(false, true);

        // Assert.
        assert!(enabled);
    }

    #[test]
    fn resolve_never_returns_false_with_tty() {
        // Arrange.
        let mode = AnsiMode::Never;

        // Act.
        let enabled = mode.resolve(true, false);

        // Assert.
        assert!(!enabled);
    }

    #[test]
    fn resolve_auto_with_tty_and_no_color_unset_returns_true() {
        // Arrange.
        let mode = AnsiMode::Auto;

        // Act.
        let enabled = mode.resolve(true, false);

        // Assert.
        assert!(enabled);
    }

    #[test]
    fn resolve_auto_without_tty_returns_false() {
        // Arrange.
        let mode = AnsiMode::Auto;

        // Act.
        let enabled = mode.resolve(false, false);

        // Assert.
        assert!(!enabled);
    }

    #[test]
    fn resolve_auto_with_no_color_set_returns_false() {
        // Arrange.
        let mode = AnsiMode::Auto;

        // Act.
        let enabled = mode.resolve(true, true);

        // Assert.
        assert!(!enabled);
    }
}
