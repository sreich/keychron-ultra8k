# Architecture

The tool is a thin binary over a library. All command logic talks to a `Board` trait,
so the same code runs against the real keyboard (through `qmk-via-api`) or an in-memory
fake in tests.

```mermaid
flowchart TD
    main[main.rs] --> cli[cli: arguments and dispatch]
    cli --> device[device: find and open the keyboard]
    cli --> commands[commands: scan info get set find backup restore docs macro]
    commands --> backup[backup: backup, verify, restore, snapshots]
    commands --> bindings[bindings: bindings.md renderer]
    commands --> macros[macros: macro buffer decoder]
    commands --> keycodes[keycodes: decode and search]
    commands --> board{{Board trait}}
    backup --> board
    macros --> keycodes
    bindings --> keycodes
    keycodes --> def[board_def: board definition]
    def --> json[(boards/q11-ultra-8k.json)]
    board --> real[KeyboardApi impl]
    board --> fake[fake: in-memory board, tests only]
    device --> real
    real --> hw[Keyboard over hidraw]
```

## Modules

Line counts are `wc -l` of the file, including its unit tests.

| File | Lines | Responsibility |
| --- | ---: | --- |
| `src/main.rs` | 18 | Parses arguments, runs the command, maps errors to the exit code. |
| `src/cli.rs` | 533 | clap definition of every command and the dispatch to `commands`. |
| `src/commands.rs` | 882 | One function per command; takes a `Board` and a writer, so tests capture the output. |
| `src/backup.rs` | 841 | Backup file format, verify, restore (diff-only writes), pre/post snapshots. |
| `src/bindings.rs` | 339 | Renders a backup as the "what is bound where" markdown. |
| `src/macros.rs` | 265 | Decodes the macro buffer; read-only. |
| `src/keycodes.rs` | 220 | Keycode decode (basic, layer-tap, mod-tap, macro, custom) and name search. |
| `src/board.rs` | 53 | The `Board` trait and its `KeyboardApi` implementation. |
| `src/device.rs` | 150 | Scans for devices, picks the PID, refuses devices not in the board definition. |
| `src/board_def.rs` | 618 | Loads and validates the board definition; key names, gaps, encoders. |
| `src/fake.rs` | 172 | In-memory `Board` (compiled for tests or `--features fake`). |
| `src/lib.rs` | 13 | Module list. |
| `boards/q11-ultra-8k.json` | 1282 | The board definition, embedded in the binary. |
| `tests/safety.rs` | 141 | Source scan that keeps destructive VIA operations unreachable. |
| `tests/parity.rs` | 102 | Generated bindings match rows from the earlier Python tool. |
| `tests/cli_smoke.rs` | 52 | Runs the built binary for commands that need no keyboard. |

## Safety layering

1. **The `Board` trait is the only door to the keyboard.** It has reads
   (`get_key`, `layer_count`, `protocol_version`, `get_encoder`, `macro_bytes`,
   `macro_count`) and exactly one write, `set_key`.
2. **Commands gate writes.** `set` and `restore` need `--yes`, take a pre-snapshot first
   (if that fails nothing is written) and a post-snapshot after, and read everything
   back.
3. **`restore` is diff-only** and stops after 5 consecutive write errors.
4. **A source scan enforces the rest.** `tests/safety.rs` fails if any source file
   names the EEPROM-reset, bootloader-jump, macro-write, lighting-write or raw-command
   operations, or uses a `KeyboardApi::` item outside a short allow-list
   (`board.rs` and `device.rs` only).

## Excerpts

The `Board` trait (`src/board.rs`):

```rust
pub trait Board {
    fn get_key(&self, layer: u8, row: u8, col: u8) -> Result<u16>;
    /// Write one keymap entry. Callers must have `--yes` and a snapshot.
    fn set_key(&self, layer: u8, row: u8, col: u8, keycode: u16) -> Result<()>;
    fn layer_count(&self) -> Result<u8>;
    fn protocol_version(&self) -> Result<u16>;
    fn get_encoder(&self, layer: u8, id: u8, clockwise: bool) -> Result<u16>;
    /// The whole macro buffer, macros separated by 0x00.
    fn macro_bytes(&self) -> Result<Vec<u8>>;
    /// Number of macros the firmware supports (read-only VIA query).
    fn macro_count(&self) -> Result<u8>;
}
```

The write loop of `restore` (`src/backup.rs`): only entries that differ are in
`to_write`, and five errors in a row abort.

```rust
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
```

The `--yes` gate in `set` (`src/commands.rs`): without it the command returns before the
snapshot and the write.

```rust
if !req.yes {
    writeln!(out, "Run with --yes to confirm the write.")?;
    return Ok(());
}
req.snapshots.take(board, def, SnapshotPhase::Pre, out)?;
board
    .set_key(req.layer, row, col, req.keycode)
    .context("write failed")?;
```

Board definition data (`boards/q11-ultra-8k.json`, whitespace condensed, `note` fields omitted); see
[board-definition.md](board-definition.md) for the schema:

```json
"matrix": {
  "rows": 6,
  "cols": 17,
  "macro_row": 6,
  "macro_slots": 10
},
"layers": { "count": 4, "primary": 2, "fn": 3 },
"keys": [
  { "name": "knob_left", "row": 0, "col": 0, "half": "left" },
  { "name": "esc", "row": 0, "col": 1, "half": "left" }
]
```
