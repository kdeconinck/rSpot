// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser and AST types for `.rspot` rule definition files.
mod error;
mod parse;
mod rule_ast;
mod source_ast;

pub use error::DefParseError;
pub use parse::parse_definition;
pub use rule_ast::RuleAst;
pub use source_ast::SourceAst;
