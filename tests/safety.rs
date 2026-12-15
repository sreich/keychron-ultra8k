//! Source-level guard: the destructive VIA commands must stay unreachable.
//!
//! The tool never sends EEPROM reset (0x0A) or bootloader jump (0x0B), and
//! never clears or writes the macro buffer. This test fails if any source
//! file names those operations or the raw command channel.

use std::path::{Path, PathBuf};

const FORBIDDEN: [&str; 22] = [
    "reset_eeprom",
    "jump_to_bootloader",
    "reset_macros",
    "set_macro_bytes",
    "EepromReset",
    "BootloaderJump",
    "DynamicKeymapMacroReset",
    "DynamicKeymapMacroSetBuffer",
    "hid_command",
    "hid_send",
    "ViaCommandId",
    "write_raw_matrix",
    "set_keyboard_value",
    "set_custom_menu_value",
    "save_custom_menu",
    "save_lighting",
    "set_encoder_value",
    "set_backlight_",
    "set_rgblight_",
    "set_rgb_matrix_",
    "set_led_matrix_",
    "set_audio_",
];

/// The only `KeyboardApi::` items the tool may name, and only in these files.
const API_FILES: [&str; 2] = ["board.rs", "device.rs"];
const API_ALLOWED: [&str; 9] = [
    "new",
    "from_device",
    "get_key",
    "set_key",
    "get_layer_count",
    "get_protocol_version",
    "get_encoder_value",
    "get_macro_bytes",
    "get_macro_count",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn source_never_names_destructive_via_operations() {
    let mut files = Vec::new();
    rust_files(Path::new("src"), &mut files);
    assert!(files.len() >= 10, "expected to scan the whole src tree");
    let mut hits = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            for word in FORBIDDEN {
                if line.contains(word) {
                    hits.push(format!("{}:{}: {word}", file.display(), n + 1));
                }
            }
            let lower = line.to_lowercase();
            if lower.contains("0x0a)") || lower.contains("0x0b)") || lower.contains("0x0a,") {
                hits.push(format!("{}:{}: raw command id", file.display(), n + 1));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "forbidden operations referenced:\n{}",
        hits.join("\n")
    );
}

#[test]
fn keyboard_api_is_only_used_for_the_allowed_calls_in_two_files() {
    let mut files = Vec::new();
    rust_files(Path::new("src"), &mut files);
    let mut hits = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            for (at, _) in line.match_indices("KeyboardApi::") {
                let item: String = line[at + "KeyboardApi::".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let allowed =
                    API_FILES.contains(&name.as_str()) && API_ALLOWED.contains(&item.as_str());
                if !allowed {
                    hits.push(format!("{}:{}: KeyboardApi::{item}", file.display(), n + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "unexpected KeyboardApi use:\n{}",
        hits.join("\n")
    );
}

#[test]
fn board_trait_has_no_destructive_methods() {
    let text = std::fs::read_to_string("src/board.rs").unwrap();
    let methods: Vec<&str> = text
        .lines()
        .take_while(|l| !l.starts_with("impl Board for"))
        .filter(|l| l.trim_start().starts_with("fn "))
        .map(str::trim)
        .collect();
    assert_eq!(methods.len(), 7, "{methods:?}");
    for m in methods {
        assert!(
            [
                "get_key",
                "set_key",
                "layer_count",
                "protocol_version",
                "get_encoder",
                "macro_bytes",
                "macro_count"
            ]
            .iter()
            .any(|name| m.starts_with(&format!("fn {name}("))),
            "unexpected Board method: {m}"
        );
    }
}
