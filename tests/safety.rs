//! Source-level guard: the destructive VIA commands must stay unreachable.
//!
//! The tool never sends EEPROM reset (0x0A) or bootloader jump (0x0B), and
//! never clears or writes the macro buffer. This test fails if any source
//! file names those operations or the raw command channel.

use std::path::{Path, PathBuf};

const FORBIDDEN: [&str; 11] = [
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
                "set_encoder",
                "macro_bytes"
            ]
            .iter()
            .any(|name| m.starts_with(&format!("fn {name}("))),
            "unexpected Board method: {m}"
        );
    }
}
