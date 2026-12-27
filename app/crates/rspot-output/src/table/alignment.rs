// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Horizontal cell alignment options for table columns.

/// Horizontal text alignment within a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Alignment {
    /// Pad trailing spaces on the right side of the cell.
    #[default]
    Left,
    /// Pad leading spaces on the left side of the cell.
    Right,
}
