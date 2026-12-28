// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared `.rspot` definition loader with `path@line:col` error formatting.

use std::fs;
use std::path::Path;

use rspot_core::{
    CompiledDefinition, DefinitionAst, Interner, JoinRule, LineMap, SourcePlan, Span, lower_join_rules, lower_source,
    parse_definition_file,
};

/// Parsed definition AST paired with its self-contained [`CompiledDefinition`].
pub struct LoadedDefinition {
    /// Full parsed definition AST including inline tests.
    pub ast: DefinitionAst,
    /// Compiled plan bundled with its owning symbol interner.
    pub compiled: CompiledDefinition,
    /// Raw `.rspot` source text retained for `line:col` error reporting.
    pub source_text: String,
}

/// Multi-source compiled plans and join rules sharing a single [`Interner`].
pub struct CompiledSuite {
    /// Lowered plans for every `source` block in declaration order.
    pub plans: Vec<SourcePlan>,
    /// Lowered top-level cross-file and cross-source join rules.
    pub joins: Vec<JoinRule>,
    /// Owning symbol interner shared across all plans and joins.
    pub interner: Interner,
}

impl LoadedDefinition {
    /// Compiles all declared `source` blocks and top-level join rules with shared symbols.
    pub fn compile_suite(&self, path: &Path) -> Result<CompiledSuite, String> {
        let mut interner = Interner::new();
        let mut plans = Vec::new();

        for source_ast in self.ast.all_sources() {
            let plan = lower_source(source_ast, &mut interner)
                .map_err(|err| format_span_error(path, &self.source_text, &err.message, err.span))?;
            plans.push(plan);
        }

        let joins = lower_join_rules(&self.ast.join_rules, &plans, &mut interner)
            .map_err(|err| format_span_error(path, &self.source_text, &err.message, err.span))?;

        Ok(CompiledSuite { plans, joins, interner })
    }
}

/// Reads, parses, and compiles a `.rspot` file, formatting errors with `line:col`.
pub fn load_definition(path: &Path) -> Result<LoadedDefinition, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;

    load_definition_text(path, &text)
}

fn load_definition_text(path: &Path, text: &str) -> Result<LoadedDefinition, String> {
    let ast = parse_definition_file(text).map_err(|err| format_span_error(path, text, &err.message, err.span))?;
    let compiled = CompiledDefinition::compile(&ast.source)
        .map_err(|err| format_span_error(path, text, &err.message, err.span))?;

    Ok(LoadedDefinition {
        ast,
        compiled,
        source_text: text.to_string(),
    })
}

fn format_span_error(path: &Path, source: &str, message: &str, span: Span) -> String {
    let pos = LineMap::new(source).position(source, span.start);

    format!("{}@{}:{} - {message}.", path.display(), pos.line, pos.column)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::load_definition_text;

    #[test]
    fn load_definition_text_parse_error_includes_line_and_column() {
        // Arrange.
        let source = "source txt from \"*.txt\" {\n  urgent R forbid \"x\" message \"m\"\n}";

        // Act.
        let err = load_definition_text(Path::new("rules.rspot"), source).err().unwrap();

        // Assert.
        assert!(err.starts_with("rules.rspot@2:3 - "));
    }

    #[test]
    fn load_definition_text_lower_error_includes_line_and_column() {
        // Arrange.
        let source = "source txt from \"*.txt\" {\n  warn R forbid \"\" message \"m\"\n}";

        // Act.
        let err = load_definition_text(Path::new("rules.rspot"), source).err().unwrap();

        // Assert.
        assert!(err.starts_with("rules.rspot@2:17 - "));
    }
}
