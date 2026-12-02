//! Running the binary in a pseudo-terminal (util-linux `script`).

// Test-only module: helpers may unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long all the steps together may wait for their markers. Generous:
/// the first Windows call of a WSL session can take seconds, and a passing
/// run ends as soon as the command does.
const STEPS_DEADLINE: Duration = Duration::from_secs(20);

/// Runs `command` (a shell line) in a pseudo-terminal made by util-linux
/// `script`, killed after 25 s so a TUI that wrongly starts cannot hang the
/// test. Each step `(marker, keys)` waits until `marker` shows in the
/// terminal (after the previous step's marker), then types `keys`; an empty
/// marker types at once. If a marker never shows, no more keys are typed and
/// the test sees the log as it is. Then waits for the command to end, and
/// returns the exit status and the terminal log.
pub fn in_pty(command: &str, steps: &[(&str, &[u8])]) -> (Option<i32>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("typescript");
    // -f: flush the log on every write, so markers show up as they are drawn.
    let mut child = Command::new("timeout")
        .args(["25", "script", "-q", "-f", "-e", "-c", command])
        .arg(&log)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("run script (util-linux)");
    let mut stdin = child.stdin.take().unwrap();
    let deadline = Instant::now() + STEPS_DEADLINE;
    let mut seen = 0;
    'steps: for (marker, keys) in steps {
        loop {
            let shown = std::fs::read(&log).unwrap_or_default();
            if let Some(at) = find(&shown[seen.min(shown.len())..], marker.as_bytes()) {
                seen += at + marker.len();
                break;
            }
            if Instant::now() > deadline || child.try_wait().unwrap().is_some() {
                break 'steps;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // The command may already have exited (e.g. it printed the help): ignore EPIPE.
        let _ = stdin.write_all(keys).and_then(|()| stdin.flush());
    }
    // Keep stdin open until the command ends: closing it early hangs up the
    // terminal under the command.
    let status = child.wait().unwrap();
    drop(stdin);
    (status.code(), std::fs::read(&log).unwrap_or_default())
}

/// Where `needle` first occurs in `haystack`; an empty needle is at 0.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}
