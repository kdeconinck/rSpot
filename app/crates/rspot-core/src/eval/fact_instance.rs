// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Extracted typed fact record carrying implicit `file.*`, `line`, `end_line`, `start`, `end`, and `span` metadata.
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{SourceId, Span, Value};

/// Single fact record extracted from a target source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactInstance {
    /// Declared fact type name.
    pub fact_name: String,

    /// Identifier of the source file containing this fact.
    pub source_id: SourceId,

    /// Normalized relative path of the source file (`file.path`).
    pub file_path: Arc<str>,

    /// Parent directory of the source file (`file.dir`).
    pub file_dir: Arc<str>,

    /// Base file name including extension (`file.name`).
    pub file_name: Arc<str>,

    /// File extension without leading dot (`file.ext`).
    pub file_ext: Arc<str>,

    /// 1-based starting line number (`line`).
    pub line: u32,

    /// 1-based inclusive ending line number (`end_line`).
    pub end_line: u32,

    /// Byte span covering the matched fact in the source file (`span`).
    pub span: Span,

    /// Captured field values stored contiguously in sorted key order.
    pub fields: Vec<(String, Value)>,
}

impl FactInstance {
    /// Looks up a declared field value without cloning.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find_map(|(key, val)| (key == name).then_some(val))
    }

    /// Inserts or updates a declared field value while keeping keys sorted.
    pub fn set_field(&mut self, name: String, value: Value) {
        if let Some((_, existing)) = self.fields.iter_mut().find(|(key, _)| *key == name) {
            *existing = value;

            return;
        }

        let pos = self
            .fields
            .binary_search_by(|(key, _)| key.as_str().cmp(name.as_str()))
            .unwrap_or_else(|idx| idx);

        self.fields.insert(pos, (name, value));
    }

    /// Materializes declared fields into a [`BTreeMap`] for expression or template evaluation.
    pub fn fields_map(&self) -> BTreeMap<String, Value> {
        self.fields.iter().cloned().collect()
    }

    /// Looks up either an implicit metadata key (`file.path`, `file.dir`, `file.name`,
    /// `file.ext`, `line`, `end_line`, `start`, `end`, `span`) or a declared field value.
    pub fn get(&self, name: &str) -> Option<Value> {
        match name {
            "file.path" => Some(Value::Str(self.file_path.to_string())),
            "file.dir" => Some(Value::Str(self.file_dir.to_string())),
            "file.name" => Some(Value::Str(self.file_name.to_string())),
            "file.ext" => Some(Value::Str(self.file_ext.to_string())),
            "line" => Some(Value::Int(i64::from(self.line))),
            "end_line" => Some(Value::Int(i64::from(self.end_line))),
            "start" => Some(Value::Int(i64::from(self.span.start))),
            "end" => Some(Value::Int(i64::from(self.span.end))),
            "span" => Some(Value::Str(format!("{}..{}", self.span.start, self.span.end))),
            _ => self.field(name).cloned(),
        }
    }
}
