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
