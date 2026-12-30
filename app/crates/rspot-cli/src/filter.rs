// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! CLI rule, tag, and minimum-severity filtering for `rspot analyze`.
use std::collections::BTreeMap;

use rspot_core::{Diagnostic, Interner, Severity, Symbol};

use crate::definition::CompiledSuite;

/// Selector parsed from `--select` or `--ignore`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Selector {
    /// Matches either a rule identifier or a rule tag.
    RuleOrTag(String),

    /// Matches only a rule tag (`tag:<name>`).
    Tag(String),
}

impl Selector {
    fn matches(&self, rule_id: &str, tags: &[String]) -> bool {
        match self {
            Self::RuleOrTag(name) => rule_id == name || tags.iter().any(|tag| tag == name),
            Self::Tag(name) => tags.iter().any(|tag| tag == name),
        }
    }
}

/// Filter constructed from `--select`, `--ignore`, and `--severity`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleFilter {
    select: Vec<Selector>,
    ignore: Vec<Selector>,
    min_severity: Option<Severity>,
}

impl RuleFilter {
    /// Parses CLI filter options into a validated [`RuleFilter`].
    pub fn parse(select: Option<&str>, ignore: Option<&str>, severity: Option<&str>) -> Result<Self, String> {
        let select = parse_selectors(select, "--select")?;
        let ignore = parse_selectors(ignore, "--ignore")?;
        let min_severity = parse_min_severity(severity)?;

        Ok(Self {
            select,
            ignore,
            min_severity,
        })
    }

    /// Returns `true` when at least one filter constraint is configured.
    pub fn is_active(&self) -> bool {
        !self.select.is_empty() || !self.ignore.is_empty() || self.min_severity.is_some()
    }

    /// Returns `true` when `diagnostic` is permitted by this filter against `tags_by_rule`.
    pub fn allows(
        &self,
        diagnostic: &Diagnostic,
        tags_by_rule: &BTreeMap<Symbol, Vec<String>>,
        interner: &Interner,
    ) -> bool {
        if let Some(min) = self.min_severity
            && diagnostic.severity < min
        {
            return false;
        }

        let rule_id = interner.resolve(diagnostic.rule_id);
        let tags = tags_by_rule.get(&diagnostic.rule_id).map(Vec::as_slice).unwrap_or(&[]);

        if !self.select.is_empty() && !self.select.iter().any(|sel| sel.matches(rule_id, tags)) {
            return false;
        }

        !self.ignore.iter().any(|sel| sel.matches(rule_id, tags))
    }

    /// Retains only diagnostics permitted by this filter against `suite`'s rule metadata.
    pub fn filter_diagnostics(&self, diagnostics: &mut Vec<Diagnostic>, suite: &CompiledSuite) {
        if !self.is_active() || diagnostics.is_empty() {
            return;
        }

        let tags_by_rule = collect_rule_tags(suite);

        diagnostics.retain(|diagnostic| self.allows(diagnostic, &tags_by_rule, &suite.interner));
    }
}

fn parse_selectors(value: Option<&str>, flag: &str) -> Result<Vec<Selector>, String> {
    let Some(raw) = value else {
        return Ok(Vec::new());
    };

    raw.split(',').map(|part| parse_single_selector(part, flag)).collect()
}

fn parse_single_selector(part: &str, flag: &str) -> Result<Selector, String> {
    let trimmed = part.trim();

    if trimmed.is_empty() {
        return Err(format!("Empty selector in '{flag}'."));
    }

    let Some(tag) = trimmed.strip_prefix("tag:") else {
        return Ok(Selector::RuleOrTag(trimmed.to_string()));
    };

    let tag = tag.trim();

    if tag.is_empty() {
        return Err(format!("Empty tag selector in '{flag}'."));
    }

    Ok(Selector::Tag(tag.to_string()))
}

fn parse_min_severity(value: Option<&str>) -> Result<Option<Severity>, String> {
    let Some(raw) = value else {
        return Ok(None);
    };

    match raw.trim().to_ascii_lowercase().as_str() {
        "info" => Ok(Some(Severity::Info)),
        "warn" | "warning" => Ok(Some(Severity::Warn)),
        "error" => Ok(Some(Severity::Error)),
        other => Err(format!(
            "Invalid value for '--severity': '{other}'. Expected 'info', 'warn', or 'error'."
        )),
    }
}

pub(crate) fn collect_rule_tags(suite: &CompiledSuite) -> BTreeMap<Symbol, Vec<String>> {
    let mut map: BTreeMap<Symbol, Vec<String>> = BTreeMap::new();

    for plan in &suite.plans {
        plan.rules
            .iter()
            .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

        plan.fact_rules
            .iter()
            .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

        plan.unique_rules
            .iter()
            .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));
    }

    suite
        .joins
        .iter()
        .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

    suite
        .groups
        .iter()
        .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

    suite
        .queries
        .iter()
        .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

    suite
        .require_any
        .iter()
        .for_each(|r| record_rule_tags(&mut map, r.id, &r.tags));

    map
}

fn record_rule_tags(map: &mut BTreeMap<Symbol, Vec<String>>, id: Symbol, tags: &[String]) {
    if tags.is_empty() {
        return;
    }

    let entry = map.entry(id).or_default();

    for tag in tags {
        if !entry.contains(tag) {
            entry.push(tag.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use rspot_core::{
        Diagnostic, Interner, Severity, SourceTable, Span, lower_cross_fact_plan, lower_derived_rules,
        lower_group_rules_with_derived, lower_join_rules_with_derived, lower_query_rules, lower_source,
        parse_definition_file,
    };

    use super::RuleFilter;
    use crate::definition::CompiledSuite;

    fn compile(def: &str) -> CompiledSuite {
        let ast = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = ast
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        let derives = lower_derived_rules(&ast.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let joins = lower_join_rules_with_derived(&ast.join_rules, &plans, &derives, &mut interner).unwrap();
        let groups = lower_group_rules_with_derived(&ast.group_rules, &plans, &derives, &mut interner).unwrap();
        let queries = lower_query_rules(&ast.query_rules, &plans, &derives, &mut interner).unwrap();
        let require_any =
            rspot_core::lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).unwrap();

        CompiledSuite {
            defines: Vec::new(),
            file_sets: Vec::new(),
            patterns: Vec::new(),
            expansions: Vec::new(),
            plans,
            derives,
            cross_plan,
            joins,
            groups,
            queries,
            require_any,
            interner,
        }
    }

    fn diag(suite: &CompiledSuite, rule: &str, severity: Severity) -> Diagnostic {
        let mut sources = SourceTable::new();
        let source = sources.add("a.txt", "x");
        let rule_id = suite
            .plans
            .iter()
            .flat_map(|p| p.rules.iter())
            .find(|r| suite.interner.resolve(r.id) == rule)
            .unwrap()
            .id;

        Diagnostic {
            rule_id,
            severity,
            location: Some(rspot_core::DiagnosticLocation {
                source,
                span: Span::new(0, 1),
            }),
            message: "m".to_string(),
            why: None,
            fix: None,
        }
    }

    #[test]
    fn parse_rejects_empty_selector() {
        // Arrange.
        let select = Some("security, ");

        // Act.
        let err = RuleFilter::parse(select, None, None).unwrap_err();

        // Assert.
        assert_eq!(err, "Empty selector in '--select'.");
    }

    #[test]
    fn parse_rejects_invalid_severity() {
        // Arrange.
        let severity = Some("fatal");

        // Act.
        let err = RuleFilter::parse(None, None, severity).unwrap_err();

        // Assert.
        assert_eq!(
            err,
            "Invalid value for '--severity': 'fatal'. Expected 'info', 'warn', or 'error'."
        );
    }

    #[test]
    fn filter_diagnostics_select_by_tag_keeps_tagged_rules() {
        // Arrange.
        let suite = compile(
            r#"
source txt from "*.txt" {
  error SEC_RULE forbid "a" message "m" tags "security"
  warn STYLE_RULE forbid "b" message "m" tags "style"
}
"#,
        );

        let filter = RuleFilter::parse(Some("security"), None, None).unwrap();
        let mut diagnostics = vec![
            diag(&suite, "SEC_RULE", Severity::Error),
            diag(&suite, "STYLE_RULE", Severity::Warn),
        ];

        // Act.
        filter.filter_diagnostics(&mut diagnostics, &suite);

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(suite.interner.resolve(diagnostics[0].rule_id), "SEC_RULE");
    }

    #[test]
    fn filter_diagnostics_ignore_overrides_select() {
        // Arrange.
        let suite = compile(
            r#"
source txt from "*.txt" {
  error A forbid "a" message "m" tags "security"
  error B forbid "b" message "m" tags "security"
}
"#,
        );

        let filter = RuleFilter::parse(Some("tag:security"), Some("B"), None).unwrap();
        let mut diagnostics = vec![diag(&suite, "A", Severity::Error), diag(&suite, "B", Severity::Error)];

        // Act.
        filter.filter_diagnostics(&mut diagnostics, &suite);

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(suite.interner.resolve(diagnostics[0].rule_id), "A");
    }

    #[test]
    fn filter_diagnostics_severity_keeps_at_or_above_threshold() {
        // Arrange.
        let suite = compile(
            r#"
source txt from "*.txt" {
  info I forbid "i" message "m"
  warn W forbid "w" message "m"
  error E forbid "e" message "m"
}
"#,
        );

        let filter = RuleFilter::parse(None, None, Some("warning")).unwrap();
        let mut diagnostics = vec![
            diag(&suite, "I", Severity::Info),
            diag(&suite, "W", Severity::Warn),
            diag(&suite, "E", Severity::Error),
        ];

        // Act.
        filter.filter_diagnostics(&mut diagnostics, &suite);

        // Assert.
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(suite.interner.resolve(diagnostics[0].rule_id), "W");
        assert_eq!(suite.interner.resolve(diagnostics[1].rule_id), "E");
    }

    #[test]
    fn filter_diagnostics_tag_prefix_does_not_match_rule_id() {
        // Arrange.
        let suite = compile(
            r#"
source txt from "*.txt" {
  error security forbid "a" message "m"
}
"#,
        );

        let filter = RuleFilter::parse(Some("tag:security"), None, None).unwrap();
        let mut diagnostics = vec![diag(&suite, "security", Severity::Error)];

        // Act.
        filter.filter_diagnostics(&mut diagnostics, &suite);

        // Assert.
        assert!(diagnostics.is_empty());
    }
}
