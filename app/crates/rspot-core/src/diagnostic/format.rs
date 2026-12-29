// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Plain-text formatting for [`Diagnostic`] entries.

use super::Diagnostic;
use crate::SourceTable;

/// Formats `diagnostic` as `[Severity]: path@line:col - message` (or `Repository` when unlocated).
pub fn format_diagnostic(diagnostic: &Diagnostic, sources: &SourceTable) -> String {
    let Some(location) = diagnostic.location else {
        return format!("[{}]: Repository - {}", diagnostic.severity, diagnostic.message);
    };

    let file = sources.get(location.source);
    let pos = file.position(location.span.start);

    format!(
        "[{}]: {}@{}:{} - {}",
        diagnostic.severity,
        file.path(),
        pos.line,
        pos.column,
        diagnostic.message
    )
}

#[cfg(test)]
mod tests {
    use super::format_diagnostic;
    use crate::{Diagnostic, Interner, Severity, SourceTable, Span};

    fn fixture(severity: Severity, rule: &str, message: &str) -> (Diagnostic, SourceTable) {
        let mut sources = SourceTable::new();
        let source = sources.add("notes/todo.txt", "ok\n  TODO");
        let mut interner = Interner::new();
        let rule_id = interner.intern(rule);
        let diagnostic = Diagnostic {
            rule_id,
            severity,
            location: Some(crate::DiagnosticLocation {
                source,
                span: Span::new(5, 9),
            }),
            message: message.to_string(),
            why: None,
            fix: None,
        };

        (diagnostic, sources)
    }

    #[test]
    fn format_diagnostic_info_renders_expected_line() {
        // Arrange.
        let (diagnostic, sources) = fixture(Severity::Info, "NOTE_FOUND", "Check note.");

        // Act.
        let line = format_diagnostic(&diagnostic, &sources);

        // Assert.
        assert_eq!(line, "[Info]: notes/todo.txt@2:3 - Check note.");
    }

    #[test]
    fn format_diagnostic_warn_renders_expected_line() {
        // Arrange.
        let (diagnostic, sources) = fixture(Severity::Warn, "NO_TODO", "Remove TODO.");

        // Act.
        let line = format_diagnostic(&diagnostic, &sources);

        // Assert.
        assert_eq!(line, "[Warn]: notes/todo.txt@2:3 - Remove TODO.");
    }

    #[test]
    fn format_diagnostic_error_renders_expected_line() {
        // Arrange.
        let (diagnostic, sources) = fixture(Severity::Error, "BAD_TOKEN", "Forbidden token.");

        // Act.
        let line = format_diagnostic(&diagnostic, &sources);

        // Assert.
        assert_eq!(line, "[Error]: notes/todo.txt@2:3 - Forbidden token.");
    }
}
