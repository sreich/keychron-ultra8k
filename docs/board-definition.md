# Board definition

The tool knows nothing about a keyboard except what a board definition file tells it.
The Q11 Ultra 8K definition, [`boards/q11-ultra-8k.json`](../boards/q11-ultra-8k.json), is
compiled into the binary with `include_str!`. `--board FILE` replaces it for one run.

## Schema (version 1)

| Field | Meaning |
| --- | --- |
| `schema` | Must be `1`. |
| `id`, `name` | Identifier and display name (the name appears in generated docs). |
| `vendor_id` | USB vendor id as a hex string. `scan` and connect only consider this vendor. |
| `products[]` | `pid` and `role`. The **first** entry is the preferred product when `--pid` is not given. |
| `firmware` | Informational: firmware family, VIA protocol version, VIA usage page. |
| `matrix` | `rows`, `cols`, `macro_row`, `macro_slots`. `macro_row` / `macro_slots` describe the extra keymap row that older backups recorded; it reads `KC_NO`, is probably out of range, is kept for backup file compatibility only and is never written by `restore`. Macro contents live in the macro buffer. |
| `layers` | `count`, `primary` (default layer for `get`, first column of generated docs), `fn` (second column), `roles` (text per layer number). |
| `keys[]` | `name`, `row`, `col`, `half`. Names are what `--key` accepts. Positions must be unique and inside the matrix. |
| `gaps[]` | Matrix cells with no known switch (`[row, col]`). |
| `wide_keys` | Keys that occupy several matrix cells, for documentation. |
| `encoders` | `left` and `right` knob: VIA encoder `id` and the `click` key name. `writes_take_effect` records the finding that raw writes do nothing. |
| `keycodes` | Name tables: `standard` (HID/QMK), `zmk` (ZMK-specific values), `rgb`. Entries are `{value, name, note?}`; `find` searches names and notes. |
| `encodings` | How structured keycodes decode: `layer_tap` (`0x4LKK`), `mod_tap` (QMK bitmask `0x2000 \| mods << 8 \| KK`, with a `mods` name list for the four mod bits and a `status`), `shifted` (`prefix`, `layout`: `LSFT(kc) = 0x0200 \| kc`, recorded but not decoded), `macro` range, `keychron_custom` range. |
| `watchlist[]` | Keycodes the generated "Do we have key X?" table checks. |

A definition is validated when loaded (also with `--board FILE`): the layer count and
`macro_slots` must be at least 1, `products` must not be empty, and `macro_row` must lie
outside the key matrix.

Fields added after the first version of the file: `encodings.mod_tap.mods`. The
`mod_tap` mask is `0xe000` (it covers `0x2000`-`0x3FFF`).

The decode order is: `KC_NO`, `KC_TRANSPARENT`, the standard table, layer-tap, mod-tap,
the ZMK table, the RGB table, the macro range, the Keychron custom range, then
`UNKNOWN (0x....)`. Mod-tap is decoded with QMK's bitmask encoding and is **unverified on
hardware**: no mod-tap binding exists on the reference unit.

Encoder ids on this board are the reverse of what one expects: **encoder 1 is the left
knob, encoder 0 the right knob** (measured).

## Why our own schema and not VIA JSON

VIA's keyboard definitions ([the-via/keyboards](https://github.com/the-via/keyboards)) are
active (last merge checked: 2026-12-14) and use the VIA v3 JSON format. For example
[`v3/keychron/q11/ansi_encoder.json`](https://github.com/the-via/keyboards/blob/master/v3/keychron/q11/ansi_encoder.json)
describes the QMK Q11 (product id `0x01E0`). No entry for the Q11 Ultra 8K or another
Keychron ZMK board was found when checked on 2026-12-15 (a quick look, not an exhaustive
search of the repository).

We keep our own schema as the source of truth because it carries things VIA JSON cannot:

- physical key **names** for every matrix cell, and which cells are gaps,
- the encoder ids and which knob they belong to,
- ZMK and Keychron keycode names and the structured encodings above,
- findings such as "encoder writes do not take effect".

This tool does not export VIA JSON. A minimal, hand-written VIA definition for vitaly
(`-m`) is in [`contrib/vitaly/q11-ultra-8k-via.json`](../contrib/vitaly/q11-ultra-8k-via.json);
it is not generated from this file and may lag it. See [vitaly.md](vitaly.md).

## Writing a definition for another board

Copy the JSON, change ids, matrix, keys, gaps and tables, and run
`keychron-ultra8k --board mine.json board` to see that it parses. The parser checks the
schema number, that key positions are unique and inside the matrix, that keycode values
are unique per table, and that the encoding ranges are well formed. Nothing else about a
new board has been exercised.
