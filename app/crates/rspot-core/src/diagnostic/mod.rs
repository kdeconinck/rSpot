// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Diagnostic data types, severity levels, and plain-text formatting.
mod entry;
mod format;
mod severity;

pub use entry::{Diagnostic, DiagnosticLocation, TextEdit};
pub use format::format_diagnostic;
pub use severity::Severity;
