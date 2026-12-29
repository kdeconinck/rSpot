// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered single-edit `fix` specification attached to a [`ForbidRule`](super::ForbidRule).
use super::MessageTemplate;

/// Operation performed by a lowered [`FixSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixAction {
    /// Replaces the target span with the rendered template.
    Replace(MessageTemplate),

    /// Inserts the rendered template immediately before the target span.
    Before(MessageTemplate),

    /// Inserts the rendered template immediately after the target span.
    After(MessageTemplate),

    /// Deletes the target span.
    Delete,
}

/// Validated single-edit autofix specification on a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixSpec {
    /// Optional capture name targeted by this fix; the diagnostic span when `None`.
    pub target: Option<String>,

    /// Edit action applied to the target span.
    pub action: FixAction,
}

impl FixSpec {
    /// Formats this fix as a single-line human-readable description for inspection commands.
    pub fn display_text(&self) -> String {
        match (&self.target, &self.action) {
            (None, FixAction::Replace(template)) => format!("\"{}\"", escape_display(&template.display_text())),
            (Some(target), FixAction::Replace(template)) => {
                format!("{target} with \"{}\"", escape_display(&template.display_text()))
            }
            (None, FixAction::Before(template)) => format!("before \"{}\"", escape_display(&template.display_text())),
            (Some(target), FixAction::Before(template)) => {
                format!("before {target} \"{}\"", escape_display(&template.display_text()))
            }
            (None, FixAction::After(template)) => format!("after \"{}\"", escape_display(&template.display_text())),
            (Some(target), FixAction::After(template)) => {
                format!("after {target} \"{}\"", escape_display(&template.display_text()))
            }
            (None, FixAction::Delete) => "delete".to_string(),
            (Some(target), FixAction::Delete) => format!("delete {target}"),
        }
    }
}

fn escape_display(text: &str) -> String {
    let mut output = String::with_capacity(text.len());

    for ch in text.chars() {
        match ch {
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            other => output.push(other),
        }
    }

    output
}
