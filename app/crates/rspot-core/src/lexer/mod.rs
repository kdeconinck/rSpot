// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Target source lexing utilities.
mod literal;
mod multi;

pub use literal::lex_literal;
pub use multi::{lex_literals, lex_literals_with_comments};
