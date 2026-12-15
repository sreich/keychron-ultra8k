# Findings

Everything here was measured on one Q11 Ultra 8K (wired, USB `3434:12b0`, VIA protocol
12, ZMK firmware on a Realtek RTL8762G). "Confirmed" means observed on that unit;
"assumed" means decoded by analogy or taken from upstream sources.

## Device model

- Only the **left half** enumerates on USB (`3434:12b0`, three HID interfaces; VIA is the
  one on usage page `0xff60`). The right half's USB-C port is charge-only. A 2.4 GHz
  receiver (`3434:d028`) is a separate device. The author observed it to be flaky for bulk reads; this is
  not documented upstream and was not re-measured here.
- VIA reports **4 layers**; the matrix is **6 rows x 17 columns** (VIA has no command
  that reports the matrix size, so this comes from the board definition). Keymap reads
  and writes use `(layer, row, col)`.
- The older Python tool also read "row 6, columns 0-9" as 10 macro slots. That row reads
  `KC_NO` on the tested unit and is probably out of range; macro contents live in the
  macro buffer ([macros.md](macros.md)); the firmware reports its macro count through a
  separate read-only command, which `macro get` uses. Backups still record the row-6
  values for file compatibility and `verify` compares them, but `restore` never writes
  them.
- The OS switch selects between two layer pairs: layers 0/1 (Mac position: base + Fn)
  and layers 2/3 (Windows position: base + Fn). This tool treats **layer 2 as primary**
  and **layer 3 as the Fn layer**.
- Example keymap (`tests/fixtures/example-backup.json`, one user's keymap, not a stock
  layout): there, layer 3 is entered with `LT(3, KC_SPACE)` on `fn_left` of layer 2, and
  `fn_left` on layer 0 reads `0x7E09`.
- 91 matrix cells carry a physical key (89 keys + 2 knob clicks); 11 cells are gaps.

## Matrix map

Left half = columns 0-7, right half = columns 8-16. Names are the `--key` names. Wide
keys occupy several cells: `shift_left` (4,1)+(4,2), `space_left` (5,6)+(5,7),
`space_right` (5,8)+(5,9)+(5,10). Whether a physical switch sits under any gap cell is
unverified; do not bind gaps without checking.

| Row | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | knob_left | esc | f1 | f2 | f3 | f4 | f5 | f6 | f7 | f8 | f9 | f10 | f11 | f12 | ins | del | knob_right |
| 1 | m1 | grave | key_1 | key_2 | key_3 | key_4 | key_5 | key_6 | key_7 | key_8 | key_9 | key_0 | minus | equals | backspace | gap | pgup |
| 2 | m2 | tab | q | w | e | r | t | gap | y | u | i | o | p | left_bracket | right_bracket | backslash | pgdn |
| 3 | m3 | caps | a | s | d | f | g | gap | h | j | k | l | semicolon | quote | enter | gap | home |
| 4 | m4 | shift_left | gap | z | x | c | v | b | n | m | comma | period | slash | shift_right | gap | arrow_up | gap |
| 5 | m5 | ctrl_left | cmd_left | fn_left | gap | option_left | space_left | gap | space_right | gap | gap | cmd_right | fn1_right | ctrl_right | arrow_left | arrow_down | arrow_right |

Notes: `m1`-`m5` are the five 1u keys of the leftmost column; `knob_left` (0,0) and
`knob_right` (0,16) are the knob clicks; there is no dedicated `end` key.

## Keycodes

The full tables are in the board definition (`keychron-ultra8k find NAME` searches
them). Standard keys use plain QMK/HID usage values (4 = `KC_A` ... 231 =
`KC_RIGHT_GUI`). Values worth knowing:

| Value | Name | Notes |
| --- | --- | --- |
| 70 (0x46) | `KC_PRINT_SCREEN` | Linux reports this HID usage as `KEY_SYSRQ`; the same usage serves Print Screen and Magic SysRq, there is no separate key. |
| 154 (0x9A) | `KC_SYSREQ` | A distinct HID usage (Attention). Linux does not treat it as Magic SysRq. |
| 72 / 71 / 73 / 77 | `KC_PAUSE` / `KC_SCROLL_LOCK` / `KC_INSERT` / `KC_END` | |
| 83 / 101 | `KC_NUM_LOCK` / `KC_APPLICATION` | |
| 104-115 | `KC_F13`-`KC_F24` | Plain HID usages. 104 is **not** a mouse button. Only F13 was confirmed on hardware; F14-F24 were added to the board definition from the HID usage table. |
| 168-174 | `KC_MUTE`, `KC_VOLU`, `KC_VOLD`, media next/prev/stop/play | 168 is plain mute, not a knob-click marker. |
| 189 / 190 | `KC_BRIGHTNESS_UP` / `KC_BRIGHTNESS_DOWN` | |
| 193 / 194 | `KC_MISSION_CONTROL` / `KC_LAUNCHPAD` | Mac-mode keys. |
| 209 (0xD1) / 210 (0xD2) | `MB1` / `MB2` | ZMK behaviour encodings for left / right mouse click. Confirmed. |

### Structured encodings

| Form | Encoding | Status |
| --- | --- | --- |
| Layer-tap `LT(l, kc)` | `0x4LKK`: `L` = layer nibble, `KK` = HID keycode. `LT(3, KC_SPACE)` = `0x432C` = 17196 | Confirmed (read from the board) |
| Mod-tap `MT(mods, kc)` | QMK bitmask: `0x2000 \| (mods << 8) \| KK`, `mods` = `(v >> 8) & 0x1F`: `0x01` CTL, `0x02` SFT, `0x04` ALT, `0x08` GUI, `0x10` = right-hand. Shown as e.g. `MT(LSFT, KC_A)`, `MT(RCTL\|RSFT, KC_A)` | **Unverified on hardware**: no mod-tap binding exists on the tested unit. This corrects the earlier Python tool, which treated the nibble as an index (0 LSHIFT, 1 RSHIFT, 2 LCTRL, ...) and so named most mod-taps wrongly and showed all right-hand ones as `UNKNOWN`. |
| Shifted `LSFT(kc)` | `0x0200 \| kc`, e.g. `LSFT(KC_GRAVE)` = `0x0235` | Recorded in the board definition; decode does not name it (shows as `UNKNOWN`) |
| `MACRO(n)` | `0x7700 + n` | Confirmed for the range; see [macros.md](macros.md) |
| RGB block | `0x7820`-`0x782A`: `RGB_TOG`, `RGB_MOD`, `RGB_RMOD`, `RGB_HUI`, `RGB_HUD`, `RGB_SAI`, `RGB_SAD`, `RGB_VAI`, `RGB_VAD`, `RGB_SPI`, `RGB_SPD` | Seen on the board |
| Keychron custom | `0x7E00`-`0x7E1F` | Keychron-specific, undecoded. `fn_left` on layer 0 reads `0x7E09` in the example keymap (`tests/fixtures/example-backup.json`). |

## Knobs (rotary encoders)

- Rotation bindings live in the **VIA encoder table**, not in the key matrix. Read with
  `get_encoder_value(layer, id, clockwise)`; `keychron-ultra8k encoder get` prints all
  layers.
- **Encoder 1 is the left knob, encoder 0 the right knob** (measured).
- Knob clicks are ordinary matrix keys: `knob_left` (0,0), `knob_right` (0,16).
- **Encoder writes do nothing.** Writing the encoder table through the VIA command
  `DYNAMIC_KEYMAP_SET_ENCODER` (`0x15`, payload `[layer, id, direction, keycode hi, lo]`)
  is accepted and reads back, but the knob keeps sending its old binding, also after a
  power cycle of both halves. A control test (left knob set to scroll, still sent volume)
  excluded a mix-up of ids. Setting the same values in Keychron Launcher worked at once.
  Launcher sends the same single `0x15` command with no extra save step, so the
  difference is unexplained. Ideas not yet tried: replaying the Keychron-specific
  handshake Launcher sends on connect, and capturing USB traffic.
  This is why the tool has `encoder get` and no `encoder set`.
- Default rotation on the tested unit: volume down/up on layers 0 and 2, RGB value
  down/up on layers 1 and 3 (counter-clockwise / clockwise).

## Known issues

### KI1. Input spam while the right half's charge port is plugged in (wired)

| Field | Detail |
| --- | --- |
| Symptom | Moments after plugging the wired board in, it floods the host with random keys (letters, symbols, `enter`, `backspace`, `scrolllock`). Stops when the board is unplugged. |
| Reproduces at | Every plug-in, across a reboot, and in the UEFI setup screen, so it is the board and not the operating system. |
| Trigger | A cable plugged into the **right half's charge port** at the same time as the main wired USB link. |
| Fix | Unplug the charge cable from the right half and power-cycle the board (off/on switch). Normal afterwards. |
| Cause | Not confirmed; a charging-path or ground-loop glitch between the halves is suspected. |
| Avoid | Do not charge the right half while the board is wired to the computer. Charge with the computer cable unplugged. |

Software that reacts to key events (hotkeys, input-method or voice-input toggles) will amplify an episode;
unplug first, investigate after. If it persists without a charge cable, try a different
USB port or hub and check Keychron's firmware release notes.

## Not covered yet

Lighting and polling rate are not implemented. The
[CaseyRo/keychron-q11](https://github.com/CaseyRo/keychron-q11) project documents both
for this board family: lighting through the VIA v3 custom-value commands, and polling rate
through Keychron vendor commands (`0xA7 0x0D` read, `0xA7 0x0E <wired> <2.4G>` set; set
both values at once or the other transport falls back to 8000 Hz). It lists the keyboard's
product id as `0x12B2`, while this unit reports `0x12B0`, so it may be a different
variant. None of this has been run through this tool.
