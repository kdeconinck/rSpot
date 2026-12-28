// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! CLI argument parsing, structured results, and parse errors.
mod error;
mod parse;
mod parsed_args;

pub use error::ParseError;
pub use parse::parse_args;
pub use parsed_args::ParsedArgs;
