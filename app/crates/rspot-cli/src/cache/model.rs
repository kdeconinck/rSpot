// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! In-memory compact cache entry records and conversion to/from [`SourceEval`].
use std::collections::HashMap;
use std::sync::Arc;

use rspot_core::{
    Diagnostic, DiagnosticLocation, FactInstance, Severity, SourceEval, SourceId, Span, Symbol, TextEdit, Value,
};

use super::FileStamp;
use super::hash::Digest128;

/// Compact metadata header retained in memory even after a warm hit moves out [`StoredPayload`].
#[derive(Clone, Copy)]
pub(super) struct EntryHeader {
    pub(super) plan_index: u32,
    pub(super) need_facts: bool,
    pub(super) file_len: u64,
    pub(super) file_digest: Digest128,
    pub(super) stat: Option<StatStamp>,
}

/// Movable diagnostic and fact payload stored inside an index entry.
#[derive(Clone, Default)]
pub(super) struct StoredPayload {
    pub(super) diagnostics: Vec<StoredDiagnostic>,
    pub(super) facts: Vec<StoredFact>,
}

/// Cached per-file entry pairing its compact header with its movable payload.
#[derive(Clone)]
pub(super) struct StoredEntry {
    pub(super) header: EntryHeader,
    pub(super) payload: StoredPayload,
}

/// Pair of file mtime and verification timestamp used for racy-clean checks.
#[derive(Clone, Copy)]
pub(super) struct StatStamp {
    pub(super) mtime: FileStamp,
    pub(super) checked_at: FileStamp,
}

/// Serialized representation of a located diagnostic.
#[derive(Clone)]
pub(super) struct StoredDiagnostic {
    pub(super) rule_id: u32,
    pub(super) severity: Severity,
    pub(super) span: Span,
    pub(super) message: String,
    pub(super) why: Option<String>,
    pub(super) fix: Option<TextEdit>,
}

/// Serialized representation of an extracted fact instance without duplicated path metadata.
#[derive(Clone)]
pub(super) struct StoredFact {
    pub(super) fact_name: String,
    pub(super) span: Span,
    pub(super) line: u32,
    pub(super) end_line: u32,
    pub(super) fields: Vec<(String, Value)>,
}

/// Index map grouping entries by normalized relative file path for allocation-free lookups.
pub(super) type EntryMap = HashMap<String, Vec<StoredEntry>>;

impl StoredEntry {
    /// Captures a [`SourceEval`] into compact storage ready for index serialization.
    pub(super) fn from_eval(
        plan_index: u32,
        need_facts: bool,
        file_len: u64,
        file_digest: Digest128,
        stat: Option<StatStamp>,
        eval: &SourceEval,
    ) -> Self {
        Self {
            header: EntryHeader {
                plan_index,
                need_facts,
                file_len,
                file_digest,
                stat,
            },
            payload: StoredPayload::from_eval(eval),
        }
    }

    /// Rehydrates a [`SourceEval`] by cloning this entry, validating symbols and optional UTF-8 spans.
    pub(super) fn to_eval(
        &self,
        source_id: SourceId,
        path: &str,
        file_text: Option<&str>,
        symbols: usize,
    ) -> Option<SourceEval> {
        self.payload
            .clone()
            .into_eval(source_id, path, self.header.file_len, file_text, symbols)
    }
}

impl StoredPayload {
    pub(super) fn from_eval(eval: &SourceEval) -> Self {
        let diagnostics = eval
            .diagnostics
            .iter()
            .filter_map(|diagnostic| {
                let location = diagnostic.location?;

                Some(StoredDiagnostic {
                    rule_id: diagnostic.rule_id.0,
                    severity: diagnostic.severity,
                    span: location.span,
                    message: diagnostic.message.clone(),
                    why: diagnostic.why.clone(),
                    fix: diagnostic.fix.clone(),
                })
            })
            .collect();

        let facts = eval
            .facts
            .iter()
            .map(|fact| StoredFact {
                fact_name: fact.fact_name.clone(),
                span: fact.span,
                line: fact.line,
                end_line: fact.end_line,
                fields: fact
                    .fields
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
            })
            .collect();

        Self { diagnostics, facts }
    }

    /// Moves diagnostics and facts into a [`SourceEval`] without cloning field strings or values.
    pub(super) fn into_eval(
        self,
        source_id: SourceId,
        path: &str,
        file_len: u64,
        file_text: Option<&str>,
        symbols: usize,
    ) -> Option<SourceEval> {
        let target = DecodeTarget {
            source_id,
            path,
            file_len,
            file_text,
            symbols,
        };

        let diagnostics = decode_diagnostics(self.diagnostics, &target)?;
        let facts = decode_facts(self.facts, &target)?;

        Some(SourceEval { diagnostics, facts })
    }
}

struct DecodeTarget<'a> {
    source_id: SourceId,
    path: &'a str,
    file_len: u64,
    file_text: Option<&'a str>,
    symbols: usize,
}

fn decode_diagnostics(stored_diags: Vec<StoredDiagnostic>, target: &DecodeTarget<'_>) -> Option<Vec<Diagnostic>> {
    let mut diagnostics = Vec::with_capacity(stored_diags.len());

    for stored in stored_diags {
        if stored.rule_id as usize >= target.symbols
            || !span_valid(stored.span, target.file_len, target.file_text)
            || stored
                .fix
                .as_ref()
                .is_some_and(|edit| !span_valid(edit.span, target.file_len, target.file_text))
        {
            return None;
        }

        diagnostics.push(Diagnostic {
            rule_id: Symbol(stored.rule_id),
            severity: stored.severity,
            location: Some(DiagnosticLocation {
                source: target.source_id,
                span: stored.span,
            }),
            message: stored.message,
            why: stored.why,
            fix: stored.fix,
        });
    }

    Some(diagnostics)
}

fn decode_facts(stored_facts: Vec<StoredFact>, target: &DecodeTarget<'_>) -> Option<Vec<FactInstance>> {
    let (file_dir, file_name, file_ext) = path_parts(target.path);
    let shared_path: Arc<str> = Arc::from(target.path);
    let shared_dir: Arc<str> = Arc::from(file_dir);
    let shared_name: Arc<str> = Arc::from(file_name);
    let shared_ext: Arc<str> = Arc::from(file_ext);
    let mut facts = Vec::with_capacity(stored_facts.len());

    for stored in stored_facts {
        if !span_valid(stored.span, target.file_len, target.file_text) {
            return None;
        }

        facts.push(FactInstance {
            fact_name: stored.fact_name,
            source_id: target.source_id,
            file_path: Arc::clone(&shared_path),
            file_dir: Arc::clone(&shared_dir),
            file_name: Arc::clone(&shared_name),
            file_ext: Arc::clone(&shared_ext),
            line: stored.line,
            end_line: stored.end_line,
            span: stored.span,
            fields: stored.fields,
        });
    }

    Some(facts)
}

fn span_valid(span: Span, file_len: u64, file_text: Option<&str>) -> bool {
    if span.start > span.end || u64::from(span.end) > file_len {
        return false;
    }

    if let Some(text) = file_text {
        return text.get(span.start as usize..span.end as usize).is_some();
    }

    true
}

fn path_parts(path: &str) -> (&str, &str, &str) {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let ext = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => "",
    };
    (dir, name, ext)
}
