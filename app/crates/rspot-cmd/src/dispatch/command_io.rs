// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared stdout, stderr, and color settings passed to command handlers.
use std::io::Write;

/// Output streams and styling flag passed to a [`Command`](super::Command) handler.
pub struct CommandIo<'a> {
    /// Standard output writer.
    pub stdout: &'a mut dyn Write,

    /// Standard error writer.
    pub stderr: &'a mut dyn Write,

    /// Whether ANSI escape codes should be emitted.
    pub color: bool,
}
