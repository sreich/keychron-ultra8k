//! Command-line definition and dispatch.

use crate::backup::{self, Backup};
use crate::board::Board;
use crate::board_def::{BoardDef, parse_number};
use crate::commands::{self, KeyTarget, SetRequest, SnapshotPolicy};
use crate::device;
use crate::layout;
use crate::ui;
use anyhow::{Result, bail};
use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use std::io::Write;
use std::path::PathBuf;

fn parse_u16_arg(text: &str) -> Result<u16, String> {
    parse_number(text)
        .map_err(|e| e.to_string())
        .and_then(|n| u16::try_from(n).map_err(|_| format!("{text} does not fit in 16 bits")))
}

/// `--color` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorArg {
    /// Colour only on a terminal; honours NO_COLOR and CLICOLOR_FORCE
    Auto,
    Always,
    Never,
}

impl From<ColorArg> for anstream::ColorChoice {
    fn from(arg: ColorArg) -> Self {
        match arg {
            ColorArg::Auto => anstream::ColorChoice::Auto,
            ColorArg::Always => anstream::ColorChoice::Always,
            ColorArg::Never => anstream::ColorChoice::Never,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "keychron-ultra8k",
    version,
    about = "Read, back up, restore and document the keymap of the Keychron Q11 Ultra 8K over VIA"
)]
pub struct Cli {
    /// Device PID, decimal or 0x hex (default: prefer the wired 0x12b0)
    #[arg(long, global = true, value_parser = parse_u16_arg)]
    pub pid: Option<u16>,

    /// Board definition JSON to use instead of the embedded one
    #[arg(long, global = true, value_name = "FILE")]
    pub board: Option<PathBuf>,

    /// When to colour output (files the tool writes are never coloured)
    #[arg(long, global = true, value_enum, default_value = "auto")]
    pub color: ColorArg,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List connected keyboards of the board's vendor
    Scan,
    /// Show protocol version, layer count and matrix size
    Info,
    /// Print the keyboard grid with matrix coordinates, coloured by key role, or by the
    /// bindings of a backup file (--from) or the board (--live)
    Layout(LayoutArgs),
    /// Look up keycode values by name or note, e.g. `find sysrq`
    Find {
        /// Case-insensitive substring
        name: String,
    },
    /// Read one key
    Get(GetArgs),
    /// Write one key (requires --yes)
    Set(SetArgs),
    /// Back up the keymap, macro slots and encoders to JSON, then verify the file
    Backup {
        /// Output path, overwritten if it exists (default: ./keymap-backup-YYYY-MM-DD.json,
        /// never overwritten: -1, -2 ... is added)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Compare the board with a backup file
    Verify {
        /// Backup JSON file
        file: PathBuf,
    },
    /// Write a backup file back to the board (requires --yes)
    Restore(RestoreArgs),
    /// Render a bindings markdown document from a backup file or the live board
    Docs(DocsArgs),
    /// Read knob (rotary encoder) bindings
    Encoder {
        #[command(subcommand)]
        command: EncoderCommand,
    },
    /// Read the macro buffer
    #[command(name = "macro")]
    Macros {
        #[command(subcommand)]
        command: MacroCommand,
    },
    /// Print a summary of the board definition in use
    #[command(name = "board")]
    BoardInfo,
}

#[derive(Debug, Subcommand)]
pub enum EncoderCommand {
    /// Show every layer's left/right knob bindings (ccw / cw)
    Get,
}

#[derive(Debug, Subcommand)]
pub enum MacroCommand {
    /// Read the macro buffer and decode it into actions
    Get {
        /// Also print the raw buffer as hex
        #[arg(long)]
        raw: bool,
    },
}

#[derive(Debug, Args)]
pub struct GetArgs {
    /// Layer (default: the board's primary layer, 2 on the Q11 Ultra 8K)
    pub layer: Option<u8>,
    /// Matrix row
    #[arg(
        requires = "col",
        conflicts_with = "key",
        required_unless_present = "key"
    )]
    pub row: Option<u8>,
    /// Matrix column
    #[arg(requires = "row", conflicts_with = "key")]
    pub col: Option<u8>,
    /// Physical key name (see `layout`), e.g. esc, space_left
    #[arg(long)]
    pub key: Option<String>,
}

impl GetArgs {
    pub fn layer_or_primary(&self, def: &BoardDef) -> u8 {
        self.layer.unwrap_or(def.layers.primary)
    }

    pub fn target(&self) -> KeyTarget {
        target_of(&self.key, self.row, self.col)
    }
}

#[derive(Debug, Args)]
pub struct SnapshotArgs {
    /// Skip the automatic pre/post snapshots
    #[arg(long)]
    pub no_snapshot: bool,
    /// Snapshot directory (default: $XDG_DATA_HOME/keychron-ultra8k/snapshots)
    #[arg(long, value_name = "DIR")]
    pub snapshot_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct SetArgs {
    /// Layer
    pub layer: u8,
    /// Keycode, decimal or 0x hex
    #[arg(value_parser = parse_u16_arg)]
    pub keycode: u16,
    /// Matrix row
    #[arg(
        requires = "col",
        conflicts_with = "key",
        required_unless_present = "key"
    )]
    pub row: Option<u8>,
    /// Matrix column
    #[arg(requires = "row", conflicts_with = "key")]
    pub col: Option<u8>,
    /// Physical key name
    #[arg(long)]
    pub key: Option<String>,
    /// Confirm the write
    #[arg(long)]
    pub yes: bool,
    /// Also allow writing to gap cells and the macro-slot row (warned about)
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub snapshots: SnapshotArgs,
}

impl SetArgs {
    pub fn target(&self) -> KeyTarget {
        target_of(&self.key, self.row, self.col)
    }
}

fn target_of(key: &Option<String>, row: Option<u8>, col: Option<u8>) -> KeyTarget {
    match (key, row, col) {
        (Some(name), _, _) => KeyTarget::Name(name.clone()),
        (None, Some(r), Some(c)) => KeyTarget::Position(r, c),
        _ => unreachable!("clap requires --key or row+col"),
    }
}

#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// Backup JSON file
    pub file: PathBuf,
    /// Confirm the restore
    #[arg(long)]
    pub yes: bool,
    /// Show what would change without writing
    #[arg(long)]
    pub dry_run: bool,
    #[command(flatten)]
    pub snapshots: SnapshotArgs,
}

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("source").args(["from", "live"])))]
pub struct LayoutArgs {
    /// Colour the keys by their bindings in this keymap JSON (backup or snapshot)
    #[arg(long, value_name = "FILE")]
    pub from: Option<PathBuf>,
    /// Colour the keys by the bindings read from the board (read-only)
    #[arg(long)]
    pub live: bool,
    /// Layer to show (default: the board's primary layer)
    #[arg(long, requires = "source")]
    pub layer: Option<u8>,
}

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("source").required(true).args(["from", "live"])))]
pub struct DocsArgs {
    /// Keymap JSON (backup or snapshot) to render
    #[arg(long, value_name = "FILE")]
    pub from: Option<PathBuf>,
    /// Read the board instead of a file
    #[arg(long)]
    pub live: bool,
    /// Output path
    #[arg(short, long, default_value = "bindings.md")]
    pub output: PathBuf,
    /// Plain-text note appended to the document
    #[arg(long)]
    pub note: Option<String>,
}

fn load_def(cli: &Cli) -> Result<BoardDef> {
    match &cli.board {
        Some(path) => BoardDef::from_file(path),
        None => BoardDef::embedded(),
    }
}

fn snapshot_policy(args: &SnapshotArgs, source: &str) -> Result<SnapshotPolicy> {
    let dir = match (&args.snapshot_dir, args.no_snapshot) {
        (Some(dir), _) => dir.clone(),
        (None, true) => PathBuf::new(),
        (None, false) => backup::default_snapshot_dir()?,
    };
    Ok(SnapshotPolicy {
        enabled: !args.no_snapshot,
        dir,
        source: source.to_owned(),
    })
}

/// `source` value recorded in backups: the wired PID is `wired_usb`.
pub fn source_label(def: &BoardDef, pid: u16) -> String {
    if def.preferred_pid().ok() == Some(pid) {
        "wired_usb".to_owned()
    } else {
        format!("usb_pid_{pid:#06x}")
    }
}

/// Run a parsed command line, writing normal output to `out`.
pub fn run(cli: &Cli, out: &mut dyn Write) -> Result<()> {
    let def = load_def(cli)?;
    match &cli.command {
        Command::Layout(args) if !args.live => {
            return layout_command(cli, &def, args, None, out);
        }
        Command::Find { name } => return commands::find(&def, name, out),
        Command::BoardInfo => return commands::board_summary(&def, out),
        Command::Docs(DocsArgs {
            from: Some(file),
            output,
            note,
            ..
        }) => {
            let data = Backup::load(file)?;
            let source = file.file_name().map_or_else(
                || file.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            return commands::docs(&def, &data, &source, output, note.as_deref(), out);
        }
        Command::Scan => {
            let devices = device::scan(&def)?;
            return commands::scan(&def, &devices, cli.pid, out);
        }
        _ => {}
    }
    let conn = device::connect(&def, cli.pid)?;
    let source = source_label(&def, conn.pid);
    if matches!(cli.command, Command::Set(_) | Command::Restore(_)) {
        writeln!(
            out,
            "{}",
            device::describe_styled(&def, conn.vendor_id, conn.pid)
        )?;
    }
    let board: &dyn Board = &conn.api;
    dispatch_connected(cli, &def, board, &source, out)
}

/// `layout`: plain role colours, or the bindings of a file or the board.
fn layout_command(
    cli: &Cli,
    def: &BoardDef,
    args: &LayoutArgs,
    board: Option<&dyn Board>,
    out: &mut dyn Write,
) -> Result<()> {
    let layer = args.layer.unwrap_or(def.layers.primary);
    let loaded;
    let (cells, source): (Option<Vec<Vec<u16>>>, Option<PathBuf>) = match (&args.from, board) {
        (Some(file), _) => {
            def.check_address(layer, 0, 0)?;
            loaded = Backup::load(file)?;
            loaded.check_shape(def)?;
            let Some(cells) = loaded.layers.get(usize::from(layer)) else {
                bail!("{} has no layer {layer}", file.display());
            };
            (Some(cells.clone()), Some(file.clone()))
        }
        (None, Some(board)) => {
            def.check_address(layer, 0, 0)?;
            (Some(backup::read_layer(board, def, layer)?), None)
        }
        (None, None) => (None, None),
    };
    let options = layout::Options {
        bindings: cells.as_ref().map(|cells| layout::Bindings {
            layer,
            cells,
            source,
        }),
        color: ui::color_on(cli.color.into()),
        width: ui::table_width(),
    };
    commands::layout(def, &options, out)
}

/// Commands that need an open keyboard. Separate from [`run`] so tests can
/// drive them with a fake board.
pub fn dispatch_connected(
    cli: &Cli,
    def: &BoardDef,
    board: &dyn Board,
    source: &str,
    out: &mut dyn Write,
) -> Result<()> {
    match &cli.command {
        Command::Info => commands::info(board, def, out),
        Command::Layout(args) => layout_command(cli, def, args, Some(board), out),
        Command::Get(args) => {
            commands::get(board, def, args.layer_or_primary(def), &args.target(), out)
        }
        Command::Set(args) => commands::set(
            board,
            def,
            &SetRequest {
                layer: args.layer,
                keycode: args.keycode,
                target: args.target(),
                yes: args.yes,
                force: args.force,
                snapshots: snapshot_policy(&args.snapshots, source)?,
            },
            out,
        ),
        Command::Backup { output } => {
            let keep_existing = output.is_none();
            let path = output.clone().unwrap_or_else(backup::default_backup_path);
            commands::backup(board, def, &path, keep_existing, source, out)
        }
        Command::Verify { file } => commands::verify(board, def, file, out),
        Command::Restore(args) => commands::restore(
            board,
            def,
            &args.file,
            args.yes,
            args.dry_run,
            &snapshot_policy(&args.snapshots, source)?,
            out,
        ),
        Command::Docs(args) => {
            if !args.live {
                bail!("docs needs --from FILE or --live");
            }
            let data = backup::read_board(board, def, source)?;
            commands::docs(
                def,
                &data,
                "live board read",
                &args.output,
                args.note.as_deref(),
                out,
            )
        }
        Command::Encoder {
            command: EncoderCommand::Get,
        } => commands::encoder_get(board, def, out),
        Command::Macros {
            command: MacroCommand::Get { raw },
        } => commands::macro_get(board, def, *raw, out),
        Command::Scan | Command::Find { .. } | Command::BoardInfo => {
            unreachable!("handled without a device")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeBoard;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("keychron-ultra8k").chain(args.iter().copied()))
    }

    #[test]
    fn clap_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn get_layer_defaults_to_primary() {
        let def = BoardDef::embedded().unwrap();
        let Command::Get(args) = parse(&["get", "--key", "esc"]).unwrap().command else {
            panic!("not get");
        };
        assert_eq!(args.layer, None);
        assert_eq!(args.layer_or_primary(&def), 2);
        assert_eq!(args.key.as_deref(), Some("esc"));
        assert_eq!(args.target(), KeyTarget::Name("esc".into()));
    }

    #[test]
    fn get_explicit_layer_and_position() {
        let def = BoardDef::embedded().unwrap();
        let Command::Get(a) = parse(&["get", "0", "--key", "esc"]).unwrap().command else {
            panic!();
        };
        assert_eq!(a.layer_or_primary(&def), 0);
        let Command::Get(a) = parse(&["get", "3", "1", "2"]).unwrap().command else {
            panic!();
        };
        assert_eq!(
            (a.layer_or_primary(&def), a.target()),
            (3, KeyTarget::Position(1, 2))
        );
    }

    #[test]
    fn get_needs_key_or_row_and_col() {
        assert!(parse(&["get"]).is_err());
        assert!(parse(&["get", "2", "1"]).is_err());
        assert!(parse(&["get", "--key", "esc", "2", "1", "2"]).is_err());
    }

    #[test]
    fn set_requires_layer() {
        assert!(parse(&["set", "--key", "esc", "71", "--yes"]).is_err());
        let ok = parse(&["set", "2", "71", "--key", "esc", "--yes"]).unwrap();
        let Command::Set(a) = ok.command else {
            panic!()
        };
        assert_eq!((a.layer, a.keycode, a.yes), (2, 71, true));
    }

    #[test]
    fn set_force_flag_parses() {
        let Command::Set(a) = parse(&["set", "2", "71", "1", "15", "--force"])
            .unwrap()
            .command
        else {
            panic!();
        };
        assert!(a.force && !a.yes);
    }

    #[test]
    fn set_accepts_hex_keycodes_and_positions() {
        let Command::Set(a) = parse(&["set", "2", "0x432c", "5", "3"]).unwrap().command else {
            panic!();
        };
        assert_eq!(a.keycode, 0x432c);
        assert_eq!(a.target(), KeyTarget::Position(5, 3));
        assert!(!a.yes && !a.snapshots.no_snapshot);
        assert!(parse(&["set", "2", "70000", "--key", "esc"]).is_err());
        assert!(parse(&["set", "2", "71"]).is_err());
    }

    #[test]
    fn color_defaults_to_auto_and_is_global() {
        assert_eq!(parse(&["info"]).unwrap().color, ColorArg::Auto);
        assert_eq!(
            parse(&["--color", "always", "info"]).unwrap().color,
            ColorArg::Always
        );
        assert_eq!(
            parse(&["info", "--color", "never"]).unwrap().color,
            ColorArg::Never
        );
        assert!(parse(&["info", "--color", "sometimes"]).is_err());
    }

    #[test]
    fn pid_and_board_are_global() {
        let c = parse(&["info", "--pid", "0xd028", "--board", "x.json"]).unwrap();
        assert_eq!(c.pid, Some(0xd028));
        assert_eq!(c.board, Some(PathBuf::from("x.json")));
        assert_eq!(parse(&["--pid", "4784", "scan"]).unwrap().pid, Some(4784));
    }

    #[test]
    fn docs_needs_one_source_and_defaults_output() {
        assert!(parse(&["docs"]).is_err());
        assert!(parse(&["docs", "--live", "--from", "a.json"]).is_err());
        let Command::Docs(d) = parse(&["docs", "--live"]).unwrap().command else {
            panic!();
        };
        assert_eq!(d.output, PathBuf::from("bindings.md"));
    }

    #[test]
    fn there_is_no_encoder_set_and_no_reset_commands() {
        assert!(parse(&["encoder", "set", "2", "left", "1", "2"]).is_err());
        let encoder = Cli::command()
            .find_subcommand("encoder")
            .unwrap()
            .get_subcommands()
            .map(|c| c.get_name().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(encoder, vec!["get"]);
        for name in ["reset", "bootloader", "eeprom"] {
            assert!(parse(&[name]).is_err());
        }
    }

    #[test]
    fn restore_flags_parse() {
        let Command::Restore(r) = parse(&["restore", "f.json", "--dry-run", "--no-snapshot"])
            .unwrap()
            .command
        else {
            panic!();
        };
        assert!(r.dry_run && !r.yes && r.snapshots.no_snapshot);
    }

    #[test]
    fn dispatch_get_and_encoder_on_a_fake() {
        let def = BoardDef::embedded().unwrap();
        let board = FakeBoard::new(&def);
        board.seed_key(2, 0, 1, 41);
        let cli = parse(&["get", "--key", "esc"]).unwrap();
        let mut buf = Vec::new();
        dispatch_connected(&cli, &def, &board, "wired_usb", &mut buf).unwrap();
        assert_eq!(
            ui::strip(&String::from_utf8(buf).unwrap()),
            "esc (layer 2) = 41 (0x0029)  KC_ESC\n"
        );
        let cli = parse(&["encoder", "get"]).unwrap();
        let mut buf = Vec::new();
        dispatch_connected(&cli, &def, &board, "wired_usb", &mut buf).unwrap();
        assert!(ui::strip(&String::from_utf8(buf).unwrap()).contains("Right ccw"));
    }

    #[test]
    fn dispatch_set_without_yes_does_not_write() {
        let def = BoardDef::embedded().unwrap();
        let board = FakeBoard::new(&def);
        let cli = parse(&["set", "2", "71", "--key", "ins", "--no-snapshot"]).unwrap();
        let mut buf = Vec::new();
        dispatch_connected(&cli, &def, &board, "wired_usb", &mut buf).unwrap();
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn source_label_marks_wired() {
        let def = BoardDef::embedded().unwrap();
        assert_eq!(source_label(&def, 0x12b0), "wired_usb");
        assert_eq!(source_label(&def, 0xd028), "usb_pid_0xd028");
    }

    #[test]
    fn layout_options_parse_and_layer_needs_a_source() {
        let Command::Layout(a) = parse(&["layout"]).unwrap().command else {
            panic!();
        };
        assert!(a.from.is_none() && !a.live && a.layer.is_none());
        let Command::Layout(a) = parse(&["layout", "--from", "b.json", "--layer", "3"])
            .unwrap()
            .command
        else {
            panic!();
        };
        assert_eq!((a.from, a.layer), (Some(PathBuf::from("b.json")), Some(3)));
        assert!(parse(&["layout", "--live"]).is_ok());
        assert!(parse(&["layout", "--layer", "1"]).is_err());
        assert!(parse(&["layout", "--live", "--from", "b.json"]).is_err());
    }

    #[test]
    fn dispatch_layout_live_reads_the_primary_layer_by_default() {
        let def = BoardDef::embedded().unwrap();
        let board = FakeBoard::new(&def);
        board.seed_key(2, 0, 1, 41);
        board.seed_key(3, 0, 1, 42);
        for (extra, expected) in [
            (&[][..], "R0 no ESC"),
            (&["--layer", "3"][..], "R0 no BACKSPACE"),
        ] {
            let mut args = vec!["--color", "never", "layout", "--live"];
            args.extend_from_slice(extra);
            let cli = parse(&args).unwrap();
            let mut buf = Vec::new();
            dispatch_connected(&cli, &def, &board, "wired_usb", &mut buf).unwrap();
            let text = ui::strip(&String::from_utf8(buf).unwrap());
            assert!(!text.contains('■'), "no legend with --color never: {text}");
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(words.contains(expected), "{expected}: {text}");
            assert!(words.contains("From: live board read"), "{text}");
        }
        assert!(board.key_writes().is_empty());
        let cli = parse(&["layout", "--live", "--layer", "9"]).unwrap();
        assert!(dispatch_connected(&cli, &def, &board, "wired_usb", &mut Vec::new()).is_err());
    }
}
