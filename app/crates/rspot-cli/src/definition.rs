// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared `.rspot` definition loader with `path@line:col` error formatting.

use std::fs;
use std::path::Path;

use rspot_core::{
    DefinitionAst, Interner, JoinRule, LineMap, SourcePlan, Span, lower_join_rules, lower_source, parse_definition_file,
};

/// Parsed definition AST paired with its compiled multi-source [`CompiledSuite`].
pub struct LoadedDefinition {
    /// Original definition text used to invalidate cached analysis results.
    pub text: String,
    /// Full parsed definition AST including inline tests.
    pub ast: DefinitionAst,
    /// Compiled plans for every `source` block and top-level join rule.
    pub suite: CompiledSuite,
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

impl CompiledSuite {
    /// Returns the compiled plans matching `path`, falling back to filename matching
    /// and then the sole plan when only one source block is declared.
    pub fn matching_plans(&self, path: &str) -> Vec<&SourcePlan> {
        let matched: Vec<&SourcePlan> = self.plans.iter().filter(|plan| plan.matches_path(path)).collect();

        if !matched.is_empty() {
            return matched;
        }

        if let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) {
            let by_name: Vec<&SourcePlan> = self.plans.iter().filter(|plan| plan.matches_path(name)).collect();

            if !by_name.is_empty() {
                return by_name;
            }
        }

        if self.plans.len() == 1 {
            return vec![&self.plans[0]];
        }

        Vec::new()
    }
}

/// Reads, parses, and compiles a `.rspot` file, formatting errors with `line:col`.
pub fn load_definition(path: &Path) -> Result<LoadedDefinition, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;

    load_definition_text(path, &text)
}

fn load_definition_text(path: &Path, text: &str) -> Result<LoadedDefinition, String> {
    let ast = parse_definition_file(text).map_err(|err| format_span_error(path, text, &err.message, err.span))?;
    let mut interner = Interner::new();
    let mut plans = Vec::new();

    for source_ast in ast.all_sources() {
        let plan = lower_source(source_ast, &mut interner)
            .map_err(|err| format_span_error(path, text, &err.message, err.span))?;
        plans.push(plan);
    }

    let joins = lower_join_rules(&ast.join_rules, &plans, &mut interner)
        .map_err(|err| format_span_error(path, text, &err.message, err.span))?;

    Ok(LoadedDefinition {
        text: text.to_string(),
        ast,
        suite: CompiledSuite { plans, joins, interner },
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
