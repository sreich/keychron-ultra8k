//! Runs the built binary for the commands that need no keyboard.

use std::io::Read;
use std::process::{Command, Output, Stdio};

const ESC: &str = "\x1b";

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
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("111 0x006f KC_F20"), "{text}");
}

#[test]
fn layout_prints_both_halves() {
    let text = stdout_of(&["layout"]);
    assert!(text.contains("=== LEFT HALF ==="), "{text}");
}

#[test]
fn board_prints_the_summary() {
    let text = stdout_of(&["board"]);
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("Physical keys: 91"), "{words}");
}

fn run_with(args: &[&str], env: &[(&str, &str)]) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_keychron-ultra8k"));
    command
        .args(args)
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE");
    for (key, value) in env {
        command.env(key, value);
    }
    let out = command.output().expect("binary runs");
    assert!(out.status.success(), "{args:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn piped_output_has_no_escape_codes_by_default() {
    for args in [&["find", "sysrq"][..], &["layout"], &["board"]] {
        assert!(!run_with(args, &[]).contains(ESC), "{args:?}");
    }
}

#[test]
fn color_always_emits_escape_codes() {
    for args in [
        &["--color", "always", "find", "sysrq"][..],
        &["layout", "--color", "always"],
        &["board", "--color=always"],
    ] {
        assert!(run_with(args, &[]).contains(ESC), "{args:?}");
    }
}

#[test]
fn color_never_and_no_color_emit_none() {
    assert!(!run_with(&["--color", "never", "layout"], &[]).contains(ESC));
    // an explicit flag beats the environment
    assert!(!run_with(&["--color", "never", "layout"], &[("CLICOLOR_FORCE", "1")]).contains(ESC));
    assert!(!run_with(&["layout"], &[("NO_COLOR", "1")]).contains(ESC));
}

#[test]
fn clicolor_force_colours_piped_output_in_auto_mode() {
    assert!(run_with(&["layout"], &[("CLICOLOR_FORCE", "1")]).contains(ESC));
    assert!(!run_with(&["layout"], &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")]).contains(ESC));
}

#[test]
fn colour_never_changes_the_words() {
    let plain = run_with(&["--color", "never", "find", "sysrq"], &[]);
    let coloured = run_with(&["--color", "always", "find", "sysrq"], &[]);
    let strip = |t: &str| {
        let mut out = String::new();
        let mut chars = t.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for e in chars.by_ref() {
                    if e.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    };
    assert_eq!(strip(&coloured), plain);
}

#[test]
fn docs_file_is_plain_even_with_color_always() {
    let dir = std::env::temp_dir().join(format!("kc-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let output = dir.join("bindings.md");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/example-backup.json"
    );
    let stdout = run_with(
        &[
            "--color",
            "always",
            "docs",
            "--from",
            fixture,
            "-o",
            output.to_str().unwrap(),
        ],
        &[],
    );
    assert!(stdout.contains("Wrote:"));
    let md = std::fs::read(&output).unwrap();
    assert!(!md.contains(&0x1b), "escape byte in the bindings file");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_closed_pipe_exits_quietly() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_keychron-ultra8k"))
        .arg("layout")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("binary runs");
    // Close the read end before the child writes, as `| head -0` would.
    drop(child.stdout.take());
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{status:?}: {stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn errors_go_to_stderr_with_a_label() {
    let out = run(&["--board", "/nonexistent/board.json", "layout"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error: "), "{stderr}");
    assert!(!stderr.contains(ESC), "{stderr}");
    let coloured = Command::new(env!("CARGO_BIN_EXE_keychron-ultra8k"))
        .args([
            "--color",
            "always",
            "--board",
            "/nonexistent/board.json",
            "layout",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&coloured.stderr);
    assert!(
        stderr.contains(ESC) && stderr.contains("error:"),
        "{stderr:?}"
    );
}
