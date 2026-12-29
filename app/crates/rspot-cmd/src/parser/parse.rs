// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hand-written parser for CLI arguments, flags, subcommands, and `--` terminators.
use super::{ParseError, ParsedArgs};
use crate::{CommandSpec, FlagKind, FlagSpec};

/// Parses `raw_args` against `root` and returns structured [`ParsedArgs`].
pub fn parse_args(root: &CommandSpec, raw_args: &[String]) -> Result<ParsedArgs, ParseError> {
    let resolved = resolve_command(root, raw_args);
    let mut parser = ArgParser::new(resolved);

    parser.parse_remaining()?;
    validate_positionals(parser.command, parser.parsed.positionals())?;

    Ok(parser.parsed)
}

struct ResolvedCommand<'a, 'b> {
    command: &'a CommandSpec,
    path: Vec<&'static str>,
    remaining: &'b [String],
}

struct ArgParser<'a, 'b> {
    command: &'a CommandSpec,
    args: &'b [String],
    index: usize,
    parsed: ParsedArgs,
}

impl<'a, 'b> ArgParser<'a, 'b> {
    fn new(resolved: ResolvedCommand<'a, 'b>) -> Self {
        Self {
            command: resolved.command,
            args: resolved.remaining,
            index: 0,
            parsed: ParsedArgs::new(resolved.path),
        }
    }

    fn parse_remaining(&mut self) -> Result<(), ParseError> {
        let mut after_terminator = false;

        while let Some(token) = self.args.get(self.index) {
            if after_terminator {
                self.push_positional(token);

                continue;
            }

            if token == "--" {
                after_terminator = true;

                self.index += 1;

                continue;
            }

            if let Some(long) = token.strip_prefix("--") {
                self.parse_long_flag(long)?;

                continue;
            }

            if let Some(short) = token.strip_prefix('-').filter(|value| !value.is_empty()) {
                self.parse_short_token(token, short)?;

                continue;
            }

            self.push_positional(token);
        }

        Ok(())
    }

    fn parse_short_token(&mut self, token: &str, short: &str) -> Result<(), ParseError> {
        let mut chars = short.chars();
        let (Some(alias), None) = (chars.next(), chars.next()) else {
            return Err(ParseError::UnknownFlag(token.to_string()));
        };

        self.parse_short_flag(alias)
    }

    fn push_positional(&mut self, token: &str) {
        self.parsed.push_positional(token.to_string());
        self.index += 1;
    }

    fn parse_long_flag(&mut self, raw_flag: &str) -> Result<(), ParseError> {
        let (name, inline_value) = match raw_flag.split_once('=') {
            Some((key, value)) => (key, Some(value)),
            None => (raw_flag, None),
        };

        let spec = self
            .command
            .find_long_flag(name)
            .ok_or_else(|| ParseError::UnknownFlag(format!("--{name}")))?;

        self.apply_flag(spec, inline_value)
    }

    fn parse_short_flag(&mut self, alias: char) -> Result<(), ParseError> {
        let spec = self
            .command
            .find_short_flag(alias)
            .ok_or_else(|| ParseError::UnknownFlag(format!("-{alias}")))?;

        self.apply_flag(spec, None)
    }

    fn apply_flag(&mut self, spec: &FlagSpec, inline_value: Option<&str>) -> Result<(), ParseError> {
        match spec.kind {
            FlagKind::Bool => self.apply_bool_flag(spec.long, inline_value),
            FlagKind::Value => self.apply_value_flag(spec.long, inline_value),
        }
    }

    fn apply_bool_flag(&mut self, name: &'static str, inline_value: Option<&str>) -> Result<(), ParseError> {
        if inline_value.is_some() {
            return Err(ParseError::UnexpectedFlagValue(name));
        }

        self.parsed.set_flag(name);
        self.index += 1;

        Ok(())
    }

    fn apply_value_flag(&mut self, name: &'static str, inline_value: Option<&str>) -> Result<(), ParseError> {
        if let Some(value) = inline_value {
            self.parsed.set_option(name, value.to_string());
            self.index += 1;

            return Ok(());
        }

        let value = self.args.get(self.index + 1).ok_or(ParseError::MissingValue(name))?;

        self.parsed.set_option(name, value.clone());
        self.index += 2;

        Ok(())
    }
}

fn resolve_command<'a, 'b>(root: &'a CommandSpec, raw_args: &'b [String]) -> ResolvedCommand<'a, 'b> {
    let mut current = root;
    let mut path = vec![root.name];
    let mut consumed = 0;

    while let Some(next) = raw_args.get(consumed) {
        let Some(sub) = current.find_subcommand(next) else {
            break;
        };

        path.push(sub.name);
        current = sub;
        consumed += 1;
    }

    ResolvedCommand {
        command: current,
        path,
        remaining: &raw_args[consumed..],
    }
}

fn validate_positionals(command: &CommandSpec, positionals: &[String]) -> Result<(), ParseError> {
    if let Some(extra) = positionals.get(command.args.len()) {
        return Err(ParseError::UnexpectedArg(extra.clone()));
    }

    for (index, arg) in command.args.iter().enumerate() {
        if arg.required && index >= positionals.len() {
            return Err(ParseError::MissingArg(arg.name));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ParseError, parse_args};
    use crate::{ArgSpec, CommandSpec, FlagSpec};

    fn sample_cli() -> CommandSpec {
        let analyze = CommandSpec::new("analyze", "Analyze files.")
            .arg(ArgSpec::required("def", "Definition file."))
            .arg(ArgSpec::optional("dir", "Target directory."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color.").short('n'))
            .flag(FlagSpec::option("format", "Output format.").short('f'));

        CommandSpec::new("rspot", "Static analyzer.")
            .flag(FlagSpec::flag("help", "Show help.").short('h'))
            .subcommand(analyze)
    }

    fn owned(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_string()).collect()
    }

    #[test]
    fn parse_args_subcommand_records_command_path() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.command_path(), &["rspot", "analyze"]);
    }

    #[test]
    fn parse_args_positional_values_preserves_order() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "src"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.positionals(), &["rules.rspot", "src"]);
    }

    #[test]
    fn parse_args_long_bool_flag_sets_flag() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "--no-color"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert!(parsed.has_flag("no-color"));
    }

    #[test]
    fn parse_args_short_bool_flag_sets_long_flag() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "-n"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert!(parsed.has_flag("no-color"));
    }

    #[test]
    fn parse_args_option_with_separate_value_stores_value() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "--format", "json", "rules.rspot"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.option("format"), Some("json"));
    }

    #[test]
    fn parse_args_option_with_inline_equals_stores_value() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "--format=sarif", "rules.rspot"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.option("format"), Some("sarif"));
    }

    #[test]
    fn parse_args_short_option_stores_value() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "-f", "json", "rules.rspot"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.option("format"), Some("json"));
    }

    #[test]
    fn parse_args_after_terminator_treats_dash_arg_as_positional() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "--", "--not-a-flag"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.positionals(), &["--not-a-flag"]);
    }

    #[test]
    fn parse_args_unknown_flag_returns_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "--bogus"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::UnknownFlag("--bogus".to_string()));
    }

    #[test]
    fn parse_args_multi_char_short_flag_returns_unknown_flag_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "-bogus"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::UnknownFlag("-bogus".to_string()));
    }

    #[test]
    fn parse_args_lone_dash_is_treated_as_positional() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "-"]);

        // Act.
        let parsed = parse_args(&cli, &args).unwrap();

        // Assert.
        assert_eq!(parsed.positionals(), &["-"]);
    }

    #[test]
    fn parse_args_missing_option_value_returns_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "--format"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::MissingValue("format"));
    }

    #[test]
    fn parse_args_bool_flag_with_inline_value_returns_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "--no-color=true"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::UnexpectedFlagValue("no-color"));
    }

    #[test]
    fn parse_args_missing_required_arg_returns_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::MissingArg("def"));
    }

    #[test]
    fn parse_args_extra_positional_arg_returns_error() {
        // Arrange.
        let cli = sample_cli();
        let args = owned(&["analyze", "rules.rspot", "src", "extra"]);

        // Act.
        let err = parse_args(&cli, &args).unwrap_err();

        // Assert.
        assert_eq!(err, ParseError::UnexpectedArg("extra".to_string()));
    }
}
