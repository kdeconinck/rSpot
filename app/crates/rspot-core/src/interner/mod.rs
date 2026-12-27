// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! String interning table and compact symbol handles.
mod symbol;
mod table;

pub use symbol::Symbol;
pub use table::Interner;
