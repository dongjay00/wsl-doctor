//! Every change remedy makes to the system goes through [`Executor`].

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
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
        // Flush the data before the rename so a crash cannot leave the new name
        // pointing at an empty file.
        replace_via_temp(path, |file| {
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        })
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn run_interactive(&self, program: &str, args: &[&str]) -> io::Result<ExitStatus> {
        Command::new(program).args(args).status()
    }
}

/// Replaces `path` with a new file that `fill` writes: a temporary file next
/// to it, renamed into place only if everything succeeded. On any failure the
/// temporary file is removed and `path` is left as it was.
fn replace_via_temp(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let (tmp, mut file) = create_temp(path)?;
    // The new file is private, unless it replaces one: that keeps its mode.
    let keep = std::fs::metadata(path)
        .ok()
        .map(|m| std::fs::Permissions::from_mode(m.permissions().mode() & 0o777));
    keep.map_or(Ok(()), |mode| file.set_permissions(mode))
        .and_then(|()| fill(&mut file))
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

/// How many temporary names `write_file_atomic` tries.
const TEMP_ATTEMPTS: u32 = 8;

/// The `n`th temporary name for `path`: hidden, in the same directory (so the
/// rename stays on one filesystem), and specific to this process.
fn temp_path(path: &Path, n: u32) -> PathBuf {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.join(format!(".{name}.wsl-doctor-{}-{n}.tmp", std::process::id()))
}

/// Creates a new private temporary file next to `path`. Never opens anything already
/// there (a file, or a link someone planted), moving on to the next name when
/// one is taken. `create_new` (`O_CREAT|O_EXCL`) alone already refuses a link
/// (POSIX); `O_NOFOLLOW` is a second guard, so removing it leaves the tests
/// green by design.
fn create_temp(path: &Path) -> io::Result<(PathBuf, File)> {
    let mut taken = None;
    for n in 0..TEMP_ATTEMPTS {
        let tmp = temp_path(path, n);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600) // the contents may be private until the mode is set
            .custom_flags(crate::no_follow::NO_FOLLOW)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => taken = Some(err),
            Err(err) => return Err(err),
        }
    }
    Err(taken.unwrap_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists)))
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

    /// The temporary file is private while it is written; the file keeps
    /// the mode it had, and a new one stays private.
    #[test]
    fn an_atomic_write_is_private_and_keeps_an_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let tmp = tempfile::tempdir().unwrap();
        let new = tmp.path().join("new");
        let old = tmp.path().join("old");
        std::fs::write(&old, "a").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o640)).unwrap();

        RealExecutor.write_file_atomic(&new, "b").unwrap();
        RealExecutor.write_file_atomic(&old, "b").unwrap();
        let (tmp_path, _file) = create_temp(&tmp.path().join("third")).unwrap();

        assert_eq!(mode(&new), 0o600);
        assert_eq!(mode(&old), 0o640);
        assert_eq!(mode(&tmp_path), 0o600);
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

    /// A write that fails halfway (disk full, I/O error) leaves the file as
    /// it was and no temporary file behind.
    #[test]
    fn a_failed_write_leaves_the_file_alone_and_no_temporary_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");
        std::fs::write(&path, "old").unwrap();

        let r = replace_via_temp(&path, |file| {
            file.write_all(b"half")?;
            Err(io::Error::other("disk full"))
        });

        assert_eq!(r.unwrap_err().to_string(), "disk full");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(entries(tmp.path()), vec![".wslconfig"]);
    }

    /// Something already at a temporary name, a link above all, is never
    /// opened: the write moves on to the next name.
    #[test]
    fn a_link_or_file_planted_at_a_temporary_name_is_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");
        let outside = tmp.path().join("outside");
        std::fs::write(&outside, "precious").unwrap();
        std::os::unix::fs::symlink(&outside, temp_path(&path, 0)).unwrap();
        std::fs::write(temp_path(&path, 1), "planted").unwrap();

        RealExecutor.write_file_atomic(&path, "[wsl2]\n").unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[wsl2]\n");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "precious");
        assert_eq!(
            std::fs::read_to_string(temp_path(&path, 1)).unwrap(),
            "planted"
        );
        assert!(
            std::fs::symlink_metadata(temp_path(&path, 0))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            !temp_path(&path, 2).exists(),
            "the used temporary name is gone"
        );
    }

    /// With every temporary name taken, nothing is written anywhere.
    #[test]
    fn with_every_temporary_name_taken_nothing_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".wslconfig");
        std::fs::write(&path, "old").unwrap();
        for n in 0..TEMP_ATTEMPTS {
            std::fs::write(temp_path(&path, n), "planted").unwrap();
        }

        let err = RealExecutor.write_file_atomic(&path, "new").unwrap_err();

        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        for n in 0..TEMP_ATTEMPTS {
            assert_eq!(
                std::fs::read_to_string(temp_path(&path, n)).unwrap(),
                "planted"
            );
        }
    }

    #[test]
    fn temporary_names_are_hidden_next_to_the_file_and_differ() {
        let path = Path::new("/mnt/c/Users/u/.wslconfig");
        let first = temp_path(path, 0);

        assert_eq!(first.parent(), path.parent());
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("..wslconfig.wsl-doctor-") && name.ends_with(".tmp"),
            "{name}"
        );
        assert!(name.contains(&std::process::id().to_string()), "{name}");
        assert_ne!(first, temp_path(path, 1));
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
