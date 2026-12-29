// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Extracts [`FactInstance`] records from a target source file.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::forbid::{MatchState, find_inner_scope_span};
use super::{EvalError, FactInstance, MatchCtx, StartFilter, StreamCache, match_from};
use crate::{EvalCtx, FactDef, IgnoreRules, SourceFile, SourcePlan, Span, Value, lex_literals_ignoring};

/// Lexes `file` once and extracts all facts declared in `plan` in source order.
pub fn extract_facts(plan: &SourcePlan, file: &SourceFile) -> Result<Vec<FactInstance>, Vec<EvalError>> {
    if plan.facts.is_empty() {
        return Ok(Vec::new());
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    let mut cache = StreamCache::new(plan, file, ignore);

    extract_facts_with_cache(plan, file, &mut cache)
}

/// One located fact occurrence: its captures and the span it covers.
struct FactHit {
    captures: BTreeMap<String, Span>,
    int_captures: BTreeSet<String>,
    span: Span,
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
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    let mut facts = Vec::new();
    let mut errors = Vec::new();
    let shared_path: Arc<str> = Arc::from(file.path());
    let shared_dir: Arc<str> = Arc::from(file.dir());
    let shared_name: Arc<str> = Arc::from(file.name());
    let shared_ext: Arc<str> = Arc::from(file.ext());
    let file_meta = FileMetaArcs {
        path: &shared_path,
        dir: &shared_dir,
        name: &shared_name,
        ext: &shared_ext,
    };

    let env = FactBuildEnv {
        plan,
        file,
        file_meta,
        ignore,
    };

    for def in &plan.facts {
        extract_fact_def(&env, def, cache, &mut facts, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    facts.sort_by_key(|fact| fact.span.start);

    Ok(facts)
}

fn extract_fact_def(
    env: &FactBuildEnv<'_>,
    def: &FactDef,
    cache: &mut StreamCache<'_>,
    facts: &mut Vec<FactInstance>,
    errors: &mut Vec<EvalError>,
) {
    if def.per_file {
        let hit = FactHit {
            captures: BTreeMap::new(),
            int_captures: BTreeSet::new(),
            span: Span::new(0, 0),
        };

        facts.push(build_instance(env, def, hit, errors));

        return;
    }

    let stream = cache.get_for_steps(&def.steps);
    let tokens = stream.tokens();
    let start_filter = StartFilter::new(&def.steps, &env.plan.tokens, &env.plan.patterns);
    let match_ctx = MatchCtx {
        tokens,
        token_defs: &env.plan.tokens,
        patterns: &env.plan.patterns,
        ignore: env.ignore,
        source: env.file.text(),
    };

    let mut index = 0;

    while index < tokens.len() {
        let Some(state) = try_match_fact_at(match_ctx, &start_filter, &def.steps, index) else {
            index += 1;

            continue;
        };

        let outer_span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);

        for hit in fact_hits(def, &state, outer_span, env.file, env.ignore) {
            facts.push(build_instance(env, def, hit, errors));
        }

        index = state.tok_idx;
    }
}

fn try_match_fact_at(
    match_ctx: MatchCtx<'_>,
    start_filter: &StartFilter,
    steps: &[crate::RuleStep],
    index: usize,
) -> Option<MatchState> {
    if !start_filter.matches(match_ctx, match_ctx.tokens[index]) {
        return None;
    }

    let state = match_from(match_ctx, index, steps)?;
    (state.tok_idx > index).then_some(state)
}

/// Resolves the occurrences produced by one outer match: itself, or one per inner match.
fn fact_hits(
    def: &FactDef,
    outer: &MatchState,
    outer_span: Span,
    file: &SourceFile,
    ignore: IgnoreRules<'_>,
) -> Vec<FactHit> {
    let Some(inner) = &def.inner_match else {
        return vec![FactHit {
            captures: outer.captures.clone(),
            int_captures: outer.int_captures.clone(),
            span: outer_span,
        }];
    };

    let source = file.text();
    let scope = find_inner_scope_span(&outer.matched, outer_span, source);
    let inner_text = scope.slice(source);
    let stream = lex_literals_ignoring(inner_text, &inner.tokens, ignore);
    let match_ctx = MatchCtx {
        tokens: stream.tokens(),
        token_defs: &inner.tokens,
        patterns: &inner.patterns,
        ignore,
        source: inner_text,
    };

    collect_inner_fact_hits(match_ctx, &inner.steps, outer, scope.start)
}

fn collect_inner_fact_hits(
    match_ctx: MatchCtx<'_>,
    steps: &[crate::RuleStep],
    outer: &MatchState,
    offset: u32,
) -> Vec<FactHit> {
    let mut hits = Vec::new();
    let mut idx = 0;

    while idx < match_ctx.tokens.len() {
        let Some(state) = match_from(match_ctx, idx, steps).filter(|s| s.tok_idx > idx) else {
            idx += 1;

            continue;
        };

        let span = Span::new(
            match_ctx.tokens[idx].span.start,
            match_ctx.tokens[state.tok_idx - 1].span.end,
        );

        hits.push(merge_inner_fact_hit(outer, &state, shift(span, offset), offset));
        idx = state.tok_idx;
    }

    hits
}

fn merge_inner_fact_hit(outer: &MatchState, inner: &MatchState, span: Span, offset: u32) -> FactHit {
    let mut captures = outer.captures.clone();
    let mut int_captures = outer.int_captures.clone();

    for (name, cap_span) in &inner.captures {
        if inner.int_captures.contains(name) {
            int_captures.insert(name.clone());
        } else {
            int_captures.remove(name);
        }
        captures.insert(name.clone(), shift(*cap_span, offset));
    }

    FactHit {
        captures,
        int_captures,
        span,
    }
}

fn shift(span: Span, offset: u32) -> Span {
    Span::new(offset + span.start, offset + span.end)
}

#[derive(Clone, Copy)]
struct FileMetaArcs<'a> {
    path: &'a Arc<str>,
    dir: &'a Arc<str>,
    name: &'a Arc<str>,
    ext: &'a Arc<str>,
}

struct FactBuildEnv<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
    file_meta: FileMetaArcs<'a>,
    ignore: IgnoreRules<'a>,
}

fn build_instance(env: &FactBuildEnv<'_>, def: &FactDef, hit: FactHit, errors: &mut Vec<EvalError>) -> FactInstance {
    let mut fields = capture_fields(&hit, env.file.text());

    if !def.computed.is_empty() {
        evaluate_computed_fields(env, def, &hit, &mut fields, errors);
    }

    FactInstance {
        fact_name: def.name.clone(),
        source_id: env.file.id(),
        file_path: Arc::clone(env.file_meta.path),
        file_dir: Arc::clone(env.file_meta.dir),
        file_name: Arc::clone(env.file_meta.name),
        file_ext: Arc::clone(env.file_meta.ext),
        line: env.file.position(hit.span.start).line,
        end_line: env.file.end_line(hit.span),
        span: hit.span,
        fields: fields.into_iter().collect(),
    }
}

fn capture_fields(hit: &FactHit, source: &str) -> BTreeMap<String, Value> {
    let mut fields = BTreeMap::new();

    for (name, cap_span) in &hit.captures {
        let raw = cap_span.slice(source).to_string();
        let value = if hit.int_captures.contains(name) {
            Value::IntText(raw)
        } else {
            Value::Str(raw)
        };

        fields.insert(name.clone(), value);
    }

    fields
}

// Computed expressions also see the implicit `file.*` metadata, which is never stored as a field.
fn evaluate_computed_fields(
    env: &FactBuildEnv<'_>,
    def: &FactDef,
    hit: &FactHit,
    fields: &mut BTreeMap<String, Value>,
    errors: &mut Vec<EvalError>,
) {
    let mut scope = build_computed_scope(fields, env.file);

    for computed in &def.computed {
        let ctx = EvalCtx {
            captures: &hit.captures,
            values: Some(&scope),
            source: env.file.text(),
            ignore: env.ignore,
            patterns: &env.plan.patterns,
            cross_facts: None,
        };

        let value = match computed.expr.eval_with(ctx) {
            Ok(value) => value,
            Err(message) => {
                errors.push(EvalError::for_subject(
                    env.file.path().to_string(),
                    hit.span,
                    format!("{}.{}", def.name, computed.name),
                    message,
                ));

                continue;
            }
        };

        scope.insert(computed.name.clone(), value.clone());
        fields.insert(computed.name.clone(), value);
    }
}

fn build_computed_scope(fields: &BTreeMap<String, Value>, file: &SourceFile) -> BTreeMap<String, Value> {
    let mut scope = fields.clone();

    for (key, value) in [
        ("file.path", file.path()),
        ("file.dir", file.dir()),
        ("file.name", file.name()),
        ("file.ext", file.ext()),
    ] {
        scope.insert(key.to_string(), Value::Str(value.to_string()));
    }

    scope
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
                fact.get("end_line"),
                fact.get("start"),
                fact.get("end"),
                fact.get("span"),
            ),
            (
                Some(Value::Str("src/api/Users.cs".to_string())),
                Some(Value::Str("src/api".to_string())),
                Some(Value::Str("Users.cs".to_string())),
                Some(Value::Str("cs".to_string())),
                Some(Value::Int(2)),
                Some(Value::Int(2)),
                Some(Value::Int(10)),
                Some(Value::Int(15)),
                Some(Value::Str("10..15".to_string())),
            )
        );
    }

    #[test]
    fn extract_facts_multiline_fact_sets_end_line_to_closing_line() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  fact Block match "fn" braces
}
"#,
        );

        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "fn {\n  a\n}");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts[0].get("line"), facts[0].get("end_line")),
            (Some(Value::Int(1)), Some(Value::Int(3)))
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

    #[test]
    fn extract_facts_nested_match_yields_one_fact_per_inner_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source json from "**/*.json" {
  fact Override match "\"flags\"" ":" braces match (key:str ":")
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.json", "{\"flags\": {\"a\": 1, \"b\": 2}, \"other\": {\"c\": 3}}");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        let keys: Vec<_> = facts.iter().map(|fact| fact.get("key")).collect();

        assert_eq!(
            keys,
            vec![
                Some(Value::Str("\"a\"".to_string())),
                Some(Value::Str("\"b\"".to_string()))
            ]
        );
    }

    #[test]
    fn extract_facts_nested_match_keeps_outer_captures() {
        // Arrange.
        let plan = plan_for(
            r#"
source json from "**/*.json" {
  fact Override match owner:str ":" braces match (key:str ":")
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.json", "\"flags\": {\"a\": 1}");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(facts[0].get("owner"), Some(Value::Str("\"flags\"".to_string())));
    }

    #[test]
    fn extract_facts_computed_field_reads_file_dir_metadata() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  fact Call match name:ident "(" ")" {
    project = file.dir.first("/workspaces")
  }
}
"#,
        );

        let mut sources = SourceTable::new();
        let id = sources.add("app/workspaces/x", "Run()");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(facts[0].get("project"), Some(Value::Str("app".to_string())));
    }

    #[test]
    fn extract_facts_file_metadata_is_not_stored_as_field() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  fact Call match name:ident "(" ")" {
    dir = file.dir
  }
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/x.cs", "Run()");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(facts[0].field("file.dir").is_none());
    }

    #[test]
    fn extract_facts_computed_field_supports_item_and_quantifiers() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "//"
  fact Block match name:ident body:braces {
    second = item(body, ";", 1)
    count = item_count(body, ";")
    all_ok = all stmt in body by "\n" (stmt.endsWith(";"))
  }
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "ok {\n  a = 1;\n  b = 2;\n}");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts[0].get("second"), facts[0].get("count"), facts[0].get("all_ok"),),
            (
                Some(Value::Str("b = 2".to_string())),
                Some(Value::Int(2)),
                Some(Value::Bool(true)),
            )
        );
    }

    #[test]
    fn extract_facts_nested_match_supports_named_and_recursive_patterns() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  pattern param = ident generic name:ident
  fact Param match "fn" parens match (param)
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "fn (Map<string, List<int>> items, int count)");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        let names: Vec<_> = facts.iter().map(|fact| fact.get("name")).collect();
        assert_eq!(names, vec![Some(Value::Str("items".to_string()))]);
    }

    #[test]
    fn extract_facts_computed_field_counts_recursive_pattern() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  fact Call match name:ident args:parens {
    generics = count(args, generic)
  }
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "F(A<B<C<int>>> x, D<E> y)");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(facts[0].get("generics"), Some(Value::Int(2)));
    }

    #[test]
    fn extract_facts_per_file_empty_file_emits_single_fact_at_origin() {
        // Arrange.
        let plan = plan_for(
            r#"
source Readme from "**/README.md" {
  fact File per file
}
"#,
        );

        let mut sources = SourceTable::new();
        let id = sources.add("docs/README.md", "");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(facts.len(), 1);
        assert_eq!(
            (
                facts[0].fact_name.as_str(),
                facts[0].get("file.path"),
                facts[0].get("file.dir"),
                facts[0].get("file.name"),
                facts[0].get("file.ext"),
                facts[0].get("line"),
                facts[0].get("end_line"),
                facts[0].get("span"),
            ),
            (
                "File",
                Some(Value::Str("docs/README.md".to_string())),
                Some(Value::Str("docs".to_string())),
                Some(Value::Str("README.md".to_string())),
                Some(Value::Str("md".to_string())),
                Some(Value::Int(1)),
                Some(Value::Int(1)),
                Some(Value::Str("0..0".to_string())),
            )
        );
    }

    #[test]
    fn extract_facts_per_file_only_ignored_comments_emits_single_fact() {
        // Arrange.
        let plan = plan_for(
            r#"
source Code from "**/*.rs" {
  ignore comments "//"
  fact File per file
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/lib.rs", "// just a comment\n// nothing else\n");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts.len(), facts[0].line, facts[0].span),
            (1, 1, crate::Span::new(0, 0))
        );
    }

    #[test]
    fn extract_facts_per_file_computed_fields_read_file_metadata() {
        // Arrange.
        let plan = plan_for(
            r#"
source Docs from "**/*.md" {
  fact File per file {
    is_readme = file.name.lower() == "readme.md"
    top_dir = file.dir.first("/")
  }
}
"#,
        );

        let mut sources = SourceTable::new();
        let id = sources.add("pkg/sub/README.md", "");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts[0].get("is_readme"), facts[0].get("top_dir")),
            (Some(Value::Bool(true)), Some(Value::Str("pkg".to_string())))
        );
    }

    #[test]
    fn extract_facts_per_remains_usable_as_fact_and_capture_name() {
        // Arrange.
        let plan = plan_for(
            r#"
source Items from "**/*.txt" {
  fact per match "item" per:ident
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "item alpha");

        // Act.
        let facts = extract_facts(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (facts.len(), facts[0].fact_name.as_str(), facts[0].get("per")),
            (1, "per", Some(Value::Str("alpha".to_string())))
        );
    }
}
