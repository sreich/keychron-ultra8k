//! Decoder for the VIA/QMK dynamic-keymap macro buffer (read-only).
//!
//! Format (QMK `dynamic_keymap`, as also handled by the `vitaly` CLI and
//! `keychronctl`): macros are separated by a 0x00 byte. Inside a macro, plain
//! bytes are typed text and 0x01 starts an action:
//!
//! | bytes | action |
//! | --- | --- |
//! | `01 01 KK` | tap keycode KK |
//! | `01 02 KK` | key down |
//! | `01 03 KK` | key up |
//! | `01 04 <ASCII digits> 7C` | delay in ms (Keychron Launcher, protocol >= 11) |
//! | `01 04 D1 D2` | delay, `(D1 - 1) + (D2 - 1) * 255` ms (QMK/Vial form) |
//! | `01 05/06/07 LO HI` | tap/down/up of a 16-bit keycode (Vial only) |
//!
//! The ASCII-digit delay form is tried first; the 2-byte form is the
//! fallback. Down/up with one-byte keycodes and plain text were checked
//! against a populated buffer read from the Q11 Ultra 8K; the delay forms and
//! the 16-bit codes were not seen on hardware (see `docs/macros.md`).

use crate::board_def::BoardDef;

const PREFIX: u8 = 0x01;
const TAP: u8 = 0x01;
const DOWN: u8 = 0x02;
const UP: u8 = 0x03;
const DELAY: u8 = 0x04;
const EXT_TAP: u8 = 0x05;
const EXT_DOWN: u8 = 0x06;
const EXT_UP: u8 = 0x07;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroAction {
    Tap(u16),
    Down(u16),
    Up(u16),
    DelayMs(u32),
    Text(String),
    /// Bytes that do not fit the format (unknown action code or truncated).
    Malformed(Vec<u8>),
}

/// Launcher's delay: ASCII digits ended by `|` (0x7C). Returns the value and
/// the number of bytes used including the terminator.
fn ascii_delay(after_code: &[u8]) -> Option<(u32, usize)> {
    let digits = after_code.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || after_code.get(digits) != Some(&b'|') {
        return None;
    }
    let ms = std::str::from_utf8(&after_code[..digits])
        .ok()?
        .parse()
        .ok()?;
    Some((ms, digits + 1))
}

/// Decode one macro (bytes without the trailing 0x00).
pub fn decode_macro(data: &[u8]) -> Vec<MacroAction> {
    let mut actions = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    let flush = |actions: &mut Vec<MacroAction>, from: usize, to: usize| {
        if to > from {
            actions.push(MacroAction::Text(
                String::from_utf8_lossy(&data[from..to]).into_owned(),
            ));
        }
    };
    while i < data.len() {
        if data[i] != PREFIX {
            i += 1;
            continue;
        }
        flush(&mut actions, text_start, i);
        let rest = &data[i + 1..];
        let (action, used) = match rest.first().copied() {
            Some(code @ (TAP | DOWN | UP)) if rest.len() >= 2 => {
                let kc = u16::from(rest[1]);
                (
                    match code {
                        TAP => MacroAction::Tap(kc),
                        DOWN => MacroAction::Down(kc),
                        _ => MacroAction::Up(kc),
                    },
                    2,
                )
            }
            Some(DELAY) if ascii_delay(&rest[1..]).is_some() => {
                let (ms, len) = ascii_delay(&rest[1..]).unwrap_or_default();
                (MacroAction::DelayMs(ms), 1 + len)
            }
            Some(DELAY) if rest.len() >= 3 => (
                MacroAction::DelayMs(
                    u32::from(rest[1].saturating_sub(1))
                        + u32::from(rest[2].saturating_sub(1)) * 255,
                ),
                3,
            ),
            Some(code @ (EXT_TAP | EXT_DOWN | EXT_UP)) if rest.len() >= 3 => {
                let raw = u16::from_le_bytes([rest[1], rest[2]]);
                // Keycodes whose low byte is 0 are sent as 0xFF00 | high byte.
                let kc = if raw & 0xFF00 == 0xFF00 {
                    (raw & 0x00FF) << 8
                } else {
                    raw
                };
                (
                    match code {
                        EXT_TAP => MacroAction::Tap(kc),
                        EXT_DOWN => MacroAction::Down(kc),
                        _ => MacroAction::Up(kc),
                    },
                    3,
                )
            }
            _ => {
                actions.push(MacroAction::Malformed(data[i..].to_vec()));
                return actions;
            }
        };
        actions.push(action);
        i += 1 + used;
        text_start = i;
    }
    flush(&mut actions, text_start, data.len());
    actions
}

/// Split the macro buffer on 0x00 and decode each macro. Trailing empty
/// macros beyond `min_slots` are dropped.
pub fn decode_buffer(bytes: &[u8], min_slots: usize) -> Vec<Vec<MacroAction>> {
    let mut macros: Vec<Vec<MacroAction>> = bytes.split(|&b| b == 0).map(decode_macro).collect();
    while macros.len() > min_slots && macros.last().is_some_and(Vec::is_empty) {
        macros.pop();
    }
    while macros.len() < min_slots {
        macros.push(Vec::new());
    }
    macros
}

pub fn render_action(def: &BoardDef, action: &MacroAction) -> String {
    match action {
        MacroAction::Tap(kc) => format!("Tap({})", def.decode(*kc)),
        MacroAction::Down(kc) => format!("Down({})", def.decode(*kc)),
        MacroAction::Up(kc) => format!("Up({})", def.decode(*kc)),
        MacroAction::DelayMs(ms) => format!("Delay({ms}ms)"),
        MacroAction::Text(t) => format!("Text({t:?})"),
        MacroAction::Malformed(b) => format!("Malformed({})", hex(b)),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One line per macro, padded to `count` (the firmware's macro count):
/// `N) EMPTY` or `N) Tap(KC_A); Delay(100ms)`.
pub fn render_buffer(def: &BoardDef, bytes: &[u8], count: usize) -> Vec<String> {
    decode_buffer(bytes, count)
        .iter()
        .enumerate()
        .map(|(i, actions)| {
            if actions.is_empty() {
                format!("{i}) EMPTY")
            } else {
                let steps: Vec<String> = actions.iter().map(|a| render_action(def, a)).collect();
                format!("{i}) {}", steps.join("; "))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use MacroAction::*;

    #[test]
    fn decodes_tap_down_up() {
        assert_eq!(
            decode_macro(&[1, 1, 4, 1, 2, 225, 1, 3, 225]),
            vec![Tap(4), Down(225), Up(225)]
        );
    }

    #[test]
    fn decodes_delay() {
        // 300 ms: d1 = 300 % 255 + 1 = 46, d2 = 300 / 255 + 1 = 2
        assert_eq!(decode_macro(&[1, 4, 46, 2]), vec![DelayMs(300)]);
        assert_eq!(decode_macro(&[1, 4, 1, 1]), vec![DelayMs(0)]);
    }

    #[test]
    fn decodes_ascii_delay_form() {
        assert_eq!(decode_macro(b"\x01\x04300|"), vec![DelayMs(300)]);
        let mut bytes = vec![1, 1, 4, 1, 4];
        bytes.extend_from_slice(b"50|");
        bytes.extend([1, 1, 5]);
        assert_eq!(decode_macro(&bytes), vec![Tap(4), DelayMs(50), Tap(5)]);
    }

    #[test]
    fn ascii_digits_without_terminator_use_the_two_byte_form() {
        // '3' = 51, '0' = 48: (51 - 1) + (48 - 1) * 255
        assert_eq!(decode_macro(b"\x01\x0430"), vec![DelayMs(12035)]);
    }

    #[test]
    fn decodes_text_around_actions() {
        assert_eq!(
            decode_macro(b"hi\x01\x01\x28there"),
            vec![Text("hi".into()), Tap(0x28), Text("there".into())]
        );
        assert_eq!(decode_macro(b"plain"), vec![Text("plain".into())]);
    }

    #[test]
    fn decodes_sixteen_bit_extension() {
        assert_eq!(decode_macro(&[1, 5, 0x2c, 0x43]), vec![Tap(0x432c)]);
        // 0xFF00 | high byte form for keycodes with a zero low byte
        assert_eq!(decode_macro(&[1, 7, 0x02, 0xFF]), vec![Up(0x0200)]);
    }

    #[test]
    fn truncated_and_unknown_are_malformed() {
        assert_eq!(decode_macro(&[1, 1]), vec![Malformed(vec![1, 1])]);
        assert_eq!(decode_macro(&[1, 9, 9]), vec![Malformed(vec![1, 9, 9])]);
        assert_eq!(
            decode_macro(&[b'a', 1]),
            vec![Text("a".into()), Malformed(vec![1])]
        );
    }

    #[test]
    fn splits_buffer_on_nul_and_pads_to_slot_count() {
        let macros = decode_buffer(&[1, 1, 4, 0, 0, 1, 1, 5, 0, 0, 0, 0], 3);
        assert_eq!(macros.len(), 3);
        assert_eq!(macros[0], vec![Tap(4)]);
        assert!(macros[1].is_empty());
        assert_eq!(macros[2], vec![Tap(5)]);
        assert_eq!(decode_buffer(&[], 4).len(), 4);
    }

    #[test]
    fn keeps_populated_macros_past_the_slot_count() {
        let mut bytes = vec![0u8; 3];
        bytes.extend([1, 1, 4]);
        assert_eq!(decode_buffer(&bytes, 2).len(), 4);
    }

    #[test]
    fn renders_with_keycode_names() {
        let def = BoardDef::embedded().unwrap();
        let lines = render_buffer(&def, &[1, 1, 4, 1, 4, 46, 2, b'x', 0, 0], 16);
        assert_eq!(lines[0], r#"0) Tap(KC_A); Delay(300ms); Text("x")"#);
        assert_eq!(lines[1], "1) EMPTY");
        assert_eq!(lines.len(), 16);
        assert_eq!(hex(&[0, 255, 16]), "00 ff 10");
    }
}
