// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Declarative command, argument, and flag specifications.
mod arg_spec;
mod command_spec;
mod flag_spec;

pub use arg_spec::ArgSpec;
pub use command_spec::CommandSpec;
pub use flag_spec::{FlagKind, FlagSpec};
