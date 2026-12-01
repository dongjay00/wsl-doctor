//! `wsl-doctor` with no arguments: the TUI only on a terminal.
//!
//! Without a terminal it prints the help and never reads the system, so these
//! run by default.

// Test-only crate: helpers outside #[test] functions may unwrap too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_wsl-doctor");

/// A new pseudo-terminal has no size; the TUI would draw nothing.
const SIZE: &str = "stty cols 100 rows 30";

#[test]
fn without_a_terminal_it_prints_the_help_and_exits_two() {
    // Piped stdin and stdout: neither is a terminal.
    let out = Command::new(BIN)
        .stdin(Stdio::null())
        .output()
        .expect("run wsl-doctor");

    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty(), "nothing on stdout");
    let help = String::from_utf8(out.stderr).unwrap();
    assert!(help.contains("Usage:"), "{help}");
    for command in ["check", "fix", "undo"] {
        assert!(help.contains(command), "{command}: {help}");
    }
}

/// Runs `command` (a shell line) in a pseudo-terminal made by util-linux
/// `script`, killed after 10 s so a TUI that wrongly starts cannot hang the test.
/// Each of `steps` is typed one second after the last. Returns the exit status
/// and the terminal log.
fn in_pty(command: &str, steps: &[&[u8]]) -> (Option<i32>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("typescript");
    let mut child = Command::new("timeout")
        .args(["10", "script", "-q", "-e", "-c", command])
        .arg(&log)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("run script (util-linux)");
    let mut stdin = child.stdin.take().unwrap();
    for keys in steps {
        std::thread::sleep(Duration::from_secs(1));
        // The command may already have exited (e.g. it printed the help): ignore EPIPE.
        let _ = stdin.write_all(keys).and_then(|()| stdin.flush());
    }
    std::thread::sleep(Duration::from_secs(1));
    drop(stdin);
    let status = child.wait().unwrap();
    (status.code(), std::fs::read(&log).unwrap_or_default())
}

#[test]
fn a_terminal_on_stdin_alone_is_not_enough() {
    let dir = tempfile::tempdir().unwrap();
    let (out, err) = (dir.path().join("out"), dir.path().join("err"));

    // stdin is the pseudo-terminal; stdout goes to a file.
    let (code, _) = in_pty(
        &format!("'{BIN}' > '{}' 2> '{}'", out.display(), err.display()),
        &[b"q"],
    );

    assert_eq!(code, Some(2), "help, not the TUI (124 would mean it hung)");
    assert!(
        std::fs::read(&out).unwrap().is_empty(),
        "no TUI drawn into the file"
    );
    assert!(std::fs::read_to_string(&err).unwrap().contains("Usage:"));
}

#[test]
#[ignore = "starts the real TUI in a pseudo-terminal"]
fn on_a_terminal_the_tui_starts_and_q_restores_the_screen() {
    let (code, log) = in_pty(&format!("{SIZE}; '{BIN}'"), &[b"q"]);

    assert_eq!(code, Some(0), "{}", String::from_utf8_lossy(&log));
    let count = |seq: &[u8]| log.windows(seq.len()).filter(|w| *w == seq).count();
    assert_eq!(
        count(b"\x1b[?1049h"),
        1,
        "entered the alternate screen once"
    );
    assert_eq!(count(b"\x1b[?1049l"), 1, "and left it once");
    assert!(count(b"1 Live") > 0, "drew the tabs");
}

#[test]
#[ignore = "starts the real TUI in a pseudo-terminal"]
fn u_hands_the_terminal_to_undo_and_comes_back() {
    // An empty state directory: there is nothing to undo, so nothing changes.
    let state = tempfile::tempdir().unwrap();

    let (code, log) = in_pty(
        &format!(
            "{SIZE}; XDG_STATE_HOME='{}' '{BIN}'",
            state.path().display()
        ),
        &[b"u", b"\r", b"q"],
    );

    let text = String::from_utf8_lossy(&log);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Nothing to undo."), "{text}");
    assert!(text.contains("Press Enter to return"), "{text}");
    assert!(text.contains("undo: finished"), "back in the TUI: {text}");
    let count = |seq: &[u8]| log.windows(seq.len()).filter(|w| *w == seq).count();
    assert_eq!(
        count(b"\x1b[?1049h"),
        2,
        "entered the alternate screen twice"
    );
    assert_eq!(count(b"\x1b[?1049l"), 2, "and left it twice");
    // ratatui hides the cursor; it must be back for remedy's prompts.
    let find = |seq: &[u8]| log.windows(seq.len()).position(|w| w == seq).unwrap();
    let left = find(b"\x1b[?1049l");
    let prompt = find(b"Nothing to undo.");
    let shown = log[left..prompt].windows(6).any(|w| w == b"\x1b[?25h");
    assert!(shown, "cursor shown between leaving the TUI and the prompt");
}
