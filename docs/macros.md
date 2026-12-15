# Macros

`keychron-ultra8k macro get` reads the keyboard's macro buffer and decodes it. There is
no macro writing: the tool never writes or clears the macro buffer.

## How macros are stored

VIA keeps all macros in one byte buffer (1708 bytes on the tested unit). Macros are
separated by a `0x00` byte; macro *n* is the *n*-th segment. A key bound to
`MACRO(n)` (keycode `0x7700 + n`) plays segment *n*.

Inside a macro, ordinary bytes are text to type, and `0x01` introduces an action
(format of QMK's `dynamic_keymap` macros, also implemented by the
[vitaly](https://github.com/bskaplou/vitaly) VIA/Vial CLI, `src/protocol/macro.rs`, and
by [keychronctl](https://github.com/impact112/keychronctl), `src/macro.rs`, which
reconstructs what Keychron Launcher writes):

| Bytes | Action | Rendered as |
| --- | --- | --- |
| `01 01 KK` | tap keycode `KK` | `Tap(KC_A)` |
| `01 02 KK` | key down | `Down(KC_LEFT_ALT)` |
| `01 03 KK` | key up | `Up(KC_LEFT_ALT)` |
| `01 04 <ASCII digits> 7C` | delay in ms, digits ended by `\|` (Launcher form, protocol >= 11) | `Delay(300ms)` |
| `01 04 D1 D2` | delay of `(D1-1) + (D2-1)*255` ms (QMK/Vial form) | `Delay(300ms)` |
| `01 05/06/07 LO HI` | tap/down/up of a 16-bit keycode (Vial only; Launcher does not write these) | `Tap(...)` etc. |
| anything else after `01`, or a cut-off action | | `Malformed(hex)` |

**Two delay forms.** Per keychronctl, Keychron Launcher on protocol 11 and newer (this
board reports 12) writes a delay as `01 04`, the decimal milliseconds as ASCII digits,
and a `|` (`0x7C`) terminator, e.g. `01 04 33 30 30 7C` for 300 ms. QMK and Vial use the
2-byte form. The decoder tries the ASCII form first and falls back to the 2-byte form
when no digits-plus-`|` follow. The two forms are ambiguous in principle (digit bytes are
valid 2-byte values), which is why the ASCII form wins only when its terminator is
present. Launcher also writes every keycode as one byte, so the `05`-`07` actions are
Vial-only and are not expected in a buffer written by Launcher (in Launcher's own enum
`05` means something else). Neither delay form has been seen in a buffer read from the
tested unit.

Keycode names come from the board definition (`KC_A`, `MB1`, ...). Because `0x00`
separates macros, a macro can never contain a zero byte; 16-bit keycodes whose low
byte is zero are sent as `0xFF00 | high byte`, and the decoder reverses that.

Example (synthetic): the bytes `01 02 e2 01 03 e2 00` are one macro, `Down(KC_LEFT_ALT);
Up(KC_LEFT_ALT)`.

`macro get` asks the firmware for its macro count (read-only VIA command) and prints one
line per macro up to that count, more if later segments contain data, and `--raw` adds
the buffer as hex.

Text segments are printed verbatim.

## What was verified and what was assumed

Verified against a real read of the tested unit (wired, VIA protocol 12):

- the buffer is readable with the standard VIA macro commands (`qmk-via-api`
  `get_macro_bytes`);
- macros are `0x00`-separated and there are at least 16 segments;
- **down/up actions with one-byte keycodes** (`01 02 KK`, `01 03 KK`) decode correctly,
  including a modifier (`0xE2`), a function key and the ZMK mouse-button values
  (`0xD1`, `0xD2`);
- **plain text** segments appear as raw bytes;
- the key sequence of one macro matched what the key bound to `MACRO(0)` was observed to
  type (one data point for "`MACRO(n)` plays segment *n*").

Assumed (taken from QMK and vitaly, not observed on this board):

- tap actions (`01 01 KK`), both delay forms and the 16-bit extension codes
  `05`-`07`;
- that ZMK firmware interprets those actions the way QMK does when *playing* a macro. The
  decoder only reads the buffer; it does not claim anything about playback.

The decoder has unit tests for every action shape, text between actions, truncated and
unknown actions, both delay forms and the 16-bit encoding.
