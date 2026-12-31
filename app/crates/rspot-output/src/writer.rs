// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Streaming indentation for terminal output.
use std::io::{self, Write};

/// Adds a fixed indentation to every nonempty line written to an output stream.
pub struct IndentedWriter<'a> {
    inner: &'a mut dyn Write,
    indent: String,
    line_start: bool,
}

impl<'a> IndentedWriter<'a> {
    /// Wraps `inner`, indenting nonempty lines by `spaces` spaces across write calls.
    pub fn new(inner: &'a mut dyn Write, spaces: usize) -> Self {
        Self {
            inner,
            indent: " ".repeat(spaces),
            line_start: true,
        }
    }
}

impl Write for IndentedWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        if self.line_start && buf[0] != b'\n' {
            self.inner.write_all(self.indent.as_bytes())?;
            self.line_start = false;
        }

        let end = buf
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(buf.len(), |index| index + 1);
        let written = self.inner.write(&buf[..end])?;

        if written > 0 {
            self.line_start = buf[written - 1] == b'\n';
        }

        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
