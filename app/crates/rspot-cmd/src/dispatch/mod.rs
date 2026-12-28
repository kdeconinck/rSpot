// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Command handler trait, shared I/O context, and subcommand dispatch router.
mod command;
mod command_io;
mod router;

pub use command::Command;
pub use command_io::CommandIo;
pub use router::Router;
