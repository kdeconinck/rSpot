// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON serialization for extracted facts and unique, group, and join inspection traces.
use std::collections::BTreeMap;

use rspot_core::{FactInstance, GroupTrace, Interner, JoinKind, JoinRule, JoinTrace, UniqueBucket};

use super::{format_exemption, opt_string, relation_label};
use crate::json::{array, map, object, span, string, value};

pub(crate) struct InspectAllReport<'a> {
    pub facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    pub unique: &'a [UniqueBucket],
    pub groups: &'a [GroupTrace],
    pub joins: &'a [JoinTrace],
    pub join_rules: &'a [JoinRule],
    pub interner: &'a Interner,
}

pub(crate) fn inspect_all(report: &InspectAllReport<'_>) -> String {
    object([
        ("facts", inspect_facts(report.facts_by_source)),
        ("unique", inspect_unique(report.unique, report.interner)),
        ("groups", inspect_groups(report.groups, report.interner)),
        ("joins", inspect_joins(report.joins, report.join_rules, report.interner)),
    ])
}

fn inspect_facts(facts_by_source: &BTreeMap<String, Vec<FactInstance>>) -> String {
    array(
        facts_by_source
            .iter()
            .map(|(name, items)| object([("source", string(name)), ("data", array(items.iter().map(fact)))])),
    )
}

fn inspect_unique(unique: &[UniqueBucket], interner: &Interner) -> String {
    array(unique.iter().map(|bucket| {
        object([
            ("ruleId", string(interner.resolve(bucket.rule_id))),
            ("fact", string(&bucket.fact_name)),
            ("keyFields", array(bucket.key_fields.iter().map(|field| string(field)))),
            ("key", array(bucket.key.iter().map(|val| string(val)))),
            ("kept", fact(&bucket.kept)),
            ("duplicates", array(bucket.duplicates.iter().map(fact))),
        ])
    }))
}

fn inspect_groups(groups: &[GroupTrace], interner: &Interner) -> String {
    array(groups.iter().map(|entry| {
        let secondary = entry
            .secondary_counts
            .iter()
            .map(|(name, count)| object([("target", string(name)), ("count", count.to_string())]));

        object([
            ("ruleId", string(interner.resolve(entry.rule_id))),
            (
                "target",
                string(&format!("{}.{}", entry.target_source, entry.target_fact)),
            ),
            ("by", array(entry.by.iter().map(|field| string(field)))),
            ("key", array(entry.key.iter().map(|val| string(val)))),
            ("count", entry.count.to_string()),
            ("secondaryCounts", array(secondary)),
            ("violated", entry.violated.to_string()),
            ("representative", fact(&entry.representative)),
        ])
    }))
}

fn inspect_joins(joins: &[JoinTrace], join_rules: &[JoinRule], interner: &Interner) -> String {
    array(joins.iter().zip(join_rules).map(|(trace, rule)| {
        let kind = match trace.kind {
            JoinKind::Require => "require",
            JoinKind::Forbid => "forbid",
        };

        let entries = trace.entries.iter().map(|entry| inspect_join_entry(entry, rule));

        object([
            ("ruleId", string(interner.resolve(trace.rule_id))),
            ("kind", string(kind)),
            ("relation", string(relation_label(trace.relation))),
            ("left", string(&format!("{}.{}", trace.left_source, trace.left_fact))),
            ("right", string(&format!("{}.{}", trace.right_source, trace.right_fact))),
            ("entries", array(entries)),
        ])
    }))
}

fn inspect_join_entry(entry: &rspot_core::JoinTraceEntry, rule: &JoinRule) -> String {
    let exempted = entry.exempted_by.map(|idx| format_exemption(&rule.exemptions[idx]));

    object([
        ("left", fact(&entry.left)),
        ("matched", entry.matched.to_string()),
        ("violated", entry.violated.to_string()),
        ("parent", entry.parent.as_ref().map_or_else(|| "null".into(), fact)),
        ("exemptedBy", opt_string(exempted.as_deref())),
    ])
}

pub(super) fn fact(entry: &FactInstance) -> String {
    object([
        ("name", string(&entry.fact_name)),
        ("path", string(&entry.file_path)),
        ("dir", string(&entry.file_dir)),
        ("fileName", string(&entry.file_name)),
        ("ext", string(&entry.file_ext)),
        ("line", entry.line.to_string()),
        ("span", span(entry.span)),
        (
            "fields",
            map(entry.fields.iter().map(|(key, entry)| (key.as_str(), value(entry)))),
        ),
    ])
}
