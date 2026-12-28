// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Zero-dependency CLI command specification, argument parser, dispatcher, and help renderer.
mod dispatch;
mod help;
mod parser;
mod spec;

pub use dispatch::{Command, CommandIo, Router};
pub use help::{format_help, format_usage};
pub use parser::{ParseError, ParsedArgs, parse_args};
pub use spec::{ArgSpec, CommandSpec, FlagKind, FlagSpec};
