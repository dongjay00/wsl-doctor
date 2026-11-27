use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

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

        match child.wait_timeout(timeout).map_err(spawn_err)? {
            Some(status) => Ok(CommandOutput::from_bytes(
                status.code(),
                &join(stdout),
                &join(stderr),
            )),
            None => {
                // Kill and reap. Reader threads are left to finish on their own:
                // a grandchild may still hold the pipe open.
                let _ = child.kill();
                let _ = child.wait();
                Err(ProbeError::Timeout {
                    program: program.to_owned(),
                    after: timeout,
                })
            }
        }
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
}

fn join(handle: JoinHandle<Vec<u8>>) -> Vec<u8> {
    handle.join().unwrap_or_default()
}

/// Handle to the system being probed.
pub struct System {
    pub fs: Box<dyn Fs>,
    pub runner: Box<dyn CommandRunner>,
    pub env: Box<dyn Env>,
}

impl System {
    pub fn real() -> Self {
        Self {
            fs: Box::new(RealFs),
            runner: Box::new(RealRunner),
            env: Box::new(RealEnv),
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

    #[test]
    fn real_runner_kills_and_reaps_child_on_timeout() {
        let started = Instant::now();

        let err = RealRunner
            .run("sleep", &["7.317"], Duration::from_millis(300))
            .unwrap_err();

        assert!(matches!(err, ProbeError::Timeout { .. }), "{err}");
        assert!(err.to_string().contains("timeout"));
        assert!(started.elapsed() < Duration::from_secs(2));
        let still_running = std::process::Command::new("pgrep")
            .args(["-f", "sleep 7.317"])
            .status()
            .unwrap()
            .success();
        assert!(!still_running, "timed-out child was left running");
    }
}
