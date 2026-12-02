//! Fake system implementations for tests (enable the `testing` feature from other crates).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::ProbeError;
use crate::sys::{CommandOutput, CommandRunner, Env, Fs, FsStats, System};

/// In-memory filesystem: path → contents, or path → error kind.
#[derive(Default)]
pub struct FakeFs {
    files: HashMap<PathBuf, Result<String, io::ErrorKind>>,
    lens: HashMap<PathBuf, u64>,
    stats: HashMap<PathBuf, FsStats>,
    dirs: Vec<PathBuf>,
}

impl FakeFs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_file(mut self, path: impl Into<PathBuf>, contents: impl Into<String>) -> Self {
        self.files.insert(path.into(), Ok(contents.into()));
        self
    }

    pub fn with_error(mut self, path: impl Into<PathBuf>, kind: io::ErrorKind) -> Self {
        self.files.insert(path.into(), Err(kind));
        self
    }

    /// A file whose size is `len` bytes (contents are not readable).
    pub fn with_len(mut self, path: impl Into<PathBuf>, len: u64) -> Self {
        self.lens.insert(path.into(), len);
        self
    }

    /// An (empty) directory. Directories above registered files exist implicitly.
    pub fn with_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.dirs.push(path.into());
        self
    }

    /// `statvfs(path)` returns `stats`; other paths fail with NotFound.
    pub fn with_statvfs(mut self, path: impl Into<PathBuf>, stats: FsStats) -> Self {
        self.stats.insert(path.into(), stats);
        self
    }

    /// A system with this filesystem, a runner that knows no commands, and an empty environment.
    pub fn into_system(self) -> System {
        fake_system(self, FakeRunner::new())
    }
}

impl Fs for FakeFs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        match self.files.get(path) {
            Some(Ok(contents)) => Ok(contents.clone()),
            Some(Err(kind)) => Err(io::Error::from(*kind)),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }

    fn file_len(&self, path: &Path) -> io::Result<u64> {
        if let Some(len) = self.lens.get(path) {
            return Ok(*len);
        }
        match self.files.get(path) {
            Some(Ok(contents)) => Ok(contents.len() as u64),
            Some(Err(kind)) => Err(io::Error::from(*kind)),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }

    fn statvfs(&self, path: &Path) -> io::Result<FsStats> {
        self.stats
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }

    /// A path exists if it was registered, or if any registered path lies below it.
    /// Paths registered as `NotFound` do not count, and the empty path never exists
    /// (both as on a real filesystem).
    fn exists(&self, path: &Path) -> bool {
        if path.as_os_str().is_empty() {
            return false;
        }
        self.files
            .iter()
            .filter(|(_, result)| !matches!(result, Err(io::ErrorKind::NotFound)))
            .map(|(p, _)| p)
            .chain(self.lens.keys())
            .chain(self.stats.keys())
            .chain(self.dirs.iter())
            .any(|p| p.starts_with(path))
    }

    /// Children are derived from every registered path below `path`.
    fn read_dir_names(&self, path: &Path) -> io::Result<Vec<String>> {
        let mut names: Vec<String> = self
            .files
            .keys()
            .chain(self.lens.keys())
            .filter_map(|p| p.strip_prefix(path).ok()?.components().next())
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names.dedup();
        if names.is_empty() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        Ok(names)
    }
}

/// In-memory environment variables.
#[derive(Default)]
pub struct FakeEnv {
    vars: HashMap<String, String>,
}

impl FakeEnv {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_var(mut self, key: &str, value: &str) -> Self {
        self.vars.insert(key.to_owned(), value.to_owned());
        self
    }
}

impl Env for FakeEnv {
    fn var(&self, key: &str) -> Option<String> {
        self.vars.get(key).cloned()
    }
}

#[derive(Clone)]
enum FakeResponse {
    Output(CommandOutput),
    Timeout,
}

/// Scripted command runner. Commands are keyed by `"program arg1 arg2"`.
/// Unknown commands behave like a missing program. Clones share the call log.
#[derive(Clone, Default)]
pub struct FakeRunner {
    responses: HashMap<String, FakeResponse>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// `command` exits 0 with `stdout`.
    pub fn with_stdout(self, command: &str, stdout: &str) -> Self {
        self.with_output(
            command,
            CommandOutput::from_bytes(Some(0), stdout.as_bytes(), b""),
        )
    }

    /// Answers the queries of [`crate::windows_profile`]: `%USERPROFILE%` is
    /// `windows` (e.g. `C:\Users\user`), which `wslpath` turns into `linux`.
    /// The directory itself must also exist in the `FakeFs`.
    pub fn with_windows_profile(self, windows: &str, linux: &str) -> Self {
        self.with_stdout(
            &crate::windows::PROFILE_QUERY.join(" "),
            &format!("{windows}\r\n"),
        )
        .with_stdout(&format!("wslpath -u {windows}"), &format!("{linux}\n"))
    }

    pub fn with_output(mut self, command: &str, output: CommandOutput) -> Self {
        self.responses
            .insert(command.to_owned(), FakeResponse::Output(output));
        self
    }

    /// `command` never finishes within any timeout.
    pub fn with_timeout(mut self, command: &str) -> Self {
        self.responses
            .insert(command.to_owned(), FakeResponse::Timeout);
        self
    }

    /// Every command run so far, as `"program arg1 arg2"`.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput, ProbeError> {
        let key = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(key.clone());
        }
        match self.responses.get(&key) {
            Some(FakeResponse::Output(out)) => Ok(out.clone()),
            Some(FakeResponse::Timeout) => Err(ProbeError::Timeout {
                program: program.to_owned(),
                after: timeout,
            }),
            None => Err(ProbeError::Spawn {
                program: program.to_owned(),
                source: io::Error::from(io::ErrorKind::NotFound),
            }),
        }
    }
}

/// Builds a [`System`] from fakes, with an empty environment (see [`System::with_env`]).
pub fn fake_system(fs: FakeFs, runner: FakeRunner) -> System {
    System {
        fs: Box::new(fs),
        runner: Box::new(runner),
        env: Box::new(FakeEnv::new()),
        // Time stands still: recorded calls take 0 ms unless a test says otherwise.
        clock: Box::new(|| Duration::ZERO),
        interop_log: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exists_matches_files_and_their_parent_directories() {
        let fs = FakeFs::new().with_file("/a/b/c.txt", "x");

        assert!(fs.exists(Path::new("/a/b/c.txt")));
        assert!(fs.exists(Path::new("/a/b")));
        assert!(fs.exists(Path::new("/")));
        assert!(!fs.exists(Path::new("/a/bc")));
    }

    #[test]
    fn a_path_registered_as_not_found_does_not_exist() {
        let fs = FakeFs::new().with_error("/proc/999/status", io::ErrorKind::NotFound);

        assert!(!fs.exists(Path::new("/proc/999/status")));
    }

    #[test]
    fn a_path_registered_with_another_error_still_exists() {
        // Like a real file you lack permission to read.
        let fs = FakeFs::new().with_error("/root/secret", io::ErrorKind::PermissionDenied);

        assert!(fs.exists(Path::new("/root/secret")));
    }

    #[test]
    fn the_empty_path_does_not_exist() {
        // Matches std::path::Path::exists on a real filesystem.
        let fs = FakeFs::new().with_file("/a", "x");

        assert!(!fs.exists(Path::new("")));
    }
}
