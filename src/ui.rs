//! Terminal presentation: styles, tables and aligned blocks.
//!
//! Commands always write styled text to their output writer. Whether the
//! escape codes survive is decided once, in `main`, by wrapping stdout and
//! stderr in an [`anstream::AutoStream`] (`--color`, `NO_COLOR`,
//! `CLICOLOR_FORCE`, TTY detection). Files the tool writes (backups,
//! snapshots, bindings markdown) never pass through this module.

use anstyle::{AnsiColor, Effects, Style};
use comfy_table::presets::NOTHING;
use comfy_table::{CellAlignment, ContentArrangement, Table};
use std::fmt::Display;

pub const BOLD: Style = Style::new().effects(Effects::BOLD);
pub const DIM: Style = Style::new().effects(Effects::DIMMED);
pub const RED: Style = Style::new().fg_color(Some(anstyle::Color::Ansi(AnsiColor::Red)));
pub const GREEN: Style = Style::new().fg_color(Some(anstyle::Color::Ansi(AnsiColor::Green)));
pub const YELLOW: Style = Style::new().fg_color(Some(anstyle::Color::Ansi(AnsiColor::Yellow)));
pub const BLUE: Style = Style::new().fg_color(Some(anstyle::Color::Ansi(AnsiColor::Blue)));
pub const CYAN: Style = Style::new().fg_color(Some(anstyle::Color::Ansi(AnsiColor::Cyan)));
pub const BOLD_RED: Style = RED.effects(Effects::BOLD);
pub const BOLD_GREEN: Style = GREEN.effects(Effects::BOLD);
pub const BOLD_CYAN: Style = CYAN.effects(Effects::BOLD);

/// `text` wrapped in the escape codes for `style`.
pub fn paint(style: Style, text: impl Display) -> String {
    format!("{style}{text}{style:#}")
}

/// Remove escape codes (used by tests to compare content).
pub fn strip(text: &str) -> String {
    anstream::adapter::strip_str(text).to_string()
}

/// A borderless table with a bold header row. Width adapts to the terminal
/// when stdout is a TTY and is unlimited otherwise.
pub fn table(header: &[&str]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(NOTHING)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(header.iter().map(|h| paint(BOLD, h)).collect::<Vec<_>>());
    table
}

/// Right-align the given columns.
pub fn align_right(table: &mut Table, columns: &[usize]) {
    for &i in columns {
        if let Some(column) = table.column_mut(i) {
            column.set_cell_alignment(CellAlignment::Right);
        }
    }
}

/// Render a table without the preset's leading and trailing padding.
pub fn render(table: &Table) -> String {
    table
        .to_string()
        .lines()
        .map(|l| l.strip_prefix(' ').unwrap_or(l).trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Aligned `Label:  value` lines. An empty label continues the previous one.
pub fn key_values(rows: &[(&str, String)]) -> String {
    let width = rows
        .iter()
        .filter(|(label, _)| !label.is_empty())
        .map(|(label, _)| label.chars().count() + 1)
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (label, value) in rows {
        let shown = if label.is_empty() {
            String::new()
        } else {
            format!("{label}:")
        };
        let pad = " ".repeat(width.saturating_sub(shown.chars().count()) + 1);
        let styled = paint(BOLD, &shown);
        out.push_str(&format!("{styled}{pad}{value}\n"));
    }
    out
}

/// `OK` in bold green.
pub fn ok() -> String {
    paint(BOLD_GREEN, "OK")
}

/// Error label and message for stderr.
pub fn error_line(error: &anyhow::Error) -> String {
    format!("{} {error:#}", paint(BOLD_RED, "error:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_and_strip_round_trip() {
        let text = paint(RED, "boom");
        assert!(text.contains('\x1b'));
        assert_eq!(strip(&text), "boom");
    }

    #[test]
    fn key_values_align_the_values() {
        let text = strip(&key_values(&[
            ("A", "1".into()),
            ("Long label", "2".into()),
        ]));
        assert_eq!(text, "A:          1\nLong label: 2\n");
    }

    #[test]
    fn table_ignores_escape_codes_when_measuring() {
        let mut t = table(&["a", "b"]);
        t.add_row(vec![paint(RED, "xx"), "y".to_owned()]);
        t.add_row(vec!["zz".to_owned(), "w".to_owned()]);
        let lines: Vec<String> = strip(&render(&t)).lines().map(str::to_owned).collect();
        assert_eq!(lines[1].find('y'), lines[2].find('w'), "{lines:?}");
    }
}
