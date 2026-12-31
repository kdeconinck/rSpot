// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Terminal output formatters including ANSI-aware tables, trees, and indented blocks.
mod table;
mod tree;
mod writer;

pub use table::{Alignment, Column, Table};
pub use tree::{TreeNode, render_indented};

pub use writer::IndentedWriter;
