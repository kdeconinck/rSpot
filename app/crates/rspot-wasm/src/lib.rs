// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! In-memory browser operations and a dependency-free WebAssembly transport.
mod abi;
mod engine;
mod json;
mod report;

use engine::Engine;

/// Executes `tokenize`, `parse`, `inspect`, `test`, or `analyze` against UTF-8 virtual files.
///
/// Returns a JSON envelope with either `ok: true, result` or `ok: false, errors`.
/// File paths use `/` separators. Debug operations require exactly one file and honor source globs.
/// Definitions are self-contained; filesystem imports are rejected with their original byte span.
pub fn execute(operation: &str, definition: &str, files: &[(&str, &str)]) -> String {
    match Engine::compile(definition).and_then(|engine| engine.execute(operation, files)) {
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
                r#""message":"found","why":null}]}"#,
            )
        );
    }
}
