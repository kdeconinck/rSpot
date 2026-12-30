// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Validation and per-source expansion of top-level shared `pattern` declarations.
use std::collections::{BTreeMap, BTreeSet};

use super::{ErrorOrigin, LocatedLowerError, LowerError};
use crate::{ExprAst, PatternDeclAst, PatternItemAst, SourceAst};

/// Global table of validated top-level `pattern` declarations shared across `source` blocks and imports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatternEnv {
    decls: Vec<PatternDeclAst>,
    index: BTreeMap<String, usize>,
}

impl PatternEnv {
    /// Returns an empty shared pattern environment.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Returns `true` when no top-level `pattern` declarations are registered.
    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }

    /// Returns all validated top-level pattern declarations in declaration order.
    pub fn decls(&self) -> &[PatternDeclAst] {
        &self.decls
    }

    /// Looks up a validated top-level pattern declaration by name.
    pub fn get(&self, name: &str) -> Option<&PatternDeclAst> {
        self.index.get(name).map(|&idx| &self.decls[idx])
    }

    /// Validates all top-level `pattern` declarations globally (order-independent).
    ///
    /// Rejects duplicate names and references to unknown patterns (only literals, built-in token classes,
    /// and other top-level patterns are allowed in shared patterns).
    pub fn compile(decls: &[PatternDeclAst]) -> Result<Self, LocatedLowerError> {
        let mut index = BTreeMap::new();

        for (idx, decl) in decls.iter().enumerate() {
            if index.contains_key(&decl.name) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Pattern(idx),
                    LowerError::new(format!("duplicate pattern '{}'", decl.name), decl.name_span),
                ));
            }

            index.insert(decl.name.clone(), idx);
        }

        for (idx, decl) in decls.iter().enumerate() {
            if let Some((name, span)) = find_unknown_ref(&decl.body, &index) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Pattern(idx),
                    LowerError::new(format!("unknown pattern '{name}'"), span),
                ));
            }
        }

        Ok(Self {
            decls: decls.to_vec(),
            index,
        })
    }

    /// Returns a copy of `source` with all transitively referenced top-level patterns appended to `pattern_decls`.
    ///
    /// Local `pattern` and `token` declarations in `source` take precedence over top-level patterns of the same name.
    /// Unreferenced top-level patterns are omitted so unrelated sources do not inherit extra isolated tokens.
    pub fn expand_source(&self, source: &SourceAst) -> SourceAst {
        if self.decls.is_empty() {
            return source.clone();
        }

        let mut shadowed: BTreeSet<&str> = source.pattern_decls.iter().map(|decl| decl.name.as_str()).collect();

        for token in &source.token_decls {
            shadowed.insert(token.name.as_str());
        }

        let mut refs = BTreeSet::new();

        collect_source_pattern_refs(source, &mut refs);

        let mut visited = BTreeSet::new();
        let mut appended = Vec::new();

        for name in refs {
            self.collect_transitive(name, &shadowed, &mut visited, &mut appended);
        }

        if appended.is_empty() {
            return source.clone();
        }

        let mut expanded = source.clone();

        expanded.pattern_decls.extend(appended);

        expanded
    }

    fn collect_transitive<'a>(
        &'a self,
        name: &'a str,
        shadowed: &BTreeSet<&str>,
        visited: &mut BTreeSet<&'a str>,
        out: &mut Vec<PatternDeclAst>,
    ) {
        if shadowed.contains(name) || !visited.insert(name) {
            return;
        }

        let Some(&idx) = self.index.get(name) else {
            return;
        };

        let decl = &self.decls[idx];

        out.push(decl.clone());

        let mut nested = BTreeSet::new();

        collect_item_refs(&decl.body, &mut nested);

        for target in nested {
            if let Some(canonical) = self.index.get_key_value(target).map(|(k, _)| k.as_str()) {
                self.collect_transitive(canonical, shadowed, visited, out);
            }
        }
    }
}

fn find_unknown_ref(item: &PatternItemAst, index: &BTreeMap<String, usize>) -> Option<(String, crate::Span)> {
    match item {
        PatternItemAst::Named { name, span } => (!index.contains_key(name)).then(|| (name.clone(), *span)),
        PatternItemAst::Seq(items) | PatternItemAst::Alt(items) => {
            items.iter().find_map(|child| find_unknown_ref(child, index))
        }
        PatternItemAst::Optional(inner)
        | PatternItemAst::ZeroOrMore(inner)
        | PatternItemAst::OneOrMore(inner)
        | PatternItemAst::Capture { inner, .. }
        | PatternItemAst::Lookahead { inner, .. }
        | PatternItemAst::Lookbehind { inner, .. } => find_unknown_ref(inner, index),
        PatternItemAst::Literal(_) | PatternItemAst::Builtin { .. } | PatternItemAst::Ellipsis { .. } => None,
    }
}

fn collect_source_pattern_refs<'a>(source: &'a SourceAst, out: &mut BTreeSet<&'a str>) {
    for decl in &source.pattern_decls {
        collect_item_refs(&decl.body, out);
    }

    for fact in &source.fact_decls {
        collect_slice_refs(&fact.pattern, out);

        if let Some(inner) = &fact.inner_match {
            collect_slice_refs(inner, out);
        }

        for field in &fact.computed {
            collect_expr_refs(&field.expr, out);
        }
    }

    for rule in &source.rules {
        collect_slice_refs(&rule.pattern, out);

        if let Some(inner) = &rule.inner_match {
            collect_slice_refs(inner, out);
        }

        if let Some(filter) = &rule.filter {
            collect_expr_refs(filter, out);
        }
    }

    for rule in &source.fact_rules {
        if let Some(filter) = &rule.filter {
            collect_expr_refs(filter, out);
        }
    }
}

fn collect_slice_refs<'a>(items: &'a [PatternItemAst], out: &mut BTreeSet<&'a str>) {
    for item in items {
        collect_item_refs(item, out);
    }
}

fn collect_item_refs<'a>(item: &'a PatternItemAst, out: &mut BTreeSet<&'a str>) {
    match item {
        PatternItemAst::Named { name, .. } => {
            out.insert(name.as_str());
        }
        PatternItemAst::Seq(items) | PatternItemAst::Alt(items) => collect_slice_refs(items, out),
        PatternItemAst::Optional(inner)
        | PatternItemAst::ZeroOrMore(inner)
        | PatternItemAst::OneOrMore(inner)
        | PatternItemAst::Capture { inner, .. }
        | PatternItemAst::Lookahead { inner, .. }
        | PatternItemAst::Lookbehind { inner, .. } => collect_item_refs(inner, out),
        PatternItemAst::Literal(_) | PatternItemAst::Builtin { .. } | PatternItemAst::Ellipsis { .. } => {}
    }
}

fn collect_expr_refs<'a>(expr: &'a ExprAst, out: &mut BTreeSet<&'a str>) {
    match expr {
        ExprAst::Contains { pattern, .. } | ExprAst::Count { pattern, .. } => collect_slice_refs(pattern, out),
        ExprAst::Not(inner) => collect_expr_refs(inner, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_expr_refs(left, out);
            collect_expr_refs(right, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_expr_refs(value, out);

            for item in items {
                collect_expr_refs(item, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_expr_refs(receiver, out);

            for arg in args {
                collect_expr_refs(arg, out);
            }
        }
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                collect_expr_refs(arg, out);
            }
        }
        ExprAst::Quantify { predicate, .. } => collect_expr_refs(predicate, out),
        ExprAst::QuantifyPattern { pattern, predicate, .. } => {
            collect_slice_refs(pattern, out);
            collect_expr_refs(predicate, out);
        }
        ExprAst::Item { index, .. } => collect_expr_refs(index, out),
        ExprAst::Resolve { text, .. } => collect_expr_refs(text, out),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::PatternEnv;
    use crate::{ErrorOrigin, Span, parse_definition_file};

    #[test]
    fn compile_duplicate_pattern_reports_second_name_span() {
        // Arrange.
        let source = "pattern qual = ident\npattern qual = int\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = PatternEnv::compile(&parsed.patterns).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::Pattern(1));
        assert_eq!(err.error.message, "duplicate pattern 'qual'");
        assert_eq!(err.error.span, Span::new(29, 33));
    }

    #[test]
    fn compile_unknown_pattern_reference_reports_exact_span() {
        // Arrange.
        let source = "pattern outer = missing\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = PatternEnv::compile(&parsed.patterns).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::Pattern(0));
        assert_eq!(err.error.message, "unknown pattern 'missing'");
        assert_eq!(err.error.span.slice(source), "missing");
    }

    #[test]
    fn compile_accepts_order_independent_and_recursive_patterns() {
        // Arrange.
        let source = r#"
pattern call = qual parens
pattern qual = ident ("." ident)*
pattern generic = "<" (ident | generic)* ">"
"#;
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let env = PatternEnv::compile(&parsed.patterns).unwrap();

        // Assert.
        assert_eq!(env.decls().len(), 3);
    }

    #[test]
    fn expand_source_appends_only_transitively_referenced_patterns() {
        // Arrange.
        let source = r#"
pattern qual = ident ("." ident)*
pattern call = qual parens
pattern unused = newline str
source Code from "*.cs" {
  warn R forbid call message "m"
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = PatternEnv::compile(&parsed.patterns).unwrap();

        // Act.
        let expanded = env.expand_source(parsed.source.as_ref().unwrap());
        let names: Vec<&str> = expanded.pattern_decls.iter().map(|d| d.name.as_str()).collect();

        // Assert.
        assert_eq!(names, vec!["call", "qual"]);
    }

    #[test]
    fn expand_source_keeps_local_pattern_precedence() {
        // Arrange.
        let source = r#"
pattern qual = str
source Code from "*.cs" {
  pattern qual = ident
  warn R forbid qual message "m"
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = PatternEnv::compile(&parsed.patterns).unwrap();

        // Act.
        let expanded = env.expand_source(parsed.source.as_ref().unwrap());

        // Assert.
        assert_eq!(expanded.pattern_decls.len(), 1);
    }
}
