//! The `layout` keyboard grid: each key is a small cell holding its name and
//! matrix coordinates, coloured by the category of its current binding (when
//! a keymap is given) or by the role of the physical key (when not).
//!
//! Wide keys are one cell spanning their matrix columns. A half wider than
//! the terminal is split into column groups that each fit.

use crate::board_def::{BoardDef, KeyCell};
use crate::ui::{self, Category};
use anstyle::Style;
use anyhow::Result;
use std::io::Write;
use std::path::PathBuf;

/// One layer of a keymap to colour the grid with.
pub struct Bindings<'a> {
    pub layer: u8,
    /// `cells[row][col]`
    pub cells: &'a [Vec<u16>],
    /// File the keymap came from; `None` for a live board read.
    pub source: Option<PathBuf>,
}

pub struct Options<'a> {
    pub bindings: Option<Bindings<'a>>,
    /// Print the colour legend (only meaningful when colour is on).
    pub color: bool,
    /// Terminal width in columns; `None` = unlimited.
    pub width: Option<u16>,
}

/// Longest binding label shown in a cell.
const LABEL_LIMIT: usize = 12;
const GAP: usize = 2;
const ROW_LABEL_WIDTH: usize = 4;

/// A cell's text lines, each with its style; `span` matrix columns wide.
struct Cell {
    lines: Vec<(String, Style)>,
    span: usize,
}

/// Compact binding text for a cell: `KC_` dropped, long names cut.
pub fn short_label(decoded: &str) -> String {
    let text = if let Some(rest) = decoded.strip_prefix("KB_CUSTOM(0x") {
        format!("custom {}", rest.chars().take(4).collect::<String>())
    } else if let Some(rest) = decoded.strip_prefix("UNKNOWN (") {
        format!("?{}", rest.trim_end_matches(')'))
    } else {
        decoded.replace("KC_", "").replace(", ", ",")
    };
    let text = match text.as_str() {
        "TRANSPARENT" => "trans".to_owned(),
        "NO" => "no".to_owned(),
        _ => text,
    };
    if text.chars().count() > LABEL_LIMIT {
        let cut: String = text.chars().take(LABEL_LIMIT - 1).collect();
        format!("{cut}…")
    } else {
        text
    }
}

fn plain_width(text: &str) -> usize {
    text.chars().count()
}

fn find_key<'a>(def: &'a BoardDef, half: &str, row: u8, col: u8) -> Option<&'a KeyCell> {
    def.keys
        .iter()
        .find(|k| k.half == half && k.row == row && k.col == col)
}

/// Matrix columns a key covers to the right of (and including) its own.
fn key_span(def: &BoardDef, key: &KeyCell) -> usize {
    let Some(cells) = def.wide_keys.get(&key.name) else {
        return 1;
    };
    let mut span = 1;
    while cells.contains(&(key.row, key.col + span as u8)) {
        span += 1;
    }
    span
}

fn is_wide_continuation(def: &BoardDef, row: u8, col: u8) -> bool {
    def.wide_keys.iter().any(|(name, cells)| {
        cells.contains(&(row, col)) && def.lookup(name).ok() != Some((row, col))
    })
}

fn cell_at(def: &BoardDef, options: &Options, half: &str, row: u8, col: u8) -> Cell {
    let mut coords = (format!("{row},{col}"), ui::DIM);
    if let Some(key) = find_key(def, half, row, col) {
        let span = key_span(def, key);
        if span > 1 {
            coords.0 = format!("{row},{col}-{}", usize::from(col) + span - 1);
        }
        let name = key.name.clone();
        let lines = match &options.bindings {
            Some(b) => {
                let decoded = def.decode(b.cells[usize::from(row)][usize::from(col)]);
                let style = Category::of_keycode(&decoded).style();
                vec![(short_label(&decoded), style), (name, ui::BOLD), coords]
            }
            None => {
                let style = Category::of_physical_key(&name).style();
                vec![(name, style), coords]
            }
        };
        return Cell { lines, span };
    }
    let label = if is_wide_continuation(def, row, col) {
        "wide"
    } else if def.is_gap(row, col) {
        "gap"
    } else {
        "-"
    };
    let mut lines = vec![(label.to_owned(), ui::DIM)];
    if options.bindings.is_some() {
        lines.push((String::new(), ui::DIM));
    }
    lines.push(coords);
    Cell { lines, span: 1 }
}

/// First and last matrix column used by the keys of `half`.
fn half_columns(def: &BoardDef, half: &str) -> Option<(u8, u8)> {
    let cols = def.keys.iter().filter(|k| k.half == half).map(|k| k.col);
    Some((cols.clone().min()?, cols.max()?))
}

/// Cells of one matrix row between `first` and `last` (inclusive), spans
/// clipped to `last`. A wide key's second cell only shows up (as `wide`)
/// when the group starts on it.
fn row_cells(
    def: &BoardDef,
    options: &Options,
    half: &str,
    row: u8,
    first: u8,
    last: u8,
) -> Vec<(u8, Cell)> {
    let mut cells = Vec::new();
    let mut col = first;
    while col <= last {
        let mut cell = cell_at(def, options, half, row, col);
        cell.span = cell.span.min(usize::from(last - col) + 1);
        let span = cell.span;
        cells.push((col, cell));
        col += span as u8;
    }
    cells
}

fn pad(text: &str, style: Style, width: usize) -> String {
    let fill = " ".repeat(width.saturating_sub(plain_width(text)));
    if text.is_empty() {
        return fill;
    }
    format!("{}{fill}", ui::paint(style, text))
}

fn half_grid(def: &BoardDef, options: &Options, half: &str, first: u8, last: u8) -> Vec<String> {
    let rows = def.matrix.macro_row;
    // Column widths over the whole half, so groups line up with each other.
    let mut widths: Vec<usize> = (first..=last)
        .map(|c| plain_width(&format!("col {c}")))
        .collect();
    let full: Vec<Vec<(u8, Cell)>> = (0..rows)
        .map(|row| row_cells(def, options, half, row, first, last))
        .collect();
    for row in &full {
        for (col, cell) in row {
            let widest = cell
                .lines
                .iter()
                .map(|(t, _)| plain_width(t))
                .max()
                .unwrap_or(0);
            if cell.span == 1 {
                let w = &mut widths[usize::from(col - first)];
                *w = (*w).max(widest);
            }
        }
    }
    for row in &full {
        for (col, cell) in row.iter().filter(|(_, c)| c.span > 1) {
            let start = usize::from(col - first);
            let have: usize =
                widths[start..start + cell.span].iter().sum::<usize>() + GAP * (cell.span - 1);
            let widest = cell
                .lines
                .iter()
                .map(|(t, _)| plain_width(t))
                .max()
                .unwrap_or(0);
            if widest > have {
                widths[start + cell.span - 1] += widest - have;
            }
        }
    }

    // Pack columns into groups that fit the width. Columns joined by a wide
    // key move together, so a wide key is never cut.
    let mut joined = vec![false; widths.len()];
    for row in &full {
        for (col, cell) in row {
            let at = usize::from(col - first);
            for flag in &mut joined[at + 1..at + cell.span] {
                *flag = true;
            }
        }
    }
    let mut units: Vec<(usize, usize)> = Vec::new();
    for (col, &is_joined) in joined.iter().enumerate() {
        match units.last_mut() {
            Some(unit) if is_joined => unit.1 = col,
            _ => units.push((col, col)),
        }
    }
    let cost = |from: usize, to: usize| -> usize {
        ROW_LABEL_WIDTH + widths[from..=to].iter().map(|w| w + GAP).sum::<usize>() - GAP
    };
    let mut groups: Vec<(u8, u8)> = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    for (from, to) in units {
        current = match current {
            Some((start, end))
                if options
                    .width
                    .is_some_and(|max| cost(start, to) > usize::from(max)) =>
            {
                groups.push((first + start as u8, first + end as u8));
                Some((from, to))
            }
            Some((start, _)) => Some((start, to)),
            None => Some((from, to)),
        };
    }
    if let Some((start, end)) = current {
        groups.push((first + start as u8, first + end as u8));
    }

    let mut out = Vec::new();
    for (index, (a, b)) in groups.into_iter().enumerate() {
        if index > 0 {
            out.push(String::new());
        }
        let mut header = pad("row", ui::TABLE_HEADER, ROW_LABEL_WIDTH);
        for col in a..=b {
            let w = widths[usize::from(col - first)];
            header.push_str(&pad(&format!("col {col}"), ui::TABLE_HEADER, w + GAP));
        }
        out.push(header.trim_end().to_owned());
        for row in 0..rows {
            if row > 0 {
                out.push(String::new());
            }
            let cells = row_cells(def, options, half, row, a, b);
            let line_count = cells.iter().map(|(_, c)| c.lines.len()).max().unwrap_or(0);
            for line in 0..line_count {
                let mut text = if line == 0 {
                    pad(&format!("R{row}"), ui::DIM, ROW_LABEL_WIDTH)
                } else {
                    " ".repeat(ROW_LABEL_WIDTH)
                };
                for (col, cell) in &cells {
                    let start = usize::from(col - first);
                    let width: usize = widths[start..start + cell.span].iter().sum::<usize>()
                        + GAP * (cell.span - 1);
                    let (t, style) = cell
                        .lines
                        .get(line)
                        .map_or(("", ui::DIM), |(t, s)| (t.as_str(), *s));
                    text.push_str(&pad(t, style, width + GAP));
                }
                out.push(text.trim_end().to_owned());
            }
        }
    }
    out
}

/// Legend: one swatch per category, wrapped to `width`.
fn legend(options: &Options) -> Vec<String> {
    let categories: Vec<Category> = Category::ALL
        .into_iter()
        .filter(|c| options.bindings.is_some() || !matches!(c, Category::Unknown | Category::Inert))
        .collect();
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for category in categories {
        let item = format!("■ {}", category.label());
        let w = plain_width(&item) + 2;
        if used > 0 && options.width.is_some_and(|max| used + w > usize::from(max)) {
            lines.push(line.trim_end().to_owned());
            line.clear();
            used = 0;
        }
        line.push_str(&ui::paint(category.style(), item));
        line.push_str("  ");
        used += w;
    }
    lines.push(line.trim_end().to_owned());
    lines
}

pub fn render(def: &BoardDef, options: &Options, out: &mut dyn Write) -> Result<()> {
    if let Some(b) = &options.bindings {
        let source = b
            .source
            .as_ref()
            .map_or_else(|| "live board read".to_owned(), |p| ui::path(p));
        writeln!(
            out,
            "{} {}: {}",
            ui::paint(ui::BOLD, "Layer"),
            ui::layer(b.layer),
            def.layer_name(b.layer)
        )?;
        writeln!(out, "{} {source}", ui::paint(ui::BOLD, "From:"))?;
    }
    if options.color {
        for line in legend(options) {
            writeln!(out, "{line}")?;
        }
    }
    for half in ["left", "right"] {
        writeln!(
            out,
            "\n{}",
            ui::heading(format!("=== {} HALF ===", half.to_uppercase()))
        )?;
        let Some((first, last)) = half_columns(def, half) else {
            continue;
        };
        for line in half_grid(def, options, half, first, last) {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_short_and_plain() {
        assert_eq!(short_label("KC_ESC"), "ESC");
        assert_eq!(short_label("KC_TRANSPARENT"), "trans");
        assert_eq!(short_label("KC_NO"), "no");
        assert_eq!(short_label("LT(3, KC_SPACE)"), "LT(3,SPACE)");
        assert_eq!(short_label("KC_MEDIA_PREV_TRACK"), "MEDIA_PREV_…");
        assert_eq!(
            short_label("KB_CUSTOM(0x7E09) (Keychron-specific, undecoded)"),
            "custom 7E09"
        );
        assert_eq!(short_label("UNKNOWN (0x1234)"), "?0x1234");
        assert_eq!(short_label("MB1"), "MB1");
    }
}
