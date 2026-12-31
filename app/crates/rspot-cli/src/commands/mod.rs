// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! CLI subcommand implementations.
mod analyze;
mod inspect;
mod parse;
mod plan;
mod style;
mod test;
mod tokenize;

pub use analyze::AnalyzeCommand;
pub use inspect::InspectCommand;
pub use parse::ParseCommand;
pub use plan::PlanCommand;
pub use test::TestCommand;
pub use tokenize::TokenizeCommand;
