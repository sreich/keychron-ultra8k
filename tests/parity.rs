//! Parity of the bindings document with the original Python implementation.
//!
//! `tests/fixtures/python-bindings-rows.txt` holds the table rows (and the
//! free-slot lists) that the Python `docs` command produced once for
//! `tests/fixtures/example-backup.json`. Header, rendered timestamp and the
//! knob section are not compared (the knob table now comes from the
//! backup's `encoders` field).

use keychron_ultra8k::backup::Backup;
use keychron_ultra8k::bindings;
use keychron_ultra8k::board_def::BoardDef;
use std::path::Path;

const REFERENCE: &str = include_str!("fixtures/python-bindings-rows.txt");

/// Names the Python tool appended explanations to; the Rust decode returns
/// the bare table name. Everything else must match exactly.
const KNOWN_NAME_DIFFERENCES: [(&str, &str); 4] = [
    ("MB1 / left mouse click (confirmed)", "MB1"),
    ("MB2 / right mouse click (confirmed)", "MB2"),
    (
        "F13 (standard HID, NOT a mouse button — confirmed)",
        "KC_F13",
    ),
    ("KC_SYSREQ (Attention/SysRq, QMK 0x9A)", "KC_SYSREQ"),
];

/// Table rows of the first two sections, then `---free-slots---`, then the
/// free-slot list lines.
fn extract(markdown: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut section = "";
    for line in markdown.lines() {
        if line.starts_with("## ") {
            section = line;
        }
        if matches!(
            section,
            "## Do we have key X?" | "## Bindings by physical key"
        ) && line.starts_with('|')
        {
            rows.push(line.to_owned());
        }
    }
    rows.push("---free-slots---".to_owned());
    section = "";
    for line in markdown.lines() {
        if line.starts_with("## ") {
            section = line;
        }
        if section == "## Free slots"
            && (line.starts_with('`')
                || line.starts_with("**Fn layer, explicitly blocked")
                || line.starts_with("**Matrix gaps"))
        {
            rows.push(line.to_owned());
        }
    }
    rows
}

/// The watchlist label column is now defined by the board JSON, so rows with
/// three cells are compared without their first cell.
fn normalise(line: &str) -> String {
    let mut line = line.to_owned();
    for (python, rust) in KNOWN_NAME_DIFFERENCES {
        line = line.replace(python, rust);
    }
    let cells: Vec<&str> = line.split(" | ").collect();
    if line.starts_with('|') && cells.len() == 3 {
        return cells[1..].join(" | ");
    }
    line
}

#[test]
fn bindings_rows_match_the_python_output_for_the_example_backup() {
    let def = BoardDef::embedded().unwrap();
    let data = Backup::load(Path::new("tests/fixtures/example-backup.json")).unwrap();
    let markdown = bindings::render(&def, &data, "example-backup.json", None).unwrap();
    let rust = extract(&markdown);
    let python: Vec<String> = REFERENCE.lines().map(str::to_owned).collect();
    assert_eq!(rust.len(), python.len(), "row count differs");
    let mut differences = Vec::new();
    for (r, p) in rust.iter().zip(&python) {
        if normalise(r) != normalise(p) {
            differences.push(format!("python: {p}\n  rust: {r}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn reference_has_the_expected_shape() {
    // 8 watchlist rows + 91 key rows + 2 header rows each + separator rows.
    let bindings_rows = REFERENCE
        .lines()
        .take_while(|l| *l != "---free-slots---")
        .filter(|l| l.contains("(`"))
        .count();
    assert_eq!(bindings_rows, 91);
}
