// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Terminal output formatters including ANSI-aware vertically aligned tables.
mod table;

pub use table::{Alignment, Column, Table};
