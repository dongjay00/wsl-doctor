//! Every change remedy makes to the system goes through [`Executor`].

use std::io;
use std::path::Path;
use std::process::{Command, ExitStatus};

/// Changes the system. Real or fake.
pub trait Executor {
    /// Writes `contents` to `path` via a temporary file in the same directory and
    /// a rename, so a crash never leaves a half-written file.
    fn write_file_atomic(&self, path: &Path, contents: &str) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Runs a command attached to the user's terminal (so `sudo` can prompt).
    /// Arguments are passed as-is; no shell is involved.
    fn run_interactive(&self, program: &str, args: &[&str]) -> io::Result<ExitStatus>;
}

/// The real system.
pub struct RealExecutor;

impl Executor for RealExecutor {
    fn write_file_atomic(&self, path: &Path, contents: &str) -> io::Result<()> {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = dir.join(format!(".{name}.wsl-doctor-tmp"));
        std::fs::write(&tmp, contents)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn run_interactive(&self, program: &str, args: &[&str]) -> io::Result<ExitStatus> {
        Command::new(program).args(args).status()
    }
}
