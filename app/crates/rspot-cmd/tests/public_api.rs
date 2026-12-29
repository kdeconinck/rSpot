// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for the public `rspot-cmd` API.
use std::collections::HashSet;
use std::error::Error;
use std::process::ExitCode;

use rspot_cmd::{
    ArgSpec, Command, CommandIo, CommandSpec, FlagKind, FlagSpec, ParseError, ParsedArgs, Router, format_help,
    format_usage, parse_args,
};

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_string()).collect()
}

fn sample_cli() -> CommandSpec {
    let analyze = CommandSpec::new("analyze", "Analyze files.")
        .arg(ArgSpec::required("def", "Definition file."))
        .arg(ArgSpec::optional("dir", "Target directory."))
        .flag(FlagSpec::flag("verbose", "Enable verbose logs.").short('v'))
        .flag(FlagSpec::option("format", "Output format.").short('f'));

    CommandSpec::new("rspot", "Static analyzer.")
        .flag(FlagSpec::flag("version", "Show version.").short('V'))
        .subcommand(analyze)
}

struct EchoCommand;

impl Command for EchoCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("echo", "Print input.")
            .arg(ArgSpec::required("text", "Text to print."))
            .flag(FlagSpec::flag("quiet", "Suppress prefix.").short('q'))
            .flag(FlagSpec::option("label", "Prefix label.").short('l'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let text = &args.positionals()[0];

        if let Some(label) = args.option("label").filter(|_| !args.has_flag("quiet")) {
            let _ = writeln!(io.stdout, "{label}: {text}");
        } else {
            let _ = writeln!(io.stdout, "{text}");
        }

        ExitCode::from(0)
    }
}

struct ExitCodeCommand;

impl Command for ExitCodeCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("fail", "Exit with status 2.")
    }

    fn run(&self, _args: &ParsedArgs, _io: &mut CommandIo<'_>) -> ExitCode {
        ExitCode::from(2)
    }
}

fn run_router(router: &Router, args: &[&str], color: bool) -> (ExitCode, String, String) {
    let owned_args = owned(args);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = {
        let mut io = CommandIo {
            stdout: &mut stdout,
            stderr: &mut stderr,
            color,
        };

        router.dispatch(&owned_args, &mut io)
    };

    (
        code,
        String::from_utf8(stdout).expect("stdout should be valid UTF-8"),
        String::from_utf8(stderr).expect("stderr should be valid UTF-8"),
    )
}

// ---------------------------------------------------------------------------------------------------------------------
// Spec (ArgSpec, FlagKind, FlagSpec, CommandSpec)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn arg_spec_required_and_optional_set_expected_fields() {
    // Arrange.
    let required = ArgSpec::required("def", "Definition file.");

    // Act.
    let optional = ArgSpec::optional("dir", "Target directory.");

    // Assert.
    assert!(required.required && !optional.required && required.name == "def" && optional.name == "dir");
}

#[test]
fn flag_kind_hash_and_eq_distinguishes_variants() {
    // Arrange.
    let variants = [FlagKind::Bool, FlagKind::Value, FlagKind::Bool];

    // Act.
    let unique: HashSet<FlagKind> = variants.into_iter().collect();

    // Assert.
    assert_eq!(unique.len(), 2);
}

#[test]
fn flag_spec_builders_set_kind_and_short_alias() {
    // Arrange.
    let flag = FlagSpec::flag("verbose", "Verbose.").short('v');

    // Act.
    let option = FlagSpec::option("format", "Format.");

    // Assert.
    assert!(
        flag.kind == FlagKind::Bool
            && flag.short == Some('v')
            && option.kind == FlagKind::Value
            && option.short.is_none()
    );
}

#[test]
fn command_spec_find_methods_return_none_when_missing() {
    // Arrange.
    let spec = CommandSpec::new("app", "Summary.");

    // Act.
    let missing = (
        spec.find_subcommand("nope"),
        spec.find_long_flag("nope"),
        spec.find_short_flag('x'),
    );

    // Assert.
    assert_eq!(missing, (None, None, None));
}

// ---------------------------------------------------------------------------------------------------------------------
// Parser (ParseError, ParsedArgs, parse_args)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn parse_error_display_formats_all_variants() {
    // Arrange.
    let cases = [
        (ParseError::UnknownFlag("--x".to_string()), "Unknown flag '--x'."),
        (ParseError::MissingValue("format"), "Flag '--format' requires a value."),
        (
            ParseError::UnexpectedFlagValue("verbose"),
            "Flag '--verbose' does not take a value.",
        ),
        (ParseError::MissingArg("def"), "Missing required argument '<def>'."),
        (
            ParseError::UnexpectedArg("extra".to_string()),
            "Unexpected argument 'extra'.",
        ),
    ];

    // Act.
    let actual: Vec<String> = cases.iter().map(|(err, _)| err.to_string()).collect();

    // Assert.
    let expected: Vec<String> = cases.iter().map(|(_, msg)| (*msg).to_string()).collect();

    assert_eq!(actual, expected);
}

#[test]
fn parse_error_implements_std_error_with_no_source() {
    // Arrange.
    let err = ParseError::MissingValue("format");

    // Act.
    let source = err.source();

    // Assert.
    assert!(source.is_none());
}

#[test]
fn parse_args_empty_input_on_root_returns_root_path() {
    // Arrange.
    let cli = sample_cli();
    let args: Vec<String> = Vec::new();

    // Act.
    let parsed = parse_args(&cli, &args).expect("empty args should parse");

    // Assert.
    assert_eq!(parsed.command_path(), &["rspot"]);
}

#[test]
fn parse_args_nested_subcommands_records_full_command_path() {
    // Arrange.
    let migrate = CommandSpec::new("migrate", "Run migrations.").arg(ArgSpec::required("name", "Migration."));
    let db = CommandSpec::new("db", "Database tools.").subcommand(migrate);
    let root = CommandSpec::new("app", "App.").subcommand(db);
    let args = owned(&["db", "migrate", "init"]);

    // Act.
    let parsed = parse_args(&root, &args).expect("nested subcommand should parse");

    // Assert.
    assert_eq!(parsed.command_path(), &["app", "db", "migrate"]);
}

#[test]
fn parse_args_repeated_bool_flag_remains_set_once() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "--verbose", "-v", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("repeated bool flag should parse");

    // Assert.
    assert!(parsed.has_flag("verbose") && !parsed.has_flag("missing"));
}

#[test]
fn parse_args_repeated_option_keeps_last_value() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "--format", "json", "-f", "sarif", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("repeated option should parse");

    // Assert.
    assert_eq!(parsed.option("format"), Some("sarif"));
}

#[test]
fn parse_args_absent_option_returns_none() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("args should parse");

    // Assert.
    assert_eq!(parsed.option("format"), None);
}

#[test]
fn parse_args_inline_option_with_empty_value_stores_empty_string() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "--format=", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("empty inline option should parse");

    // Assert.
    assert_eq!(parsed.option("format"), Some(""));
}

#[test]
fn parse_args_inline_option_preserves_embedded_equals() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "--format=a=b=c", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("inline option with '=' should parse");

    // Assert.
    assert_eq!(parsed.option("format"), Some("a=b=c"));
}

#[test]
fn parse_args_option_value_starting_with_dash_is_consumed_as_value() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "--format", "--not-a-flag", "rules.rspot"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("dash-prefixed option value should parse");

    // Assert.
    assert_eq!(parsed.option("format"), Some("--not-a-flag"));
}

#[test]
fn parse_args_short_option_missing_value_returns_missing_value() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "rules.rspot", "-f"]);

    // Act.
    let err = parse_args(&cli, &args).expect_err("missing short option value should fail");

    // Assert.
    assert_eq!(err, ParseError::MissingValue("format"));
}

#[test]
fn parse_args_unknown_short_flag_returns_unknown_flag_error() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "rules.rspot", "-z"]);

    // Act.
    let err = parse_args(&cli, &args).expect_err("unknown short flag should fail");

    // Assert.
    assert_eq!(err, ParseError::UnknownFlag("-z".to_string()));
}

#[test]
fn parse_args_unknown_long_flag_with_inline_value_strips_value_in_error() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "rules.rspot", "--bogus=123"]);

    // Act.
    let err = parse_args(&cli, &args).expect_err("unknown long flag should fail");

    // Assert.
    // TODO: verify quirk — inline '=value' is dropped from UnknownFlag diagnostic name.
    assert_eq!(err, ParseError::UnknownFlag("--bogus".to_string()));
}

#[test]
fn parse_args_terminator_with_no_trailing_args_succeeds() {
    // Arrange.
    let cli = sample_cli();
    let args = owned(&["analyze", "rules.rspot", "--"]);

    // Act.
    let parsed = parse_args(&cli, &args).expect("trailing terminator should parse");

    // Assert.
    assert_eq!(parsed.positionals(), &["rules.rspot"]);
}

#[test]
fn parse_args_required_positional_after_optional_reports_missing_arg() {
    // Arrange.
    let cli = CommandSpec::new("cmd", "Summary.")
        .arg(ArgSpec::optional("first", "Optional."))
        .arg(ArgSpec::required("second", "Required."));

    let args = owned(&["only-one"]);

    // Act.
    let err = parse_args(&cli, &args).expect_err("missing later required arg should fail");

    // Assert.
    assert_eq!(err, ParseError::MissingArg("second"));
}

// ---------------------------------------------------------------------------------------------------------------------
// Help (format_help, format_usage)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn format_help_root_renders_full_plain_output() {
    // Arrange.
    let root = sample_cli();

    // Act.
    let output = format_help(&root, &["rspot"], false);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "rspot - Static analyzer.\n\n",
            "Usage: rspot <COMMAND>\n\n",
            "Commands:\n",
            "  analyze  Analyze files.\n\n",
            "Options:\n",
            "  -V, --version  Show version.\n",
            "  -h, --help     Show help.",
        )
    );
}

#[test]
fn format_help_leaf_without_args_or_flags_omits_arguments_and_shows_help_flag() {
    // Arrange.
    let leaf = CommandSpec::new("ping", "Check health.");

    // Act.
    let output = format_help(&leaf, &["rspot", "ping"], false);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "rspot ping - Check health.\n\n",
            "Usage: rspot ping [OPTIONS]\n\n",
            "Options:\n",
            "  -h, --help  Show help.",
        )
    );
}

#[test]
fn format_help_subcommand_with_color_styles_headings_and_items() {
    // Arrange.
    let sub = CommandSpec::new("run", "Run checks.");
    let root = CommandSpec::new("rspot", "Analyzer.").subcommand(sub);

    // Act.
    let output = format_help(&root, &["rspot"], true);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "\x1b[1;36mrspot\x1b[0m - Analyzer.\n\n",
            "\x1b[1;36mUsage:\x1b[0m rspot <COMMAND>\n\n",
            "\x1b[1;36mCommands:\x1b[0m\n",
            "  \x1b[32mrun\x1b[0m  Run checks.\n\n",
            "\x1b[1;36mOptions:\x1b[0m\n",
            "  \x1b[32m-h, --help\x1b[0m  Show help.",
        )
    );
}

#[test]
fn format_usage_with_subcommands_and_args_shows_only_command_placeholder() {
    // Arrange.
    let root = CommandSpec::new("rspot", "Analyzer.")
        .arg(ArgSpec::required("ignored", "Ignored."))
        .subcommand(CommandSpec::new("run", "Run."));

    // Act.
    let output = format_usage(&root, &["rspot"], false);

    // Assert.
    // TODO: verify quirk — positional args on a parent command are omitted from Usage line.
    assert_eq!(output, "Usage: rspot <COMMAND>");
}

#[test]
fn format_usage_leaf_with_color_styles_usage_heading() {
    // Arrange.
    let leaf = CommandSpec::new("run", "Run.")
        .arg(ArgSpec::required("def", "Def."))
        .arg(ArgSpec::optional("dir", "Dir."));

    // Act.
    let output = format_usage(&leaf, &["rspot", "run"], true);

    // Assert.
    assert_eq!(output, "\x1b[1;36mUsage:\x1b[0m rspot run [OPTIONS] <def> [dir]");
}

// ---------------------------------------------------------------------------------------------------------------------
// Dispatch (CommandIo, Router)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn command_io_write_error_formats_plain_and_colored_badges() {
    // Arrange.
    let mut plain_err = Vec::new();
    let mut color_err = Vec::new();
    let mut sink = Vec::new();

    // Act.
    CommandIo {
        stdout: &mut sink,
        stderr: &mut plain_err,
        color: false,
    }
    .write_error("boom");

    CommandIo {
        stdout: &mut sink,
        stderr: &mut color_err,
        color: true,
    }
    .write_error("boom");

    // Assert.
    assert_eq!(
        (
            String::from_utf8(plain_err).expect("UTF-8"),
            String::from_utf8(color_err).expect("UTF-8"),
        ),
        (
            "[Error]: boom\n".to_string(),
            "\x1b[1;31m[Error]\x1b[0m: boom\n".to_string(),
        )
    );
}

#[test]
fn router_spec_contains_registered_subcommands() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.")
        .register(EchoCommand)
        .register(ExitCodeCommand);

    // Act.
    let spec = router.spec();

    // Assert.
    assert!(spec.find_subcommand("echo").is_some() && spec.find_subcommand("fail").is_some());
}

#[test]
fn dispatch_empty_router_unknown_command_prints_options_usage() {
    // Arrange.
    let router = Router::new("rspot", "Empty.");

    // Act.
    let (code, stdout, stderr) = run_router(&router, &["missing"], false);

    // Assert.
    assert_eq!(
        (code, stdout, stderr),
        (
            ExitCode::FAILURE,
            String::new(),
            "Usage: rspot [OPTIONS]\n\n[Error]: Unknown command 'missing'.\n".to_string(),
        )
    );
}

#[test]
fn dispatch_short_help_flag_prints_root_and_subcommand_help() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.").register(EchoCommand);

    // Act.
    let (root_code, root_stdout, _) = run_router(&router, &["-h"], false);
    let (sub_code, sub_stdout, _) = run_router(&router, &["echo", "-h"], false);

    // Assert.
    assert!(
        root_code == ExitCode::SUCCESS
            && sub_code == ExitCode::SUCCESS
            && root_stdout.contains("Usage: rspot <COMMAND>")
            && sub_stdout.contains("Usage: rspot echo [OPTIONS] <text>")
    );
}

#[test]
fn dispatch_inline_option_value_does_not_swallow_following_help_flag() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.").register(EchoCommand);

    // Act.
    let (code, stdout, stderr) = run_router(&router, &["echo", "--label=tag", "--help"], false);

    // Assert.
    assert!(code == ExitCode::SUCCESS && stderr.is_empty() && stdout.contains("Usage: rspot echo [OPTIONS] <text>"));
}

#[test]
fn dispatch_short_bool_flag_does_not_swallow_following_help_flag() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.").register(EchoCommand);

    // Act.
    let (code, stdout, _) = run_router(&router, &["echo", "-q", "-h"], false);

    // Assert.
    assert!(code == ExitCode::SUCCESS && stdout.contains("Usage: rspot echo [OPTIONS] <text>"));
}

#[test]
fn dispatch_terminator_consumed_as_option_value_still_triggers_help() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.").register(EchoCommand);

    // Act.
    let (code, stdout, _) = run_router(&router, &["echo", "-l", "--", "--help"], false);

    // Assert.
    assert!(code == ExitCode::SUCCESS && stdout.contains("Usage: rspot echo [OPTIONS] <text>"));
}

#[test]
fn dispatch_handler_custom_exit_code_is_returned_verbatim() {
    // Arrange.
    let router = Router::new("rspot", "Analyzer.").register(ExitCodeCommand);

    // Act.
    let (code, stdout, stderr) = run_router(&router, &["fail"], false);

    // Assert.
    assert_eq!(
        (code, stdout, stderr),
        (ExitCode::from(2), String::new(), String::new())
    );
}
