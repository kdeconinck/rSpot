// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! In-memory browser operations and a dependency-free WebAssembly transport.
mod abi;
mod definitions;
mod engine;
mod json;
mod report;

use engine::Engine;

/// Definition files supplied by a virtual workspace, with one entry point resolving relative imports.
pub struct DefinitionProject<'a> {
    /// Relative path of the entry definition.
    pub entry: &'a str,
    /// Definition paths and their UTF-8 contents, including the entry file.
    pub files: &'a [(&'a str, &'a str)],
}

/// Executes `tokenize`, `parse`, `inspect`, `test`, or `analyze` against UTF-8 virtual files.
///
/// Returns a JSON envelope with either `ok: true, result` or `ok: false, errors`.
/// File paths use `/` separators. Debug operations require exactly one file and honor source globs.
/// Definitions are self-contained; filesystem imports are rejected with their original byte span.
pub fn execute(operation: &str, definition: &str, files: &[(&str, &str)]) -> String {
    response(Engine::compile(definition).and_then(|engine| engine.execute(operation, files)))
}

/// Executes a browser operation using an entry definition and its virtual imported files.
///
/// Imports resolve relative to their containing definitions. Errors retain the originating path and local byte span.
pub fn execute_project(operation: &str, project: &DefinitionProject<'_>, files: &[(&str, &str)]) -> String {
    response(Engine::compile_project(project).and_then(|engine| engine.execute(operation, files)))
}

fn response(result: Result<String, Vec<String>>) -> String {
    match result {
        Ok(result) => json::object([("ok", "true".into()), ("result", result)]),
        Err(errors) => json::object([("ok", "false".into()), ("errors", json::array(errors))]),
    }
}

#[cfg(test)]
mod tests {
    use super::execute;

    #[test]
    fn analyze_literal_match_returns_resolved_diagnostic() {
        // Arrange.
        let definition = r#"source txt from "*.txt" { warn A forbid "a" message "found" }"#;

        // Act.
        let response = execute("analyze", definition, &[("a.txt", "a")]);

        // Assert.
        assert_eq!(
            response,
            concat!(
                r#"{"ok":true,"result":[{"ruleId":"A","severity":"warn","path":"a.txt","#,
                r#""span":{"start":0,"end":1},"startLine":1,"startColumn":1,"endLine":1,"endColumn":2,"#,
                r#""message":"found","why":null,"fix":null}]}"#,
            )
        );
    }
}
