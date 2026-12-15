//! Keycode decode and search, driven entirely by the tables in the board
//! definition.

use crate::board_def::{BoardDef, KeycodeEntry};
use std::collections::BTreeMap;

/// One search hit from [`BoardDef::find_keycode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeycodeHit {
    pub value: u16,
    pub name: String,
    pub note: Option<String>,
}

impl BoardDef {
    fn standard_name(&self, value: u16) -> Option<&str> {
        self.index
            .standard
            .get(&value)
            .map(|&i| self.keycodes.standard[i].name.as_str())
    }

    /// Decode a 16-bit VIA keycode to a readable name.
    ///
    /// Order matches the original tool: KC_NO/KC_TRANSPARENT, standard
    /// table, layer-tap, mod-tap (unverified on hardware), ZMK table, RGB
    /// table, macro range, Keychron custom range.
    pub fn decode(&self, value: u16) -> String {
        if value == 0 {
            return "KC_NO".into();
        }
        if value == 1 {
            return "KC_TRANSPARENT".into();
        }
        if let Some(name) = self.standard_name(value) {
            return name.into();
        }
        let hex_kc = |kc: u16| {
            self.standard_name(kc)
                .map_or_else(|| format!("0x{kc:02X}"), str::to_owned)
        };
        if value & 0xF000 == self.index.layer_tap {
            let layer = (value >> 8) & 0x0F;
            return format!("LT({layer}, {})", hex_kc(value & 0xFF));
        }
        if value & 0xE000 == self.index.mod_tap {
            // QMK: MT(mods, kc) = 0x2000 | (mods & 0x1F) << 8 | kc, where the
            // low four mod bits are CTL, SFT, ALT, GUI and 0x10 selects the
            // right-hand modifiers.
            let mod_bits = (value >> 8) & 0x1F;
            let hand = if mod_bits & 0x10 != 0 { 'R' } else { 'L' };
            let names: Vec<String> = self
                .encodings
                .mod_tap
                .mods
                .iter()
                .enumerate()
                .filter(|(bit, _)| mod_bits & (1 << bit) != 0)
                .map(|(_, name)| format!("{hand}{name}"))
                .collect();
            if !names.is_empty() {
                return format!("MT({}, {})", names.join("|"), hex_kc(value & 0xFF));
            }
        }
        for (table, entries) in [
            (&self.index.zmk, &self.keycodes.zmk),
            (&self.index.rgb, &self.keycodes.rgb),
        ] {
            if let Some(&i) = table.get(&value) {
                return entries[i].name.clone();
            }
        }
        let (lo, hi) = self.index.macro_range;
        if (lo..=hi).contains(&value) {
            return format!("MACRO({})", value - lo);
        }
        let (lo, hi) = self.index.custom_range;
        if (lo..=hi).contains(&value) {
            return format!("KB_CUSTOM(0x{value:04X}) (Keychron-specific, undecoded)");
        }
        format!("UNKNOWN (0x{value:04X})")
    }

    /// Case-insensitive substring search over keycode names and notes.
    /// Each value appears once; later tables (ZMK, RGB) win over earlier ones.
    pub fn find_keycode(&self, needle: &str) -> Vec<KeycodeHit> {
        let needle = needle.to_lowercase();
        let mut hits: BTreeMap<u16, KeycodeHit> = BTreeMap::new();
        let tables: [&[KeycodeEntry]; 3] = [
            &self.keycodes.standard,
            &self.keycodes.zmk,
            &self.keycodes.rgb,
        ];
        for entry in tables.into_iter().flatten() {
            let in_note = entry
                .note
                .as_deref()
                .is_some_and(|n| n.to_lowercase().contains(&needle));
            if entry.name.to_lowercase().contains(&needle) || in_note {
                hits.insert(
                    entry.value,
                    KeycodeHit {
                        value: entry.value,
                        name: entry.name.clone(),
                        note: entry.note.clone(),
                    },
                );
            }
        }
        hits.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> BoardDef {
        BoardDef::embedded().unwrap()
    }

    #[test]
    fn decode_basics() {
        let d = def();
        assert_eq!(d.decode(0), "KC_NO");
        assert_eq!(d.decode(1), "KC_TRANSPARENT");
        assert_eq!(d.decode(168), "KC_MUTE");
        assert_eq!(d.decode(83), "KC_NUM_LOCK");
        assert_eq!(d.decode(41), "KC_ESC");
        assert_eq!(d.decode(231), "KC_RIGHT_GUI");
    }

    #[test]
    fn decode_zmk_values() {
        let d = def();
        assert_eq!(d.decode(209), "MB1");
        assert_eq!(d.decode(210), "MB2");
        assert_eq!(d.decode(104), "KC_F13");
    }

    #[test]
    fn decode_f13_to_f24() {
        let d = def();
        for (i, value) in (104u16..=115).enumerate() {
            assert_eq!(d.decode(value), format!("KC_F{}", 13 + i));
        }
        assert_eq!(d.find_keycode("f20").len(), 1);
    }

    #[test]
    fn decode_layer_tap() {
        let d = def();
        assert_eq!(d.decode(0x432c), "LT(3, KC_SPACE)");
        assert_eq!(d.decode(17196), "LT(3, KC_SPACE)");
        assert_eq!(d.decode(0x41FF), "LT(1, 0xFF)");
    }

    #[test]
    fn decode_mod_tap_unverified() {
        let d = def();
        assert_eq!(d.decode(0x2204), "MT(LSFT, KC_A)");
        assert_eq!(d.decode(0x2129), "MT(LCTL, KC_ESC)");
        assert_eq!(d.decode(0x2404), "MT(LALT, KC_A)");
        assert_eq!(d.decode(0x2804), "MT(LGUI, KC_A)");
        assert_eq!(d.decode(0x2304), "MT(LCTL|LSFT, KC_A)");
        assert_eq!(d.decode(0x3204), "MT(RSFT, KC_A)");
        assert_eq!(d.decode(0x3304), "MT(RCTL|RSFT, KC_A)");
        assert_eq!(d.decode(0x3F04), "MT(RCTL|RSFT|RALT|RGUI, KC_A)");
        // no modifier bits set: not a valid mod-tap
        assert_eq!(d.decode(0x2004), "UNKNOWN (0x2004)");
        // layer-tap still wins in 0x4000-0x4FFF
        assert_eq!(d.decode(0x4204), "LT(2, KC_A)");
    }

    #[test]
    fn decode_macro_rgb_custom_unknown() {
        let d = def();
        assert_eq!(d.decode(0x7700), "MACRO(0)");
        assert_eq!(d.decode(0x7701), "MACRO(1)");
        assert_eq!(d.decode(0x770F), "MACRO(15)");
        assert_eq!(d.decode(0x7710), "UNKNOWN (0x7710)");
        assert_eq!(d.decode(0x7820), "RGB_TOG");
        assert_eq!(d.decode(0x782A), "RGB_SPD");
        assert_eq!(
            d.decode(0x7e09),
            "KB_CUSTOM(0x7E09) (Keychron-specific, undecoded)"
        );
        assert_eq!(d.decode(0x1234), "UNKNOWN (0x1234)");
    }

    #[test]
    fn standard_table_is_the_original_102_entries_plus_f13_to_f24() {
        let d = def();
        assert_eq!(d.keycodes.standard.len(), 102 + 12);
        assert_eq!(d.decode(154), "KC_SYSREQ");
        assert_eq!(d.decode(70), "KC_PRINT_SCREEN");
    }

    #[test]
    fn find_matches_names_and_notes() {
        let d = def();
        let hits = d.find_keycode("sysrq");
        let values: Vec<u16> = hits.iter().map(|h| h.value).collect();
        assert!(values.contains(&154));
        assert!(values.contains(&70), "print screen note mentions KEY_SYSRQ");
        let sysreq = hits.iter().find(|h| h.value == 154).unwrap();
        assert_eq!(sysreq.name, "KC_SYSREQ");
    }

    #[test]
    fn find_is_case_insensitive_sorted_and_deduped() {
        let d = def();
        let hits = d.find_keycode("VOL");
        let values: Vec<u16> = hits.iter().map(|h| h.value).collect();
        assert_eq!(values, vec![169, 170]);
        assert!(d.find_keycode("no-such-key-anywhere").is_empty());
        let rgb = d.find_keycode("rgb_");
        assert_eq!(rgb.len(), 11);
    }
}
