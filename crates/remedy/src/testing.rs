//! Fake executor for tests (enable the `testing` feature from other crates).

use std::cell::RefCell;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::exec::Executor;

/// One call made on a [`FakeExecutor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecCall {
    Write { path: PathBuf, contents: String },
    Remove { path: PathBuf },
    Run { program: String, args: Vec<String> },
}

/// Records every call and changes nothing. Commands exit with `exit_code`.
#[derive(Default)]
pub struct FakeExecutor {
    calls: RefCell<Vec<ExecCall>>,
    exit_code: i32,
}

impl FakeExecutor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every command run on this executor exits with `code`.
    pub fn exiting_with(code: i32) -> Self {
        Self {
            exit_code: code,
            ..Self::default()
        }
    }

    pub fn calls(&self) -> Vec<ExecCall> {
        self.calls.borrow().clone()
    }
}

impl Executor for FakeExecutor {
    fn write_file_atomic(&self, path: &Path, contents: &str) -> io::Result<()> {
        self.calls.borrow_mut().push(ExecCall::Write {
            path: path.to_owned(),
            contents: contents.to_owned(),
        });
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.calls.borrow_mut().push(ExecCall::Remove {
            path: path.to_owned(),
        });
        Ok(())
    }

    fn run_interactive(&self, program: &str, args: &[&str]) -> io::Result<ExitStatus> {
        self.calls.borrow_mut().push(ExecCall::Run {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        });
        // A wait status: the exit code lives in the high byte.
        Ok(ExitStatus::from_raw(self.exit_code << 8))
    }
}

/// Whether a test that needs a write to be refused by file permissions must
/// be skipped: root (also root in a user namespace, as in some containers)
/// is not stopped by them. Says so on stderr, so a skip is never silent.
pub fn permissions_do_not_bind(test: &str) -> bool {
    let root = rustix::process::geteuid().is_root();
    if root {
        eprintln!("skipped {test}: running as root, which file permissions do not stop");
    }
    root
}
