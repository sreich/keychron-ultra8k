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
        .current_dir(env!("CARGO_MANIFEST_DIR"))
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

const RELATIVE_FIXTURE: &str = "tests/fixtures/example-backup.json";
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/example-backup.json"
);

fn strip_escapes(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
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
}

fn longest_line(text: &str) -> usize {
    text.lines().map(|l| l.chars().count()).max().unwrap_or(0)
}

#[test]
fn layout_from_a_backup_colours_by_binding_without_hardware() {
    let never = run_with(&["--color", "never", "layout", "--from", FIXTURE], &[]);
    assert!(!never.contains(ESC) && !never.contains('■'), "{never}");
    assert!(never.contains("Layer 2: win base"), "{never}");
    let words = never.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("R0 MUTE ESC F1 F2"), "{never}");

    let always = run_with(&["--color", "always", "layout", "--from", FIXTURE], &[]);
    assert!(
        always.contains(ESC) && always.contains('■'),
        "legend and colour"
    );
    // ESC is an editing key, F1 a function key: different colours
    assert!(always.contains("\x1b[96mESC") && always.contains("\x1b[95mF1"));
    // layer 3 is selectable and differs from layer 2
    let layer3 = run_with(
        &[
            "--color", "never", "layout", "--from", FIXTURE, "--layer", "3",
        ],
        &[],
    );
    assert!(layer3.contains("Layer 3:") && layer3 != never);
}

#[test]
fn layout_without_a_keymap_has_no_legend_in_plain_mode_and_one_in_colour() {
    let never = run_with(&["--color", "never", "layout"], &[]);
    assert!(!never.contains(ESC) && !never.contains('■'));
    let always = run_with(&["--color", "always", "layout"], &[]);
    assert!(always.contains(ESC) && always.contains('■'));
    assert_eq!(
        strip_escapes(&always)
            .lines()
            .filter(|l| !l.contains('■'))
            .collect::<Vec<_>>()
            .join("\n")
            .replace("\n\n\n", "\n\n"),
        never.trim_end().replace("\n\n\n", "\n\n")
    );
}

#[test]
fn columns_sets_the_width_of_layout_and_tables_in_plain_mode() {
    for width in [60usize, 200] {
        let w = width.to_string();
        for args in [
            &["--color", "never", "layout"][..],
            &["--color", "never", "layout", "--from", RELATIVE_FIXTURE],
            &["--color", "never", "find", "sysrq"],
            &["--color", "never", "find", "kc_"],
        ] {
            let text = run_with(args, &[("COLUMNS", &w)]);
            assert!(
                longest_line(&text) <= width,
                "COLUMNS={width} {args:?}: {}\n{text}",
                longest_line(&text)
            );
        }
    }
    let narrow = run_with(&["--color", "never", "layout"], &[("COLUMNS", "60")]);
    let wide = run_with(&["--color", "never", "layout"], &[("COLUMNS", "200")]);
    let groups = |t: &str| t.lines().filter(|l| l.starts_with("row ")).count();
    assert_eq!(groups(&wide), 2);
    assert!(groups(&narrow) > 2);
    // piped and no COLUMNS: unlimited, so one group per half
    assert_eq!(groups(&run_with(&["--color", "never", "layout"], &[])), 2);
}

#[test]
fn layout_layer_needs_a_source() {
    assert!(!run(&["layout", "--layer", "1"]).status.success());
    assert!(
        !run(&["layout", "--from", FIXTURE, "--layer", "9"])
            .status
            .success()
    );
}
