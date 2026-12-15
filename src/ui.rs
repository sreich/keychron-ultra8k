//! Terminal presentation: the colour palette, tables and aligned blocks.
//!
//! Every colour in the program is defined here, using the 16 ANSI colours so
//! the terminal theme decides the actual shades. Commands always write styled
//! text to their output writer. Whether the escape codes survive is decided
//! once, in `main`, by wrapping stdout and stderr in an [`anstream::AutoStream`]
//! (`--color`, `NO_COLOR`, `CLICOLOR_FORCE`, TTY detection). Files the tool
//! writes (backups, snapshots, bindings markdown) never pass through this
//! module.

use anstyle::{AnsiColor, Color, Effects, Style};
use comfy_table::presets::NOTHING;
use comfy_table::{CellAlignment, ContentArrangement, Table};
use std::fmt::Display;
use std::path::Path;

const fn fg(color: AnsiColor) -> Style {
    Style::new().fg_color(Some(Color::Ansi(color)))
}

pub const BOLD: Style = Style::new().effects(Effects::BOLD);
pub const DIM: Style = Style::new().effects(Effects::DIMMED);
pub const UNDERLINE: Style = Style::new().effects(Effects::UNDERLINE);
pub const BOLD_UNDERLINE: Style = Style::new().effects(Effects::BOLD.insert(Effects::UNDERLINE));
pub const RED: Style = fg(AnsiColor::Red);
pub const GREEN: Style = fg(AnsiColor::Green);
pub const YELLOW: Style = fg(AnsiColor::Yellow);
pub const BLUE: Style = fg(AnsiColor::Blue);
pub const CYAN: Style = fg(AnsiColor::Cyan);
pub const BOLD_RED: Style = RED.effects(Effects::BOLD);
pub const BOLD_GREEN: Style = GREEN.effects(Effects::BOLD);
pub const BOLD_YELLOW: Style = YELLOW.effects(Effects::BOLD);
pub const BOLD_CYAN: Style = CYAN.effects(Effects::BOLD);
/// Table header cells.
pub const TABLE_HEADER: Style = fg(AnsiColor::BrightWhite).effects(Effects::BOLD);

/// What kind of key a keycode (or a physical key) is. One colour per
/// category, used wherever a keycode name appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Letter,
    Digit,
    Punctuation,
    Modifier,
    Navigation,
    Function,
    Editing,
    Media,
    Mouse,
    LayerMacro,
    Rgb,
    System,
    /// KC_NO and KC_TRANSPARENT.
    Inert,
    Unknown,
}

impl Category {
    pub const ALL: [Category; 14] = [
        Category::Letter,
        Category::Digit,
        Category::Punctuation,
        Category::Modifier,
        Category::Navigation,
        Category::Function,
        Category::Editing,
        Category::Media,
        Category::Mouse,
        Category::LayerMacro,
        Category::Rgb,
        Category::System,
        Category::Inert,
        Category::Unknown,
    ];

    /// Legend and documentation name.
    pub fn label(self) -> &'static str {
        match self {
            Category::Letter => "letter",
            Category::Digit => "digit",
            Category::Punctuation => "punctuation",
            Category::Modifier => "modifier",
            Category::Navigation => "navigation",
            Category::Function => "function",
            Category::Editing => "editing",
            Category::Media => "media",
            Category::Mouse => "mouse",
            Category::LayerMacro => "layer/macro",
            Category::Rgb => "rgb",
            Category::System => "system",
            Category::Inert => "none/transparent",
            Category::Unknown => "unknown",
        }
    }

    /// The one place that assigns a style to a category.
    pub fn style(self) -> Style {
        match self {
            Category::Letter => CYAN,
            Category::Digit => BLUE,
            Category::Punctuation => fg(AnsiColor::Magenta),
            Category::Modifier => YELLOW,
            Category::Navigation => GREEN,
            Category::Function => fg(AnsiColor::BrightMagenta),
            Category::Editing => fg(AnsiColor::BrightCyan),
            Category::Media => fg(AnsiColor::BrightGreen),
            Category::Mouse => fg(AnsiColor::White),
            Category::LayerMacro => fg(AnsiColor::BrightYellow).effects(Effects::BOLD),
            Category::Rgb => fg(AnsiColor::BrightBlue),
            Category::System => fg(AnsiColor::BrightRed),
            Category::Inert => DIM,
            Category::Unknown => RED.effects(Effects::BOLD.insert(Effects::UNDERLINE)),
        }
    }

    /// Colour name in docs/output.md.
    pub fn colour_name(self) -> &'static str {
        match self {
            Category::Letter => "cyan",
            Category::Digit => "blue",
            Category::Punctuation => "magenta",
            Category::Modifier => "yellow",
            Category::Navigation => "green",
            Category::Function => "bright magenta",
            Category::Editing => "bright cyan",
            Category::Media => "bright green",
            Category::Mouse => "white",
            Category::LayerMacro => "bold bright yellow",
            Category::Rgb => "bright blue",
            Category::System => "bright red",
            Category::Inert => "dim",
            Category::Unknown => "bold red, underlined",
        }
    }

    /// Category of a decoded keycode name (the output of `BoardDef::decode`).
    pub fn of_keycode(name: &str) -> Category {
        if matches!(name, "KC_NO" | "KC_TRANSPARENT") {
            return Category::Inert;
        }
        if name.starts_with("UNKNOWN") {
            return Category::Unknown;
        }
        if name.starts_with("KB_CUSTOM") {
            return Category::System;
        }
        if name.starts_with("RGB_") {
            return Category::Rgb;
        }
        if ["MACRO(", "LT(", "MO(", "TO(", "TG(", "TT(", "OSL(", "DF("]
            .iter()
            .any(|p| name.starts_with(p))
        {
            return Category::LayerMacro;
        }
        if name.starts_with("MT(") {
            return Category::Modifier;
        }
        if let Some(n) = name.strip_prefix("MB") {
            if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                return Category::Mouse;
            }
        }
        let Some(kc) = name.strip_prefix("KC_") else {
            return Category::Unknown;
        };
        if kc.len() == 1 {
            return match kc.as_bytes()[0] {
                b'A'..=b'Z' => Category::Letter,
                b'0'..=b'9' => Category::Digit,
                _ => Category::Unknown,
            };
        }
        if let Some(n) = kc.strip_prefix('F') {
            if n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) {
                return Category::Function;
            }
        }
        match kc {
            "LEFT_CTRL" | "LEFT_SHIFT" | "LEFT_ALT" | "LEFT_GUI" | "RIGHT_CTRL" | "RIGHT_SHIFT"
            | "RIGHT_ALT" | "RIGHT_GUI" => Category::Modifier,
            "INSERT" | "HOME" | "PAGE_UP" | "DELETE" | "END" | "PAGE_DOWN" | "RIGHT" | "LEFT"
            | "DOWN" | "UP" => Category::Navigation,
            "ENTER" | "ESC" | "BACKSPACE" | "TAB" | "SPACE" | "CAPS_LOCK" => Category::Editing,
            "MINUS" | "EQUAL" | "LEFT_BRACKET" | "RIGHT_BRACKET" | "BACKSLASH" | "SEMICOLON"
            | "QUOTE" | "GRAVE" | "COMMA" | "DOT" | "SLASH" => Category::Punctuation,
            "MUTE" | "VOLU" | "VOLD" | "MISSION_CONTROL" | "LAUNCHPAD" => Category::Media,
            _ if kc.starts_with("MEDIA_") || kc.starts_with("BRIGHTNESS_") => Category::Media,
            "PRINT_SCREEN" | "SCROLL_LOCK" | "PAUSE" | "NUM_LOCK" | "APPLICATION" | "SYSREQ" => {
                Category::System
            }
            _ => Category::Unknown,
        }
    }

    /// Category a physical key (`esc`, `m1`, `knob_left`, ...) is normally
    /// bound to; colours the layout grid when no keymap is given.
    pub fn of_physical_key(name: &str) -> Category {
        match name {
            "knob_left" | "knob_right" => Category::Media,
            "m1" | "m2" | "m3" | "m4" | "m5" => Category::LayerMacro,
            "esc" | "tab" | "caps" | "enter" | "backspace" | "space_left" | "space_right" => {
                Category::Editing
            }
            "ins" | "del" | "pgup" | "pgdn" | "home" | "arrow_up" | "arrow_down" | "arrow_left"
            | "arrow_right" => Category::Navigation,
            "grave" | "minus" | "equals" | "left_bracket" | "right_bracket" | "backslash"
            | "semicolon" | "quote" | "comma" | "period" | "slash" => Category::Punctuation,
            "shift_left" | "shift_right" | "ctrl_left" | "ctrl_right" | "cmd_left"
            | "cmd_right" | "option_left" | "fn_left" | "fn1_right" => Category::Modifier,
            _ if name.len() == 1 && name.as_bytes()[0].is_ascii_lowercase() => Category::Letter,
            _ if name.starts_with("key_") => Category::Digit,
            _ if name
                .strip_prefix('f')
                .is_some_and(|n| n.parse::<u8>().is_ok()) =>
            {
                Category::Function
            }
            _ => Category::Unknown,
        }
    }
}

/// Style of layer `n`: 0 and 1 dim, 2 (primary) bold green, 3 (fn) bold yellow.
pub fn layer_style(layer: u8) -> Style {
    match layer {
        0 | 1 => DIM,
        2 => BOLD_GREEN,
        3 => BOLD_YELLOW,
        _ => Style::new(),
    }
}

/// `text` wrapped in the escape codes for `style`.
pub fn paint(style: Style, text: impl Display) -> String {
    let text = text.to_string();
    if text.is_empty() {
        return text;
    }
    format!("{style}{text}{style:#}")
}

/// A decoded keycode name in its category colour.
pub fn keycode(name: &str) -> String {
    paint(Category::of_keycode(name).style(), name)
}

/// A physical key name (`esc`, `space_left`): bold.
pub fn physical(name: &str) -> String {
    paint(BOLD, name)
}

/// A matrix coordinate such as `R2 C3`: dim.
pub fn coordinate(text: impl Display) -> String {
    paint(DIM, text)
}

/// A layer number in the colour of its layer.
pub fn layer(layer: u8) -> String {
    paint(layer_style(layer), layer)
}

/// A count or other summary number: bold.
pub fn count(n: impl Display) -> String {
    paint(BOLD, n)
}

/// `41 (0x0029)`: decimal plain, hex dim.
pub fn number(value: u16) -> String {
    format!("{value} {}", paint(DIM, format!("(0x{value:04x})")))
}

/// A file path: underlined.
pub fn path(path: &Path) -> String {
    paint(UNDERLINE, path.display())
}

/// A section heading: bold and underlined.
pub fn heading(text: impl Display) -> String {
    paint(BOLD_UNDERLINE, text)
}

/// A flag the user may need to type: bold yellow.
pub fn flag(text: &str) -> String {
    paint(BOLD_YELLOW, text)
}

/// `WARNING:` label followed by `text`, all yellow.
pub fn warning(text: impl Display) -> String {
    format!("{} {}", paint(BOLD_YELLOW, "WARNING:"), paint(YELLOW, text))
}

/// `FAILED` in bold red.
pub fn failed() -> String {
    paint(BOLD_RED, "FAILED")
}

/// Remove escape codes (used by tests to compare content).
pub fn strip(text: &str) -> String {
    anstream::adapter::strip_str(text).to_string()
}

/// Whether colour output is on for `choice`, resolved against the
/// environment and whether stdout is a terminal.
pub fn color_on(choice: anstream::ColorChoice) -> bool {
    anstream::AutoStream::new(std::io::stdout(), choice).current_choice()
        != anstream::ColorChoice::Never
}

/// Table width in columns: the `COLUMNS` variable if it is a positive
/// number, else the terminal width, else `None` (unlimited).
pub fn width_from(columns: Option<&str>, terminal: Option<u16>) -> Option<u16> {
    columns
        .and_then(|c| c.trim().parse::<u16>().ok())
        .filter(|w| *w > 0)
        .or(terminal)
}

/// [`width_from`] for this process: `COLUMNS`, then comfy-table's own
/// terminal probe (stdout must be a TTY), else `None`.
pub fn table_width() -> Option<u16> {
    width_from(
        std::env::var("COLUMNS").ok().as_deref(),
        Table::new().width(),
    )
}

/// A borderless table with a header row, as wide as [`table_width`] allows.
pub fn table(header: &[&str]) -> Table {
    table_with_width(header, table_width())
}

/// [`table`] with an explicit width (`None` = unlimited unless comfy-table
/// finds a terminal).
pub fn table_with_width(header: &[&str], width: Option<u16>) -> Table {
    let mut table = Table::new();
    table
        .load_preset(NOTHING)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(
            header
                .iter()
                .map(|h| paint(TABLE_HEADER, h))
                .collect::<Vec<_>>(),
        );
    if let Some(width) = width {
        table.set_width(width);
    }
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

    #[test]
    fn keycodes_fall_into_their_categories() {
        use Category::*;
        let cases = [
            ("KC_A", Letter),
            ("KC_Z", Letter),
            ("KC_1", Digit),
            ("KC_0", Digit),
            ("KC_MINUS", Punctuation),
            ("KC_SLASH", Punctuation),
            ("KC_LEFT_SHIFT", Modifier),
            ("KC_RIGHT_GUI", Modifier),
            ("MT(LCTL|LSFT, KC_A)", Modifier),
            ("KC_LEFT", Navigation),
            ("KC_PAGE_DOWN", Navigation),
            ("KC_INSERT", Navigation),
            ("KC_F1", Function),
            ("KC_F24", Function),
            ("KC_ENTER", Editing),
            ("KC_CAPS_LOCK", Editing),
            ("KC_MUTE", Media),
            ("KC_BRIGHTNESS_UP", Media),
            ("KC_MEDIA_PLAY_PAUSE", Media),
            ("MB1", Mouse),
            ("LT(3, KC_SPACE)", LayerMacro),
            ("MACRO(4)", LayerMacro),
            ("RGB_TOG", Rgb),
            ("KC_SYSREQ", System),
            ("KC_PRINT_SCREEN", System),
            ("KB_CUSTOM(0x7E09) (Keychron-specific, undecoded)", System),
            ("KC_NO", Inert),
            ("KC_TRANSPARENT", Inert),
            ("UNKNOWN (0x1234)", Unknown),
            ("KC_BOGUS", Unknown),
        ];
        for (name, category) in cases {
            assert_eq!(Category::of_keycode(name), category, "{name}");
        }
    }

    #[test]
    fn every_decodable_keycode_and_physical_key_has_a_known_category() {
        let def = crate::board_def::BoardDef::embedded().unwrap();
        let tables = [&def.keycodes.standard, &def.keycodes.zmk, &def.keycodes.rgb];
        for entry in tables.into_iter().flatten() {
            assert_ne!(
                Category::of_keycode(&entry.name),
                Category::Unknown,
                "{}",
                entry.name
            );
        }
        for key in &def.keys {
            assert_ne!(
                Category::of_physical_key(&key.name),
                Category::Unknown,
                "{}",
                key.name
            );
        }
        assert_eq!(Category::of_keycode(&def.decode(0x1234)), Category::Unknown);
    }

    #[test]
    fn every_category_has_a_distinct_style() {
        let styles: Vec<String> = Category::ALL
            .iter()
            .map(|c| format!("{:?}", c.style()))
            .collect();
        let mut unique = styles.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), Category::ALL.len(), "{styles:?}");
        // all colours are from the 16-colour ANSI palette: no 256-colour or RGB codes
        for category in Category::ALL {
            let code = format!("{}", category.style());
            assert!(!code.contains("38;"), "{code:?}");
        }
        let unknown = paint(Category::Unknown.style(), "x");
        assert!(
            unknown.contains("\x1b[4m") && unknown.contains("\x1b[31m"),
            "{unknown:?}"
        );
    }

    #[test]
    fn layers_have_their_own_colour() {
        assert_eq!(layer_style(0), DIM);
        assert_eq!(layer_style(1), DIM);
        assert_eq!(layer_style(2), BOLD_GREEN);
        assert_eq!(layer_style(3), BOLD_YELLOW);
        assert_eq!(strip(&layer(3)), "3");
    }

    #[test]
    fn width_prefers_columns_then_the_terminal_then_unlimited() {
        assert_eq!(width_from(Some("60"), Some(120)), Some(60));
        assert_eq!(width_from(Some(" 200 "), None), Some(200));
        assert_eq!(width_from(None, Some(120)), Some(120));
        assert_eq!(width_from(None, None), None);
        // junk and zero fall through to the terminal
        assert_eq!(width_from(Some("wide"), Some(90)), Some(90));
        assert_eq!(width_from(Some("0"), Some(90)), Some(90));
        assert_eq!(width_from(Some(""), None), None);
    }

    #[test]
    fn comfy_table_gets_its_width_from_the_terminal_probe_on_a_tty() {
        // Under `cargo test` stdout is not a terminal, so the probe says
        // "unlimited"; on a TTY comfy-table reads the size via crossterm
        // (checked by hand with `script`, see docs/output.md).
        use std::io::IsTerminal;
        let probe = Table::new().width();
        if std::io::stdout().is_terminal() {
            assert!(probe.is_some());
        } else {
            assert_eq!(probe, None);
        }
    }

    #[test]
    fn tables_wrap_to_the_given_width() {
        let long = "word ".repeat(40);
        for width in [30u16, 60, 120] {
            let mut t = table_with_width(&["Name", "Note"], Some(width));
            t.add_row(vec!["KC_A".to_owned(), paint(DIM, long.trim())]);
            let text = strip(&render(&t));
            let longest = text.lines().map(|l| l.chars().count()).max().unwrap();
            assert!(longest <= usize::from(width), "{width}: {longest}\n{text}");
        }
        let mut unlimited = table_with_width(&["Name", "Note"], None);
        unlimited.add_row(vec!["KC_A".to_owned(), long.trim().to_owned()]);
        assert!(
            strip(&render(&unlimited))
                .lines()
                .any(|l| l.chars().count() > 150)
        );
    }

    #[test]
    fn output_doc_lists_every_category_and_colour() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/output.md"))
            .unwrap();
        for category in Category::ALL {
            let row = doc
                .lines()
                .find(|l| l.starts_with(&format!("| {} |", category.label())))
                .unwrap_or_else(|| panic!("no row for {}", category.label()));
            assert!(
                row.contains(&format!("| {} |", category.colour_name())),
                "{row}"
            );
        }
    }
}
