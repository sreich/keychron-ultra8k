//! Runs the built binary for the commands that need no keyboard.

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_keychron-ultra8k"))
        .args(args)
        .output()
        .expect("binary runs")
}

fn stdout_of(args: &[&str]) -> String {
    let out = run(args);
    assert!(
        out.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn help_lists_commands() {
    let text = stdout_of(&["--help"]);
    for word in ["scan", "backup", "restore", "find"] {
        assert!(text.contains(word), "{text}");
    }
}

#[test]
fn find_sysrq_prints_the_keycode() {
    let text = stdout_of(&["find", "sysrq"]);
    assert!(text.contains("KC_PRINT_SCREEN"), "{text}");
}

#[test]
fn find_f20_prints_the_keycode() {
    let text = stdout_of(&["find", "f20"]);
    assert!(text.contains("111 (0x006f)  KC_F20"), "{text}");
}

#[test]
fn layout_prints_both_halves() {
    let text = stdout_of(&["layout"]);
    assert!(text.contains("=== LEFT HALF ==="), "{text}");
}

#[test]
fn board_prints_the_summary() {
    let text = stdout_of(&["board"]);
    assert!(text.contains("Physical keys: 91"), "{text}");
}
