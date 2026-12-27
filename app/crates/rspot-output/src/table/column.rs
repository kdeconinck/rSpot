// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Column header and alignment specification for a [`Table`](super::Table).
use super::Alignment;

/// Header label and horizontal alignment for a single table column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// Text displayed in the header row for this column.
    pub header: String,

    /// Horizontal alignment applied to every cell in this column.
    pub alignment: Alignment,
}

impl Column {
    /// Creates a left-aligned column with the given header label.
    pub fn left(header: impl Into<String>) -> Self {
        Self {
            header: header.into(),
            alignment: Alignment::Left,
        }
    }

    /// Creates a right-aligned column with the given header label.
    pub fn right(header: impl Into<String>) -> Self {
        Self {
            header: header.into(),
            alignment: Alignment::Right,
        }
    }
}
