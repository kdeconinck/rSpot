// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Self-contained compiled definition pairing a [`SourcePlan`] with its owning [`Interner`].
use super::{LowerError, SourcePlan, lower_source};
use crate::{
    Diagnostic, FactInstance, IgnoreRules, Interner, ParseReport, SourceAst, SourceFile, TestAst, TestResult,
    TokenStream, evaluate_source, evaluate_unique, extract_facts, lex_literals_ignoring, parse_source, run_tests,
};

/// Lowered execution plan bundled with the [`Interner`] that owns its symbols.
#[derive(Debug)]
pub struct CompiledDefinition {
    plan: SourcePlan,
    interner: Interner,
}

impl CompiledDefinition {
    /// Lowers `ast` into a self-contained [`CompiledDefinition`].
    pub fn compile(ast: &SourceAst) -> Result<Self, LowerError> {
        let mut interner = Interner::new();
        let plan = lower_source(ast, &mut interner)?;

        Ok(Self { plan, interner })
    }

    /// Returns the lowered [`SourcePlan`].
    pub fn plan(&self) -> &SourcePlan {
        &self.plan
    }

    /// Returns the [`Interner`] owning this plan's symbols.
    pub fn interner(&self) -> &Interner {
        &self.interner
    }

    /// Resolves the declared name of the source block.
    pub fn source_name(&self) -> &str {
        self.interner.resolve(self.plan.name)
    }

    /// Extracts all declared fact instances from `file`.
    pub fn extract_facts(&self, file: &SourceFile) -> Result<Vec<FactInstance>, Vec<crate::EvalError>> {
        extract_facts(&self.plan, file)
    }

    /// Evaluates all lowered rules against `file`.
    pub fn evaluate(&self, file: &SourceFile) -> Result<Vec<Diagnostic>, Vec<crate::EvalError>> {
        evaluate_source(&self.plan, file)
    }

    /// Evaluates all `unique` rules across `facts` extracted from every file in a source.
    pub fn evaluate_unique(&self, facts: &[FactInstance]) -> Result<Vec<Diagnostic>, Vec<crate::EvalError>> {
        evaluate_unique(&self.plan, facts)
    }

    /// Parses `file` into its token stream and detailed rule match trees.
    pub fn parse(&self, file: &SourceFile) -> Result<ParseReport, Vec<crate::EvalError>> {
        parse_source(&self.plan, file)
    }

    /// Tokenizes `file` using this plan's registered tokens and skip rules.
    pub fn tokenize(&self, file: &SourceFile) -> TokenStream {
        lex_literals_ignoring(
            file.text(),
            &self.plan.tokens,
            IgnoreRules {
                comments: &self.plan.comments,
                comment_exceptions: &self.plan.comment_exceptions,
                strings: &self.plan.strings,
                interpolations: &self.plan.interpolations,
            },
        )
    }

    /// Executes inline `tests` using this definition's own plan and symbol table.
    pub fn run_tests(&self, tests: &[TestAst]) -> Vec<TestResult> {
        run_tests(&self.plan, tests, &self.interner)
    }
}

#[cfg(test)]
mod tests {
    use super::CompiledDefinition;
    use crate::{SourceTable, TestOutcome, parse_definition_file};

    const SAMPLE: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  TODO
""" expect NO_TODO at 1
"#;

    #[test]
    fn compile_valid_source_resolves_source_name() {
        // Arrange.
        let parsed = parse_definition_file(SAMPLE).unwrap();

        // Act.
        let compiled = CompiledDefinition::compile(parsed.source.as_ref().unwrap()).unwrap();

        // Assert.
        assert_eq!(compiled.source_name(), "txt");
    }

    #[test]
    fn evaluate_matching_file_returns_diagnostic() {
        // Arrange.
        let parsed = parse_definition_file(SAMPLE).unwrap();
        let compiled = CompiledDefinition::compile(parsed.source.as_ref().unwrap()).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("notes.txt", "TODO");

        // Act.
        let diagnostics = compiled.evaluate(sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn run_tests_uses_owning_interner_and_passes() {
        // Arrange.
        let parsed = parse_definition_file(SAMPLE).unwrap();
        let compiled = CompiledDefinition::compile(parsed.source.as_ref().unwrap()).unwrap();

        // Act.
        let results = compiled.run_tests(&parsed.tests);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }
}
