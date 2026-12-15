# keychron-ultra8k

Command-line tool for the **Keychron Q11 Ultra 8K** (the wireless, knob, ZMK-firmware
keyboard). It talks to the keyboard over the VIA raw-HID protocol and gives you what
Keychron's web Launcher does not:

- read any key by physical name (`get --key esc`) or by matrix position,
- a verified **backup**, **verify** and **restore** of the whole keymap,
- automatic **pre/post snapshots** around every write,
- a generated `bindings.md` ("is key X bound? where is a free slot?"),
- keycode lookup and decoding, including the ZMK/Keychron values VIA tools do not know,
- read-only views of the knob bindings and the macro buffer.

It is written in Rust on top of the [`qmk-via-api`](https://github.com/srwi/qmk-via-api)
crate. Board knowledge (matrix, key names, gaps, encoder ids, keycode names) lives in a
data file, [`boards/q11-ultra-8k.json`](boards/q11-ultra-8k.json), embedded in the
binary. See [docs/board-definition.md](docs/board-definition.md).

## Supported hardware

| Device | USB id | Status |
| --- | --- | --- |
| Q11 Ultra 8K, wired (left half) | `3434:12b0` | Developed and tested on one unit (VIA protocol 12) |
| 2.4 GHz receiver | `3434:d028` | Listed in the board definition, untested here (the author observed it to be flaky for bulk reads; no upstream source) |

Use the wired connection for anything that reads or writes the whole keymap. Other
Keychron boards are not supported (a different board needs its own definition file;
`--board FILE` loads one, but only this layout has been exercised).

## Install

You need a Rust toolchain, a C compiler and the libudev development files (hidapi
builds against them; package names vary by distribution).

```bash
git clone <this repository>
cd keychron-ultra8k
cargo install --path .
```

### udev (Linux)

The keyboard's VIA interface is the hidraw node of USB interface 01 (raw HID, usage
page 0xFF60). If a command fails with a permission error, give your user access to
that node only with this two-step rule in `/etc/udev/rules.d/70-keychron-ultra8k.rules`
(the name must sort before `73-seat-late.rules` for `uaccess` to apply). A single
rule combining `idVendor` and `bInterfaceNumber` never matches, because they sit on
different parent devices.

```text
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="3434", ATTRS{idProduct}=="12b0", ENV{KC_ULTRA8K}="1"
SUBSYSTEM=="hidraw", ENV{KC_ULTRA8K}=="1", ATTRS{bInterfaceNumber}=="01", TAG+="uaccess"
```

Then run `sudo udevadm control --reload && sudo udevadm trigger` and re-plug the
keyboard. Only the wired PID `12b0` is covered. Matching was checked with
`udevadm test` on one unit; a machine without other Keychron rules has not been tried.

## Usage

Global options: `--pid 0x12b0` (default: the first listed product of the board definition
that is connected, preferring the wired PID; other devices of the same vendor are never
opened unless you name them with `--pid`), `--board FILE`. `set` and `restore` print a
`Device: VID:PID (role)` line first.

```bash
keychron-ultra8k scan                       # list keyboards
keychron-ultra8k info                       # protocol version, layers, matrix
keychron-ultra8k layout                     # physical layout with matrix coordinates
keychron-ultra8k board                      # summary of the board definition in use
keychron-ultra8k find sysrq                 # keycode values by name or note

keychron-ultra8k get --key esc              # layer defaults to the primary layer (2)
keychron-ultra8k get 3 --key fn_left        # explicit layer
keychron-ultra8k get 2 5 3                  # layer row col

keychron-ultra8k set 2 0x46 --key ins       # shows current/new value, writes nothing
keychron-ultra8k set 2 0x46 --key ins --yes # writes, reads back, takes snapshots

keychron-ultra8k backup -o keymap.json      # writes, then verifies the file
keychron-ultra8k verify keymap.json
keychron-ultra8k restore keymap.json --dry-run
keychron-ultra8k restore keymap.json --yes

keychron-ultra8k docs --from keymap.json -o bindings.md --note "Layout notes go here"
keychron-ultra8k docs --live -o bindings.md

keychron-ultra8k encoder get                # knob bindings, all layers
keychron-ultra8k macro get                  # macro buffer, decoded
```

`set` takes `<layer> <keycode>` plus either `--key NAME` or `ROW COL`; the layer is
required. Keycodes are decimal or `0x` hex (`find` shows the values).

There is **no `encoder set`** on purpose: raw VIA encoder writes read back correctly but
do not change what the knob sends on this keyboard (see
[docs/findings.md](docs/findings.md)). Use Keychron Launcher for knob bindings.

## Safety

- Every write needs `--yes`. Without it `set` and `restore` only describe what they
  would do (`restore --dry-run` lists the differing entries).
- `set` warns about gap cells (no known switch) and the macro-slot row, and refuses to
  write there unless you also pass `--force`.
- Every write takes a **pre** and a **post** snapshot (a full backup including the knob
  bindings) in `$XDG_DATA_HOME/keychron-ultra8k/snapshots`
  (`~/.local/share/keychron-ultra8k/snapshots`). Change it with `--snapshot-dir DIR`;
  skip with `--no-snapshot`. Snapshots and the default `backup` file name are never
  overwritten (a `-1`, `-2` suffix is added); `backup -o FILE` does overwrite `FILE`. If the pre-snapshot cannot be written, nothing
  is written to the keyboard.
- `restore` writes only keymap entries that differ from the board, stops after 5
  consecutive write errors, and never writes the macro-slot row (it reads `KC_NO` and is
  probably out of range) or knob bindings (it reports how many knob bindings differ).
- `set` and `restore` read everything back after writing and report mismatches; a
  mismatch makes the command exit non-zero.
- The tool never sends the VIA EEPROM-reset or bootloader-jump commands and has no code
  path that writes or clears the macro buffer. A test scans the source for them.
- `macro get` prints text macros verbatim.

Backups keep the format of the earlier Python version of this tool (`layers`,
`macro_slots`, `num_layers`, `matrix_rows`, `matrix_cols`, `timestamp`, `source`), plus an
optional `encoders` map written by new backups. Old files still load.
`tests/fixtures/example-backup.json` is a real backup.

## Status

- **Reads** (`scan`, `info`, `get`, `backup`, `verify`, `encoder get`, `macro get`) have
  been run on the author's unit. **Writes** (`set`, `restore`) are tested against the
  in-memory fake board only and have **not yet been run on hardware by this tool**.
  Treat the first real write as an experiment: keep your own backup file and the
  snapshots it takes. The test suite never touches hardware.
- Mod-tap (`MT`) decoding follows QMK's bitmask encoding and is **unverified** on hardware
  (no mod-tap binding exists on the tested unit).
- Macro decoding was checked against a populated macro buffer for down/up, text and
  separators only; see [docs/macros.md](docs/macros.md).
- Not implemented: knob writes (they do nothing), macro writes, lighting, polling rate,
  VIA-JSON export of the board definition.

## Documentation

- [docs/board-definition.md](docs/board-definition.md): the data file and why it is not
  VIA JSON
- [docs/findings.md](docs/findings.md): matrix map, keycode tables, ZMK encodings, knob
  findings, known issue KI1
- [docs/macros.md](docs/macros.md): macro buffer format

## Credits

- [qmk-via-api](https://github.com/srwi/qmk-via-api) by srwi (GPL-3.0): the VIA transport
  and commands this tool is built on.
- [vitaly](https://github.com/bskaplou/vitaly) by bskaplou (MIT): a Rust VIA/Vial CLI;
  its macro serializer/deserializer was the reference when checking the macro buffer
  format. No code was copied.
- [keychronctl](https://github.com/impact112/keychronctl) by impact112 (GPL-3.0): its
  [PROTOCOL.md](https://github.com/impact112/keychronctl/blob/main/docs/PROTOCOL.md) is
  the best public map of the Keychron Launcher commands (protocol notes only).
- [CaseyRo/keychron-q11](https://github.com/CaseyRo/keychron-q11) (MIT): lighting and
  polling-rate findings for this board. Not implemented here yet.
- [Keychron/zmk](https://github.com/Keychron/zmk/tree/rtl8762g) (MIT): the ZMK fork the
  Ultra 8K line runs, used to cross-check keycode encodings.

## License

GPL-3.0-only, the same as `qmk-via-api`. See [LICENSE](LICENSE).
