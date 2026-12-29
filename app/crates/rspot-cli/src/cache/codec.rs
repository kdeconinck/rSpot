// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Length-prefixed cache records with exact input validation and corruption detection.
use std::collections::BTreeMap;

use rspot_core::{Diagnostic, FactInstance, Severity, SourceEval, SourceFile, Span, Symbol, Value};

/// Encodes exact inputs and successful per-file results into a checksummed record.
pub(super) fn encode(key: &str, result: &SourceEval) -> Vec<u8> {
    let mut fields = vec![key.to_string(), result.diagnostics.len().to_string()];
    for diagnostic in &result.diagnostics {
        let Some(location) = diagnostic.location else {
            continue;
        };
        fields.extend([
            diagnostic.rule_id.0.to_string(),
            diagnostic.severity.to_string(),
            location.span.start.to_string(),
            location.span.end.to_string(),
            diagnostic.message.clone(),
            diagnostic.why.is_some().to_string(),
            diagnostic.why.clone().unwrap_or_default(),
        ]);
    }
    fields.push(result.facts.len().to_string());
    for fact in &result.facts {
        fields.extend([
            fact.fact_name.clone(),
            fact.span.start.to_string(),
            fact.span.end.to_string(),
            fact.fields.len().to_string(),
        ]);
        for (name, value) in &fact.fields {
            let (kind, text) = match value {
                Value::Str(text) => ("str", text.clone()),
                Value::IntText(text) => ("int_text", text.clone()),
                Value::Int(number) => ("int", number.to_string()),
                Value::Bool(flag) => ("bool", flag.to_string()),
            };
            fields.extend([name.clone(), kind.to_string(), text]);
        }
    }
    let mut bytes = Vec::new();
    for field in fields {
        bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    bytes.extend_from_slice(&super::hash(&bytes).to_le_bytes());
    bytes
}

/// Validates a complete record and restores source IDs and metadata for this run.
pub(super) fn decode(bytes: &[u8], key: &str, file: &SourceFile, symbols: usize) -> Option<SourceEval> {
    let (payload, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if super::hash(payload).to_le_bytes() != checksum {
        return None;
    }
    let mut reader = Reader(payload);
    if reader.text()? != key {
        return None;
    }
    let mut result = SourceEval::default();
    let count = reader.number()?;
    for _ in 0..count {
        result.diagnostics.push(read_diagnostic(&mut reader, file, symbols)?);
    }
    let count = reader.number()?;
    for _ in 0..count {
        result.facts.push(read_fact(&mut reader, file)?);
    }
    reader.0.is_empty().then_some(result)
}

fn read_diagnostic(reader: &mut Reader<'_>, file: &SourceFile, symbols: usize) -> Option<Diagnostic> {
    let rule_id = Symbol(reader.text()?.parse().ok()?);
    if rule_id.0 as usize >= symbols {
        return None;
    }
    let severity = match reader.text()? {
        "Error" => Severity::Error,
        "Warn" => Severity::Warn,
        "Info" => Severity::Info,
        _ => return None,
    };
    let span = reader.span(file)?;
    let message = reader.text()?.to_string();
    let has_why = reader.text()?.parse::<bool>().ok()?;
    let why = reader.text()?.to_string();
    Some(Diagnostic {
        rule_id,
        severity,
        location: Some(rspot_core::DiagnosticLocation {
            source: file.id(),
            span,
        }),
        message,
        why: has_why.then_some(why),
    })
}

fn read_fact(reader: &mut Reader<'_>, file: &SourceFile) -> Option<FactInstance> {
    let fact_name = reader.text()?.to_string();
    let span = reader.span(file)?;
    let count = reader.number()?;
    let mut fields = BTreeMap::new();
    for _ in 0..count {
        let name = reader.text()?.to_string();
        let kind = reader.text()?;
        let text = reader.text()?;
        let value = match kind {
            "str" => Value::Str(text.to_string()),
            "int_text" => Value::IntText(text.to_string()),
            "int" => Value::Int(text.parse().ok()?),
            "bool" => Value::Bool(text.parse().ok()?),
            _ => return None,
        };
        fields.insert(name, value);
    }
    Some(FactInstance {
        fact_name,
        source_id: file.id(),
        file_path: file.path().to_string(),
        file_dir: file.dir().to_string(),
        file_name: file.name().to_string(),
        file_ext: file.ext().to_string(),
        line: file.position(span.start).line,
        end_line: file.end_line(span),
        span,
        fields,
    })
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn text(&mut self) -> Option<&'a str> {
        let (length, rest) = self.0.split_at_checked(8)?;
        let length = usize::try_from(u64::from_le_bytes(length.try_into().ok()?)).ok()?;
        let (text, rest) = rest.split_at_checked(length)?;
        self.0 = rest;
        std::str::from_utf8(text).ok()
    }

    fn number(&mut self) -> Option<usize> {
        self.text()?.parse().ok()
    }

    fn span(&mut self, file: &SourceFile) -> Option<Span> {
        let start = self.text()?.parse::<u32>().ok()?;
        let end = self.text()?.parse::<u32>().ok()?;
        (start <= end && file.text().get(start as usize..end as usize).is_some()).then_some(Span { start, end })
    }
}
