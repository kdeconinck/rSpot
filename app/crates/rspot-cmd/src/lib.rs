// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Zero-dependency CLI command specification and argument parser.
mod parser;
mod spec;

pub use parser::{ParseError, ParsedArgs, parse_args};
pub use spec::{ArgSpec, CommandSpec, FlagKind, FlagSpec};
