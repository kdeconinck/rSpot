// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Vertically aligned, ANSI-aware terminal table rendering.
mod alignment;
mod column;
mod grid;

pub use alignment::Alignment;
pub use column::Column;
pub use grid::Table;
