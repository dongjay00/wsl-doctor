use std::cell::RefCell;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use wait_timeout::ChildExt;

use crate::error::ProbeError;

/// Filesystem access used by every probe. Real or fake.
pub trait Fs: Send + Sync {
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
    fn file_len(&self, path: &Path) -> io::Result<u64>;
    /// `true` if `path` exists (file or directory).
    fn exists(&self, path: &Path) -> bool;
    fn statvfs(&self, path: &Path) -> io::Result<FsStats>;
    /// Names of the entries directly inside `path` (used to list `/proc/<pid>`).
    fn read_dir_names(&self, path: &Path) -> io::Result<Vec<String>>;
}

/// Block counts of a mounted filesystem (from `statvfs(3)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsStats {
    /// Fragment size (`f_frsize`): the unit of the block counts below.
    pub fragment_size: u64,
    pub blocks: u64,
    /// Free blocks, including those reserved for root.
    pub blocks_free: u64,
    /// Free blocks available to unprivileged users.
    pub blocks_available: u64,
}

/// The real filesystem.
pub struct RealFs;

impl Fs for RealFs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn file_len(&self, path: &Path) -> io::Result<u64> {
        Ok(std::fs::metadata(path)?.len())
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn statvfs(&self, path: &Path) -> io::Result<FsStats> {
        let st = rustix::fs::statvfs(path)?;
        Ok(FsStats {
            // Some filesystems leave f_frsize at 0; f_bsize is the fallback.
            fragment_size: if st.f_frsize > 0 {
                st.f_frsize
            } else {
                st.f_bsize
            },
            blocks: st.f_blocks,
            blocks_free: st.f_bfree,
            blocks_available: st.f_bavail,
        })
    }

    fn read_dir_names(&self, path: &Path) -> io::Result<Vec<String>> {
        std::fs::read_dir(path)?
            .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

/// Process environment variables. Real or fake.
pub trait Env: Send + Sync {
    fn var(&self, key: &str) -> Option<String>;
}

/// The real process environment.
pub struct RealEnv;

impl Env for RealEnv {
    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }
}

/// Output of an external command. Text is decoded as lossy UTF-8 so Windows
/// output in other encodings (e.g. CP949) never fails a probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code; `None` if the process was terminated by a signal.
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn from_bytes(status: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Self {
        Self {
            status,
            stdout: String::from_utf8_lossy(stdout).into_owned(),
            stderr: String::from_utf8_lossy(stderr).into_owned(),
        }
    }

    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// Runs external commands. Real or fake.
pub trait CommandRunner: Send + Sync {
    /// Runs `program` with `args`. If it outlives `timeout`, the child is killed
    /// and reaped, and `ProbeError::Timeout` is returned.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput, ProbeError>;
}

/// Runs real processes with a timeout.
pub struct RealRunner;

impl CommandRunner for RealRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput, ProbeError> {
        let spawn_err = |source| ProbeError::Spawn {
            program: program.to_owned(),
            source,
        };
        let deadline = Instant::now() + timeout;
        let timed_out = || ProbeError::Timeout {
            program: program.to_owned(),
            after: timeout,
        };
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(spawn_err)?;

        // Drain pipes on threads so a chatty child can't block on a full pipe.
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());

        let Some(status) = child.wait_timeout(timeout).map_err(spawn_err)? else {
            // Kill and reap. The reader threads end when the pipes close.
            let _ = child.kill();
            let _ = child.wait();
            return Err(timed_out());
        };
        // A grandchild may still hold a pipe open after the child exits; the
        // same deadline covers waiting for the output. Its reader thread is
        // left to finish when the grandchild does.
        let stdout = collect(&stdout, deadline).ok_or_else(timed_out)?;
        let stderr = collect(&stderr, deadline).ok_or_else(timed_out)?;
        Ok(CommandOutput::from_bytes(status.code(), &stdout, &stderr))
    }
}

/// Reads `pipe` to the end on its own thread; the bytes arrive on the channel.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let _ = tx.send(buf);
    });
    rx
}

/// How long the output may still take once the child has exited, even at
/// the deadline: the reader thread needs a moment to hand the bytes over.
const READ_GRACE: Duration = Duration::from_millis(50);

/// The drained bytes, or `None` if the pipe is still open at `deadline`
/// (or [`READ_GRACE`] from now, whichever is later).
fn collect(rx: &Receiver<Vec<u8>>, deadline: Instant) -> Option<Vec<u8>> {
    let wait = deadline
        .saturating_duration_since(Instant::now())
        .max(READ_GRACE);
    match rx.recv_timeout(wait) {
        Ok(bytes) => Some(bytes),
        Err(RecvTimeoutError::Timeout) => None,
        // The reader thread died (it does not panic); treat as no output.
        Err(RecvTimeoutError::Disconnected) => Some(Vec::new()),
    }
}

/// One call into Windows (`cmd.exe`, `powershell.exe`) and how long it took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InteropCall {
    pub program: String,
    pub elapsed_ms: u64,
    /// It hit its timeout and was stopped; its item is unavailable.
    pub timed_out: bool,
}

/// The Windows calls of one [`crate::static_snapshot`], in order. Empty when
/// none was made (not WSL2, or interop disabled).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct InteropCalls {
    pub calls: Vec<InteropCall>,
}

/// Where Windows calls are recorded while a snapshot is collected.
#[derive(Default)]
pub struct InteropLog(RefCell<Vec<InteropCall>>);

impl InteropLog {
    pub(crate) fn record(&self, call: InteropCall) {
        self.0.borrow_mut().push(call);
    }

    /// The calls recorded so far, leaving the log empty.
    pub(crate) fn take(&self) -> Vec<InteropCall> {
        self.0.take()
    }
}

/// Handle to the system being probed.
pub struct System {
    pub fs: Box<dyn Fs>,
    pub runner: Box<dyn CommandRunner>,
    pub env: Box<dyn Env>,
    /// Time since some fixed start, for timing Windows calls (tests set it).
    pub clock: Box<dyn Fn() -> Duration>,
    pub interop_log: InteropLog,
}

impl System {
    pub fn real() -> Self {
        let start = Instant::now();
        Self {
            fs: Box::new(RealFs),
            runner: Box::new(RealRunner),
            env: Box::new(RealEnv),
            clock: Box::new(move || start.elapsed()),
            interop_log: InteropLog::default(),
        }
    }

    /// Replaces the environment (used by tests).
    pub fn with_env(mut self, env: impl Env + 'static) -> Self {
        self.env = Box::new(env);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn invalid_utf8_is_decoded_lossily() {
        // "한" in CP949 is 0xC7 0xD1, which is not valid UTF-8.
        let out = CommandOutput::from_bytes(Some(0), b"ok \xC7\xD1", b"");

        assert!(out.stdout.starts_with("ok "));
        assert!(out.stdout.contains('\u{FFFD}'));
    }

    #[test]
    fn real_runner_captures_stdout_and_exit_code() {
        let out = RealRunner
            .run(
                "sh",
                &["-c", "printf hello; exit 3"],
                Duration::from_secs(5),
            )
            .unwrap();

        assert_eq!(out.stdout, "hello");
        assert_eq!(out.status, Some(3));
    }

    #[test]
    fn real_runner_decodes_invalid_utf8_from_a_real_process() {
        let out = RealRunner
            .run("sh", &["-c", r"printf '\307\321'"], Duration::from_secs(5))
            .unwrap();

        assert!(out.stdout.contains('\u{FFFD}'), "{:?}", out.stdout);
    }

    #[test]
    fn real_runner_reports_missing_program_as_spawn_error() {
        let err = RealRunner
            .run("definitely-not-a-program-xyz", &[], Duration::from_secs(1))
            .unwrap_err();

        assert!(matches!(err, ProbeError::Spawn { .. }), "{err}");
    }

    /// More than a pipe buffer on both streams: both are read while the child
    /// runs (or it would block), and stderr is kept, not dropped.
    #[test]
    fn a_chatty_child_on_both_pipes_is_read_in_full() {
        let out = RealRunner
            .run(
                "sh",
                &[
                    "-c",
                    "head -c 200000 /dev/zero | tr '\\0' e >&2; head -c 100000 /dev/zero | tr '\\0' o",
                ],
                Duration::from_secs(5),
            )
            .unwrap();

        assert_eq!(out.status, Some(0));
        assert_eq!(out.stdout.len(), 100_000);
        assert!(out.stdout.bytes().all(|b| b == b'o'));
        assert_eq!(out.stderr.len(), 200_000);
        assert!(out.stderr.bytes().all(|b| b == b'e'));
    }

    /// The child exited right at the deadline: its pipes are closed, but the
    /// reader thread has not handed over the bytes yet. That is not a timeout.
    #[test]
    fn output_that_is_a_moment_late_after_the_deadline_still_counts() {
        let (tx, rx) = mpsc::channel();
        let late = thread::spawn(move || {
            thread::sleep(Duration::from_millis(5));
            let _ = tx.send(b"done".to_vec());
        });

        let got = collect(&rx, Instant::now());
        late.join().unwrap();

        assert_eq!(got.as_deref(), Some(&b"done"[..]));
    }

    /// The child exits at once, but the background `sleep` it started keeps
    /// the output pipe open.
    #[test]
    fn a_grandchild_holding_the_pipe_does_not_outlast_the_timeout() {
        let started = Instant::now();

        // The grandchild is left to end by itself, 3 s later.
        let result = RealRunner.run(
            "sh",
            &["-c", "sleep 3 & echo started"],
            Duration::from_millis(500),
        );
        let elapsed = started.elapsed();

        let err = result.unwrap_err();
        assert!(matches!(err, ProbeError::Timeout { .. }), "{err}");
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    }

    #[test]
    fn real_runner_kills_and_reaps_child_on_timeout() {
        let pid_file = std::env::temp_dir().join(format!(
            "wsl-doctor-test-{}-timeout-pid",
            std::process::id()
        ));
        let started = Instant::now();

        // The shell writes its PID, then becomes `sleep` (same PID).
        let script = format!("echo $$ > '{}'; exec sleep 7", pid_file.display());
        let err = RealRunner
            .run("sh", &["-c", &script], Duration::from_millis(300))
            .unwrap_err();

        assert!(matches!(err, ProbeError::Timeout { .. }), "{err}");
        assert!(err.to_string().contains("timeout"));
        assert!(started.elapsed() < Duration::from_secs(2));
        // The shell may not have written its PID before being killed; then
        // there is nothing to look for.
        let Ok(pid) = std::fs::read_to_string(&pid_file) else {
            return;
        };
        let _ = std::fs::remove_file(&pid_file);
        // Gone entirely: not running, not even a zombie (reaped). PID reuse
        // within these milliseconds is negligible.
        let proc = format!("/proc/{}", pid.trim());
        assert!(
            !std::path::Path::new(&proc).exists(),
            "timed-out child left running or unreaped: {:?}",
            std::fs::read_to_string(format!("{proc}/stat"))
        );
    }
}
