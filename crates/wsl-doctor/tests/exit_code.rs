//! `check`'s exit codes, against the real binary (read-only).

// Test-only crate: helpers may unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_wsl-doctor");

/// Without a PATH, `git` cannot run, so at least one check is Unknown on any
/// machine. Then `check` exits 1 if something else warns, and 3 otherwise:
/// never 0 with results missing.
#[test]
fn an_unknown_result_makes_check_exit_three_unless_something_warns() {
    let dir = tempfile::tempdir().unwrap();

    let out = Command::new(BIN)
        .arg("check")
        .current_dir(dir.path())
        .env("PATH", "")
        .env("LANG", "C.UTF-8")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .output()
        .unwrap();

    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.lines().any(|l| l.starts_with("UNKNOWN")), "{text}");
    let warns = text.lines().any(|l| l.starts_with("WARN"));
    assert_eq!(out.status.code(), Some(if warns { 1 } else { 3 }), "{text}");
}

#[test]
fn the_help_lists_the_exit_codes() {
    let out = Command::new(BIN)
        .args(["check", "--help"])
        .output()
        .unwrap();

    let help = String::from_utf8(out.stdout).unwrap();
    for line in [
        "  0: no warning, and every check was done",
        "  1: at least one warning",
        "  2: wsl-doctor itself failed",
        "  3: no warning, but some checks could not be done",
    ] {
        assert!(
            help.lines().any(|l| l.starts_with(line)),
            "{line:?}: {help}"
        );
    }
}
