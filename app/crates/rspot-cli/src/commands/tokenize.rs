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
use rspot_core::{
    IgnoreRules, SkippedKind, SkippedSpan, SourceFile, SourceTable, Span, TokenPattern, TokenStream,
    lex_literals_with_skipped,
};

use rspot_output::Table;

use crate::definition::load_definition;
use crate::format::{escape_preview, format_pattern};

/// Prints a vertically aligned table of recognized tokens and unknown spans for a target file.
pub struct TokenizeCommand;

impl Command for TokenizeCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("tokenize", "Inspect tokens and unknown spans for a single file.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("file", "Target file to tokenize."))
            .flag(FlagSpec::flag(
                "show-ignored",
                "Include skipped comment, string, and interpolation spans.",
            ))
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

        let suite = loaded.suite;
        let display_path = target_path.to_string_lossy().replace('\\', "/");
        let mut sources = SourceTable::new();
        let source_id = sources.add(display_path.clone(), content);
        let file = sources.get(source_id);
        let plans = suite.matching_plans(&display_path);

        if plans.is_empty() {
            io.write_error(&format!("No source block matches '{display_path}'."));

            return ExitCode::FAILURE;
        }

        let opts = TokenizeOpts {
            show_ignored: args.has_flag("show-ignored"),
            show_header: plans.len() > 1,
            color,
        };

        for (index, plan) in plans.into_iter().enumerate() {
            tokenize_with_plan(file, plan, &suite.interner, opts, index, io);
        }

        ExitCode::SUCCESS
    }
}

#[derive(Clone, Copy)]
struct TokenizeOpts {
    show_ignored: bool,
    show_header: bool,
    color: bool,
}

fn tokenize_with_plan(
    file: &SourceFile,
    plan: &rspot_core::SourcePlan,
    interner: &rspot_core::Interner,
    opts: TokenizeOpts,
    index: usize,
    io: &mut CommandIo<'_>,
) {
    let (stream, skipped) = lex_literals_with_skipped(
        file.text(),
        &plan.tokens,
        IgnoreRules {
            comments: &plan.comments,
            comment_exceptions: &plan.comment_exceptions,
            strings: &plan.strings,
            interpolations: &plan.interpolations,
        },
    );

    if opts.show_header {
        if index > 0 {
            let _ = writeln!(io.stdout);
        }

        let _ = writeln!(io.stdout, "Source {}:", interner.resolve(plan.name));
    }

    let visible_skipped = if opts.show_ignored { skipped.as_slice() } else { &[] };
    let ignored_view = if opts.show_ignored {
        IgnoredVisibility::Show
    } else {
        IgnoredVisibility::Hide
    };

    let view = StreamView {
        file,
        stream: &stream,
        patterns: &plan.tokens,
        skipped: visible_skipped,
        ignored: ignored_view,
        color: opts.color,
    };

    render_stream(&view, io);
}

enum IgnoredVisibility {
    Hide,
    Show,
}

struct StreamView<'a> {
    file: &'a SourceFile,
    stream: &'a TokenStream,
    patterns: &'a [rspot_core::TokenDef],
    skipped: &'a [SkippedSpan],
    ignored: IgnoredVisibility,
    color: bool,
}

enum EntryKind<'a> {
    Token(&'a TokenPattern),
    Skipped(SkippedKind),
    Unknown,
}

struct StreamEntry<'a> {
    span: Span,
    kind: EntryKind<'a>,
}

fn render_stream(view: &StreamView<'_>, io: &mut CommandIo<'_>) {
    let entries = collect_stream_entries(view.stream, view.patterns, view.skipped);

    if !entries.is_empty() {
        let _ = writeln!(io.stdout, "{}\n", format_stream_table(view.file, &entries, view.color));
    }

    match view.ignored {
        IgnoredVisibility::Show => {
            let _ = writeln!(
                io.stdout,
                "Tokenized {}: {} token(s), {} unknown span(s), {} ignored span(s).",
                view.file.path(),
                view.stream.len(),
                view.stream.unknown_spans().len(),
                view.skipped.len()
            );
        }
        IgnoredVisibility::Hide => {
            let _ = writeln!(
                io.stdout,
                "Tokenized {}: {} token(s), {} unknown span(s).",
                view.file.path(),
                view.stream.len(),
                view.stream.unknown_spans().len()
            );
        }
    }
}

fn collect_stream_entries<'a>(
    stream: &TokenStream,
    patterns: &'a [rspot_core::TokenDef],
    skipped: &[SkippedSpan],
) -> Vec<StreamEntry<'a>> {
    let mut entries = Vec::with_capacity(stream.len() + stream.unknown_spans().len() + skipped.len());

    entries.extend(stream.tokens().iter().filter_map(|token| {
        let def = patterns.iter().find(|def| def.id == token.id)?;

        Some(StreamEntry {
            span: token.span,
            kind: EntryKind::Token(&def.pattern),
        })
    }));
    entries.extend(stream.unknown_spans().iter().map(|&span| StreamEntry {
        span,
        kind: EntryKind::Unknown,
    }));
    entries.extend(skipped.iter().map(|item| StreamEntry {
        span: item.span,
        kind: EntryKind::Skipped(item.kind),
    }));
    entries.sort_by_key(|entry| entry.span.start);

    entries
}

fn format_stream_table(file: &SourceFile, entries: &[StreamEntry<'_>], color: bool) -> String {
    let header_style = Style::new().bold();
    let token_style = Style::new().fg(Color::Cyan);
    let ignored_style = Style::new().fg(Color::Yellow);
    let unknown_style = Style::new().fg(Color::BrightBlack);
    let mut table = Table::new().column_gap(2).headers([
        header_style.paint("KIND", color),
        header_style.paint("LOCATION", color),
        header_style.paint("SPAN", color),
        header_style.paint("TEXT", color),
    ]);

    for entry in entries {
        let pos = file.position(entry.span.start);
        let location = format!("{}@{}:{}", file.path(), pos.line, pos.column);
        let span_text = format!("{}..{}", entry.span.start, entry.span.end);
        let preview = escape_preview(entry.span.slice(file.text()));
        let kind = match entry.kind {
            EntryKind::Token(pattern) => token_style.paint(&format_pattern(pattern), color),
            EntryKind::Skipped(SkippedKind::Comment) => ignored_style.paint("ignored comment", color),
            EntryKind::Skipped(SkippedKind::String) => ignored_style.paint("ignored string", color),
            EntryKind::Skipped(SkippedKind::Interpolation) => ignored_style.paint("ignored interpolation", color),
            EntryKind::Unknown => unknown_style.paint("unknown", color),
        };

        table.row([kind, location, span_text, preview]);
    }

    table.render()
}
