// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Extracted typed fact record carrying implicit `file.*`, `line`, `end_line`, `start`, `end`, and `span` metadata.
use std::collections::BTreeMap;

use crate::{SourceId, Span, Value};

/// Single fact record extracted from a target source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactInstance {
    /// Declared fact type name.
    pub fact_name: String,

    /// Identifier of the source file containing this fact.
    pub source_id: SourceId,

    /// Normalized relative path of the source file (`file.path`).
    pub file_path: String,

    /// Parent directory of the source file (`file.dir`).
    pub file_dir: String,

    /// Base file name including extension (`file.name`).
    pub file_name: String,

    /// File extension without leading dot (`file.ext`).
    pub file_ext: String,

    /// 1-based starting line number (`line`).
    pub line: u32,

    /// 1-based inclusive ending line number (`end_line`).
    pub end_line: u32,

    /// Byte span covering the matched fact in the source file (`span`).
    pub span: Span,

    /// Captured field values keyed by field name.
    pub fields: BTreeMap<String, Value>,
}

impl FactInstance {
    /// Looks up either an implicit metadata key (`file.path`, `file.dir`, `file.name`,
    /// `file.ext`, `line`, `end_line`, `start`, `end`, `span`) or a declared field value.
    pub fn get(&self, name: &str) -> Option<Value> {
        match name {
            "file.path" => Some(Value::Str(self.file_path.clone())),
            "file.dir" => Some(Value::Str(self.file_dir.clone())),
            "file.name" => Some(Value::Str(self.file_name.clone())),
            "file.ext" => Some(Value::Str(self.file_ext.clone())),
            "line" => Some(Value::Int(i64::from(self.line))),
            "end_line" => Some(Value::Int(i64::from(self.end_line))),
            "start" => Some(Value::Int(i64::from(self.span.start))),
            "end" => Some(Value::Int(i64::from(self.span.end))),
            "span" => Some(Value::Str(format!("{}..{}", self.span.start, self.span.end))),
            _ => self.fields.get(name).cloned(),
        }
    }
}
