//! Runs the real `wsl-doctor` binary on this machine (read-only).
//!
//! Ignored by default: `cargo test --workspace -- --ignored --test-threads=1`.
//! A finding may be Unknown during a Windows interop stall; these tests only
//! check what holds regardless (exit codes, output shape, write failures).

// Test-only crate: helpers outside #[test] functions may unwrap too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_wsl-doctor");

fn check(args: &[&str], lang: &str) -> std::process::Output {
    Command::new(BIN)
        .arg("check")
        .args(args)
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env("LANG", lang)
        .output()
        .expect("run wsl-doctor")
}

#[test]
#[ignore = "runs the real binary against this machine"]
fn text_report_ends_with_a_summary_and_exits_zero_or_one() {
    let out = check(&[], "C.UTF-8");

    let code = out.status.code();
    assert!(matches!(code, Some(0 | 1)), "{code:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let last = text.lines().last().unwrap_or_default();
    assert!(last.contains("warning") && last.ends_with(" ok"), "{text}");
}

#[test]
#[ignore = "runs the real binary against this machine"]
fn korean_report_uses_the_korean_summary() {
    let out = check(&[], "ko_KR.UTF-8");

    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.lines().last().unwrap_or_default().starts_with("경고 "),
        "{text}"
    );
}

#[test]
#[ignore = "runs the real binary against this machine"]
fn json_report_parses_and_exit_code_matches_its_summary() {
    let out = check(&["--json"], "ko_KR.UTF-8");

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let warn = json["summary"]["warn"].as_u64().unwrap();
    assert_eq!(out.status.code(), Some(i32::from(warn > 0)));
    assert_eq!(json["findings"].as_array().unwrap().len(), 5);
}

#[test]
#[ignore = "runs the real binary against this machine"]
fn a_closed_pipe_exits_two_with_a_message() {
    let mut child = Command::new(BIN)
        .arg("check")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run wsl-doctor");
    drop(child.stdout.take()); // close the read end: the report write gets EPIPE

    let out = child.wait_with_output().expect("wait");

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("cannot write the report"), "{stderr}");
}

/// Runs `wsl-doctor <args>` with stdin from a pipe (not a terminal) and the
/// state directory pointed at `state`, so nothing outside it can be touched.
fn run_piped(args: &[&str], state: &std::path::Path) -> std::process::Output {
    Command::new(BIN)
        .args(args)
        .env("XDG_STATE_HOME", state)
        .env("LANG", "C.UTF-8")
        .env_remove("LC_ALL")
        .stdin(Stdio::piped())
        .output()
        .expect("run wsl-doctor")
}

#[test]
#[ignore = "runs the real binary against this machine (read-only)"]
fn fix_dry_run_changes_nothing_and_creates_no_state() {
    let tmp = tempfile::tempdir().unwrap();

    let out = run_piped(&["fix", "git-autocrlf", "--dry-run"], tmp.path());

    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!tmp.path().join("wsl-doctor").exists());
}

#[test]
#[ignore = "runs the real binary against this machine (read-only)"]
fn fixing_a_check_without_a_fix_is_refused() {
    let tmp = tempfile::tempdir().unwrap();

    let out = run_piped(&["fix", "vhdx-bloat"], tmp.path());

    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Cannot fix vhdx-bloat"));
    assert!(!tmp.path().join("wsl-doctor").exists());
}

#[test]
#[ignore = "runs the real binary against this machine (read-only)"]
fn undo_with_an_empty_journal_says_so_and_creates_no_state() {
    let tmp = tempfile::tempdir().unwrap();

    let out = run_piped(&["undo"], tmp.path());

    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Nothing to undo"));
    assert!(!tmp.path().join("wsl-doctor").exists());
}
