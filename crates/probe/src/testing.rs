//! Fake system implementations for tests (enable the `testing` feature from other crates).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::ProbeError;
use crate::sys::{CommandOutput, CommandRunner, Fs, System};

/// In-memory filesystem: path → contents, or path → error kind.
#[derive(Default)]
pub struct FakeFs {
    files: HashMap<PathBuf, Result<String, io::ErrorKind>>,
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

    /// A system with this filesystem and a runner that knows no commands.
    pub fn into_system(self) -> System {
        System {
            fs: Box::new(self),
            runner: Box::new(FakeRunner::new()),
        }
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

/// Builds a [`System`] from fakes.
pub fn fake_system(fs: FakeFs, runner: FakeRunner) -> System {
    System {
        fs: Box::new(fs),
        runner: Box::new(runner),
    }
}
