// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Extracts [`FactInstance`] records from a target source file.
use std::collections::BTreeMap;

use super::{EvalError, FactInstance, MatchCtx, StreamCache, match_from};
use crate::{EvalCtx, IgnoreRules, SourceFile, SourcePlan, Span, Value};

/// Lexes `file` once and extracts all facts declared in `plan` in source order.
pub fn extract_facts(plan: &SourcePlan, file: &SourceFile) -> Result<Vec<FactInstance>, Vec<EvalError>> {
    if plan.facts.is_empty() {
        return Ok(Vec::new());
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let mut cache = StreamCache::new(plan, file, ignore);

    extract_facts_with_cache(plan, file, &mut cache)
}

pub(crate) fn extract_facts_with_cache(
    plan: &SourcePlan,
    file: &SourceFile,
    cache: &mut StreamCache<'_>,
) -> Result<Vec<FactInstance>, Vec<EvalError>> {
    if plan.facts.is_empty() {
        return Ok(Vec::new());
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let mut facts = Vec::new();
    let mut errors = Vec::new();

    for def in &plan.facts {
        let stream = cache.get_for_steps(&def.steps);
        let tokens = stream.tokens();
        let mut index = 0;

        while index < tokens.len() {
            let match_ctx = MatchCtx {
                tokens,
                token_defs: &plan.tokens,
                patterns: &plan.patterns,
                ignore,
                source: file.text(),
            };

            if let Some(state) = match_from(match_ctx, index, &def.steps)
                && state.tok_idx > index
            {
                let span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);
                let line = file.position(span.start).line;
                let mut fields = BTreeMap::new();

                for (name, cap_span) in &state.captures {
                    fields.insert(name.clone(), Value::Str(cap_span.slice(file.text()).to_string()));
                }

                for computed in &def.computed {
                    let ctx = EvalCtx {
                        captures: &state.captures,
                        values: Some(&fields),
                        source: file.text(),
                        ignore,
                        patterns: &plan.patterns,
                    };

                    match computed.expr.eval_with(ctx) {
                        Ok(value) => {
                            fields.insert(computed.name.clone(), value);
                        }
                        Err(message) => {
                            errors.push(EvalError::for_subject(
                                file.path().to_string(),
                                span,
                                format!("{}.{}", def.name, computed.name),
                                message,
                            ));
                        }
                    }
                }

                facts.push(FactInstance {
                    fact_name: def.name.clone(),
                    source_id: file.id(),
                    file_path: file.path().to_string(),
                    file_dir: file.dir().to_string(),
                    file_name: file.name().to_string(),
                    file_ext: file.ext().to_string(),
                    line,
                    span,
                    fields,
                });

                index = state.tok_idx;
                continue;
            }

            index += 1;
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    facts.sort_by_key(|fact| fact.span.start);

    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::extract_facts;
    use crate::{Interner, SourceTable, Value, lower_source, parse_definition};

    fn plan_for(definition: &str) -> crate::SourcePlan {
        let ast = parse_definition(definition).unwrap();
        let mut interner = Interner::new();

        lower_source(&ast, &mut interner).unwrap()
    }

    #[test]
    fn extract_facts_populates_captured_fields() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\""
  fact Endpoint match "." verb:("MapGet" | "MapPost") "(" route:str ")"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/api/Users.cs", "app.MapGet(\"/users\")");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts[0].get("verb"), facts[0].get("route")),
            (
                Some(Value::Str("MapGet".to_string())),
                Some(Value::Str("\"/users\"".to_string()))
            )
        );
    }

    #[test]
    fn extract_facts_evaluates_boolean_and_string_computed_fields() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" chain:("." ident "(" str ")")* {
    clean_route = route.unquote().lower()
    has_tag = chain contains ".tag("
    is_api = clean_route.startsWith("/api/")
  }
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "Routes.cs",
            "MapGet(\"/API/users\").tag(\"Users\"); MapPost(\"/health\")",
        );

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (
                facts[0].get("clean_route"),
                facts[0].get("has_tag"),
                facts[0].get("is_api"),
                facts[1].get("has_tag"),
                facts[1].get("is_api"),
            ),
            (
                Some(Value::Str("/api/users".to_string())),
                Some(Value::Bool(true)),
                Some(Value::Bool(true)),
                Some(Value::Bool(false)),
                Some(Value::Bool(false)),
            )
        );
    }

    #[test]
    fn extract_facts_populates_implicit_file_metadata_and_line() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  fact Call match name:ident "(" ")"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/api/Users.cs", "// header\nRun()");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();
        let fact = &facts[0];

        // Assert.
        assert_eq!(
            (
                fact.get("file.path"),
                fact.get("file.dir"),
                fact.get("file.name"),
                fact.get("file.ext"),
                fact.get("line"),
                fact.get("span"),
            ),
            (
                Some(Value::Str("src/api/Users.cs".to_string())),
                Some(Value::Str("src/api".to_string())),
                Some(Value::Str("Users.cs".to_string())),
                Some(Value::Str("cs".to_string())),
                Some(Value::Int(2)),
                Some(Value::Str("10..15".to_string())),
            )
        );
    }

    #[test]
    fn extract_facts_failed_computed_field_returns_eval_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  fact Call match name:ident "(" ")" {
    bad = name > 5
  }
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "Run()");

        // Act.
        let result = extract_facts(&plan, sources.get(id));

        // Assert.
        let errors = result.unwrap_err();

        assert!(errors.len() == 1 && errors[0].subject == "Call.bad");
    }

    #[test]
    fn extract_facts_longer_custom_token_does_not_hide_literal_fact() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  fact Foo match name:"foo"
  warn SLUG_RULE forbid slug message "slug"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "foo-bar");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(facts.len(), 1);
    }
}
