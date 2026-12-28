// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lexer for `.rspot` rule definition files.
mod error;
mod scan;
mod token;
mod token_kind;

pub use error::DefLexError;
pub use scan::lex_definition;
pub use token::DefToken;
pub use token_kind::DefTokenKind;
