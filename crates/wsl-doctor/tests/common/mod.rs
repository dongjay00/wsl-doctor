//! Running the binary in a pseudo-terminal (util-linux `script`).

// Test-only module: helpers may unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Runs `command` (a shell line) in a pseudo-terminal made by util-linux
/// `script`, killed after 10 s so a TUI that wrongly starts cannot hang the test.
/// Each of `steps` is typed one second after the last. Returns the exit status
/// and the terminal log.
pub fn in_pty(command: &str, steps: &[&[u8]]) -> (Option<i32>, Vec<u8>) {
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
