# vitaly on the Q11 Ultra 8K

[vitaly](https://github.com/bskaplou/vitaly) (MIT) is a general VIA/Vial command-line tool.
This page records a **read-only** test of it against one Q11 Ultra 8K (wired, `3434:12b0`,
VIA protocol 12), run 2026-12-15 with vitaly commit `e851da2` (v0.1.32). Nothing was
written to the keyboard. Writes (`keys -v`, `encoders -v`, `load`) were not run.

## Setup

vitaly has no entry for this board, so it needs a VIA definition passed with `-m`:
[`contrib/vitaly/q11-ultra-8k-via.json`](../contrib/vitaly/q11-ultra-8k-via.json)
(name, vendor/product id, matrix 6x17, a KLE layout with the two knobs as encoder
pseudo-keys). Key widths for a few keys (tab, caps, enter) are guessed from the matrix, not
measured against the hardware.

`-i` selects a device by its USB **product id in decimal** (`-i 4784` is `0x12b0`).
Always pass it: vitaly's default is every connected device.

```bash
vitaly -i 4784 layers -m contrib/vitaly/q11-ultra-8k-via.json
```

## Results (measured on one unit)

| Area | Result |
| --- | --- |
| Connect, `devices -c`, `layers`, `keys` (read), `save` | Work. vitaly sends Vial probes (`0xFE`, `0x88`) that the firmware ignores; no change to the keymap was seen afterwards |
| Keymap | `save` file parsed back: 408 cells, 0 differences from this tool's backup |
| Key names | LT, MO, F13, media decode sensibly. Mouse buttons print as `QK_MOUSE_BUTTON_n`, macros as `QK_MACRO_n`, RGB as `QK_UNDERGLOW_*` (QMK names; this firmware is ZMK, so their meaning there is unchecked). `0x7E00` range printed as `QK_KB_n` (undecoded here as well) |
| Encoders | **Wrong values.** vitaly reads encoders with a Vial command (`0xFE 0x03`) that the firmware does not handle; it echoes the request and vitaly prints that as data. The standard VIA read (`0x14`) is the one that works (this tool uses it) |
| Macros | **Incomplete.** vitaly stops at the first empty slot, so it listed 3 of the firmware's 16 macros; a text macro in slot 15 was never shown |
| `settings` | `Qmk settings are not supported` |
| Reliability | One of about 14 capability scans reported "doesn't support macros"; re-runs were fine. Cause unknown |

## Consequences

- vitaly `load` on this board would rewrite the whole macro buffer from the macros it
  parsed and so drop the macros it could not see. It was not run.
- A definition file alone does not give full support; encoder and macro reads would need
  vitaly changes (VIA `0x14` for VIA-only boards; count-based macro parsing).
- For key reads, layer dumps and `save`, vitaly with this definition works. Use whichever
  tool you prefer; this one adds named keys, verified backup/restore with snapshots,
  correct encoder and macro reads, and the generated bindings document.
