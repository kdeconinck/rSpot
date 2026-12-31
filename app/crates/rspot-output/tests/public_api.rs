// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for the public `rspot-output` API.
use std::collections::HashSet;

use rspot_ansi::{Color, Style};
use rspot_output::{Alignment, Column, Table, TreeNode, render_indented};

// ---------------------------------------------------------------------------------------------------------------------
// Alignment
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn alignment_default_is_left() {
    // Arrange.
    let expected = Alignment::Left;

    // Act.
    let actual = Alignment::default();

    // Assert.
    assert_eq!(actual, expected);
}

#[test]
fn alignment_hash_and_eq_distinguishes_variants() {
    // Arrange.
    let variants = [Alignment::Left, Alignment::Right, Alignment::Left];

    // Act.
    let unique: HashSet<Alignment> = variants.into_iter().collect();

    // Assert.
    assert_eq!(unique.len(), 2);
}

// ---------------------------------------------------------------------------------------------------------------------
// Column
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn column_left_sets_header_and_left_alignment() {
    // Arrange.
    let expected = Column {
        header: "Name".to_string(),
        alignment: Alignment::Left,
    };

    // Act.
    let actual = Column::left("Name");

    // Assert.
    assert_eq!(actual, expected);
}

#[test]
fn column_right_sets_header_and_right_alignment() {
    // Arrange.
    let expected = Column {
        header: String::new(),
        alignment: Alignment::Right,
    };

    // Act.
    let actual = Column::right("");

    // Assert.
    assert_eq!(actual, expected);
}

// ---------------------------------------------------------------------------------------------------------------------
// Table
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn table_default_equals_new() {
    // Arrange.
    let default_table = Table::default();

    // Act.
    let new_table = Table::new();

    // Assert.
    assert_eq!(default_table, new_table);
}

#[test]
fn render_empty_row_without_headers_returns_empty_string() {
    // Arrange.
    let mut table = Table::new();

    table.row([] as [&str; 0]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "");
}

#[test]
fn render_empty_row_with_headers_pads_before_final_left_column() {
    // Arrange.
    let mut table = Table::new().headers(["AA", "B"]);

    table.row([] as [&str; 0]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "AA  B\n    ");
}

#[test]
fn render_single_left_column_omits_gap_and_trailing_spaces() {
    // Arrange.
    let mut table = Table::new().headers(["Name"]).column_gap(5);

    table.row(["a"]).row(["longer"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "Name\na\nlonger");
}

#[test]
fn render_single_right_column_pads_every_cell_to_width() {
    // Arrange.
    let mut table = Table::new().columns([Column::right("N")]);

    table.row(["7"]).row(["120"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "  N\n  7\n120");
}

#[test]
fn render_headers_replaced_by_columns_uses_latest_spec() {
    // Arrange.
    let mut table = Table::new()
        .headers(["OldA", "OldB"])
        .columns([Column::right("X"), Column::left("Y")]);

    table.row(["1", "ok"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "X  Y\n1  ok");
}

#[test]
fn render_empty_headers_after_setting_headers_omits_header_row() {
    // Arrange.
    let mut table = Table::new().headers(["A", "B"]).headers([] as [&str; 0]);
    table.row(["x", "yy"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "x  yy");
}

#[test]
fn render_right_aligned_styled_cell_pads_using_visible_width() {
    // Arrange.
    let ok = Style::new().bold().fg(Color::Green).paint("7", true);
    let mut table = Table::new().columns([Column::right("Count")]);

    table.row([ok.as_str()]).row(["123456"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, " Count\n     \x1b[1;32m7\x1b[0m\n123456");
}

#[test]
fn render_styled_header_aligns_against_plain_rows() {
    // Arrange.
    let header = Style::new().underline().paint("Id", true);
    let mut table = Table::new().headers([header.as_str(), "Val"]);

    table.row(["1234", "x"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "\x1b[4mId\x1b[0m    Val\n1234  x");
}

#[test]
fn render_utf8_cells_align_by_unicode_scalar_count() {
    // Arrange.
    let mut table = Table::new().headers(["Key", "Val"]);

    table.row(["café", "1"]);
    table.row(["a", "2"]);

    // Act.
    let output = table.render();

    // Assert.
    assert_eq!(output, "Key   Val\ncafé  1\na     2");
}

#[test]
fn render_embedded_newline_in_cell_is_emitted_verbatim() {
    // Arrange.
    let mut table = Table::new().headers(["A", "B"]);

    table.row(["x\ny", "z"]);

    // Act.
    let output = table.render();

    // Assert.
    // TODO: verify quirk — embedded newlines count as visible width and are not split across table rows.
    assert_eq!(output, "A    B\nx\ny  z");
}

#[test]
fn render_called_twice_returns_identical_output() {
    // Arrange.
    let mut table = Table::new().headers(["A", "B"]);

    table.row(["1", "2"]);

    // Act.
    let first = table.render();
    let second = table.render();

    // Assert.
    assert_eq!(first, second);
}

// ---------------------------------------------------------------------------------------------------------------------
// render_indented
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn render_indented_zero_spaces_joins_with_newlines() {
    // Arrange.
    let lines = ["one", "two"];

    // Act.
    let output = render_indented("Head", &lines, 0);

    // Assert.
    assert_eq!(output, "Head\none\ntwo");
}

#[test]
fn render_indented_empty_header_and_empty_lines_returns_empty_string() {
    // Arrange.
    let lines: [&str; 0] = [];

    // Act.
    let output = render_indented("", &lines, 4);

    // Assert.
    assert_eq!(output, "");
}

#[test]
fn render_indented_empty_header_with_lines_starts_with_newline() {
    // Arrange.
    let lines = ["a", "b"];

    // Act.
    let output = render_indented("", &lines, 2);

    // Assert.
    assert_eq!(output, "\n  a\n  b");
}

#[test]
fn render_indented_empty_line_element_still_receives_indent() {
    // Arrange.
    let lines = ["first", "", "third"];

    // Act.
    let output = render_indented("H", &lines, 2);

    // Assert.
    // TODO: verify quirk — empty lines still emit trailing indentation spaces.
    assert_eq!(output, "H\n  first\n  \n  third");
}

#[test]
fn render_indented_embedded_newline_is_not_reindented() {
    // Arrange.
    let lines = ["a\nb"];

    // Act.
    let output = render_indented("H", &lines, 2);

    // Assert.
    // TODO: verify quirk — embedded newlines inside a line item are not indented.
    assert_eq!(output, "H\n  a\nb");
}

// ---------------------------------------------------------------------------------------------------------------------
// TreeNode
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn render_single_child_uses_last_branch_connector() {
    // Arrange.
    let root = TreeNode::new("root").child(TreeNode::new("only"));

    // Act.
    let output = root.render();

    // Assert.
    assert_eq!(output, "root\n└── only");
}

#[test]
fn render_three_level_tree_mixes_continuation_bars_and_spaces() {
    // Arrange.
    let root = TreeNode::new("root")
        .child(
            TreeNode::new("a")
                .child(TreeNode::new("a1").child(TreeNode::new("a1i")))
                .child(TreeNode::new("a2").child(TreeNode::new("a2i"))),
        )
        .child(TreeNode::new("b").child(TreeNode::new("b1")));

    // Act.
    let output = root.render();

    // Assert.
    assert_eq!(
        output,
        concat!(
            "root\n",
            "├── a\n",
            "│   ├── a1\n",
            "│   │   └── a1i\n",
            "│   └── a2\n",
            "│       └── a2i\n",
            "└── b\n",
            "    └── b1",
        )
    );
}

#[test]
fn render_styled_node_label_preserves_ansi_sequences() {
    // Arrange.
    let label = Style::new().fg(Color::Cyan).paint("leaf", true);
    let root = TreeNode::new("root").child(TreeNode::new(label));

    // Act.
    let output = root.render();

    // Assert.
    assert_eq!(output, "root\n└── \x1b[36mleaf\x1b[0m");
}

#[test]
fn render_multiline_label_emits_continuation_line_without_prefix() {
    // Arrange.
    let root = TreeNode::new("root").child(TreeNode::new("line1\nline2"));

    // Act.
    let output = root.render();

    // Assert.
    // TODO: verify quirk — embedded newlines in labels are not prefixed with tree connectors.
    assert_eq!(output, "root\n└── line1\nline2");
}

#[test]
fn tree_node_render_called_twice_returns_identical_output() {
    // Arrange.
    let root = TreeNode::new("root").child(TreeNode::new("child"));

    // Act.
    let first = root.render();
    let second = root.render();

    // Assert.
    assert_eq!(first, second);
}

#[test]
fn write_multiline_output_indents_nonempty_lines() {
    // Arrange.
    use std::io::Write;
    let mut output = Vec::new();
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 2);

    // Act.
    writer.write_all(b"heading\n\n  child\nfooter\n").unwrap();

    // Assert.
    assert_eq!(output, b"  heading\n\n    child\n  footer\n");
}

#[test]
fn write_fragmented_output_indents_each_line_once() {
    // Arrange.
    use std::io::Write;
    let mut output = Vec::new();
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 2);

    // Act.
    for fragment in ["\x1b[", "1m", "Title", "\x1b[0m", "\n", "next"] {
        writer.write_all(fragment.as_bytes()).unwrap();
    }

    // Assert.
    assert_eq!(output, b"  \x1b[1mTitle\x1b[0m\n  next");
}

#[test]
fn write_empty_buffer_does_not_add_indentation() {
    // Arrange.
    use std::io::Write;
    let mut output = Vec::new();
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 2);

    // Act.
    writer.write_all(b"").unwrap();

    // Assert.
    assert!(output.is_empty());
}

#[test]
fn write_zero_indent_preserves_bytes() {
    // Arrange.
    use std::io::Write;
    let mut output = Vec::new();
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 0);

    // Act.
    writer.write_all("└── item\n\n  detail".as_bytes()).unwrap();

    // Assert.
    assert_eq!(output, "└── item\n\n  detail".as_bytes());
}

#[test]
fn write_short_inner_writes_preserves_indentation() {
    // Arrange.
    use std::io::{self, Write};
    struct ShortWriter(Vec<u8>);

    impl Write for ShortWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let end = buf.len().min(1);
            self.0.extend_from_slice(&buf[..end]);
            Ok(end)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut output = ShortWriter(Vec::new());
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 2);

    // Act.
    writer.write_all(b"one\ntwo\n").unwrap();

    // Assert.
    assert_eq!(output.0, b"  one\n  two\n");
}

#[test]
fn flush_inner_error_is_returned() {
    // Arrange.
    use std::io::{self, Write};
    struct FailingFlush;

    impl Write for FailingFlush {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    let mut output = FailingFlush;
    let mut writer = rspot_output::IndentedWriter::new(&mut output, 2);

    // Act.
    let error = writer.flush().unwrap_err();

    // Assert.
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
}
