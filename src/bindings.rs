//! Render a keymap backup as a "what is bound where" markdown document.

use crate::backup::{Backup, EncoderLayer};
use crate::board_def::BoardDef;
use anyhow::{Result, ensure};
use chrono::Local;

fn cell(def: &BoardDef, value: u16) -> String {
    format!("{} (`{value}`)", def.decode(value))
}

fn label(name: &str) -> String {
    name.replace("key_", "")
}

fn knob_cell(def: &BoardDef, bindings: Option<[u16; 2]>) -> String {
    match bindings {
        Some([ccw, cw]) => format!("{} / {}", def.decode(ccw), def.decode(cw)),
        None => "not recorded".to_owned(),
    }
}

/// Render the bindings document. `source` is shown as the data origin;
/// `note` (if any) is appended as a plain paragraph.
pub fn render(def: &BoardDef, data: &Backup, source: &str, note: Option<&str>) -> Result<String> {
    let primary = def.layers.primary;
    let fn_layer = def.layers.fn_layer;
    ensure!(
        data.layers.len() > usize::from(primary.max(fn_layer)),
        "keymap has {} layers; layers {primary} and {fn_layer} are needed",
        data.layers.len()
    );
    data.check_shape(def)?;
    let l_primary = &data.layers[usize::from(primary)];
    let l_fn = &data.layers[usize::from(fn_layer)];
    let keys = def.keys_by_position();
    let other_layers: Vec<String> = (0..def.layers.count)
        .filter(|l| *l != primary && *l != fn_layer)
        .map(|l| l.to_string())
        .collect();

    let mut out: Vec<String> = Vec::new();
    let mut w = |line: String| out.push(line);
    w(format!("# {} - current bindings (generated)", def.name));
    w(String::new());
    w("> **Generated file - do not edit.** Regenerate with `keychron-ultra8k docs`.".into());
    w(format!(
        "> Source: `{source}` (keymap timestamp {}); rendered {}.",
        data.timestamp.as_deref().unwrap_or("?"),
        Local::now().format("%Y-%m-%d %H:%M")
    ));
    w(String::new());
    w(format!(
        "Layer roles: **{primary}** = {}; **{fn_layer}** = {}. Layers {} are omitted \
         here; they remain in the source JSON. A layer-{fn_layer} `KC_TRANSPARENT` means \
         the key just does its layer-{primary} job while the Fn layer is active.",
        def.layer_name(primary),
        def.layer_name(fn_layer),
        other_layers.join(", ")
    ));
    w(String::new());

    w("## Do we have key X?".into());
    w(String::new());
    w(format!("Checked on layers {primary} and {fn_layer}:"));
    w(String::new());
    w("| Key | Status | Where |".into());
    w("| --- | --- | --- |".into());
    for item in &def.watchlist {
        let mut spots = Vec::new();
        for (layer_no, layer) in [(primary, l_primary), (fn_layer, l_fn)] {
            for (r, row) in layer.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    if *v == item.value {
                        let place = def
                            .reverse_lookup(r as u8, c as u8)
                            .map_or_else(|| format!("({r},{c})"), str::to_owned);
                        spots.push(format!("L{layer_no} {place}"));
                    }
                }
            }
        }
        let status = if spots.is_empty() {
            "**not bound**"
        } else {
            "bound"
        };
        let where_ = if spots.is_empty() {
            "-".to_owned()
        } else {
            spots.join(", ")
        };
        w(format!("| {} | {status} | {where_} |", item.label));
    }
    w(String::new());

    w("## Bindings by physical key".into());
    w(String::new());
    w(format!(
        "`Layer {fn_layer}` shows `-` where it is transparent. Key names are the \
         `keychron-ultra8k get --key` names."
    ));
    w(String::new());
    w(format!(
        "| Physical key | Matrix | Layer {primary} (primary) | Layer {fn_layer} (Fn) |"
    ));
    w("| --- | --- | --- | --- |".into());
    for k in &keys {
        let (r, c) = (usize::from(k.row), usize::from(k.col));
        let (v_primary, v_fn) = (l_primary[r][c], l_fn[r][c]);
        let fn_cell = if v_fn == 1 {
            "-".to_owned()
        } else {
            cell(def, v_fn)
        };
        w(format!(
            "| {} | ({},{}) | {} | {fn_cell} |",
            label(&k.name),
            k.row,
            k.col,
            cell(def, v_primary)
        ));
    }
    w(String::new());

    w("## Knob rotation".into());
    w(String::new());
    w(format!(
        "Rotation lives in the VIA encoder table, not the key matrix. Values are \
         counter-clockwise / clockwise. Raw VIA encoder writes read back but do not take \
         effect on this board, so change rotation in Keychron Launcher. Knob *clicks* are \
         the `{}` / `{}` rows above.",
        def.encoders.left.click, def.encoders.right.click
    ));
    w(String::new());
    w("| Layer | Left knob | Right knob |".into());
    w("| --- | --- | --- |".into());
    for layer in [primary, fn_layer] {
        let enc: Option<&EncoderLayer> = data.encoders.as_ref().and_then(|e| e.get(&layer));
        w(format!(
            "| {layer} | {} | {} |",
            knob_cell(def, enc.map(|e| e.left)),
            knob_cell(def, enc.map(|e| e.right))
        ));
    }
    w(String::new());

    let free_fn: Vec<&str> = keys
        .iter()
        .filter(|k| l_fn[usize::from(k.row)][usize::from(k.col)] == 1)
        .map(|k| k.name.as_str())
        .collect();
    let blocked_fn: Vec<&str> = keys
        .iter()
        .filter(|k| l_fn[usize::from(k.row)][usize::from(k.col)] == 0)
        .map(|k| k.name.as_str())
        .collect();
    let mut gaps = def.gaps.clone();
    gaps.sort_unstable();
    let list = |names: &[&str]| {
        names
            .iter()
            .map(|n| format!("`{}`", label(n)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    w("## Free slots".into());
    w(String::new());
    w(format!(
        "**Fn layer ({fn_layer}), pass-through keys.** Claiming one of these removes no \
         existing Fn function (the key currently just repeats its layer-{primary} binding \
         while Fn is held):"
    ));
    w(String::new());
    w(if free_fn.is_empty() {
        "(none)".to_owned()
    } else {
        list(&free_fn)
    });
    w(String::new());
    if !blocked_fn.is_empty() {
        w(format!(
            "**Fn layer, explicitly blocked (`KC_NO`):** {}",
            list(&blocked_fn)
        ));
        w(String::new());
    }
    w(format!(
        "**Primary layer ({primary}):** no spare keys - every physical key is bound. \
         Reassigning one means losing its current function (see table above)."
    ));
    w(String::new());
    w(format!(
        "**Matrix gaps (no known switch, `KC_NO`):** {}. Whether a physical switch sits at \
         any of these is unverified (wide keys occupy several columns); do not bind \
         without checking.",
        gaps.iter()
            .map(|(r, c)| format!("({r},{c})"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    w(String::new());
    w(format!(
        "**Macros:** `MACRO(n)` entries in the table above play macro *n* from the \
         keyboard's macro buffer (read it with `keychron-ultra8k macro get`). The keymap \
         \"row {}\" (cols 0-{}) is only read for file compatibility; it reads `KC_NO`.",
        def.matrix.macro_row,
        def.matrix.macro_slots - 1
    ));
    w(String::new());

    if let Some(note) = note.filter(|n| !n.trim().is_empty()) {
        w(note.trim().to_owned());
        w(String::new());
    }
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> BoardDef {
        BoardDef::embedded().unwrap()
    }

    fn sample(def: &BoardDef) -> Backup {
        let mut layers = vec![vec![vec![1u16; 17]; 6]; 4];
        layers[2] = vec![vec![44u16; 17]; 6];
        layers[2][0][14] = 71; // ins = scroll lock
        Backup {
            layers,
            macro_slots: vec![0; usize::from(def.matrix.macro_slots)],
            num_layers: Some(4),
            matrix_rows: Some(6),
            matrix_cols: Some(17),
            timestamp: Some("t".into()),
            source: None,
            encoders: None,
        }
    }

    #[test]
    fn flags_unbound_sysrq_and_finds_scroll_lock() {
        let d = def();
        let md = render(&d, &sample(&d), "x.json", None).unwrap();
        assert!(md.contains("**not bound**"));
        assert!(md.contains("Scroll Lock | bound | L2 ins"));
        assert!(md.starts_with("# Keychron"));
    }

    #[test]
    fn has_all_four_sections() {
        let d = def();
        let md = render(&d, &sample(&d), "x.json", None).unwrap();
        for h in [
            "## Do we have key X?",
            "## Bindings by physical key",
            "## Knob rotation",
            "## Free slots",
        ] {
            assert!(md.contains(h), "missing {h}");
        }
        let rows = md
            .lines()
            .filter(|l| l.starts_with("| ") && l.contains("(`"))
            .count();
        assert!(rows >= 91, "only {rows} binding rows");
    }

    #[test]
    fn knobs_say_not_recorded_without_encoders() {
        let d = def();
        let md = render(&d, &sample(&d), "x.json", None).unwrap();
        assert!(md.contains("| 2 | not recorded | not recorded |"));
    }

    #[test]
    fn knobs_come_from_the_encoders_field() {
        let d = def();
        let mut data = sample(&d);
        data.encoders = Some(
            [(
                2,
                EncoderLayer {
                    left: [170, 169],
                    right: [0x7820, 0x7821],
                },
            )]
            .into(),
        );
        let md = render(&d, &data, "x.json", None).unwrap();
        assert!(md.contains("| 2 | KC_VOLD / KC_VOLU | RGB_TOG / RGB_MOD |"));
        assert!(md.contains("| 3 | not recorded | not recorded |"));
    }

    #[test]
    fn note_is_appended_as_a_plain_paragraph() {
        let d = def();
        let md = render(
            &d,
            &sample(&d),
            "x.json",
            Some("  Layout v2, tested on firmware X.  "),
        )
        .unwrap();
        assert!(
            md.trim_end()
                .ends_with("\n\nLayout v2, tested on firmware X.")
        );
        let plain = render(&d, &sample(&d), "x.json", Some("   ")).unwrap();
        assert!(plain.trim_end().ends_with("it reads `KC_NO`."));
    }

    #[test]
    fn free_slots_split_transparent_and_blocked() {
        let d = def();
        let mut data = sample(&d);
        data.layers[3][0][1] = 0; // esc blocked on the Fn layer
        data.layers[3][0][2] = 41; // f1 bound on the Fn layer
        let md = render(&d, &data, "x.json", None).unwrap();
        assert!(md.contains("**Fn layer, explicitly blocked (`KC_NO`):** `esc`"));
        let free = md
            .lines()
            .skip_while(|l| !l.starts_with("**Fn layer (3)"))
            .nth(2)
            .unwrap();
        assert!(!free.contains("`esc`") && !free.contains("`f1`") && free.contains("`f2`"));
        assert!(md.contains("(1,15)"));
    }

    #[test]
    fn rejects_incomplete_keymap() {
        let d = def();
        let mut data = sample(&d);
        data.layers.truncate(3);
        assert!(render(&d, &data, "x", None).is_err());
    }
}
