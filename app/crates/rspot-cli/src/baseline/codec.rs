// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Deterministic JSON encoding and strict decoding for baseline files.
use std::fmt::Write;

use super::{BASELINE_VERSION, Baseline, BaselineEntry};

/// Encodes `baseline` as deterministic, diff-friendly JSON.
pub(super) fn encode(baseline: &Baseline) -> String {
    if baseline.entries.is_empty() {
        return format!("{{\n  \"version\": {BASELINE_VERSION},\n  \"entries\": []\n}}\n");
    }

    let entries: Vec<String> = baseline
        .entries
        .iter()
        .map(|entry| {
            format!(
                concat!(
                    "    {{\n",
                    "      \"ruleId\": {},\n",
                    "      \"path\": {},\n",
                    "      \"fingerprint\": {},\n",
                    "      \"count\": {}\n",
                    "    }}"
                ),
                quote(&entry.rule_id),
                quote(&entry.path),
                quote(&entry.fingerprint),
                entry.count
            )
        })
        .collect();

    format!(
        "{{\n  \"version\": {BASELINE_VERSION},\n  \"entries\": [\n{}\n  ]\n}}\n",
        entries.join(",\n")
    )
}

/// Decodes and validates a baseline JSON document.
pub(super) fn decode(text: &str) -> Result<Baseline, String> {
    let mut parser = Parser::new(text);

    parser.expect_char('{')?;

    let mut version: Option<u64> = None;
    let mut entries: Option<Vec<BaselineEntry>> = None;

    parser.skip_ws();

    if parser.consume_char('}') {
        return Err("Baseline is missing required 'version' field.".to_string());
    }

    loop {
        let key = parser.parse_string()?;

        parser.expect_char(':')?;

        match key.as_str() {
            "version" => version = Some(parser.parse_u64()?),
            "entries" => entries = Some(parser.parse_entries()?),
            other => return Err(format!("Unknown baseline field '{other}'.")),
        }

        parser.skip_ws();

        if parser.consume_char(',') {
            continue;
        }

        parser.expect_char('}')?;

        break;
    }

    parser.skip_ws();

    if !parser.is_eof() {
        return Err("Unexpected trailing content after baseline object.".to_string());
    }

    match version {
        Some(BASELINE_VERSION) => {}
        Some(other) => {
            return Err(format!(
                "Unsupported baseline version {other}. Expected {BASELINE_VERSION}."
            ));
        }
        None => return Err("Baseline is missing required 'version' field.".to_string()),
    }

    let entries = entries.ok_or_else(|| "Baseline is missing required 'entries' field.".to_string())?;

    Ok(Baseline { entries })
}

fn quote(value: &str) -> String {
    let mut output = String::from("\"");

    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{00}'..='\u{1f}' => write!(output, "\\u{:04x}", ch as u32).unwrap(),
            _ => output.push(ch),
        }
    }

    output.push('"');

    output
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.input.len()
    }

    fn rest(&self) -> &'a str {
        &self.input[self.pos..]
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.rest().chars().next() {
            if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn consume_char(&mut self, expected: char) -> bool {
        if let Some(ch) = self.rest().chars().next()
            && ch == expected
        {
            self.pos += ch.len_utf8();

            return true;
        }

        false
    }

    fn expect_char(&mut self, expected: char) -> Result<(), String> {
        self.skip_ws();

        if self.consume_char(expected) {
            return Ok(());
        }

        Err(format!("Expected '{expected}' at byte {}.", self.pos))
    }

    fn parse_entries(&mut self) -> Result<Vec<BaselineEntry>, String> {
        self.expect_char('[')?;
        self.skip_ws();

        let mut entries = Vec::new();

        if self.consume_char(']') {
            return Ok(entries);
        }

        loop {
            entries.push(self.parse_entry()?);

            self.skip_ws();

            if self.consume_char(',') {
                continue;
            }

            self.expect_char(']')?;

            break;
        }

        Ok(entries)
    }

    fn parse_entry(&mut self) -> Result<BaselineEntry, String> {
        self.expect_char('{')?;

        let mut fields = RawEntryFields::default();

        loop {
            let key = self.parse_string()?;

            self.expect_char(':')?;
            self.parse_entry_field(&key, &mut fields)?;
            self.skip_ws();

            if self.consume_char(',') {
                continue;
            }

            self.expect_char('}')?;

            break;
        }

        fields.into_entry()
    }

    fn parse_entry_field(&mut self, key: &str, fields: &mut RawEntryFields) -> Result<(), String> {
        match key {
            "ruleId" => fields.rule_id = Some(self.parse_string()?),
            "path" => fields.path = Some(self.parse_string()?),
            "fingerprint" => fields.fingerprint = Some(self.parse_string()?),
            "count" => fields.count = Some(self.parse_u64()?),
            other => return Err(format!("Unknown baseline entry field '{other}'.")),
        }

        Ok(())
    }

    fn parse_u64(&mut self) -> Result<u64, String> {
        self.skip_ws();

        let start = self.pos;

        while let Some(ch) = self.rest().chars().next() {
            if ch.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }

        if self.pos == start {
            return Err(format!("Expected integer at byte {}.", self.pos));
        }

        self.input[start..self.pos]
            .parse::<u64>()
            .map_err(|_| format!("Invalid integer at byte {start}."))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_char('"')?;

        let mut out = String::new();

        loop {
            let Some(ch) = self.rest().chars().next() else {
                return Err("Unterminated string in baseline.".to_string());
            };

            self.pos += ch.len_utf8();

            match ch {
                '"' => return Ok(out),
                '\\' => out.push(self.parse_escape_char()?),
                '\u{00}'..='\u{1f}' => {
                    return Err(format!(
                        "Unescaped control character in baseline string at byte {}.",
                        self.pos
                    ));
                }
                other => out.push(other),
            }
        }
    }

    fn parse_escape_char(&mut self) -> Result<char, String> {
        let Some(escaped) = self.rest().chars().next() else {
            return Err("Unterminated escape sequence in baseline.".to_string());
        };

        self.pos += escaped.len_utf8();

        match escaped {
            '"' => Ok('"'),
            '\\' => Ok('\\'),
            '/' => Ok('/'),
            'b' => Ok('\u{0008}'),
            'f' => Ok('\u{000c}'),
            'n' => Ok('\n'),
            'r' => Ok('\r'),
            't' => Ok('\t'),
            'u' => self.parse_unicode_escape(),
            other => Err(format!("Invalid escape '\\{other}' in baseline.")),
        }
    }

    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        if self.rest().len() < 4 {
            return Err("Incomplete unicode escape in baseline.".to_string());
        }

        let hex = &self.input[self.pos..self.pos + 4];

        self.pos += 4;

        let code =
            u32::from_str_radix(hex, 16).map_err(|_| format!("Invalid unicode escape '\\u{hex}' in baseline."))?;

        if let Some(ch) = char::from_u32(code) {
            return Ok(ch);
        }

        if let Some(ch) = self.try_parse_low_surrogate(code) {
            return Ok(ch);
        }

        Err(format!("Invalid unicode scalar '\\u{hex}' in baseline."))
    }

    fn try_parse_low_surrogate(&mut self, high: u32) -> Option<char> {
        if !(0xD800..=0xDBFF).contains(&high) {
            return None;
        }

        let after = self.rest().strip_prefix("\\u")?;

        if after.len() < 4 {
            return None;
        }

        let low = u32::from_str_radix(&after[..4], 16).ok()?;

        if !(0xDC00..=0xDFFF).contains(&low) {
            return None;
        }

        self.pos += 6;

        char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
    }
}

#[derive(Default)]
struct RawEntryFields {
    rule_id: Option<String>,
    path: Option<String>,
    fingerprint: Option<String>,
    count: Option<u64>,
}

impl RawEntryFields {
    fn into_entry(self) -> Result<BaselineEntry, String> {
        let rule_id = self
            .rule_id
            .ok_or_else(|| "Baseline entry is missing 'ruleId'.".to_string())?;

        let path = self
            .path
            .ok_or_else(|| "Baseline entry is missing 'path'.".to_string())?;

        let fingerprint = self
            .fingerprint
            .ok_or_else(|| "Baseline entry is missing 'fingerprint'.".to_string())?;

        let raw_count = self
            .count
            .ok_or_else(|| "Baseline entry is missing 'count'.".to_string())?;

        let count = usize::try_from(raw_count)
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| format!("Invalid baseline entry count {raw_count}. Expected >= 1."))?;

        Ok(BaselineEntry {
            rule_id,
            path,
            fingerprint,
            count,
        })
    }
}
