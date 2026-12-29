// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for the public `rspot-ansi` API.
use std::collections::HashSet;
use std::process::Command;

use rspot_ansi::{AnsiMode, Color, Style, strip_ansi, visible_width};

// ---------------------------------------------------------------------------------------------------------------------
// Color
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn fg_code_all_standard_and_bright_colors_returns_sgr_codes() {
    // Arrange.
    let cases = [
        (Color::Black, 30),
        (Color::Red, 31),
        (Color::Green, 32),
        (Color::Yellow, 33),
        (Color::Blue, 34),
        (Color::Magenta, 35),
        (Color::Cyan, 36),
        (Color::White, 37),
        (Color::BrightBlack, 90),
        (Color::BrightRed, 91),
        (Color::BrightGreen, 92),
        (Color::BrightYellow, 93),
        (Color::BrightBlue, 94),
        (Color::BrightMagenta, 95),
        (Color::BrightCyan, 96),
        (Color::BrightWhite, 97),
    ];

    // Act.
    let actual: Vec<(Color, u8)> = cases.iter().map(|(color, _)| (*color, color.fg_code())).collect();

    // Assert.
    assert_eq!(actual, cases);
}

#[test]
fn bg_code_all_standard_and_bright_colors_returns_fg_plus_ten() {
    // Arrange.
    let cases = [
        (Color::Black, 40),
        (Color::Red, 41),
        (Color::Green, 42),
        (Color::Yellow, 43),
        (Color::Blue, 44),
        (Color::Magenta, 45),
        (Color::Cyan, 46),
        (Color::White, 47),
        (Color::BrightBlack, 100),
        (Color::BrightRed, 101),
        (Color::BrightGreen, 102),
        (Color::BrightYellow, 103),
        (Color::BrightBlue, 104),
        (Color::BrightMagenta, 105),
        (Color::BrightCyan, 106),
        (Color::BrightWhite, 107),
    ];

    // Act.
    let actual: Vec<(Color, u8)> = cases.iter().map(|(color, _)| (*color, color.bg_code())).collect();

    // Assert.
    assert_eq!(actual, cases);
}

#[test]
fn color_hash_and_eq_distinguishes_all_variants() {
    // Arrange.
    let variants = [
        Color::Black,
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
        Color::White,
        Color::BrightBlack,
        Color::BrightRed,
        Color::BrightGreen,
        Color::BrightYellow,
        Color::BrightBlue,
        Color::BrightMagenta,
        Color::BrightCyan,
        Color::BrightWhite,
    ];

    // Act.
    let unique: HashSet<Color> = variants.into_iter().collect();

    // Assert.
    assert_eq!(unique.len(), 16);
}

// ---------------------------------------------------------------------------------------------------------------------
// Style
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn style_default_equals_new() {
    // Arrange.
    let default_style = Style::default();

    // Act.
    let new_style = Style::new();

    // Assert.
    assert_eq!(default_style, new_style);
}

#[test]
fn paint_empty_text_with_style_enabled_still_emits_escape_pair() {
    // Arrange.
    let style = Style::new().fg(Color::Red);

    // Act.
    let output = style.paint("", true);

    // Assert.
    assert_eq!(output, "\x1b[31m\x1b[0m");
}

#[test]
fn paint_repeated_fg_and_bg_calls_keep_last_color() {
    // Arrange.
    let style = Style::new()
        .fg(Color::Red)
        .fg(Color::Cyan)
        .bg(Color::Black)
        .bg(Color::BrightBlue);

    // Act.
    let output = style.paint("x", true);

    // Assert.
    assert_eq!(output, "\x1b[36;104mx\x1b[0m");
}

#[test]
fn paint_duplicate_flags_emit_each_sgr_code_once() {
    // Arrange.
    let style = Style::new().bold().bold().dim().dim().underline().underline();

    // Act.
    let output = style.paint("x", true);

    // Assert.
    assert_eq!(output, "\x1b[1;2;4mx\x1b[0m");
}

#[test]
fn paint_reverse_builder_order_emits_canonical_sgr_order() {
    // Arrange.
    let style = Style::new().bg(Color::White).fg(Color::Black).underline().dim().bold();

    // Act.
    let output = style.paint("ok", true);

    // Assert.
    assert_eq!(output, "\x1b[1;2;4;30;47mok\x1b[0m");
}

#[test]
fn paint_style_with_embedded_ansi_preserves_inner_sequence() {
    // Arrange.
    let style = Style::new().bold();
    let inner = "\x1b[32min\x1b[0m";

    // Act.
    let output = style.paint(inner, true);

    // Assert.
    assert_eq!(output, "\x1b[1m\x1b[32min\x1b[0m\x1b[0m");
}

// ---------------------------------------------------------------------------------------------------------------------
// Measure (strip_ansi / visible_width)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn strip_ansi_csi_min_final_byte_terminates_sequence() {
    // Arrange.
    let input = "\x1b[2@after";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "after");
}

#[test]
fn strip_ansi_csi_max_final_byte_terminates_sequence() {
    // Arrange.
    let input = "\x1b[200~paste";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "paste");
}

#[test]
fn strip_ansi_csi_empty_sequence_removes_markers() {
    // Arrange.
    let input = "a\x1b[mb";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "ab");
}

#[test]
fn strip_ansi_csi_intermediate_and_private_bytes_removes_full_sequence() {
    // Arrange.
    let input = "\x1b[?25lhidden\x1b[?25h\x1b[0 q";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "hidden");
}

#[test]
fn strip_ansi_csi_del_byte_does_not_terminate_sequence() {
    // Arrange.
    let input = "a\x1b[31\x7fb";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "a");
}

#[test]
fn strip_ansi_double_escape_before_csi_preserves_leading_escape() {
    // Arrange.
    let input = "\x1b\x1b[31mx\x1b[0m";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, "\x1bx");
}

#[test]
fn strip_ansi_osc_sequence_is_preserved_verbatim() {
    // Arrange.
    let input = "\x1b]0;title\x07hi";

    // Act.
    let stripped = strip_ansi(input);

    // Assert.
    assert_eq!(stripped, input);
}

#[test]
fn strip_ansi_painted_text_roundtrips_to_original() {
    // Arrange.
    let style = Style::new()
        .bold()
        .underline()
        .fg(Color::Magenta)
        .bg(Color::BrightBlack);

    let raw = "café ✓";
    let painted = style.paint(raw, true);

    // Act.
    let stripped = strip_ansi(&painted);

    // Assert.
    assert_eq!(stripped, raw);
}

#[test]
fn visible_width_wide_cjk_char_counts_as_one_scalar_value() {
    // Arrange.
    let input = "\x1b[33m界\x1b[0m";

    // Act.
    let width = visible_width(input);

    // Assert.
    assert_eq!(width, 1);
}

#[test]
fn visible_width_combining_mark_counts_separately() {
    // Arrange.
    let input = "e\u{0301}";

    // Act.
    let width = visible_width(input);

    // Assert.
    assert_eq!(width, 2);
}

#[test]
fn visible_width_control_chars_outside_csi_are_counted() {
    // Arrange.
    let input = "a\tb\nc";

    // Act.
    let width = visible_width(input);

    // Assert.
    assert_eq!(width, 5);
}

#[test]
fn visible_width_painted_text_matches_plain_width() {
    // Arrange.
    let style = Style::new().fg(Color::Green).bg(Color::Yellow).dim();
    let raw = "status: ok";
    let painted = style.paint(raw, true);

    // Act.
    let width = visible_width(&painted);

    // Assert.
    assert_eq!(width, visible_width(raw));
}

// ---------------------------------------------------------------------------------------------------------------------
// AnsiMode
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn ansi_mode_default_is_auto() {
    // Arrange.
    let expected = AnsiMode::Auto;

    // Act.
    let actual = AnsiMode::default();

    // Assert.
    assert_eq!(actual, expected);
}

#[test]
fn ansi_mode_resolve_matrix_matches_mode_contract() {
    // Arrange.
    let cases = [
        (AnsiMode::Auto, false, false, false),
        (AnsiMode::Auto, false, true, false),
        (AnsiMode::Auto, true, false, true),
        (AnsiMode::Auto, true, true, false),
        (AnsiMode::Always, false, false, true),
        (AnsiMode::Always, false, true, true),
        (AnsiMode::Always, true, false, true),
        (AnsiMode::Always, true, true, true),
        (AnsiMode::Never, false, false, false),
        (AnsiMode::Never, false, true, false),
        (AnsiMode::Never, true, false, false),
        (AnsiMode::Never, true, true, false),
    ];

    // Act.
    let actual: Vec<_> = cases
        .iter()
        .map(|(mode, is_tty, no_color, _)| (*mode, *is_tty, *no_color, mode.resolve(*is_tty, *no_color)))
        .collect();

    // Assert.
    assert_eq!(actual, cases);
}

#[test]
fn ansi_mode_auto_is_enabled_with_no_color_env_returns_false_without_tty() {
    // Arrange.
    let exe = std::env::current_exe().expect("current test executable path should exist");
    let test_name = "ansi_mode_auto_is_enabled_child_probe";

    // Act.
    let output_set = Command::new(&exe)
        .args(["--exact", test_name])
        .env("RSPOT_ANSI_PROBE", "1")
        .env("NO_COLOR", "1")
        .output()
        .expect("probe subprocess with NO_COLOR=1 should run");

    let output_empty = Command::new(&exe)
        .args(["--exact", test_name])
        .env("RSPOT_ANSI_PROBE", "1")
        .env("NO_COLOR", "")
        .output()
        .expect("probe subprocess with NO_COLOR='' should run");

    // Assert.
    assert!(output_set.status.success() && output_empty.status.success());
}

#[test]
fn ansi_mode_auto_is_enabled_child_probe() {
    if std::env::var_os("RSPOT_ANSI_PROBE").is_none() {
        return;
    }

    // Arrange.
    let mode = AnsiMode::Auto;

    // Act.
    let enabled = mode.is_enabled();

    // Assert.
    assert!(!enabled);
}
