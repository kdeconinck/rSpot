// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Binary cache index encoder and decoder with checksum validation.
use std::collections::HashMap;

use rspot_core::{Severity, SourceEval, Span, TextEdit, Value};

use super::FileStamp;
use super::hash::{Digest128, hash128};
use super::model::{EntryHeader, EntryMap, StatStamp, StoredDiagnostic, StoredEntry, StoredFact, StoredPayload};

const MAGIC: &[u8; 4] = b"RSI2";
const SEV_INFO: u8 = 0;
const SEV_WARN: u8 = 1;
const SEV_ERROR: u8 = 2;
const VAL_STR: u8 = 0;
const VAL_INT_TEXT: u8 = 1;
const VAL_INT: u8 = 2;
const VAL_BOOL: u8 = 3;

/// Encodes the index directly from `(path, header, payload)` triples without cloning untouched payloads.
pub(super) fn encode_index_refs<'a>(
    def_digest: Digest128,
    def_len: u64,
    entries: &[(&'a str, EntryHeader, &'a SourceEval)],
    extra: &[(&'a str, &'a StoredEntry)],
) -> Vec<u8> {
    let entry_count = entries.len() + extra.len();
    let mut bytes = Vec::with_capacity(48 + entry_count * 128);

    bytes.extend_from_slice(MAGIC);
    write_u64(&mut bytes, def_digest.lo);
    write_u64(&mut bytes, def_digest.hi);
    write_u64(&mut bytes, def_len);
    write_u32(&mut bytes, entry_count as u32);

    for (path, header, eval) in entries {
        write_entry_eval(&mut bytes, path, *header, eval);
    }

    for (path, entry) in extra {
        write_entry(&mut bytes, path, entry);
    }

    let checksum = hash128(&bytes).lo;

    bytes.extend_from_slice(&checksum.to_le_bytes());

    bytes
}

/// Validates and decodes an index image when its checksum, magic, and definition namespace match.
pub(super) fn decode_index(bytes: &[u8], def_digest: Digest128, def_len: u64) -> Option<EntryMap> {
    let (payload, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;

    if hash128(payload).lo.to_le_bytes() != checksum {
        return None;
    }

    let mut reader = Reader(payload);

    if reader.take(MAGIC.len())? != MAGIC {
        return None;
    }

    if reader.u64()? != def_digest.lo || reader.u64()? != def_digest.hi || reader.u64()? != def_len {
        return None;
    }

    let count = reader.u32()? as usize;
    let mut map: EntryMap = HashMap::with_capacity(count);

    for _ in 0..count {
        let (path, entry) = read_entry(&mut reader)?;

        map.entry(path).or_default().push(entry);
    }

    reader.0.is_empty().then_some(map)
}

fn write_header(out: &mut Vec<u8>, path: &str, header: EntryHeader) {
    write_u32(out, header.plan_index);
    out.push(u8::from(header.need_facts));
    write_str(out, path);
    write_u64(out, header.file_len);
    write_u64(out, header.file_digest.lo);
    write_u64(out, header.file_digest.hi);
    write_stat(out, header.stat);
}

fn write_entry(out: &mut Vec<u8>, path: &str, entry: &StoredEntry) {
    write_header(out, path, entry.header);

    write_u32(out, entry.payload.diagnostics.len() as u32);

    for diagnostic in &entry.payload.diagnostics {
        write_diagnostic(out, diagnostic);
    }

    write_u32(out, entry.payload.facts.len() as u32);

    for fact in &entry.payload.facts {
        write_fact(out, fact);
    }
}

fn write_entry_eval(out: &mut Vec<u8>, path: &str, header: EntryHeader, eval: &SourceEval) {
    write_header(out, path, header);
    let diag_count = eval.diagnostics.iter().filter(|d| d.location.is_some()).count();

    write_u32(out, diag_count as u32);

    for diagnostic in &eval.diagnostics {
        write_eval_diagnostic(out, diagnostic);
    }

    write_u32(out, eval.facts.len() as u32);

    for fact in &eval.facts {
        write_eval_fact(out, fact);
    }
}

fn write_eval_diagnostic(out: &mut Vec<u8>, diagnostic: &rspot_core::Diagnostic) {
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
    write_fix(out, diagnostic.fix.as_ref());
}

fn write_eval_fact(out: &mut Vec<u8>, fact: &rspot_core::FactInstance) {
    write_str(out, &fact.fact_name);
    write_u32(out, fact.span.start);
    write_u32(out, fact.span.end);
    write_u32(out, fact.line);
    write_u32(out, fact.end_line);
    write_u32(out, fact.fields.len() as u32);

    for (name, value) in &fact.fields {
        write_field(out, name, value);
    }
}

fn read_entry(reader: &mut Reader<'_>) -> Option<(String, StoredEntry)> {
    let plan_index = reader.u32()?;
    let need_facts = reader.bool()?;
    let path = reader.text()?.to_string();
    let file_len = reader.u64()?;
    let file_digest = Digest128 {
        lo: reader.u64()?,
        hi: reader.u64()?,
    };

    let stat = read_stat(reader)?;

    let diag_count = reader.u32()? as usize;
    let mut diagnostics = Vec::with_capacity(diag_count);

    for _ in 0..diag_count {
        diagnostics.push(read_diagnostic(reader, file_len)?);
    }

    let fact_count = reader.u32()? as usize;
    let mut facts = Vec::with_capacity(fact_count);

    for _ in 0..fact_count {
        facts.push(read_fact(reader, file_len)?);
    }

    Some((
        path,
        StoredEntry {
            header: EntryHeader {
                plan_index,
                need_facts,
                file_len,
                file_digest,
                stat,
            },
            payload: StoredPayload { diagnostics, facts },
        },
    ))
}

fn write_stat(out: &mut Vec<u8>, stat: Option<StatStamp>) {
    match stat {
        Some(stat) => {
            out.push(1);
            out.extend_from_slice(&stat.mtime.secs.to_le_bytes());
            write_u32(out, stat.mtime.nanos);
            out.extend_from_slice(&stat.checked_at.secs.to_le_bytes());
            write_u32(out, stat.checked_at.nanos);
        }
        None => out.push(0),
    }
}

fn read_stat(reader: &mut Reader<'_>) -> Option<Option<StatStamp>> {
    match reader.byte()? {
        0 => Some(None),
        1 => Some(Some(read_stat_stamp(reader)?)),
        _ => None,
    }
}

fn read_stat_stamp(reader: &mut Reader<'_>) -> Option<StatStamp> {
    Some(StatStamp {
        mtime: FileStamp {
            secs: reader.i64()?,
            nanos: reader.u32()?,
        },
        checked_at: FileStamp {
            secs: reader.i64()?,
            nanos: reader.u32()?,
        },
    })
}

fn write_diagnostic(out: &mut Vec<u8>, diagnostic: &StoredDiagnostic) {
    let severity = match diagnostic.severity {
        Severity::Info => SEV_INFO,
        Severity::Warn => SEV_WARN,
        Severity::Error => SEV_ERROR,
    };

    write_u32(out, diagnostic.rule_id);
    out.push(severity);
    write_u32(out, diagnostic.span.start);
    write_u32(out, diagnostic.span.end);
    write_str(out, &diagnostic.message);
    match &diagnostic.why {
        Some(why) => {
            out.push(1);
            write_str(out, why);
        }
        None => out.push(0),
    }
    write_fix(out, diagnostic.fix.as_ref());
}

fn write_fix(out: &mut Vec<u8>, fix: Option<&TextEdit>) {
    match fix {
        Some(edit) => {
            out.push(1);
            write_u32(out, edit.span.start);
            write_u32(out, edit.span.end);
            write_str(out, &edit.replacement);
        }
        None => out.push(0),
    }
}

fn read_diagnostic(reader: &mut Reader<'_>, file_len: u64) -> Option<StoredDiagnostic> {
    let rule_id = reader.u32()?;
    let severity = match reader.byte()? {
        SEV_INFO => Severity::Info,
        SEV_WARN => Severity::Warn,
        SEV_ERROR => Severity::Error,
        _ => return None,
    };

    let span = reader.span(file_len)?;
    let message = reader.text()?.to_string();
    let why = match reader.byte()? {
        0 => None,
        1 => Some(reader.text()?.to_string()),
        _ => return None,
    };

    let fix = match reader.byte()? {
        0 => None,
        1 => Some(TextEdit {
            span: reader.span(file_len)?,
            replacement: reader.text()?.to_string(),
        }),
        _ => return None,
    };

    Some(StoredDiagnostic {
        rule_id,
        severity,
        span,
        message,
        why,
        fix,
    })
}

fn write_fact(out: &mut Vec<u8>, fact: &StoredFact) {
    write_str(out, &fact.fact_name);
    write_u32(out, fact.span.start);
    write_u32(out, fact.span.end);
    write_u32(out, fact.line);
    write_u32(out, fact.end_line);
    write_u32(out, fact.fields.len() as u32);

    for (name, value) in &fact.fields {
        write_field(out, name, value);
    }
}

fn write_field(out: &mut Vec<u8>, name: &str, value: &Value) {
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

fn read_fact(reader: &mut Reader<'_>, file_len: u64) -> Option<StoredFact> {
    let fact_name = reader.text()?.to_string();
    let span = reader.span(file_len)?;
    let line = reader.u32()?;
    let end_line = reader.u32()?;
    let count = reader.u32()? as usize;
    let mut fields = Vec::with_capacity(count);

    for _ in 0..count {
        let name = reader.text()?.to_string();
        let value = match reader.byte()? {
            VAL_STR => Value::Str(reader.text()?.to_string()),
            VAL_INT_TEXT => Value::IntText(reader.text()?.to_string()),
            VAL_INT => Value::Int(reader.i64()?),
            VAL_BOOL => Value::Bool(reader.bool()?),
            _ => return None,
        };

        fields.push((name, value));
    }

    Some(StoredFact {
        fact_name,
        span,
        line,
        end_line,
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

    fn span(&mut self, file_len: u64) -> Option<Span> {
        let start = self.u32()?;
        let end = self.u32()?;

        if start > end || u64::from(end) > file_len {
            return None;
        }

        Some(Span { start, end })
    }
}
