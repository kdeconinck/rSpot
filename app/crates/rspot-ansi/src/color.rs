// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Standard 16-color ANSI foreground and background color codes.

/// Standard ANSI terminal colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    /// Standard black.
    Black,

    /// Standard red.
    Red,

    /// Standard green.
    Green,

    /// Standard yellow.
    Yellow,

    /// Standard blue.
    Blue,

    /// Standard magenta.
    Magenta,

    /// Standard cyan.
    Cyan,

    /// Standard white.
    White,

    /// Bright black (gray).
    BrightBlack,

    /// Bright red.
    BrightRed,

    /// Bright green.
    BrightGreen,

    /// Bright yellow.
    BrightYellow,

    /// Bright blue.
    BrightBlue,

    /// Bright magenta.
    BrightMagenta,

    /// Bright cyan.
    BrightCyan,

    /// Bright white.
    BrightWhite,
}

impl Color {
    /// Returns the ANSI SGR foreground color code.
    pub fn fg_code(self) -> u8 {
        match self {
            Self::Black => 30,
            Self::Red => 31,
            Self::Green => 32,
            Self::Yellow => 33,
            Self::Blue => 34,
            Self::Magenta => 35,
            Self::Cyan => 36,
            Self::White => 37,
            Self::BrightBlack => 90,
            Self::BrightRed => 91,
            Self::BrightGreen => 92,
            Self::BrightYellow => 93,
            Self::BrightBlue => 94,
            Self::BrightMagenta => 95,
            Self::BrightCyan => 96,
            Self::BrightWhite => 97,
        }
    }

    /// Returns the ANSI SGR background color code.
    pub fn bg_code(self) -> u8 {
        self.fg_code() + 10
    }
}

#[cfg(test)]
mod tests {
    use super::Color;

    #[test]
    fn fg_code_red_returns_31() {
        // Arrange.
        let color = Color::Red;

        // Act.
        let code = color.fg_code();

        // Assert.
        assert_eq!(code, 31);
    }

    #[test]
    fn fg_code_bright_cyan_returns_96() {
        // Arrange.
        let color = Color::BrightCyan;

        // Act.
        let code = color.fg_code();

        // Assert.
        assert_eq!(code, 96);
    }

    #[test]
    fn bg_code_red_returns_41() {
        // Arrange.
        let color = Color::Red;

        // Act.
        let code = color.bg_code();

        // Assert.
        assert_eq!(code, 41);
    }
}
