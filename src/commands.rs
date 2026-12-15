//! Command implementations. They take a [`Board`] and an output writer so the
//! tests can run them against the in-memory fake.

use crate::backup::{self, Backup, Difference, Place, SnapshotPhase};
use crate::bindings;
use crate::board::Board;
use crate::board_def::BoardDef;
use crate::device;
use crate::layout;
use crate::macros::{self, MacroAction};
use crate::ui;
use anyhow::{Context, Result, bail};
use qmk_via_api::scan::KeyboardDeviceInfo;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Which key a `get`/`set` addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyTarget {
    Name(String),
    Position(u8, u8),
}

impl KeyTarget {
    pub fn resolve(&self, def: &BoardDef) -> Result<(u8, u8)> {
        match self {
            KeyTarget::Name(name) => def.lookup(name),
            KeyTarget::Position(row, col) => Ok((*row, *col)),
        }
    }
}

/// Snapshot policy for write commands.
#[derive(Debug, Clone)]
pub struct SnapshotPolicy {
    pub enabled: bool,
    pub dir: PathBuf,
    /// Recorded as `source` in the snapshot files.
    pub source: String,
}

impl SnapshotPolicy {
    fn take(
        &self,
        board: &dyn Board,
        def: &BoardDef,
        phase: SnapshotPhase,
        out: &mut dyn Write,
    ) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let path = backup::snapshot(board, def, phase, &self.dir, &self.source)
            .with_context(|| format!("taking the {} snapshot", phase.as_str()))?;
        let label = match phase {
            SnapshotPhase::Pre => "Pre-snapshot",
            SnapshotPhase::Post => "Post-snapshot",
        };
        writeln!(out, "{}: {}", ui::paint(ui::BOLD, label), ui::path(&path))?;
        Ok(())
    }
}

fn place(def: &BoardDef, row: u8, col: u8) -> String {
    match def.reverse_lookup(row, col) {
        Some(name) => name.to_owned(),
        None if row == def.matrix.macro_row => format!("macro slot {col}"),
        None => "(gap/unknown)".to_owned(),
    }
}

/// `KC_A (4)`: name in its category colour, the value in `value_style`.
fn named(def: &BoardDef, value: u16, value_style: anstyle::Style) -> String {
    format!(
        "{} {}",
        ui::keycode(&def.decode(value)),
        ui::paint(value_style, format!("({value})"))
    )
}

pub fn info(board: &dyn Board, def: &BoardDef, out: &mut dyn Write) -> Result<()> {
    let rows = [
        ("Board", ui::paint(ui::BOLD_CYAN, &def.name)),
        ("Protocol version", ui::count(board.protocol_version()?)),
        ("Layers", ui::count(board.layer_count()?)),
        (
            "Matrix",
            format!(
                "{}x{}",
                ui::count(def.matrix.rows),
                ui::count(def.matrix.cols)
            ),
        ),
        ("Macros (firmware)", ui::count(board.macro_count()?)),
    ];
    write!(out, "{}", ui::key_values(&rows))?;
    Ok(())
}

pub fn get(
    board: &dyn Board,
    def: &BoardDef,
    layer: u8,
    target: &KeyTarget,
    out: &mut dyn Write,
) -> Result<()> {
    let (row, col) = target.resolve(def)?;
    def.check_address(layer, row, col)?;
    let value = board.get_key(layer, row, col)?;
    let name = place(def, row, col);
    let decoded = ui::keycode(&def.decode(value));
    let value = ui::number(value);
    match target {
        KeyTarget::Name(n) => writeln!(
            out,
            "{} (layer {}) = {value}  {decoded}",
            ui::physical(n),
            ui::layer(layer)
        )?,
        KeyTarget::Position(..) => writeln!(
            out,
            "layer {} row {row} col {col} ({}) = {value}  {decoded}",
            ui::layer(layer),
            ui::physical(&name)
        )?,
    }
    Ok(())
}

pub struct SetRequest {
    pub layer: u8,
    pub keycode: u16,
    pub target: KeyTarget,
    pub yes: bool,
    /// Allow writing to gap cells and the macro-slot row.
    pub force: bool,
    pub snapshots: SnapshotPolicy,
}

/// Why a matrix cell is not an ordinary key position, if it is not.
fn unusual_cell(def: &BoardDef, row: u8, col: u8) -> Option<&'static str> {
    if row == def.matrix.macro_row {
        Some("in the macro-slot row (reads KC_NO and is probably out of range)")
    } else if def.is_gap(row, col) {
        Some("a gap cell with no known switch")
    } else {
        None
    }
}

/// Write one key: show current -> new, require `--yes`, snapshot, write, read
/// back. Errors if the read-back differs.
pub fn set(board: &dyn Board, def: &BoardDef, req: &SetRequest, out: &mut dyn Write) -> Result<()> {
    let (row, col) = req.target.resolve(def)?;
    def.check_address(req.layer, row, col)?;
    let current = board.get_key(req.layer, row, col)?;
    writeln!(
        out,
        "Layer {} {} {}:",
        ui::layer(req.layer),
        ui::physical(&place(def, row, col)),
        ui::coordinate(format!("(row {row}, col {col})")),
    )?;
    let new_name = def.decode(req.keycode);
    let new_style = ui::Category::of_keycode(&new_name).style().bold();
    writeln!(
        out,
        "  {}  {}  {}  {}  {}",
        ui::number(current),
        ui::keycode(&def.decode(current)),
        ui::paint(ui::DIM, "->"),
        ui::number(req.keycode),
        ui::paint(new_style, new_name),
    )?;
    if let Some(reason) = unusual_cell(def, row, col) {
        writeln!(
            out,
            "{} {}",
            ui::paint(ui::BOLD_YELLOW, "Warning:"),
            ui::paint(ui::YELLOW, format!("row {row}, col {col} is {reason}."))
        )?;
        if !req.force {
            bail!("refusing to write there without --force");
        }
    }
    if !req.yes {
        writeln!(out, "Run with {} to confirm the write.", ui::flag("--yes"))?;
        return Ok(());
    }
    req.snapshots.take(board, def, SnapshotPhase::Pre, out)?;
    board
        .set_key(req.layer, row, col, req.keycode)
        .context("write failed")?;
    let actual = match board.get_key(req.layer, row, col) {
        Ok(value) => value,
        Err(e) => {
            writeln!(
                out,
                "{}",
                ui::paint(
                    ui::BOLD_RED,
                    format!("Read-back after the write failed: {e}")
                )
            )?;
            // Best effort: record whatever state the board is in.
            if let Err(snap) = req.snapshots.take(board, def, SnapshotPhase::Post, out) {
                writeln!(out, "Post-snapshot also failed: {snap:#}")?;
            }
            return Err(e.context("reading back after the write"));
        }
    };
    let verified = actual == req.keycode;
    if verified {
        writeln!(out, "Write verified: {}", ui::ok())?;
    } else {
        writeln!(
            out,
            "{}",
            ui::paint(
                ui::BOLD_RED,
                format!(
                    "Write MISMATCH: expected {}, read back {actual}",
                    req.keycode
                )
            )
        )?;
    }
    req.snapshots.take(board, def, SnapshotPhase::Post, out)?;
    if !verified {
        bail!(
            "read-back after the write was {actual}, expected {}",
            req.keycode
        );
    }
    Ok(())
}

pub fn layout(def: &BoardDef, options: &layout::Options, out: &mut dyn Write) -> Result<()> {
    layout::render(def, options, out)
}

pub fn find(def: &BoardDef, name: &str, out: &mut dyn Write) -> Result<()> {
    let hits = def.find_keycode(name);
    if hits.is_empty() {
        writeln!(out, "No known keycode matches.")?;
        return Ok(());
    }
    let mut table = ui::table(&["Dec", "Hex", "Name", "Note"]);
    ui::align_right(&mut table, &[0]);
    for h in hits {
        table.add_row(vec![
            h.value.to_string(),
            ui::paint(ui::DIM, format!("0x{:04x}", h.value)),
            ui::keycode(&h.name),
            ui::paint(ui::DIM, h.note.unwrap_or_default()),
        ]);
    }
    writeln!(out, "{}", ui::render(&table))?;
    Ok(())
}

/// Footer for backup and restore: `Summary: 4 layers x 102 keys, 0 mismatches`.
fn summary_line(def: &BoardDef, layers: usize, detail: &str, mismatches: usize) -> String {
    let status = if mismatches == 0 {
        ui::BOLD_GREEN
    } else {
        ui::BOLD_RED
    };
    format!(
        "{} {} layers x {} keys, {detail}{}",
        ui::paint(ui::BOLD, "Summary:"),
        ui::count(layers),
        ui::count(usize::from(def.matrix.rows) * usize::from(def.matrix.cols)),
        ui::paint(status, format!("{mismatches} mismatches"))
    )
}

/// How many differing entries a report lists before summarising the rest.
const DIFFERENCE_LIMIT: usize = 20;

/// Table of entries where the board differs from a backup: board value in
/// red, backup value in green, both with decoded names.
fn difference_table(def: &BoardDef, diffs: &[Difference]) -> String {
    let mut table = ui::table(&["Layer", "Key", "Board", "Backup"]);
    for d in diffs.iter().take(DIFFERENCE_LIMIT) {
        let (layer, key) = match d.place {
            Place::Key { layer, row, col } => (
                ui::layer(layer),
                format!(
                    "{} {}",
                    ui::physical(&place(def, row, col)),
                    ui::coordinate(format!("(R{row} C{col})"))
                ),
            ),
            Place::MacroSlot(col) => (
                ui::paint(ui::DIM, "-"),
                ui::physical(&format!("macro slot {col}")),
            ),
            Place::Knob {
                layer,
                side,
                direction,
            } => (
                ui::layer(layer),
                ui::physical(&format!("{side} knob {direction}")),
            ),
        };
        let board = match (d.board, &d.error) {
            (Some(value), _) => named(def, value, ui::RED),
            (None, error) => ui::paint(
                ui::YELLOW,
                format!("read error: {}", error.as_deref().unwrap_or("?")),
            ),
        };
        table.add_row(vec![layer, key, board, named(def, d.backup, ui::GREEN)]);
    }
    let mut text = ui::render(&table);
    if diffs.len() > DIFFERENCE_LIMIT {
        text.push_str(&format!(
            "\n{}",
            ui::paint(
                ui::DIM,
                format!("... and {} more", diffs.len() - DIFFERENCE_LIMIT)
            )
        ));
    }
    text
}

/// Write a backup, then read the file back from disk and verify it against
/// the board. Errors if anything differs. With `keep_existing` an existing
/// file is never replaced (a `-1`, `-2`, ... suffix is added); otherwise
/// `path` is overwritten.
pub fn backup(
    board: &dyn Board,
    def: &BoardDef,
    path: &Path,
    keep_existing: bool,
    source: &str,
    out: &mut dyn Write,
) -> Result<()> {
    let data = backup::read_board(board, def, source)?;
    let path = if keep_existing {
        data.save_new(path)?
    } else {
        data.save(path)?;
        path.to_path_buf()
    };
    writeln!(
        out,
        "{} {}",
        ui::paint(ui::BOLD, "Backup written to:"),
        ui::path(&path)
    )?;
    let written = Backup::load(&path)?;
    let report = backup::verify(board, def, &written, true)?;
    if report.mismatches == 0 {
        writeln!(out, "Verification: {} (0 mismatches)", ui::ok())?;
        writeln!(out, "{}", summary_line(def, written.layers.len(), "", 0))?;
        Ok(())
    } else {
        writeln!(
            out,
            "Verification: {} {}",
            ui::failed(),
            ui::paint(ui::BOLD_RED, format!("({} mismatches)", report.mismatches))
        )?;
        writeln!(
            out,
            "{}",
            summary_line(def, written.layers.len(), "", report.mismatches)
        )?;
        writeln!(out, "{}", difference_table(def, &report.details))?;
        bail!("backup verification found {} mismatches", report.mismatches)
    }
}

pub fn verify(board: &dyn Board, def: &BoardDef, file: &Path, out: &mut dyn Write) -> Result<()> {
    let data = Backup::load(file)?;
    let report = backup::verify(board, def, &data, true)?;
    let style = if report.mismatches == 0 {
        ui::BOLD_GREEN
    } else {
        ui::BOLD_RED
    };
    writeln!(out, "Mismatches: {}", ui::paint(style, report.mismatches))?;
    if report.mismatches == 0 {
        writeln!(out, "Backup verified: {}", ui::ok())?;
        Ok(())
    } else {
        writeln!(out, "{}", difference_table(def, &report.details))?;
        bail!(
            "board differs from {} in {} places",
            file.display(),
            report.mismatches
        )
    }
}

pub fn restore(
    board: &dyn Board,
    def: &BoardDef,
    file: &Path,
    yes: bool,
    dry_run: bool,
    snapshots: &SnapshotPolicy,
    out: &mut dyn Write,
) -> Result<()> {
    let data = Backup::load(file)?;
    data.check_shape(def)?;
    if dry_run {
        let report = backup::restore(board, def, &data, true)?;
        let style = if report.differing.is_empty() && report.errors.is_empty() {
            ui::BOLD_GREEN
        } else {
            ui::BOLD_YELLOW
        };
        writeln!(
            out,
            "{} {} entries differ from {} ({} unchanged); nothing written.",
            ui::paint(ui::BOLD, "Dry run:"),
            ui::paint(style, report.differing.len()),
            ui::path(file),
            ui::count(report.unchanged)
        )?;
        if !report.differing.is_empty() {
            writeln!(out, "{}", difference_table(def, &report.differing))?;
        }
        for e in report.errors.iter().take(10) {
            writeln!(out, "  {}", ui::paint(ui::RED, e))?;
        }
        return Ok(());
    }
    if !yes {
        writeln!(
            out,
            "{} {} {}.",
            ui::paint(ui::BOLD_YELLOW, "WARNING:"),
            ui::paint(ui::YELLOW, "this will overwrite the keyboard keymap with"),
            ui::path(file)
        )?;
        writeln!(
            out,
            "Run with {} to confirm (or {} to preview).",
            ui::flag("--yes"),
            ui::flag("--dry-run")
        )?;
        return Ok(());
    }
    snapshots.take(board, def, SnapshotPhase::Pre, out)?;
    let report = backup::restore(board, def, &data, false)?;
    writeln!(
        out,
        "Written: {}; unchanged (not written): {}; skipped after aborting: {}",
        ui::count(report.written),
        ui::count(report.unchanged),
        ui::count(report.skipped)
    )?;
    writeln!(out, "Macro slot row: not written")?;
    if !report.errors.is_empty() {
        writeln!(
            out,
            "{}",
            ui::paint(
                ui::BOLD_RED,
                format!("Write errors: {}", report.errors.len())
            )
        )?;
        for e in report.errors.iter().take(10) {
            writeln!(out, "  {}", ui::paint(ui::RED, e))?;
        }
    }
    if report.aborted {
        writeln!(
            out,
            "{}",
            ui::paint(
                ui::BOLD_RED,
                "Aborted after 5 consecutive write errors; no read-back was done."
            )
        )?;
        bail!(
            "restore aborted: {} write errors, {} entries not attempted",
            report.errors.len(),
            report.skipped
        );
    }
    if report.readback.mismatches == 0 {
        writeln!(out, "Read-back: {} (0 mismatches)", ui::ok())?;
    } else {
        writeln!(
            out,
            "{}",
            ui::paint(
                ui::BOLD_RED,
                format!("Read-back: {} MISMATCHES", report.readback.mismatches)
            )
        )?;
        writeln!(out, "{}", difference_table(def, &report.readback.details))?;
    }
    writeln!(
        out,
        "{}",
        summary_line(
            def,
            data.layers.len(),
            &format!(
                "{} written, {} unchanged, ",
                report.written, report.unchanged
            ),
            report.readback.mismatches
        )
    )?;
    if let Some(encoders) = &data.encoders {
        let differ = backup::encoder_differences(board, def, encoders).len();
        if differ > 0 {
            writeln!(
                out,
                "{}",
                ui::paint(
                    ui::YELLOW,
                    format!("Knob bindings: {differ} differ; not restored (use Keychron Launcher)")
                )
            )?;
        }
    }
    snapshots.take(board, def, SnapshotPhase::Post, out)?;
    if !report.errors.is_empty() || report.readback.mismatches > 0 {
        bail!(
            "restore incomplete: {} write errors, {} read-back mismatches",
            report.errors.len(),
            report.readback.mismatches
        );
    }
    Ok(())
}

pub fn encoder_get(board: &dyn Board, def: &BoardDef, out: &mut dyn Write) -> Result<()> {
    let encoders = backup::read_encoders(board, def)?;
    writeln!(
        out,
        "{} left knob = {}, right knob = {} (ccw / cw)",
        ui::paint(ui::BOLD, "Encoder ids:"),
        ui::count(def.encoders.left.id),
        ui::count(def.encoders.right.id)
    )?;
    let mut table = ui::table(&["Layer", "Left ccw", "Left cw", "Right ccw", "Right cw"]);
    ui::align_right(&mut table, &[0]);
    for (layer, e) in &encoders {
        let mut cells = vec![ui::layer(*layer)];
        cells.extend(
            [e.left[0], e.left[1], e.right[0], e.right[1]]
                .into_iter()
                .map(|v| named(def, v, ui::DIM)),
        );
        table.add_row(cells);
    }
    writeln!(out, "{}", ui::render(&table))?;
    writeln!(
        out,
        "{}",
        ui::paint(
            ui::DIM,
            "Note: this tool has no encoder write; raw encoder writes read back but do not \
             change what the knob sends. Use Keychron Launcher."
        )
    )?;
    Ok(())
}

/// Colour for an action kind in `macro get`.
fn action_style(action: &MacroAction) -> anstyle::Style {
    match action {
        MacroAction::Tap(_) => ui::CYAN,
        MacroAction::Down(_) => ui::GREEN,
        MacroAction::Up(_) => ui::YELLOW,
        MacroAction::DelayMs(_) => ui::BLUE,
        MacroAction::Text(_) => ui::BOLD,
        MacroAction::Malformed(_) => ui::BOLD_RED,
    }
}

/// One macro action: the verb in its action colour, the keycode in its
/// category colour. Plain text is the same as `macros::render_action`.
fn styled_action(def: &BoardDef, action: &MacroAction) -> String {
    match action {
        MacroAction::Tap(kc) | MacroAction::Down(kc) | MacroAction::Up(kc) => {
            let verb = match action {
                MacroAction::Tap(_) => "Tap",
                MacroAction::Down(_) => "Down",
                _ => "Up",
            };
            format!(
                "{}({})",
                ui::paint(action_style(action), verb),
                ui::keycode(&def.decode(*kc))
            )
        }
        _ => ui::paint(action_style(action), macros::render_action(def, action)),
    }
}

pub fn macro_get(board: &dyn Board, def: &BoardDef, raw: bool, out: &mut dyn Write) -> Result<()> {
    let bytes = board.macro_bytes()?;
    let count = usize::from(board.macro_count()?);
    let used = bytes.iter().filter(|b| **b != 0).count();
    writeln!(
        out,
        "{} {} bytes, {} non-zero; firmware reports {} macros",
        ui::paint(ui::BOLD, "Macro buffer:"),
        ui::count(bytes.len()),
        ui::count(used),
        ui::count(count)
    )?;
    for (i, actions) in macros::decode_buffer(&bytes, count).iter().enumerate() {
        let index = ui::paint(ui::BOLD, format!("{i})"));
        if actions.is_empty() {
            writeln!(out, "{index} {}", ui::paint(ui::DIM, "EMPTY"))?;
        } else {
            let steps: Vec<String> = actions.iter().map(|a| styled_action(def, a)).collect();
            writeln!(out, "{index} {}", steps.join("; "))?;
        }
    }
    if raw {
        writeln!(
            out,
            "{} {}",
            ui::paint(ui::BOLD, "Raw:"),
            ui::paint(ui::DIM, macros::hex(&bytes))
        )?;
    }
    Ok(())
}

/// Render the bindings markdown for `data` into `output`. The file is plain
/// markdown; only the status line printed to `out` is styled.
pub fn docs(
    def: &BoardDef,
    data: &Backup,
    source: &str,
    output: &Path,
    note: Option<&str>,
    out: &mut dyn Write,
) -> Result<()> {
    let md = bindings::render(def, data, source, note)?;
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, md + "\n").with_context(|| format!("writing {}", output.display()))?;
    writeln!(
        out,
        "{} {} ({} layers x {} keys, {} macro slots)",
        ui::paint(ui::BOLD, "Wrote:"),
        ui::path(output),
        ui::count(data.layers.len()),
        ui::count(usize::from(def.matrix.rows) * usize::from(def.matrix.cols)),
        ui::count(data.macro_slots.len())
    )?;
    Ok(())
}

pub fn scan(
    def: &BoardDef,
    devices: &[KeyboardDeviceInfo],
    pid: Option<u16>,
    out: &mut dyn Write,
) -> Result<()> {
    if devices.is_empty() {
        writeln!(
            out,
            "{}",
            ui::paint(
                ui::YELLOW,
                format!("No {:#06x} keyboards found.", def.vendor_id)
            )
        )?;
        return Ok(());
    }
    let mut table = ui::table(&["Sel", "VID", "PID", "Role", "Product", "Serial"]);
    for row in device::scan_rows(def, devices, pid) {
        let dim = |text: String| {
            if row.known {
                text
            } else {
                ui::paint(ui::DIM, text)
            }
        };
        table.add_row(vec![
            if row.selected {
                ui::paint(ui::BOLD_GREEN, "*")
            } else {
                String::new()
            },
            ui::paint(ui::DIM, format!("{:#06x}", row.vendor_id)),
            ui::paint(ui::DIM, format!("{:#06x}", row.product_id)),
            if row.known {
                ui::paint(ui::BOLD_CYAN, row.role)
            } else {
                dim(row.role)
            },
            row.product,
            ui::paint(ui::DIM, row.serial),
        ]);
    }
    writeln!(out, "{}", ui::render(&table))?;
    writeln!(
        out,
        "{} {}",
        ui::paint(ui::BOLD_GREEN, "*"),
        ui::paint(ui::DIM, "= the device the other commands open by default")
    )?;
    Ok(())
}

pub fn board_summary(def: &BoardDef, out: &mut dyn Write) -> Result<()> {
    let hex = |value: u32| ui::paint(ui::DIM, format!("{value:#06x}"));
    let mut rows: Vec<(String, String)> = vec![
        (
            "Board".into(),
            format!(
                "{} ({}, schema 1)",
                ui::paint(ui::BOLD_CYAN, &def.name),
                def.id
            ),
        ),
        ("Vendor id".into(), hex(u32::from(def.vendor_id))),
    ];
    for p in &def.products {
        rows.push((format!("Product {}", p.pid), p.role.clone()));
    }
    rows.push((
        "Firmware".into(),
        format!(
            "{} (VIA protocol {}, usage page {})",
            ui::paint(ui::BOLD, &def.firmware.family),
            ui::count(def.firmware.via_protocol),
            ui::paint(ui::DIM, &def.firmware.via_usage_page)
        ),
    ));
    rows.push((
        "Matrix".into(),
        format!(
            "{} rows x {} cols, macro row {} with {} slots",
            ui::count(def.matrix.rows),
            ui::count(def.matrix.cols),
            ui::count(def.matrix.macro_row),
            ui::count(def.matrix.macro_slots)
        ),
    ));
    rows.push((
        "Layers".into(),
        format!(
            "{} (primary {}, fn {})",
            ui::count(def.layers.count),
            ui::layer(def.layers.primary),
            ui::layer(def.layers.fn_layer)
        ),
    ));
    for (n, role) in &def.layers.roles {
        let shown = n.parse::<u8>().map_or_else(|_| n.clone(), ui::layer);
        rows.push((String::new(), format!("  layer {shown}: {role}")));
    }
    rows.push((
        "Physical keys".into(),
        format!(
            "{} ({} gaps, {} wide keys)",
            ui::count(def.keys.len()),
            ui::count(def.gaps.len()),
            ui::count(def.wide_keys.len())
        ),
    ));
    rows.push((
        "Encoders".into(),
        format!(
            "left id {} (click {}), right id {} (click {}); writes take effect: {}",
            ui::count(def.encoders.left.id),
            ui::physical(&def.encoders.left.click),
            ui::count(def.encoders.right.id),
            ui::physical(&def.encoders.right.click),
            ui::paint(
                if def.encoders.writes_take_effect {
                    ui::BOLD_GREEN
                } else {
                    ui::BOLD_RED
                },
                def.encoders.writes_take_effect
            )
        ),
    ));
    rows.push((
        "Keycode tables".into(),
        format!(
            "{} standard, {} zmk, {} rgb; watchlist {} entries",
            ui::count(def.keycodes.standard.len()),
            ui::count(def.keycodes.zmk.len()),
            ui::count(def.keycodes.rgb.len()),
            ui::count(def.watchlist.len())
        ),
    ));
    rows.push((
        "Mod-tap decode".into(),
        def.encodings.mod_tap.status.clone(),
    ));
    let borrowed: Vec<(&str, String)> = rows.iter().map(|(l, v)| (l.as_str(), v.clone())).collect();
    write!(out, "{}", ui::key_values(&borrowed))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeBoard;

    fn def() -> BoardDef {
        BoardDef::embedded().unwrap()
    }

    fn policy(dir: &Path, enabled: bool) -> SnapshotPolicy {
        SnapshotPolicy {
            enabled,
            dir: dir.to_path_buf(),
            source: "wired_usb".into(),
        }
    }

    /// Output with escape codes removed.
    fn run<F: FnOnce(&mut dyn Write) -> Result<()>>(f: F) -> (Result<()>, String) {
        let (r, raw) = run_raw(f);
        (r, ui::strip(&raw))
    }

    /// Output as the command wrote it, escape codes included.
    fn run_raw<F: FnOnce(&mut dyn Write) -> Result<()>>(f: F) -> (Result<()>, String) {
        let mut buf = Vec::new();
        let r = f(&mut buf);
        (r, String::from_utf8(buf).unwrap())
    }

    fn words(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn snapshot_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn set_req(d: &BoardDef, yes: bool, snaps: SnapshotPolicy) -> SetRequest {
        let _ = d;
        SetRequest {
            layer: 2,
            keycode: 71,
            target: KeyTarget::Name("ins".into()),
            yes,
            force: false,
            snapshots: snaps,
        }
    }

    #[test]
    fn get_by_name_and_position() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(2, 0, 1, 41);
        let (r, text) = run(|o| get(&board, &d, 2, &KeyTarget::Name("esc".into()), o));
        r.unwrap();
        assert_eq!(text, "esc (layer 2) = 41 (0x0029)  KC_ESC\n");
        let (r, text) = run(|o| get(&board, &d, 2, &KeyTarget::Position(1, 15), o));
        r.unwrap();
        assert!(text.contains("(gap/unknown)"), "{text}");
        let (r, _) = run(|o| get(&board, &d, 9, &KeyTarget::Name("esc".into()), o));
        assert!(r.is_err());
        let (r, _) = run(|o| get(&board, &d, 2, &KeyTarget::Name("bogus".into()), o));
        assert!(r.is_err());
    }

    #[test]
    fn set_without_yes_writes_nothing_and_snapshots_nothing() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let (r, text) = run(|o| set(&board, &d, &set_req(&d, false, policy(dir.path(), true)), o));
        r.unwrap();
        assert!(text.contains("Run with --yes"));
        assert!(board.key_writes().is_empty());
        assert!(snapshot_names(dir.path()).is_empty());
    }

    #[test]
    fn set_with_yes_takes_pre_and_post_snapshots_and_verifies() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let (r, text) = run(|o| set(&board, &d, &set_req(&d, true, policy(dir.path(), true)), o));
        r.unwrap();
        assert!(text.contains("Write verified: OK"), "{text}");
        assert_eq!(board.key_writes(), vec![(2, 0, 14, 71)]);
        let names = snapshot_names(dir.path());
        assert_eq!(names.len(), 2);
        assert!(names.iter().any(|n| n.ends_with("-pre.json")));
        assert!(names.iter().any(|n| n.ends_with("-post.json")));
        let pre = names.iter().find(|n| n.ends_with("-pre.json")).unwrap();
        let post = names.iter().find(|n| n.ends_with("-post.json")).unwrap();
        assert_eq!(
            Backup::load(&dir.path().join(pre)).unwrap().layers[2][0][14],
            0
        );
        assert_eq!(
            Backup::load(&dir.path().join(post)).unwrap().layers[2][0][14],
            71
        );
    }

    #[test]
    fn set_no_snapshot_skips_them() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let (r, _) = run(|o| set(&board, &d, &set_req(&d, true, policy(dir.path(), false)), o));
        r.unwrap();
        assert!(snapshot_names(dir.path()).is_empty());
        assert_eq!(board.key_writes().len(), 1);
    }

    #[test]
    fn set_reports_readback_mismatch_as_error() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.ignore_writes_at(2, 0, 14);
        let dir = tempfile::tempdir().unwrap();
        let (r, text) = run(|o| set(&board, &d, &set_req(&d, true, policy(dir.path(), true)), o));
        assert!(r.is_err());
        assert!(
            text.contains("Write MISMATCH: expected 71, read back 0"),
            "{text}"
        );
        assert_eq!(snapshot_names(dir.path()).len(), 2);
    }

    #[test]
    fn set_takes_a_post_snapshot_even_when_the_readback_errors() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.fail_next_read_after_write_at(2, 0, 14);
        let dir = tempfile::tempdir().unwrap();
        let (r, text) = run(|o| set(&board, &d, &set_req(&d, true, policy(dir.path(), true)), o));
        assert!(r.is_err());
        assert!(text.contains("Read-back after the write failed"), "{text}");
        assert!(text.contains("Post-snapshot:"), "{text}");
        assert_eq!(snapshot_names(dir.path()).len(), 2);
    }

    #[test]
    fn set_aborts_before_writing_when_the_pre_snapshot_fails() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        std::fs::write(&blocker, "x").unwrap();
        let (r, _) = run(|o| set(&board, &d, &set_req(&d, true, policy(&blocker, true)), o));
        assert!(r.is_err());
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn set_refuses_gap_and_macro_row_cells_without_force() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        for (done, (row, col, what)) in [(1, 15, "gap cell"), (6, 0, "macro-slot row")]
            .into_iter()
            .enumerate()
        {
            let mut req = set_req(&d, true, policy(dir.path(), false));
            req.target = KeyTarget::Position(row, col);
            let (r, text) = run(|o| set(&board, &d, &req, o));
            assert!(r.is_err());
            assert!(text.contains("Warning:") && text.contains(what), "{text}");
            assert_eq!(board.key_writes().len(), done);
            req.force = true;
            let (r, text) = run(|o| set(&board, &d, &req, o));
            r.unwrap();
            assert!(text.contains("Warning:"), "{text}");
        }
        assert_eq!(board.key_writes().len(), 2);
    }

    #[test]
    fn set_validates_the_address() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let mut req = set_req(&d, true, policy(dir.path(), true));
        req.layer = 7;
        assert!(run(|o| set(&board, &d, &req, o)).0.is_err());
        req.layer = 2;
        req.target = KeyTarget::Position(6, 10);
        assert!(run(|o| set(&board, &d, &req, o)).0.is_err());
        assert!(board.key_writes().is_empty());
    }

    #[test]
    fn restore_needs_yes_and_dry_run_is_free() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.layers[0][0][1] = 99;
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), true);

        let (r, text) = run(|o| restore(&board, &d, &file, false, false, &snaps, o));
        r.unwrap();
        assert!(text.contains("Run with --yes"));
        assert!(board.key_writes().is_empty());

        let (r, text) = run(|o| restore(&board, &d, &file, false, true, &snaps, o));
        r.unwrap();
        assert!(text.contains("Dry run: 1 entries differ"), "{text}");
        assert!(text.contains("(407 unchanged)"), "{text}");
        assert!(board.key_writes().is_empty());
        assert!(!dir.path().join("snaps").exists());
    }

    #[test]
    fn restore_with_yes_snapshots_writes_and_reads_back() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.layers[0][0][1] = 99;
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), true);
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        r.unwrap();
        assert!(text.contains("Read-back: OK"), "{text}");
        assert!(
            text.contains("Written: 1; unchanged (not written): 407"),
            "{text}"
        );
        assert!(text.contains("Macro slot row: not written"), "{text}");
        assert_eq!(board.get_key(0, 0, 1).unwrap(), 99);
        assert_eq!(snapshot_names(&dir.path().join("snaps")).len(), 2);
    }

    #[test]
    fn restore_reports_knob_bindings_that_differ_without_failing() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.encoders.as_mut().unwrap().get_mut(&2).unwrap().left = [170, 169];
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), false);
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        r.unwrap();
        assert!(
            text.contains("Knob bindings: 2 differ; not restored (use Keychron Launcher)"),
            "{text}"
        );
        // knob bindings that match print nothing
        let matching = backup::read_board(&board, &d, "x").unwrap();
        matching.save(&file).unwrap();
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        r.unwrap();
        assert!(!text.contains("Knob bindings"), "{text}");
        // a backup without encoders prints nothing about knobs
        let mut plain = backup::read_keymap(&board, &d).unwrap();
        plain.encoders = None;
        plain.save(&file).unwrap();
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        r.unwrap();
        assert!(!text.contains("Knob bindings"), "{text}");
    }

    #[test]
    fn restore_aborts_and_fails_after_repeated_write_errors() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        for col in 0..6u8 {
            data.layers[0][0][usize::from(col)] = 9;
            board.fail_writes_at(0, 0, col);
        }
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), false);
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        assert!(r.is_err());
        assert!(text.contains("skipped after aborting: 1"), "{text}");
        assert!(text.contains("Aborted after 5 consecutive"), "{text}");
    }

    #[test]
    fn restore_reports_readback_mismatches_as_failure() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.ignore_writes_at(1, 2, 3);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.layers[1][2][3] = 5;
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), false);
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        assert!(r.is_err());
        assert!(text.contains("Read-back: 1 MISMATCHES"), "{text}");
        assert!(
            text.contains("w (R2 C3)") && text.contains("KC_NO (0)"),
            "{text}"
        );
    }

    #[test]
    fn backup_writes_then_verifies() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(0, 0, 1, 41);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out/b.json");
        let (r, text) = run(|o| backup(&board, &d, &file, true, "wired_usb", o));
        r.unwrap();
        assert!(text.contains("Verification: OK (0 mismatches)"), "{text}");
        assert!(file.exists());
        // a second default-named backup keeps the first
        let (r, text) = run(|o| backup(&board, &d, &file, true, "wired_usb", o));
        r.unwrap();
        assert!(text.contains("b-1.json"), "{text}");
        assert!(dir.path().join("out/b.json").exists());
        // an explicit path is overwritten
        let (r, _) = run(|o| backup(&board, &d, &file, false, "wired_usb", o));
        r.unwrap();
        let (r, text) = run(|o| verify(&board, &d, &file, o));
        r.unwrap();
        assert!(text.contains("Backup verified: OK"));
        board.seed_key(0, 0, 1, 42);
        let (r, text) = run(|o| verify(&board, &d, &file, o));
        assert!(r.is_err());
        assert!(text.contains("Mismatches: 1"));
    }

    #[test]
    fn encoder_get_prints_both_knobs_for_every_layer() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_encoder(2, 1, false, 170);
        board.seed_encoder(2, 1, true, 169);
        let (r, text) = run(|o| encoder_get(&board, &d, o));
        r.unwrap();
        let row = text
            .lines()
            .find(|l| l.trim_start().starts_with("2 "))
            .unwrap();
        assert_eq!(
            words(row),
            "2 KC_VOLD (170) KC_VOLU (169) KC_NO (0) KC_NO (0)"
        );
        assert_eq!(
            text.lines()
                .filter(|l| l.trim_start().starts_with(char::is_numeric))
                .count(),
            4
        );
        assert!(text.contains("no encoder write"));
    }

    #[test]
    fn macro_get_pads_to_the_firmware_macro_count() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_macro_count(16);
        let (r, text) = run(|o| macro_get(&board, &d, false, o));
        r.unwrap();
        assert!(text.contains("firmware reports 16 macros"), "{text}");
        assert_eq!(text.lines().filter(|l| l.contains(") EMPTY")).count(), 16);
    }

    #[test]
    fn macro_get_decodes_the_buffer() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_macro_bytes(&[1, 1, 4, 0, 0]);
        let (r, text) = run(|o| macro_get(&board, &d, true, o));
        r.unwrap();
        assert!(text.contains("0) Tap(KC_A)"));
        assert!(text.contains("1) EMPTY"));
        assert!(text.contains("Raw: 01 01 04 00 00"));
    }

    #[test]
    fn find_prints_value_name_and_note() {
        let d = def();
        let (r, text) = run(|o| find(&d, "sysreq", o));
        r.unwrap();
        assert!(
            words(&text).contains("154 0x009a KC_SYSREQ Distinct HID usage"),
            "{text}"
        );
        assert!(words(&text).starts_with("Dec Hex Name Note"), "{text}");
        let (_, none) = run(|o| find(&d, "zzzzzz", o));
        assert_eq!(none, "No known keycode matches.\n");
    }

    fn plain_layout(width: Option<u16>) -> layout::Options<'static> {
        layout::Options {
            bindings: None,
            color: false,
            width,
        }
    }

    #[test]
    fn layout_lists_both_halves() {
        let d = def();
        let (r, text) = run(|o| layout(&d, &plain_layout(None), o));
        r.unwrap();
        assert!(text.contains("=== LEFT HALF ==="));
        assert!(text.contains("=== RIGHT HALF ==="));
        let words = words(&text);
        assert!(words.contains("R0 knob_left esc f1"), "{text}");
        assert!(words.contains("0,0 0,1 0,2"), "{text}");
        assert!(words.contains("arrow_down arrow_right"), "{text}");
        // a wide key is one cell spanning its matrix columns; gaps are shown
        assert!(words.contains("R4 m4 shift_left z x"), "{text}");
        assert!(words.contains("4,0 4,1-2 4,3"), "{text}");
        assert!(words.contains("space_right cmd_right"), "{text}");
        assert!(words.contains("5,8-10 5,11"), "{text}");
        assert!(words.contains("fn_left gap option_left"), "{text}");
        assert!(!words.contains("wide"), "{text}");
    }

    #[test]
    fn layout_wraps_to_the_terminal_width_by_column_group() {
        let d = def();
        let groups = |text: &str| text.lines().filter(|l| l.starts_with("row ")).count();
        let (r, wide) = run(|o| layout(&d, &plain_layout(Some(200)), o));
        r.unwrap();
        assert_eq!(groups(&wide), 2, "one group per half at 200 columns");
        for width in [200usize, 120, 80, 60, 40] {
            let (r, text) = run(|o| layout(&d, &plain_layout(Some(width as u16)), o));
            r.unwrap();
            let longest = text.lines().map(|l| l.chars().count()).max().unwrap();
            assert!(
                longest <= width,
                "width {width}: longest line {longest}\n{text}"
            );
        }
        let (_, narrow) = run(|o| layout(&d, &plain_layout(Some(60)), o));
        assert!(groups(&narrow) > groups(&wide), "{narrow}");
        // every physical key still appears once per grid
        for key in d.all_key_names() {
            assert!(words(&narrow).contains(key), "{key} missing at 60 columns");
        }
    }

    fn fixture_layer(d: &BoardDef, layer: u8) -> Vec<Vec<u16>> {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/example-backup.json");
        let data = Backup::load(&file).unwrap();
        data.check_shape(d).unwrap();
        data.layers[usize::from(layer)].clone()
    }

    fn bound_layout<'a>(cells: &'a [Vec<u16>], color: bool) -> layout::Options<'a> {
        layout::Options {
            bindings: Some(layout::Bindings {
                layer: 2,
                cells,
                source: Some(PathBuf::from("b.json")),
            }),
            color,
            width: Some(200),
        }
    }

    #[test]
    fn layout_with_bindings_shows_each_keys_binding_and_name() {
        let d = def();
        let cells = fixture_layer(&d, 2);
        let (r, text) = run(|o| layout(&d, &bound_layout(&cells, false), o));
        r.unwrap();
        let words = words(&text);
        assert!(words.starts_with("Layer 2: win base"), "{text}");
        assert!(words.contains("R0 MUTE ESC F1 F2"), "{text}");
        assert!(words.contains("knob_left esc f1 f2"), "{text}");
        assert!(words.contains("LT(3,SPACE)"), "{text}");
        assert!(!text.contains("Legend"), "{text}");
        assert!(!text.contains('■'), "{text}");
    }

    #[test]
    fn layout_colours_by_binding_category_and_prints_a_legend_only_in_colour() {
        let d = def();
        let cells = fixture_layer(&d, 2);
        let (r, raw) = run_raw(|o| layout(&d, &bound_layout(&cells, true), o));
        r.unwrap();
        assert!(raw.contains('■'), "legend swatches");
        let esc_line = raw.lines().find(|l| l.contains("ESC")).unwrap();
        // ESC is editing (bright cyan), F1 function (bright magenta),
        // MUTE media (bright green), LT(...) layer/macro (bold bright yellow)
        assert!(esc_line.contains("\x1b[96mESC"), "{esc_line:?}");
        assert!(esc_line.contains("\x1b[95mF1"), "{esc_line:?}");
        assert!(esc_line.contains("\x1b[92mMUTE"), "{esc_line:?}");
        assert!(raw.contains("\x1b[93mLT(3,SPACE)"), "{raw:?}");
        // the stripped colour output is the plain output plus the legend
        let plain = run(|o| layout(&d, &bound_layout(&cells, false), o)).1;
        let stripped = ui::strip(&raw);
        let without_legend: String = stripped
            .lines()
            .filter(|l| !l.contains('■'))
            .map(|l| format!("{l}\n"))
            .collect();
        let squeeze = |t: &str| t.replace("\n\n\n", "\n\n");
        assert_eq!(squeeze(&without_legend), squeeze(&plain));
    }

    #[test]
    fn layout_without_bindings_colours_by_physical_role() {
        let d = def();
        let options = layout::Options {
            bindings: None,
            color: true,
            width: Some(200),
        };
        let (r, raw) = run_raw(|o| layout(&d, &options, o));
        r.unwrap();
        let line = raw.lines().find(|l| l.contains("knob_left")).unwrap();
        assert!(
            line.contains("\x1b[92mknob_left"),
            "media-coloured knob: {line:?}"
        );
        assert!(line.contains("\x1b[96mesc"), "{line:?}");
        assert!(line.contains("\x1b[95mf1"), "{line:?}");
        assert!(raw.contains("\x1b[1m\x1b[93mm1"), "macro key: {raw:?}");
    }

    #[test]
    fn info_and_board_summary() {
        let d = def();
        let board = FakeBoard::new(&d);
        let (r, text) = run(|o| info(&board, &d, o));
        r.unwrap();
        assert!(words(&text).contains("Protocol version: 12"), "{text}");
        assert!(words(&text).contains("Matrix: 6x17"), "{text}");
        board.seed_macro_count(16);
        let (r, text) = run(|o| info(&board, &d, o));
        r.unwrap();
        assert!(words(&text).contains("Macros (firmware): 16"), "{text}");
        let (r, text) = run(|o| board_summary(&d, o));
        r.unwrap();
        assert!(
            words(&text).contains("Physical keys: 91 (11 gaps, 6 wide keys)"),
            "{text}"
        );
    }

    #[test]
    fn styled_output_has_escape_codes_that_strip_cleanly() {
        let d = def();
        let board = FakeBoard::new(&d);
        let (r, raw) = run_raw(|o| find(&d, "sysreq", o));
        r.unwrap();
        assert!(raw.contains('\x1b'));
        assert!(!ui::strip(&raw).contains('\x1b'));
        let (r, raw) = run_raw(|o| layout(&d, &plain_layout(None), o));
        r.unwrap();
        assert!(raw.contains('\x1b'));
        let (r, raw) = run_raw(|o| encoder_get(&board, &d, o));
        r.unwrap();
        assert!(raw.contains('\x1b'));
    }

    #[test]
    fn set_preview_shows_current_to_new_and_warnings() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(2, 0, 14, 0);
        let dir = tempfile::tempdir().unwrap();
        let (r, text) = run(|o| {
            set(
                &board,
                &d,
                &set_req(&d, false, policy(dir.path(), false)),
                o,
            )
        });
        r.unwrap();
        assert!(
            words(&text).contains("0 (0x0000) KC_NO -> 71 (0x0047)"),
            "{text}"
        );
        let mut req = set_req(&d, false, policy(dir.path(), false));
        req.target = KeyTarget::Position(1, 15);
        let (r, raw) = run_raw(|o| set(&board, &d, &req, o));
        assert!(r.is_err());
        let warning = raw.lines().find(|l| l.contains("Warning:")).unwrap();
        assert!(warning.contains("\x1b[33m"), "yellow: {warning:?}");
    }

    #[test]
    fn verify_and_dry_run_tables_list_decoded_board_and_backup_values() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.layers[2][0][1] = 41; // esc
        data.save(&file).unwrap();
        let (r, text) = run(|o| verify(&board, &d, &file, o));
        assert!(r.is_err());
        assert!(words(&text).contains("Mismatches: 1"), "{text}");
        assert!(words(&text).contains("Layer Key Board Backup"), "{text}");
        assert!(
            words(&text).contains("2 esc (R0 C1) KC_NO (0) KC_ESC (41)"),
            "{text}"
        );
        let snaps = policy(&dir.path().join("snaps"), false);
        let (r, raw) = run_raw(|o| restore(&board, &d, &file, false, true, &snaps, o));
        r.unwrap();
        assert!(
            raw.contains("\x1b[31m") && raw.contains("\x1b[32m"),
            "red and green: {raw:?}"
        );
        assert!(words(&ui::strip(&raw)).contains("2 esc (R0 C1) KC_NO (0) KC_ESC (41)"));
        // a matching board: green zero summary and no table
        board.seed_key(2, 0, 1, 41);
        let (r, raw) = run_raw(|o| verify(&board, &d, &file, o));
        r.unwrap();
        assert!(raw.contains("Mismatches: \x1b[1m\x1b[32m0"), "{raw:?}");
    }

    #[test]
    fn files_written_by_the_tool_never_contain_escape_codes() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let (r, raw) = run_raw(|o| backup(&board, &d, &file, true, "wired_usb", o));
        r.unwrap();
        assert!(raw.contains('\x1b'), "status text is styled");
        let snaps = policy(&dir.path().join("snaps"), true);
        let (r, _) = run(|o| snaps.take(&board, &d, SnapshotPhase::Pre, o));
        r.unwrap();
        let md = dir.path().join("bindings.md");
        let data = Backup::load(&file).unwrap();
        let (r, _) = run_raw(|o| docs(&d, &data, "b.json", &md, None, o));
        r.unwrap();
        let mut files = vec![file, md];
        files.extend(
            std::fs::read_dir(dir.path().join("snaps"))
                .unwrap()
                .map(|e| e.unwrap().path()),
        );
        assert_eq!(files.len(), 3);
        for path in files {
            let bytes = std::fs::read(&path).unwrap();
            assert!(!bytes.contains(&0x1b), "escape byte in {}", path.display());
        }
    }

    #[test]
    fn macro_get_text_is_unchanged_by_styling() {
        let d = def();
        let board = FakeBoard::new(&d);
        let bytes = [
            1, 1, 4, 1, 4, b'5', b'0', b'|', b'h', b'i', 0, 1, 2, 225, 1, 3, 225,
        ];
        board.seed_macro_bytes(&bytes);
        board.seed_macro_count(4);
        let (r, text) = run(|o| macro_get(&board, &d, false, o));
        r.unwrap();
        let expected: Vec<String> = macros::render_buffer(&d, &bytes, 4);
        let got: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(got, expected, "{text}");
        let (_, raw) = run_raw(|o| macro_get(&board, &d, false, o));
        // verb in the action colour, keycode in its category colour (letter: cyan)
        assert!(
            raw.contains("\x1b[36mTap\x1b[0m(\x1b[36mKC_A\x1b[0m)"),
            "{raw:?}"
        );
        assert!(
            raw.contains("\x1b[32mDown\x1b[0m(\x1b[33mKC_LEFT_SHIFT"),
            "{raw:?}"
        );
    }

    #[test]
    fn scan_marks_the_default_device_and_the_other_ones() {
        use qmk_via_api::scan::KeyboardDeviceInfo;
        let d = def();
        let info = |pid: u16, product: &str, serial: &str| KeyboardDeviceInfo {
            vendor_id: 0x3434,
            product_id: pid,
            usage_page: 0xff60,
            manufacturer: None,
            product: Some(product.into()),
            serial_number: Some(serial.into()),
        };
        let devices = [
            info(0xd026, "Keychron Link-KM", "0123456789ABCDEF"),
            info(0x12b0, "Q11 Ultra 8K", ""),
        ];
        let (r, text) = run(|o| scan(&d, &devices, None, o));
        r.unwrap();
        let words = words(&text);
        assert!(
            words.contains("0x3434 0xd026 other Keychron device (not this board; ignored unless --pid) Keychron Link-KM 0123456789ABCDEF"),
            "{text}"
        );
        assert!(words.contains("* 0x3434 0x12b0"), "{text}");
        assert!(words.contains("Q11 Ultra 8K -"), "{text}");
        let (_, none) = run(|o| scan(&d, &[], None, o));
        assert!(none.starts_with("No 0x3434 keyboards found."));
    }

    #[test]
    fn backup_and_restore_end_with_a_coloured_summary() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.json");
        let (r, raw) = run_raw(|o| backup(&board, &d, &file, true, "wired_usb", o));
        r.unwrap();
        assert!(
            ui::strip(&raw).contains("Summary: 4 layers x 102 keys, 0 mismatches\n"),
            "{raw}"
        );
        assert!(
            raw.contains("\x1b[1m\x1b[32m0 mismatches"),
            "green zero: {raw:?}"
        );
        let mut data = backup::read_board(&board, &d, "x").unwrap();
        data.layers[0][0][1] = 99;
        data.save(&file).unwrap();
        let snaps = policy(&dir.path().join("snaps"), false);
        let (r, text) = run(|o| restore(&board, &d, &file, true, false, &snaps, o));
        r.unwrap();
        assert!(
            text.contains("Summary: 4 layers x 102 keys, 1 written, 407 unchanged, 0 mismatches"),
            "{text}"
        );
    }

    #[test]
    fn keycode_names_carry_their_category_colour_everywhere() {
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(2, 0, 1, 41);
        // get: physical name bold, layer 2 bold green, KC_ESC editing (bright cyan)
        let (r, raw) = run_raw(|o| get(&board, &d, 2, &KeyTarget::Name("esc".into()), o));
        r.unwrap();
        assert!(raw.contains("\x1b[1mesc"), "{raw:?}");
        assert!(raw.contains("\x1b[1m\x1b[32m2"), "{raw:?}");
        assert!(raw.contains("\x1b[96mKC_ESC"), "{raw:?}");
        assert!(raw.contains("\x1b[2m(0x0029)"), "hex is dim: {raw:?}");
        // find: KC_SYSREQ is a system key (bright red)
        let (_, raw) = run_raw(|o| find(&d, "sysreq", o));
        assert!(raw.contains("\x1b[91mKC_SYSREQ"), "{raw:?}");
        // set preview: current KC_NO is dim, the new KC_SCROLL_LOCK is system (bold bright red)
        let dir = tempfile::tempdir().unwrap();
        let (r, raw) = run_raw(|o| {
            set(
                &board,
                &d,
                &set_req(&d, false, policy(dir.path(), false)),
                o,
            )
        });
        r.unwrap();
        assert!(raw.contains("\x1b[2mKC_NO"), "{raw:?}");
        assert!(raw.contains("\x1b[1m\x1b[91mKC_SCROLL_LOCK"), "{raw:?}");
        assert!(raw.contains("\x1b[1m\x1b[33m--yes"), "yes hint: {raw:?}");
        // encoder get: layer numbers and keycodes
        board.seed_encoder(3, 1, false, 170);
        let (r, raw) = run_raw(|o| encoder_get(&board, &d, o));
        r.unwrap();
        assert!(raw.contains("\x1b[92mKC_VOLD"), "media: {raw:?}");
        assert!(
            raw.contains("\x1b[1m\x1b[33m3"),
            "layer 3 bold yellow: {raw:?}"
        );
    }

    #[test]
    fn docs_summary_counts_layers_and_keys() {
        let d = def();
        let board = FakeBoard::new(&d);
        let dir = tempfile::tempdir().unwrap();
        let data = backup::read_board(&board, &d, "x").unwrap();
        let md = dir.path().join("b.md");
        let (r, raw) = run_raw(|o| docs(&d, &data, "b.json", &md, None, o));
        r.unwrap();
        assert!(raw.contains("\x1b[4m"), "path underlined: {raw:?}");
        assert!(
            ui::strip(&raw).starts_with("Wrote: ")
                && ui::strip(&raw).contains("(4 layers x 102 keys, "),
            "{raw}"
        );
    }

    #[test]
    fn scan_marks_the_default_device_in_green() {
        use qmk_via_api::scan::KeyboardDeviceInfo;
        let d = def();
        let devices = [KeyboardDeviceInfo {
            vendor_id: 0x3434,
            product_id: 0x12b0,
            usage_page: 0xff60,
            manufacturer: None,
            product: Some("Q11 Ultra 8K".into()),
            serial_number: None,
        }];
        let (r, raw) = run_raw(|o| scan(&d, &devices, None, o));
        r.unwrap();
        assert!(raw.contains("\x1b[1m\x1b[32m*"), "{raw:?}");
    }

    #[test]
    fn layout_marks_set_cells_of_live_reads_without_writing() {
        // read_layer only reads; the fake records writes
        let d = def();
        let board = FakeBoard::new(&d);
        board.seed_key(2, 0, 1, 41);
        let cells = backup::read_layer(&board, &d, 2).unwrap();
        assert_eq!(cells[0][1], 41);
        assert!(board.key_writes().is_empty());
        let (r, text) = run(|o| layout(&d, &bound_layout(&cells, false), o));
        r.unwrap();
        assert!(words(&text).contains("R0 no ESC no no"), "{text}");
    }
}
