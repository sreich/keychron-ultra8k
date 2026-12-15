//! Keymap backup, verify, restore and snapshots.
//!
//! The JSON layout is compatible with the files written by the earlier Python
//! tool (`layers`, `macro_slots`, `num_layers`, `matrix_rows`, `matrix_cols`,
//! `timestamp`, `source`). New files add an optional `encoders` map.

use crate::board::Board;
use crate::board_def::BoardDef;
use anyhow::{Context, Result, bail, ensure};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Rotation bindings of one layer: `[counter-clockwise, clockwise]` per knob.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncoderLayer {
    pub left: [u16; 2],
    pub right: [u16; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// `layers[layer][row][col]`
    pub layers: Vec<Vec<Vec<u16>>>,
    #[serde(default)]
    pub macro_slots: Vec<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_layers: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_rows: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_cols: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Layer number -> knob bindings. Absent in files from the Python tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoders: Option<BTreeMap<u8, EncoderLayer>>,
}

/// Local time in the same shape Python's `datetime.isoformat()` produced.
pub fn timestamp_now() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
}

impl Backup {
    pub fn load(path: &Path) -> Result<Backup> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing backup {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    }

    /// Write to `path`, or to `path` with `-1`, `-2`, ... added before the
    /// extension if that name exists. Never overwrites; returns the path used.
    pub fn save_new(&self, path: &Path) -> Result<PathBuf> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        for attempt in 0..10_000u32 {
            let candidate = if attempt == 0 {
                path.to_path_buf()
            } else {
                numbered(path, attempt)
            };
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())
                        .with_context(|| format!("writing {}", candidate.display()))?;
                    return Ok(candidate);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(e).with_context(|| format!("creating {}", candidate.display()));
                }
            }
        }
        bail!("no free file name near {}", path.display())
    }

    /// Check the backup has the shape of `def` before it is used for writes.
    pub fn check_shape(&self, def: &BoardDef) -> Result<()> {
        ensure!(!self.layers.is_empty(), "backup has no layers");
        for (l, layer) in self.layers.iter().enumerate().take(layer_limit(def)) {
            ensure!(
                layer.len() == usize::from(def.matrix.rows),
                "backup layer {l} has {} rows, expected {}",
                layer.len(),
                def.matrix.rows
            );
            for (r, row) in layer.iter().enumerate() {
                ensure!(
                    row.len() == usize::from(def.matrix.cols),
                    "backup layer {l} row {r} has {} cols, expected {}",
                    row.len(),
                    def.matrix.cols
                );
            }
        }
        Ok(())
    }
}

/// `dir/name.json` -> `dir/name-N.json`.
fn numbered(path: &Path, n: u32) -> PathBuf {
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let name = match path.extension() {
        Some(ext) => format!("{stem}-{n}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{n}"),
    };
    path.with_file_name(name)
}

fn layer_limit(def: &BoardDef) -> usize {
    usize::from(def.layers.count)
}

/// Read one layer's `[row][col]` matrix from the board (reads only).
pub fn read_layer(board: &dyn Board, def: &BoardDef, layer: u8) -> Result<Vec<Vec<u16>>> {
    let mut matrix = Vec::new();
    for row in 0..def.matrix.rows {
        let mut cells = Vec::new();
        for col in 0..def.matrix.cols {
            cells.push(
                board
                    .get_key(layer, row, col)
                    .with_context(|| format!("reading L{layer} R{row} C{col}"))?,
            );
        }
        matrix.push(cells);
    }
    Ok(matrix)
}

/// Read the whole keymap (and the macro-slot row) from the board.
pub fn read_keymap(board: &dyn Board, def: &BoardDef) -> Result<Backup> {
    let reported = board.layer_count()?;
    ensure!(
        reported >= def.layers.count,
        "board reports {reported} layers, definition expects {}",
        def.layers.count
    );
    let layers = (0..def.layers.count)
        .map(|layer| read_layer(board, def, layer))
        .collect::<Result<Vec<_>>>()?;
    let mut macro_slots = Vec::new();
    for col in 0..def.matrix.macro_slots {
        macro_slots.push(
            board
                .get_key(0, def.matrix.macro_row, col)
                .with_context(|| format!("reading macro slot {col}"))?,
        );
    }
    Ok(Backup {
        layers,
        macro_slots,
        num_layers: Some(def.layers.count),
        matrix_rows: Some(def.matrix.rows),
        matrix_cols: Some(def.matrix.cols),
        timestamp: None,
        source: None,
        encoders: None,
    })
}

/// Read both knobs on every layer.
pub fn read_encoders(board: &dyn Board, def: &BoardDef) -> Result<BTreeMap<u8, EncoderLayer>> {
    let mut out = BTreeMap::new();
    for layer in 0..def.layers.count {
        let knob = |id: u8| -> Result<[u16; 2]> {
            Ok([
                board
                    .get_encoder(layer, id, false)
                    .with_context(|| format!("reading encoder {id} layer {layer} ccw"))?,
                board
                    .get_encoder(layer, id, true)
                    .with_context(|| format!("reading encoder {id} layer {layer} cw"))?,
            ])
        };
        out.insert(
            layer,
            EncoderLayer {
                left: knob(def.encoders.left.id)?,
                right: knob(def.encoders.right.id)?,
            },
        );
    }
    Ok(out)
}

/// Full read of the board: keymap, macro slots, encoders, timestamp.
pub fn read_board(board: &dyn Board, def: &BoardDef, source: &str) -> Result<Backup> {
    let mut data = read_keymap(board, def)?;
    data.encoders = Some(read_encoders(board, def)?);
    data.timestamp = Some(timestamp_now());
    data.source = Some(source.to_owned());
    Ok(data)
}

/// Default file name for `backup` without `-o`.
pub fn default_backup_path() -> PathBuf {
    PathBuf::from(format!(
        "keymap-backup-{}.json",
        Local::now().format("%Y-%m-%d")
    ))
}

/// `$XDG_DATA_HOME/keychron-ultra8k/snapshots`, else
/// `$HOME/.local/share/keychron-ultra8k/snapshots`.
pub fn default_snapshot_dir() -> Result<PathBuf> {
    let non_empty = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let base = match non_empty("XDG_DATA_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(non_empty("HOME").context("neither XDG_DATA_HOME nor HOME is set")?)
            .join(".local/share"),
    };
    Ok(base.join("keychron-ultra8k").join("snapshots"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotPhase {
    Pre,
    Post,
}

impl SnapshotPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            SnapshotPhase::Pre => "pre",
            SnapshotPhase::Post => "post",
        }
    }
}

pub fn snapshot_path(dir: &Path, phase: SnapshotPhase) -> PathBuf {
    dir.join(format!(
        "keymap-{}-{}.json",
        Local::now().format("%Y%m%d-%H%M%S"),
        phase.as_str()
    ))
}

/// Write a full snapshot (keymap + encoders) of the current board state to a
/// new file; an existing snapshot is never replaced.
pub fn snapshot(
    board: &dyn Board,
    def: &BoardDef,
    phase: SnapshotPhase,
    dir: &Path,
    source: &str,
) -> Result<PathBuf> {
    read_board(board, def, source)?.save_new(&snapshot_path(dir, phase))
}

/// Where a compared value lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Key {
        layer: u8,
        row: u8,
        col: u8,
    },
    MacroSlot(u8),
    Knob {
        layer: u8,
        side: &'static str,
        direction: &'static str,
    },
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Place::Key { layer, row, col } => write!(f, "L{layer} R{row} C{col}"),
            Place::MacroSlot(col) => write!(f, "macro slot {col}"),
            Place::Knob {
                layer,
                side,
                direction,
            } => write!(f, "encoder L{layer} {side} {direction}"),
        }
    }
}

/// One value where the board differs from a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub place: Place,
    /// What the board holds; `None` when it could not be read.
    pub board: Option<u16>,
    /// What the backup holds.
    pub backup: u16,
    /// The read error, when `board` is `None`.
    pub error: Option<String>,
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.board, &self.error) {
            (Some(board), _) => write!(f, "{}: expected {}, got {board}", self.place, self.backup),
            (None, error) => write!(
                f,
                "{}: read error {}",
                self.place,
                error.as_deref().unwrap_or("?")
            ),
        }
    }
}

impl Difference {
    fn unreadable(place: Place, backup: u16, error: impl std::fmt::Display) -> Self {
        Difference {
            place,
            board: None,
            backup,
            error: Some(error.to_string()),
        }
    }
}

/// Result of comparing a backup with the board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub mismatches: usize,
    pub details: Vec<Difference>,
}

impl VerifyReport {
    fn push(&mut self, detail: Difference) {
        self.mismatches += 1;
        self.details.push(detail);
    }
}

/// Keymap cells of the backup, plus the macro-slot cells when
/// `with_macro_slots`. Macro-slot cells are read for file compatibility and
/// verification only; `restore` never writes them.
fn expected_entries(
    backup: &Backup,
    def: &BoardDef,
    with_macro_slots: bool,
) -> Vec<((u8, u8, u8), u16)> {
    let mut out = Vec::new();
    for (layer, matrix) in backup.layers.iter().enumerate().take(layer_limit(def)) {
        for (row, cells) in matrix.iter().enumerate() {
            for (col, value) in cells.iter().enumerate() {
                out.push(((layer as u8, row as u8, col as u8), *value));
            }
        }
    }
    if with_macro_slots {
        for (col, value) in backup
            .macro_slots
            .iter()
            .enumerate()
            .take(usize::from(def.matrix.macro_slots))
        {
            out.push(((0, def.matrix.macro_row, col as u8), *value));
        }
    }
    out
}

fn place_of(def: &BoardDef, (layer, row, col): (u8, u8, u8)) -> Place {
    if row == def.matrix.macro_row {
        Place::MacroSlot(col)
    } else {
        Place::Key { layer, row, col }
    }
}

fn describe(def: &BoardDef, address: (u8, u8, u8)) -> String {
    place_of(def, address).to_string()
}

/// Compare keymap and macro slots (and the encoders, if `check_encoders` and
/// the backup recorded them) against the board.
pub fn verify(
    board: &dyn Board,
    def: &BoardDef,
    backup: &Backup,
    check_encoders: bool,
) -> Result<VerifyReport> {
    verify_scope(board, def, backup, check_encoders, true)
}

fn verify_scope(
    board: &dyn Board,
    def: &BoardDef,
    backup: &Backup,
    check_encoders: bool,
    check_macro_slots: bool,
) -> Result<VerifyReport> {
    backup.check_shape(def)?;
    let mut report = VerifyReport::default();
    for (address, expected) in expected_entries(backup, def, check_macro_slots) {
        match board.get_key(address.0, address.1, address.2) {
            Ok(actual) if actual == expected => {}
            Ok(actual) => report.push(Difference {
                place: place_of(def, address),
                board: Some(actual),
                backup: expected,
                error: None,
            }),
            Err(e) => report.push(Difference::unreadable(place_of(def, address), expected, e)),
        }
    }
    if let (true, Some(encoders)) = (check_encoders, &backup.encoders) {
        for detail in encoder_differences(board, def, encoders) {
            report.push(detail);
        }
    }
    Ok(report)
}

/// Compare recorded knob bindings with the board; one line per difference
/// (read errors count as differences).
pub fn encoder_differences(
    board: &dyn Board,
    def: &BoardDef,
    encoders: &BTreeMap<u8, EncoderLayer>,
) -> Vec<Difference> {
    let mut out = Vec::new();
    for (&layer, expected) in encoders.iter().filter(|(l, _)| **l < def.layers.count) {
        for (label, id, want) in [
            ("left", def.encoders.left.id, expected.left),
            ("right", def.encoders.right.id, expected.right),
        ] {
            for (direction, clockwise, want) in [("ccw", false, want[0]), ("cw", true, want[1])] {
                let place = Place::Knob {
                    layer,
                    side: label,
                    direction,
                };
                match board.get_encoder(layer, id, clockwise) {
                    Ok(got) if got == want => {}
                    Ok(got) => out.push(Difference {
                        place,
                        board: Some(got),
                        backup: want,
                        error: None,
                    }),
                    Err(e) => out.push(Difference::unreadable(place, want, e)),
                }
            }
        }
    }
    out
}

/// Stop writing after this many write errors in a row.
const MAX_CONSECUTIVE_WRITE_ERRORS: usize = 5;

/// What `restore` did (or, for a dry run, would do).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub dry_run: bool,
    pub written: usize,
    /// Keymap entries already equal to the backup, so not written.
    pub unchanged: usize,
    /// Entries that differed but were not attempted because writing aborted.
    pub skipped: usize,
    /// Writing stopped after repeated consecutive write errors.
    pub aborted: bool,
    pub errors: Vec<String>,
    /// Entries where the board differs from the backup before any write.
    pub differing: Vec<Difference>,
    /// Read-back comparison after writing (empty for a dry run).
    pub readback: VerifyReport,
}

/// Write the keymap entries of a backup that differ from the board, then read
/// them back. Neither encoders (raw encoder writes do not take effect on this
/// board) nor the macro-slot row (it reads `KC_NO` and is probably outside the
/// matrix; macro contents live in the macro buffer) are written. Writing
/// aborts after 5 consecutive write errors. With `dry_run` nothing is written
/// and `differing` lists the entries that would change.
pub fn restore(
    board: &dyn Board,
    def: &BoardDef,
    backup: &Backup,
    dry_run: bool,
) -> Result<RestoreReport> {
    backup.check_shape(def)?;
    let entries = expected_entries(backup, def, false);
    let mut report = RestoreReport {
        dry_run,
        ..RestoreReport::default()
    };
    let mut to_write = Vec::new();
    for &(address, value) in &entries {
        match board.get_key(address.0, address.1, address.2) {
            Ok(current) if current == value => report.unchanged += 1,
            Ok(current) => {
                report.differing.push(Difference {
                    place: place_of(def, address),
                    board: Some(current),
                    backup: value,
                    error: None,
                });
                to_write.push((address, value));
            }
            Err(e) => report
                .errors
                .push(format!("{}: read error {e}", describe(def, address))),
        }
    }
    if dry_run {
        return Ok(report);
    }
    if !report.errors.is_empty() {
        bail!(
            "refusing to write: could not read the board first ({})",
            report.errors[0]
        );
    }
    let mut consecutive_errors = 0;
    for (done, &(address, value)) in to_write.iter().enumerate() {
        match board.set_key(address.0, address.1, address.2, value) {
            Ok(()) => {
                report.written += 1;
                consecutive_errors = 0;
            }
            Err(e) => {
                report
                    .errors
                    .push(format!("{}: {e}", describe(def, address)));
                consecutive_errors += 1;
                if consecutive_errors >= MAX_CONSECUTIVE_WRITE_ERRORS {
                    report.aborted = true;
                    report.skipped = to_write.len() - done - 1;
                    return Ok(report);
                }
            }
        }
    }
    report.readback = verify_scope(board, def, backup, false, false)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeBoard;

    fn def() -> BoardDef {
        BoardDef::embedded().unwrap()
    }

    fn blank_backup(def: &BoardDef) -> Backup {
        read_keymap(&FakeBoard::new(def), def).unwrap()
    }

    #[test]
    fn read_keymap_shape_and_values() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let data = read_keymap(&board, &d).unwrap();
        assert_eq!(data.layers[0][0][1], 41);
        assert_eq!(data.layers.len(), 4);
        assert_eq!(data.layers[0].len(), 6);
        assert_eq!(data.layers[0][0].len(), 17);
        assert_eq!(data.macro_slots.len(), 10);
    }

    #[test]
    fn macro_slots_are_still_read_for_file_compatibility() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 6, 3, 0x7703);
        assert_eq!(read_keymap(&board, &d).unwrap().macro_slots[3], 0x7703);
    }

    #[test]
    fn save_and_load_round_trip() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/test-backup.json");
        let data = read_board(&board, &d, "wired_usb").unwrap();
        data.save(&path).unwrap();
        let loaded = Backup::load(&path).unwrap();
        assert_eq!(loaded, data);
        assert_eq!(loaded.layers[0][0][1], 41);
        assert!(loaded.timestamp.is_some());
        assert_eq!(loaded.source.as_deref(), Some("wired_usb"));
    }

    #[test]
    fn read_board_records_encoders_by_knob_id() {
        let d = def();
        let board = FakeBoard::new(&d);
        // left knob = encoder 1, right knob = encoder 0
        board.seed_encoder(2, 1, false, 170);
        board.seed_encoder(2, 1, true, 169);
        board.seed_encoder(2, 0, false, 200);
        board.seed_encoder(2, 0, true, 201);
        let data = read_board(&board, &d, "wired_usb").unwrap();
        let enc = data.encoders.unwrap();
        assert_eq!(enc.len(), 4);
        assert_eq!(enc[&2].left, [170, 169]);
        assert_eq!(enc[&2].right, [200, 201]);
    }

    #[test]
    fn timestamp_shape_matches_python_isoformat() {
        let t = timestamp_now();
        // 2026-12-15T09:39:41.894742
        assert_eq!(t.len(), 26);
        assert_eq!(&t[10..11], "T");
        assert_eq!(&t[19..20], ".");
    }

    #[test]
    fn restore_dry_run_writes_nothing() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        data.layers[0][0][1] = 99;
        let report = restore(&board, &d, &data, true).unwrap();
        assert!(report.dry_run);
        assert_eq!(report.written, 0);
        assert_eq!(report.differing.len(), 1);
        assert_eq!(
            report.differing[0].to_string(),
            "L0 R0 C1: expected 99, got 0"
        );
        assert!(board.key_writes().is_empty());
        assert_eq!(board.get_key(0, 0, 1).unwrap(), 0);
    }

    #[test]
    fn restore_writes_only_changed_keymap_entries_and_never_the_macro_row() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        data.layers[0][0][1] = 99;
        data.layers[3][5][16] = 7;
        data.macro_slots[2] = 0x7702;
        let report = restore(&board, &d, &data, false).unwrap();
        assert_eq!(report.written, 2);
        assert_eq!(report.unchanged, 4 * 6 * 17 - 2);
        assert_eq!(report.skipped, 0);
        assert!(report.errors.is_empty() && !report.aborted);
        assert_eq!(report.readback.mismatches, 0);
        assert_eq!(board.key_writes(), vec![(0, 0, 1, 99), (3, 5, 16, 7)]);
        assert_eq!(board.get_key(0, 6, 2).unwrap(), 0);
    }

    #[test]
    fn restore_of_an_identical_backup_writes_nothing() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let data = read_keymap(&board, &d).unwrap();
        let report = restore(&board, &d, &data, false).unwrap();
        assert_eq!((report.written, report.unchanged), (0, 4 * 6 * 17));
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn restore_ignores_macro_slot_differences_in_the_backup() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        data.macro_slots[0] = 0x7700;
        let dry = restore(&board, &d, &data, true).unwrap();
        assert!(dry.differing.is_empty());
        let report = restore(&board, &d, &data, false).unwrap();
        assert_eq!(report.readback.mismatches, 0);
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn restore_aborts_after_five_consecutive_write_errors() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        for col in 0..8u8 {
            data.layers[0][0][usize::from(col)] = 10 + u16::from(col);
            board.fail_writes_at(0, 0, col);
        }
        let report = restore(&board, &d, &data, false).unwrap();
        assert!(report.aborted);
        assert_eq!(report.errors.len(), 5);
        assert_eq!(report.written, 0);
        assert_eq!(report.skipped, 3);
        assert_eq!(report.readback, VerifyReport::default());
    }

    #[test]
    fn a_success_resets_the_consecutive_error_count() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        for col in 0..12u8 {
            data.layers[0][0][usize::from(col)] = 10 + u16::from(col);
            if col % 5 != 4 {
                board.fail_writes_at(0, 0, col);
            }
        }
        // 4 failures, 1 success, 4 failures, 1 success, 2 failures: never 5 in a row
        let report = restore(&board, &d, &data, false).unwrap();
        assert!(!report.aborted);
        assert_eq!(report.errors.len(), 10);
        assert_eq!(report.written, 2);
    }

    #[test]
    fn restore_reports_readback_mismatch() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.ignore_writes_at(2, 3, 4);
        let mut data = blank_backup(&d);
        data.layers[2][3][4] = 77;
        let report = restore(&board, &d, &data, false).unwrap();
        assert!(report.errors.is_empty());
        assert_eq!(report.readback.mismatches, 1);
        assert_eq!(
            report.readback.details[0].to_string(),
            "L2 R3 C4: expected 77, got 0"
        );
    }

    #[test]
    fn restore_collects_write_errors() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.fail_writes_at(1, 1, 1);
        let mut data = blank_backup(&d);
        data.layers[1][1][1] = 5;
        let report = restore(&board, &d, &data, false).unwrap();
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.written, 0);
        assert!(!report.aborted);
        assert_eq!(report.readback.mismatches, 1);
    }

    #[test]
    fn restore_rejects_wrong_shape_before_writing() {
        let d = def();
        let board = FakeBoard::new(&d);
        let mut data = blank_backup(&d);
        data.layers[1][2].pop();
        assert!(restore(&board, &d, &data, false).is_err());
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn restore_accepts_minimal_python_style_file() {
        let d = def();
        let board = FakeBoard::new(&d);
        let text = format!(
            r#"{{"layers": {}, "macro_slots": [0,0,0,0,0,0,0,0,0,0]}}"#,
            serde_json::to_string(&blank_backup(&d).layers).unwrap()
        );
        let data: Backup = serde_json::from_str(&text).unwrap();
        assert!(data.timestamp.is_none() && data.encoders.is_none());
        let report = restore(&board, &d, &data, false).unwrap();
        assert_eq!((report.written, report.unchanged), (0, 4 * 102));
    }

    #[test]
    fn verify_match_and_mismatch() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let mut data = blank_backup(&d);
        data.layers[0][0][1] = 41;
        assert_eq!(verify(&board, &d, &data, true).unwrap().mismatches, 0);
        data.layers[0][0][1] = 99;
        let report = verify(&board, &d, &data, true).unwrap();
        assert_eq!(report.mismatches, 1);
        assert_eq!(report.details.len(), 1);
        assert_eq!(
            report.details[0].to_string(),
            "L0 R0 C1: expected 99, got 41"
        );
        assert_eq!(report.details[0].board, Some(41));
    }

    #[test]
    fn verify_checks_macro_slots_and_encoders() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_encoder(3, 0, true, 7);
        let mut data = read_board(&board, &d, "x").unwrap();
        assert_eq!(verify(&board, &d, &data, true).unwrap().mismatches, 0);
        board.seed_key(0, 6, 0, 0x7700);
        board.seed_encoder(3, 0, true, 8);
        let report = verify(&board, &d, &data, true).unwrap();
        assert_eq!(report.mismatches, 2);
        assert!(
            report
                .details
                .iter()
                .any(|x| x.place == Place::MacroSlot(0))
        );
        assert!(
            report
                .details
                .iter()
                .any(|x| x.to_string().contains("encoder L3 right cw"))
        );
        // encoder checking can be switched off, and absent encoders are skipped
        assert_eq!(verify(&board, &d, &data, false).unwrap().mismatches, 1);
        data.encoders = None;
        assert_eq!(verify(&board, &d, &data, true).unwrap().mismatches, 1);
    }

    #[test]
    fn snapshot_path_names() {
        let dir = tempfile::tempdir().unwrap();
        let pre = snapshot_path(dir.path(), SnapshotPhase::Pre);
        let post = snapshot_path(dir.path(), SnapshotPhase::Post);
        assert_eq!(pre.parent().unwrap(), dir.path());
        assert!(
            pre.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .ends_with("-pre.json")
        );
        assert!(
            post.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .ends_with("-post.json")
        );
    }

    #[test]
    fn save_new_never_overwrites_and_numbers_collisions() {
        let d = def();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap-backup-2026-01-01.json");
        let mut first = blank_backup(&d);
        first.layers[0][0][1] = 1;
        let mut second = blank_backup(&d);
        second.layers[0][0][1] = 2;
        let a = first.save_new(&path).unwrap();
        let b = second.save_new(&path).unwrap();
        let c = second.save_new(&path).unwrap();
        assert_eq!(a, path);
        assert_eq!(b, dir.path().join("keymap-backup-2026-01-01-1.json"));
        assert_eq!(c, dir.path().join("keymap-backup-2026-01-01-2.json"));
        assert_eq!(Backup::load(&a).unwrap().layers[0][0][1], 1);
        assert_eq!(Backup::load(&b).unwrap().layers[0][0][1], 2);
    }

    #[test]
    fn two_snapshots_in_the_same_second_both_survive() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let mut paths = std::collections::BTreeSet::new();
        for _ in 0..4 {
            paths.insert(snapshot(&board, &d, SnapshotPhase::Pre, dir.path(), "x").unwrap());
        }
        assert_eq!(paths.len(), 4);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
    }

    #[test]
    fn snapshot_writes_file_with_encoders() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let dir = tempfile::tempdir().unwrap();
        let path = snapshot(&board, &d, SnapshotPhase::Pre, dir.path(), "wired_usb").unwrap();
        assert!(path.exists());
        let data = Backup::load(&path).unwrap();
        assert_eq!(data.layers[0][0][1], 41);
        assert!(data.encoders.is_some());
    }

    #[test]
    fn default_snapshot_dir_ends_with_app_path() {
        // The environment is process-global, so only the fixed tail is checked.
        let dir = default_snapshot_dir().unwrap();
        assert!(dir.ends_with("keychron-ultra8k/snapshots"));
    }

    const EXAMPLE: &str = include_str!("../tests/fixtures/example-backup.json");

    #[test]
    fn example_backup_loads_and_round_trips() {
        let original: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        let data: Backup = serde_json::from_str(EXAMPLE).unwrap();
        assert_eq!(data.layers.len(), 4);
        assert_eq!(data.macro_slots.len(), 10);
        assert_eq!(data.num_layers, Some(4));
        assert!(data.encoders.is_none());
        data.check_shape(&def()).unwrap();
        let rewritten = serde_json::to_string_pretty(&data).unwrap();
        let again: serde_json::Value = serde_json::from_str(&rewritten).unwrap();
        assert_eq!(again, original);
        let reloaded: Backup = serde_json::from_str(&rewritten).unwrap();
        assert_eq!(reloaded, data);
    }

    #[test]
    fn encoders_field_round_trips() {
        let d = def();
        let mut data = blank_backup(&d);
        data.encoders = Some(BTreeMap::from([(
            2,
            EncoderLayer {
                left: [170, 169],
                right: [1, 2],
            },
        )]));
        let text = serde_json::to_string(&data).unwrap();
        assert!(text.contains(r#""encoders":{"2":{"left":[170,169],"right":[1,2]}}"#));
        assert_eq!(serde_json::from_str::<Backup>(&text).unwrap(), data);
    }
}
