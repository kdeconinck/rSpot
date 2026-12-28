// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot tokenize <def> <file>` subcommand.
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{SourceFile, SourceTable, Span, TokenPattern, TokenStream};
use rspot_output::Table;

use crate::definition::load_definition;

/// Prints a vertically aligned table of recognized tokens and unknown spans for a target file.
pub struct TokenizeCommand;

impl Command for TokenizeCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("tokenize", "Inspect tokens and unknown spans for a single file.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("file", "Target file to tokenize."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");
        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);
        let target_path = Path::new(&args.positionals()[1]);

        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let content = match fs::read_to_string(target_path) {
            Ok(text) => text,
            Err(err) => {
                io.write_error(&format!("Cannot read '{}': {err}.", target_path.display()));

                return ExitCode::FAILURE;
            }
        };

        let display_path = target_path.to_string_lossy().replace('\\', "/");
        let mut sources = SourceTable::new();
        let source_id = sources.add(display_path, content);
        let file = sources.get(source_id);
        let stream = loaded.compiled.tokenize(file);
        let patterns = &loaded.compiled.plan().tokens;

        render_stream(file, &stream, patterns, color, io);

        ExitCode::SUCCESS
    }
}

enum EntryKind<'a> {
    Token(&'a TokenPattern),
    Unknown,
}

struct StreamEntry<'a> {
    span: Span,
    kind: EntryKind<'a>,
}

fn render_stream(
    file: &SourceFile,
    stream: &TokenStream,
    patterns: &[rspot_core::TokenDef],
    color: bool,
    io: &mut CommandIo<'_>,
) {
    let mut entries = Vec::with_capacity(stream.len() + stream.unknown_spans().len());

    for token in stream.tokens() {
        if let Some(def) = patterns.iter().find(|def| def.id == token.id) {
            entries.push(StreamEntry {
                span: token.span,
                kind: EntryKind::Token(&def.pattern),
            });
        }
    }

    for &span in stream.unknown_spans() {
        entries.push(StreamEntry {
            span,
            kind: EntryKind::Unknown,
        });
    }

    entries.sort_by_key(|entry| entry.span.start);

    if !entries.is_empty() {
        let header_style = Style::new().bold();
        let token_style = Style::new().fg(Color::Cyan);
        let unknown_style = Style::new().fg(Color::BrightBlack);
        let mut table = Table::new().column_gap(2).headers([
            header_style.paint("KIND", color),
            header_style.paint("LOCATION", color),
            header_style.paint("SPAN", color),
            header_style.paint("TEXT", color),
        ]);

        for entry in &entries {
            let pos = file.position(entry.span.start);
            let location = format!("{}@{}:{}", file.path(), pos.line, pos.column);
            let span_text = format!("{}..{}", entry.span.start, entry.span.end);
            let preview = escape_preview(entry.span.slice(file.text()));
            let kind = match entry.kind {
                EntryKind::Token(pattern) => token_style.paint(&format_pattern(pattern), color),
                EntryKind::Unknown => unknown_style.paint("unknown", color),
            };

            table.row([kind, location, span_text, preview]);
        }

        let _ = writeln!(io.stdout, "{}\n", table.render());
    }

    let _ = writeln!(
        io.stdout,
        "Tokenized {}: {} token(s), {} unknown span(s).",
        file.path(),
        stream.len(),
        stream.unknown_spans().len()
    );
}

fn format_pattern(pattern: &TokenPattern) -> String {
    match pattern {
        TokenPattern::Literal(lit) => format!("token(\"{}\")", escape_preview(lit)),
        TokenPattern::Ident => "ident".to_string(),
        TokenPattern::Int => "int".to_string(),
        TokenPattern::Str => "str".to_string(),
        TokenPattern::Newline => "newline".to_string(),
        TokenPattern::Parens => "parens".to_string(),
        TokenPattern::Braces => "braces".to_string(),
        TokenPattern::Brackets => "brackets".to_string(),
        TokenPattern::Custom(_) => "custom".to_string(),
    }
}

fn escape_preview(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }

    out
}
