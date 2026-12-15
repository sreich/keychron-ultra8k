# keychron-ultra8k

[![CI](https://github.com/sreich/keychron-ultra8k/actions/workflows/ci.yml/badge.svg)](https://github.com/sreich/keychron-ultra8k/actions/workflows/ci.yml)

A command-line tool for owners of the **Keychron Q11 Ultra 8K** on Linux. It talks to the
keyboard over the VIA raw-HID protocol and reads keys by physical name (`esc`, `fn_left`)
or matrix position, gets, sets and finds keycodes, makes a verified backup and restores it
with automatic pre/post snapshots, decodes the macro buffer, and generates a
`bindings.md` that shows what is bound where and which slots are free.

## Status

- Verified on **one unit**, wired (`3434:12b0`), **Linux only**: the read commands,
  `docs --live`, `restore --dry-run`, one real `set` followed by `restore --yes` (layer 1,
  restored, 0 mismatches) and `macro get`.
- **Unverified:** mod-tap (`MT`) decoding (no mod-tap binding exists on the unit) and the
  format of the firmware's macro-count reply (16 on this unit, used as reported).
- **Untested:** the 2.4 GHz dongle (`3434:d028`, listed in the board definition), other
  Keychron boards, macOS and Windows.

## Install

```bash
cargo install --git https://github.com/sreich/keychron-ultra8k
# or, from a checkout:
cargo install --path .
```

Rust 1.85 or newer is declared (`rust-version`) but untested: development used a newer
toolchain and CI runs `stable` only.

**System dependencies.** hidapi is built with its hidraw backend, which locates
libudev through `pkg-config`. Building needs a C compiler, `pkg-config` and the libudev
development files (Debian/Ubuntu: `libudev-dev`). The release binary links `libudev.so.1`
dynamically, plus `libgcc_s` and `libc` (checked with `ldd` on an Arch build); it does not
link libusb or a separate hidapi library.

## Permissions (udev)

Opening the keyboard needs access to its **raw-HID interface** (USB interface 01, report
descriptor usage page `0xFF60`), which appears as a `/dev/hidraw*` node owned by root. The
rule below makes the logged-in user the owner of that one node, for vendor `3434`,
product `12b0` only. It does not touch the interfaces that carry keystrokes (interface 00,
the boot keyboard, and interface 02). Only the wired PID `12b0` is covered, not the dongle.

`/etc/udev/rules.d/70-keychron-ultra8k.rules` (the name must sort before
`73-seat-late.rules` so that `uaccess` takes effect):

```text
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="3434", ATTRS{idProduct}=="12b0", ENV{KC_ULTRA8K}="1"
SUBSYSTEM=="hidraw", ENV{KC_ULTRA8K}=="1", ATTRS{bInterfaceNumber}=="01", TAG+="uaccess"
```

Two steps are needed because udev requires all `ATTRS` of one rule to match the same
parent device, while `idVendor` is on the USB device and `bInterfaceNumber` on the USB
interface; a single rule with both never matches.

Install, then unplug and replug the keyboard:

```bash
sudo tee /etc/udev/rules.d/70-keychron-ultra8k.rules <<'EOF'
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="3434", ATTRS{idProduct}=="12b0", ENV{KC_ULTRA8K}="1"
SUBSYSTEM=="hidraw", ENV{KC_ULTRA8K}=="1", ATTRS{bInterfaceNumber}=="01", TAG+="uaccess"
EOF
sudo udevadm control --reload
sudo udevadm trigger
```

Check: `ls -l /dev/hidraw*` shows a `+` after the mode bits on the board's node (an ACL
for your user), or `getfacl /dev/hidrawN` lists `user:<you>:rw-`. `keychron-ultra8k scan`
should then work without root.

Alternatives: other tools' udev rules for Keychron/VIA devices may already grant access,
so check (`ls -l`, `getfacl`) before adding this one. Running as root also works but is
not recommended.

*Evidence:* rule matching was measured with `udevadm test` on one Arch unit (it selects
interface 01 only). End-to-end use on a machine with no other Keychron rules is untested.

## Quick start

```bash
keychron-ultra8k scan                         # is the keyboard visible?
keychron-ultra8k get --key esc                # read one key by name
keychron-ultra8k find sysrq                   # keycode values by name or note
keychron-ultra8k backup -o keymap.json        # write, then verify the file
keychron-ultra8k restore keymap.json --dry-run
keychron-ultra8k docs --live -o bindings.md   # generate the bindings document
```

## Commands

Global options: `--pid 0x12b0`, `--board FILE`, `--color auto|always|never`. `set` and
`restore` print a `Device: VID:PID (role)` line first.

| Command | What it does |
| --- | --- |
| `scan` | List connected keyboards of the board's vendor |
| `info` | Protocol version, layers, matrix, firmware macro count |
| `layout [--from FILE \| --live] [--layer N]` | Keyboard grid with matrix coordinates; keys coloured by role, or by their bindings from a backup file or the board (read-only) |
| `board` | Summary of the board definition in use |
| `find NAME` | Keycode values by name or note (`find f20`) |
| `get [LAYER] --key NAME` or `get LAYER ROW COL` | Read one key; the layer defaults to the primary layer (2) |
| `set LAYER KEYCODE --key NAME` or `ROW COL` | Show current and new value; write only with `--yes` |
| `backup -o FILE` | Back up keymap, macro slots and knob bindings, then verify the file |
| `verify FILE` | Compare the board with a backup file |
| `restore FILE` | Write differing entries back (`--dry-run` previews, `--yes` writes) |
| `docs --from FILE` or `--live` | Render `bindings.md` (`-o`, `--note`) |
| `encoder get` | Knob bindings, all layers (read-only) |
| `macro get` | Decode the macro buffer (`--raw` also prints it as hex) |

Keycodes are decimal or `0x` hex. Backups keep the format of this tool's earlier Python
version (`layers`, `macro_slots`, `num_layers`, `matrix_rows`, `matrix_cols`,
`timestamp`, `source`) plus an optional `encoders` map.

## Output

Terminal output is for humans: tables, a keyboard grid for `layout`, and colour: every
keycode name is coloured by its category (letters, modifiers, navigation, media, ...), plus
status words, layer numbers, paths and headings. The colours are the 16 ANSI colours, so
your terminal theme decides the shades. The full palette, the flags and the environment
variables are in [docs/output.md](docs/output.md). `--color` takes
`auto` (the default: colour only on a terminal; `NO_COLOR` turns it off and
`CLICOLOR_FORCE` forces it), `always` or `never`. Piped output has no escape codes.
Tables and the layout grid use the terminal width (or `COLUMNS`) and wrap to fit.

Files the tool writes (backup and snapshot JSON, the `docs -o` markdown) are never
coloured or reformatted. The JSON backup and the markdown document are the stable
formats to script against; the layout of the terminal output may change. Errors go to
stderr with a red `error:` label when stderr is a terminal. A closed pipe
(`layout | head`) ends the program quietly.

## Safety model

- Every write needs `--yes`; without it `set` and `restore` only describe the change.
- Every write takes a **pre** and a **post** snapshot (a full backup) in
  `$XDG_DATA_HOME/keychron-ultra8k/snapshots`; `--snapshot-dir DIR` changes the place and
  `--no-snapshot` skips them. Snapshots are never overwritten. If the pre-snapshot fails,
  nothing is written.
- `set` refuses gap cells (no known switch) and the macro-slot row unless `--force`.
- `restore` writes only entries that differ, stops after 5 consecutive write errors,
  and never writes the macro-slot row. `set` and `restore` read back and exit non-zero on
  any mismatch.
- The tool never sends the EEPROM-reset or bootloader-jump commands. It has no encoder,
  macro or lighting writes (raw VIA knob writes read back but do not change what the
  knob sends on this board, see [docs/findings.md](docs/findings.md)).
- Devices not listed in the board definition are not opened without `--pid`.
- The `Device:` line printed before a write names the device the write goes to.

Details and the test that enforces this: [docs/architecture.md](docs/architecture.md).

## Tests

```bash
cargo test
```

137 tests (unit, parity with the earlier tool's output, a source-scan safety test and a
CLI smoke test). None needs hardware; the logic runs against an in-memory fake board.

## Repository layout

```text
.
├── boards/q11-ultra-8k.json   board definition, embedded in the binary
├── docs/
│   ├── architecture.md        modules, safety layering, code excerpts
│   ├── board-definition.md    schema of the definition file
│   ├── findings.md            matrix map, keycodes, ZMK encodings, knob findings
│   ├── macros.md              macro buffer format
│   └── output.md              colour palette, flags, environment
├── src/                       library and binary
├── tests/                     parity, safety, CLI smoke test, fixtures/
├── .github/workflows/ci.yml   fmt, clippy, test, release build
├── Cargo.toml
└── LICENSE
```

Architecture: [docs/architecture.md](docs/architecture.md). Board data and schema:
[boards/q11-ultra-8k.json](boards/q11-ultra-8k.json),
[docs/board-definition.md](docs/board-definition.md).

## Credits and licence

- [qmk-via-api](https://github.com/srwi/qmk-via-api) by srwi (GPL-3.0): VIA transport and
  commands.
- [vitaly](https://github.com/bskaplou/vitaly) by bskaplou (MIT): reference for the macro
  buffer format; no code copied.
- [keychronctl](https://github.com/impact112/keychronctl) by impact112 (GPL-3.0): its
  [PROTOCOL.md](https://github.com/impact112/keychronctl/blob/main/docs/PROTOCOL.md) is
  the best public map of the Launcher commands (notes only).
- [CaseyRo/keychron-q11](https://github.com/CaseyRo/keychron-q11) (MIT): lighting and
  polling-rate findings; not implemented here.
- [Keychron/zmk](https://github.com/Keychron/zmk/tree/rtl8762g) (MIT): the ZMK fork used
  to cross-check keycode encodings.

GPL-3.0-only, the same as `qmk-via-api`. See [LICENSE](LICENSE).

## Why this exists / other tools considered

Checked 2026-12-15.

| Tool | Licence | Keyboard keymap CLI | Covers Q11 Ultra 8K | Named keys | Backup/restore | Docs gen |
| --- | --- | --- | --- | --- | --- | --- |
| [vitaly](https://github.com/bskaplou/vitaly) | MIT | yes (VIA/Vial): keys, layers, encoders, macros, combos, tap dances, key overrides, RGB | with a VIA definition passed by `-m` ([ours](contrib/vitaly/q11-ultra-8k-via.json)): keymap read and `save` match this tool cell for cell; encoder read returns wrong values and macros after the first empty slot are not listed. No entry for `3434:12b0` by default. Read-only test, one unit, 2026-12-15: [docs/vitaly.md](docs/vitaly.md) | QMK keycode names and aliases, not this board's physical key names | `save`/`load` of the whole configuration to a file (Vial `.vil` format); no pre/post snapshots; `load` not run here (it would rewrite the whole macro buffer) | no |
| [keychronctl](https://github.com/impact112/keychronctl) | GPL-3.0 | its README lists keyboard keymap, macro and encoder code as implemented and unit-tested but not yet validated on hardware; as we read its CLI on 2026-12-15, no subcommand reaches it (the subcommands cover mouse settings, lighting, profiles and definitions) | its README reports live checks on a Keychron M6 mouse via the Link-KM receiver; no keyboard check reported | no | no | no |
| [CaseyRo/keychron-q11](https://github.com/CaseyRo/keychron-q11) | MIT | no (macOS host automation: key actions, backlight, polling rate; not a keymap tool) | yes, but lighting and polling rate only | no | no | no |
| Keychron Launcher (web app) | n/a | no (GUI only) | yes | n/a | not checked in this review | not checked |
| [VIA](https://usevia.app) / [the-via/keyboards](https://github.com/the-via/keyboards) | n/a | no (GUI) | no Ultra 8K/ZMK entry found | n/a | n/a | no |

The gap: a scriptable Linux CLI for this specific board with safe backup/restore, named
keys and documented matrix, keycode and encoder findings. For boards it supports,
vitaly is the better general tool: it covers far more of the VIA/Vial feature set than
this one. On this board specifically it needs a definition file and has two read problems
(see [docs/vitaly.md](docs/vitaly.md)).
