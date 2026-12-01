//! Every change remedy makes to the system goes through [`Executor`].

use std::io::{self, Write};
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
        // Flush the data before the rename so a crash cannot leave the new name
        // pointing at an empty file.
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(contents.as_bytes())
            .and_then(|()| file.sync_all())
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_atomic_write_creates_then_replaces_the_file_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");

        RealExecutor
            .write_file_atomic(&path, "[wsl2]\r\nmemory=8GB\r\n")
            .unwrap();
        RealExecutor
            .write_file_atomic(&path, "\u{feff}[wsl2]\r\nmemory=4GB\r\n")
            .unwrap();

        assert_eq!(
            std::fs::read(&path).unwrap(),
            "\u{feff}[wsl2]\r\nmemory=4GB\r\n".as_bytes()
        );
        assert_eq!(
            entries(tmp.path()),
            vec![".wslconfig"],
            "no temporary file is left"
        );
    }

    /// A reader holding the old file sees the old contents whole: the new
    /// contents arrive as a new file renamed into place, not written in place.
    #[test]
    fn replacing_puts_a_new_file_in_place_instead_of_rewriting_the_old_one() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");
        std::fs::write(&path, "old\n").unwrap();
        let old = std::fs::File::open(&path).unwrap();
        let old_inode = old.metadata().unwrap().ino();

        RealExecutor.write_file_atomic(&path, "new\n").unwrap();

        assert_ne!(std::fs::metadata(&path).unwrap().ino(), old_inode);
        let mut held = String::new();
        std::io::Read::read_to_string(&mut &old, &mut held).unwrap();
        assert_eq!(held, "old\n", "the open old file is untouched");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
    }

    #[test]
    fn a_failed_rename_leaves_the_target_alone_and_no_temporary_file() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("taken");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("inside"), "keep").unwrap();

        let r = RealExecutor.write_file_atomic(&target, "new");

        assert!(r.is_err());
        assert_eq!(
            std::fs::read_to_string(target.join("inside")).unwrap(),
            "keep"
        );
        assert_eq!(entries(tmp.path()), vec!["taken"]);
    }

    #[test]
    fn remove_deletes_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");
        std::fs::write(&path, "x").unwrap();

        RealExecutor.remove_file(&path).unwrap();

        assert!(!path.exists());
    }

    #[test]
    fn commands_get_their_arguments_verbatim_without_a_shell() {
        let tmp = tempfile::tempdir().unwrap();
        // A shell would expand `$HOME`, split on the space and stop at `;`.
        let name = tmp.path().join("a;$HOME b");

        let status = RealExecutor
            .run_interactive("touch", &[name.to_str().unwrap()])
            .unwrap();

        assert!(status.success());
        assert_eq!(entries(tmp.path()), vec!["a;$HOME b"]);
    }
}
