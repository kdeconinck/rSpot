// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared `.rspot` definition loader with `path@line:col` error formatting.
use std::fs;
use std::path::Path;

use rspot_core::{DefinitionAst, Interner, LineMap, SourcePlan, Span, lower_source, parse_definition_file};

/// Parsed definition AST paired with its lowered execution plan.
pub struct LoadedDefinition {
    /// Full parsed definition AST including inline tests.
    pub ast: DefinitionAst,

    /// Lowered execution plan for the definition's source block.
    pub plan: SourcePlan,
}

/// Reads, parses, and lowers a `.rspot` file, formatting syntax/lowering errors with `line:col`.
pub fn load_definition(path: &Path, interner: &mut Interner) -> Result<LoadedDefinition, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;

    load_definition_text(path, &text, interner)
}

fn load_definition_text(path: &Path, text: &str, interner: &mut Interner) -> Result<LoadedDefinition, String> {
    let ast = parse_definition_file(text).map_err(|err| format_span_error(path, text, &err.message, err.span))?;
    let plan =
        lower_source(&ast.source, interner).map_err(|err| format_span_error(path, text, &err.message, err.span))?;

    Ok(LoadedDefinition { ast, plan })
}

fn format_span_error(path: &Path, source: &str, message: &str, span: Span) -> String {
    let pos = LineMap::new(source).position(source, span.start);

    format!("{}@{}:{} - {message}.", path.display(), pos.line, pos.column)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::load_definition_text;
    use rspot_core::Interner;

    #[test]
    fn load_definition_text_parse_error_includes_line_and_column() {
        // Arrange.
        let source = "source txt from \"*.txt\" {\n  urgent R forbid \"x\" message \"m\"\n}";
        let mut interner = Interner::new();

        // Act.
        let err = load_definition_text(Path::new("rules.rspot"), source, &mut interner)
            .err()
            .unwrap();

        // Assert.
        assert!(err.starts_with("rules.rspot@2:3 - "));
    }

    #[test]
    fn load_definition_text_lower_error_includes_line_and_column() {
        // Arrange.
        let source = "source txt from \"*.txt\" {\n  warn R forbid \"\" message \"m\"\n}";
        let mut interner = Interner::new();

        // Act.
        let err = load_definition_text(Path::new("rules.rspot"), source, &mut interner)
            .err()
            .unwrap();

        // Assert.
        assert!(err.starts_with("rules.rspot@2:17 - "));
    }
}
