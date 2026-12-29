// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! ANSI-aware vertically aligned table builder and renderer.
use rspot_ansi::visible_width;

use super::{Alignment, Column};

const DEFAULT_COLUMN_GAP: usize = 2;

/// Builds and renders a vertically aligned terminal table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    column_gap: usize,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            rows: Vec::new(),
            column_gap: DEFAULT_COLUMN_GAP,
        }
    }
}

impl Table {
    /// Creates an empty table with default two-space column padding.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets left-aligned header labels for the table.
    pub fn headers(mut self, headers: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.columns = headers.into_iter().map(Column::left).collect();

        self
    }

    /// Sets explicit column specifications (header label and alignment).
    pub fn columns(mut self, columns: impl IntoIterator<Item = Column>) -> Self {
        self.columns = columns.into_iter().collect();

        self
    }

    /// Sets the number of spaces separating adjacent columns.
    pub fn column_gap(mut self, spaces: usize) -> Self {
        self.column_gap = spaces;

        self
    }

    /// Appends a row of cell values to the table.
    pub fn row(&mut self, cells: impl IntoIterator<Item = impl Into<String>>) -> &mut Self {
        let values = cells.into_iter().map(Into::into).collect();

        self.rows.push(values);

        self
    }

    /// Renders the table with vertically aligned columns using ANSI-aware widths.
    pub fn render(&self) -> String {
        let max_row = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let col_count = self.columns.len().max(max_row);

        if col_count == 0 {
            return String::new();
        }

        let widths = self.column_widths(col_count);
        let mut output = String::new();

        if !self.columns.is_empty() {
            let header_cells = self.columns.iter().map(|col| col.header.as_str());

            self.write_row(header_cells, &widths, &mut output);
        }

        for row in &self.rows {
            if !output.is_empty() {
                output.push('\n');
            }

            self.write_row(row.iter().map(String::as_str), &widths, &mut output);
        }

        output
    }

    fn column_widths(&self, col_count: usize) -> Vec<usize> {
        let mut widths = vec![0; col_count];

        update_widths(&mut widths, self.columns.iter().map(|col| col.header.as_str()));

        for row in &self.rows {
            update_widths(&mut widths, row.iter().map(String::as_str));
        }

        widths
    }

    fn write_row<'a>(&self, mut cells: impl Iterator<Item = &'a str>, widths: &[usize], out: &mut String) {
        let last_index = widths.len() - 1;

        for (index, &width) in widths.iter().enumerate() {
            if index > 0 {
                out.extend(std::iter::repeat_n(' ', self.column_gap));
            }

            let cell = cells.next().unwrap_or("");
            let alignment = self.columns.get(index).map_or(Alignment::Left, |col| col.alignment);

            // Avoid trailing whitespace after the final left-aligned column.
            if index == last_index && alignment == Alignment::Left {
                out.push_str(cell);
            } else {
                write_padded_cell(cell, width, alignment, out);
            }
        }
    }
}

fn update_widths<'a>(widths: &mut [usize], cells: impl Iterator<Item = &'a str>) {
    for (width, cell) in widths.iter_mut().zip(cells) {
        *width = (*width).max(visible_width(cell));
    }
}

fn write_padded_cell(text: &str, width: usize, alignment: Alignment, out: &mut String) {
    let padding = width.saturating_sub(visible_width(text));

    match alignment {
        Alignment::Left => {
            out.push_str(text);
            out.extend(std::iter::repeat_n(' ', padding));
        }
        Alignment::Right => {
            out.extend(std::iter::repeat_n(' ', padding));
            out.push_str(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use rspot_ansi::{Color, Style};

    use super::{Column, Table};

    #[test]
    fn render_empty_table_returns_empty_string() {
        // Arrange.
        let table = Table::new();

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "");
    }

    #[test]
    fn render_headers_without_rows_returns_header_line() {
        // Arrange.
        let table = Table::new().headers(["A", "B"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "A  B");
    }

    #[test]
    fn render_plain_rows_aligns_columns_vertically() {
        // Arrange.
        let mut table = Table::new().headers(["Kind", "Name"]);

        table.row(["kw", "if"]);
        table.row(["ident", "count"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "Kind   Name\nkw     if\nident  count");
    }

    #[test]
    fn render_right_aligned_column_pads_leading_spaces() {
        // Arrange.
        let mut table = Table::new().columns([Column::left("Item"), Column::right("Line")]);

        table.row(["a", "7"]);
        table.row(["b", "120"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "Item  Line\na        7\nb      120");
    }

    #[test]
    fn render_custom_column_gap_separates_columns() {
        // Arrange.
        let mut table = Table::new().column_gap(4);

        table.row(["a", "b"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "a    b");
    }

    #[test]
    fn render_zero_column_gap_preserves_column_alignment() {
        // Arrange.
        let mut table = Table::new().column_gap(0);

        table.row(["a", "b"]);
        table.row(["cc", "d"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "a b\nccd");
    }

    #[test]
    fn render_styled_cells_aligns_using_visible_width() {
        // Arrange.
        let ok = Style::new().fg(Color::Green).paint("ok", true);
        let mut table = Table::new();

        table.row([ok.as_str(), "done"]);
        table.row(["fail", "stop"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "\x1b[32mok\x1b[0m    done\nfail  stop");
    }

    #[test]
    fn render_ragged_rows_fills_missing_cells_with_empty_space() {
        // Arrange.
        let mut table = Table::new().headers(["A", "B", "C"]);

        table.row(["1"]);
        table.row(["2", "3", "4"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "A  B  C\n1     \n2  3  4");
    }

    #[test]
    fn render_rows_wider_than_headers_defaults_extra_columns_to_left_alignment() {
        // Arrange.
        let mut table = Table::new().headers(["A"]);

        table.row(["1", "x", "end"]);
        table.row(["2", "yy", "stop"]);

        // Act.
        let output = table.render();

        // Assert.
        assert_eq!(output, "A      \n1  x   end\n2  yy  stop");
    }
}
