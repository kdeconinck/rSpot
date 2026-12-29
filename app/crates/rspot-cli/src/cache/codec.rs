// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compact binary cache records with exact key checks and corruption detection.
use std::collections::BTreeMap;

use rspot_core::{Diagnostic, FactInstance, Severity, SourceEval, SourceFile, Span, Symbol, Value};

use super::{EntryKey, hash128};

const MAGIC: &[u8; 4] = b"RSC2";
const SEV_INFO: u8 = 0;
const SEV_WARN: u8 = 1;
const SEV_ERROR: u8 = 2;
const VAL_STR: u8 = 0;
const VAL_INT_TEXT: u8 = 1;
const VAL_INT: u8 = 2;
const VAL_BOOL: u8 = 3;

/// Encodes compact validation metadata and per-file results into a checksummed record.
pub(super) fn encode(key: &EntryKey<'_>, result: &SourceEval) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(64 + key.path.len() + result.diagnostics.len() * 48 + result.facts.len() * 48);
    bytes.extend_from_slice(MAGIC);
    write_key(&mut bytes, key);

    let diag_count = result.diagnostics.iter().filter(|d| d.location.is_some()).count();
    write_u32(&mut bytes, diag_count as u32);
    for diagnostic in &result.diagnostics {
        write_diagnostic(&mut bytes, diagnostic);
    }

    write_u32(&mut bytes, result.facts.len() as u32);
    for fact in &result.facts {
        write_fact(&mut bytes, fact);
    }

    let checksum = hash128(&bytes).lo;
    bytes.extend_from_slice(&checksum.to_le_bytes());
    bytes
}

/// Validates a complete record and restores source IDs and metadata for this run.
pub(super) fn decode(bytes: &[u8], key: &EntryKey<'_>, file: &SourceFile, symbols: usize) -> Option<SourceEval> {
    let (payload, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if hash128(payload).lo.to_le_bytes() != checksum {
        return None;
    }

    let mut reader = Reader(payload);
    if reader.take(MAGIC.len())? != MAGIC || !key_matches(&mut reader, key)? {
        return None;
    }

    let diag_count = reader.u32()? as usize;
    let mut diagnostics = Vec::with_capacity(diag_count);
    for _ in 0..diag_count {
        diagnostics.push(read_diagnostic(&mut reader, file, symbols)?);
    }

    let fact_count = reader.u32()? as usize;
    let mut facts = Vec::with_capacity(fact_count);
    for _ in 0..fact_count {
        facts.push(read_fact(&mut reader, file)?);
    }

    reader.0.is_empty().then_some(SourceEval { diagnostics, facts })
}

fn write_key(out: &mut Vec<u8>, key: &EntryKey<'_>) {
    write_u64(out, key.def_digest.lo);
    write_u64(out, key.def_digest.hi);
    write_u64(out, key.def_len);
    write_u32(out, key.plan_index);
    out.push(u8::from(key.need_facts));
    write_str(out, key.path);
    write_u64(out, key.file_digest.lo);
    write_u64(out, key.file_digest.hi);
    write_u64(out, key.file_len);
}

fn key_matches(reader: &mut Reader<'_>, key: &EntryKey<'_>) -> Option<bool> {
    let def_lo = reader.u64()?;
    let def_hi = reader.u64()?;
    let def_len = reader.u64()?;
    let plan_index = reader.u32()?;
    let need_facts = reader.bool()?;
    let path = reader.text()?;
    let file_lo = reader.u64()?;
    let file_hi = reader.u64()?;
    let file_len = reader.u64()?;

    Some(
        def_lo == key.def_digest.lo
            && def_hi == key.def_digest.hi
            && def_len == key.def_len
            && plan_index == key.plan_index
            && need_facts == key.need_facts
            && path == key.path
            && file_lo == key.file_digest.lo
            && file_hi == key.file_digest.hi
            && file_len == key.file_len,
    )
}

fn write_diagnostic(out: &mut Vec<u8>, diagnostic: &Diagnostic) {
    let Some(location) = diagnostic.location else {
        return;
    };
    let severity = match diagnostic.severity {
        Severity::Info => SEV_INFO,
        Severity::Warn => SEV_WARN,
        Severity::Error => SEV_ERROR,
    };
    write_u32(out, diagnostic.rule_id.0);
    out.push(severity);
    write_u32(out, location.span.start);
    write_u32(out, location.span.end);
    write_str(out, &diagnostic.message);
    match &diagnostic.why {
        Some(why) => {
            out.push(1);
            write_str(out, why);
        }
        None => out.push(0),
    }
}

fn read_diagnostic(reader: &mut Reader<'_>, file: &SourceFile, symbols: usize) -> Option<Diagnostic> {
    let rule_id = Symbol(reader.u32()?);
    if rule_id.0 as usize >= symbols {
        return None;
    }
    let severity = match reader.byte()? {
        SEV_INFO => Severity::Info,
        SEV_WARN => Severity::Warn,
        SEV_ERROR => Severity::Error,
        _ => return None,
    };
    let span = reader.span(file)?;
    let message = reader.text()?.to_string();
    let why = match reader.byte()? {
        0 => None,
        1 => Some(reader.text()?.to_string()),
        _ => return None,
    };
    Some(Diagnostic {
        rule_id,
        severity,
        location: Some(rspot_core::DiagnosticLocation {
            source: file.id(),
            span,
        }),
        message,
        why,
    })
}

fn write_fact(out: &mut Vec<u8>, fact: &FactInstance) {
    write_str(out, &fact.fact_name);
    write_u32(out, fact.span.start);
    write_u32(out, fact.span.end);
    write_u32(out, fact.fields.len() as u32);
    for (name, value) in &fact.fields {
        write_str(out, name);
        match value {
            Value::Str(text) => {
                out.push(VAL_STR);
                write_str(out, text);
            }
            Value::IntText(text) => {
                out.push(VAL_INT_TEXT);
                write_str(out, text);
            }
            Value::Int(number) => {
                out.push(VAL_INT);
                out.extend_from_slice(&number.to_le_bytes());
            }
            Value::Bool(flag) => {
                out.push(VAL_BOOL);
                out.push(u8::from(*flag));
            }
        }
    }
}

fn read_fact(reader: &mut Reader<'_>, file: &SourceFile) -> Option<FactInstance> {
    let fact_name = reader.text()?.to_string();
    let span = reader.span(file)?;
    let count = reader.u32()? as usize;
    let mut fields = BTreeMap::new();
    for _ in 0..count {
        let name = reader.text()?.to_string();
        let value = match reader.byte()? {
            VAL_STR => Value::Str(reader.text()?.to_string()),
            VAL_INT_TEXT => Value::IntText(reader.text()?.to_string()),
            VAL_INT => Value::Int(reader.i64()?),
            VAL_BOOL => Value::Bool(reader.bool()?),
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

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_str(out: &mut Vec<u8>, text: &str) {
    write_u32(out, text.len() as u32);
    out.extend_from_slice(text.as_bytes());
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(head)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn bool(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes = self.take(4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        let bytes = self.take(8)?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        let bytes = self.take(8)?;
        Some(i64::from_le_bytes(bytes.try_into().ok()?))
    }

    fn text(&mut self) -> Option<&'a str> {
        let length = self.u32()? as usize;
        std::str::from_utf8(self.take(length)?).ok()
    }

    fn span(&mut self, file: &SourceFile) -> Option<Span> {
        let start = self.u32()?;
        let end = self.u32()?;
        (start <= end && file.text().get(start as usize..end as usize).is_some()).then_some(Span { start, end })
    }
}
