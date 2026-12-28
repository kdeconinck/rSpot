// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared stdout, stderr, and color settings passed to command handlers.
use std::io::Write;

use rspot_ansi::{Color, Style};

/// Output streams and styling flag passed to a [`Command`](super::Command) handler.
pub struct CommandIo<'a> {
    /// Standard output writer.
    pub stdout: &'a mut dyn Write,

    /// Standard error writer.
    pub stderr: &'a mut dyn Write,

    /// Whether ANSI escape codes should be emitted.
    pub color: bool,
}

impl CommandIo<'_> {
    /// Writes a formatted `[Error]: <message>` line to stderr, coloring `[Error]` red when enabled.
    pub fn write_error(&mut self, message: &str) {
        let badge = Style::new().bold().fg(Color::Red).paint("[Error]", self.color);
        let _ = writeln!(self.stderr, "{badge}: {message}");
    }
}
