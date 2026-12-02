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
fn text_report_ends_with_a_summary_and_exits_zero_one_or_three() {
    let out = check(&[], "C.UTF-8");

    let code = out.status.code();
    assert!(matches!(code, Some(0 | 1 | 3)), "{code:?}");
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
    let count = |key: &str| json["summary"][key].as_u64().unwrap();
    let expected = match (count("warn"), count("unknown")) {
        (1.., _) => 1,
        (0, 1..) => 3,
        (0, 0) => 0,
    };
    assert_eq!(out.status.code(), Some(expected));
    assert_eq!(
        json["findings"].as_array().unwrap().len(),
        doctor::all_checks().len()
    );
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

/// Everything a fix could change on this machine: `.wslconfig` and the git
/// config files that hold `core.autocrlf`. Looked up once per test, so an
/// interop stall cannot change the list between "before" and "after".
fn changeable_paths() -> Vec<String> {
    let home = std::env::var("HOME").unwrap();
    let profile = match probe::windows_profile(&probe::System::real()) {
        probe::Probed::Ok(p) => p,
        probe::Probed::Unavailable { reason } => {
            panic!("Windows profile unavailable ({reason}); an interop stall? rerun once")
        }
    };
    vec![
        format!("{home}/.gitconfig"),
        format!("{home}/.config/git/config"),
        "/etc/gitconfig".to_owned(),
        profile.join(".wslconfig").to_string_lossy().into_owned(),
    ]
}

/// The raw bytes of each path (`None`: missing).
fn contents(paths: &[String]) -> Vec<Option<Vec<u8>>> {
    paths.iter().map(|p| std::fs::read(p).ok()).collect()
}

#[test]
#[ignore = "runs the real binary against this machine (read-only)"]
fn every_fix_dry_run_changes_no_file_and_creates_no_state() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = changeable_paths();
    let before = contents(&paths);

    for args in [
        &["fix", "git-autocrlf", "--dry-run"][..],
        &["fix", "page-cache", "--dry-run"],
        &["fix", "wslconfig-memory", "--dry-run"],
        &["fix", "wslconfig-memory", "--dry-run", "--memory", "4GB"],
        &["undo", "--dry-run"],
    ] {
        let out = run_piped(args, tmp.path());
        let stdout = String::from_utf8_lossy(&out.stdout);
        // 0: nothing to fix, or a preview. 2 only if the state could not be read
        // (an interop stall); never a change.
        assert!(
            matches!(out.status.code(), Some(0 | 2)),
            "{args:?}: {stdout}"
        );
        if out.status.code() == Some(0) && stdout.contains("will:") {
            assert!(
                stdout.contains("Dry run: nothing was changed."),
                "{args:?}: {stdout}"
            );
        }
    }

    assert_eq!(contents(&paths), before);
    assert!(!tmp.path().join("wsl-doctor").exists());
}

#[test]
#[ignore = "runs the real binary and real git, on a git config it creates"]
fn without_a_terminal_a_fix_changes_nothing() {
    // State the test controls: a global git config with autocrlf=true, so the
    // fix is planned and reaches the confirmation step. The real git config and
    // .wslconfig are never involved.
    let tmp = tempfile::tempdir().unwrap();
    let gitconfig = tmp.path().join("gitconfig");
    let original = "[core]\n\tautocrlf = true\n";
    std::fs::write(&gitconfig, original).unwrap();
    let cwd = tmp.path().join("work");
    std::fs::create_dir(&cwd).unwrap();
    let state = tmp.path().join("state");

    // stdin is a pipe, so even an answer of "y" is not taken as confirmation.
    let out = Command::new(BIN)
        .args(["fix", "git-autocrlf"])
        .current_dir(&cwd)
        .env("GIT_CONFIG_GLOBAL", &gitconfig)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CEILING_DIRECTORIES", tmp.path())
        .env("XDG_STATE_HOME", &state)
        .env("LANG", "C.UTF-8")
        .env_remove("LC_ALL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped()) // `spawn` does not capture output by default
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(b"y\n")?;
            child.wait_with_output()
        })
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Fix git-autocrlf will:"),
        "the fix was planned: {stdout}"
    );
    assert!(stdout.contains("confirmation needs a terminal"), "{stdout}");
    assert_eq!(out.status.code(), Some(2), "{stdout}");
    assert_eq!(std::fs::read_to_string(&gitconfig).unwrap(), original);
    assert!(!state.exists(), "no journal was written");
}
