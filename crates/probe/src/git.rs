use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{ProbeError, Probed};
use crate::sys::System;
use crate::windows::run_ok;

const GIT_TIMEOUT: Duration = Duration::from_secs(2);

/// Effective line-ending settings as seen from the current directory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GitSettings {
    /// `core.autocrlf`, if set.
    pub autocrlf: Option<String>,
    /// `core.eol`, if set.
    pub eol: Option<String>,
    /// Where `core.autocrlf` is set, e.g. `file:/home/user/.gitconfig`.
    pub origin: Option<String>,
}

/// Where the user is working.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WorkLocation {
    pub cwd: PathBuf,
    /// Top of the git work tree containing `cwd`, if any.
    pub git_root: Option<PathBuf>,
    /// `cwd` is on a Windows drive mounted under `/mnt/<drive>/` (slow from WSL2).
    pub on_windows_mount: bool,
}

/// Reads `core.autocrlf` (with origin) and `core.eol` as seen from `cwd`, so a
/// repository's local config counts. Unset keys are `None`; a missing or failing
/// `git` makes the whole result `Unavailable`.
pub fn git_settings(sys: &System, cwd: &Path) -> Probed<GitSettings> {
    read_settings(sys, cwd).into()
}

fn read_settings(sys: &System, cwd: &Path) -> Result<GitSettings, ProbeError> {
    let autocrlf = config_get(sys, cwd, &["--show-origin", "--get", "core.autocrlf"])?;
    // `--show-origin` prints `<origin>\t<value>`.
    let (origin, autocrlf) = match autocrlf.as_deref().map(|s| s.split_once('\t')) {
        Some(Some((origin, value))) => (Some(origin.to_owned()), Some(value.to_owned())),
        Some(None) => (None, autocrlf),
        None => (None, None),
    };
    let eol = config_get(sys, cwd, &["--get", "core.eol"])?;
    Ok(GitSettings {
        autocrlf,
        eol,
        origin,
    })
}

/// Runs `git -C <cwd> config <args>`; exit 1 (key not set) is `Ok(None)`.
fn config_get(sys: &System, cwd: &Path, args: &[&str]) -> Result<Option<String>, ProbeError> {
    let cwd = cwd.to_string_lossy();
    let full: Vec<&str> = ["-C", &cwd, "config"]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    let out = sys.runner.run("git", &full, GIT_TIMEOUT)?;
    match out.status {
        Some(0) => Ok(Some(out.stdout.trim().to_owned())),
        Some(1) => Ok(None),
        status => Err(ProbeError::CommandFailed {
            program: "git".into(),
            status,
            stderr: out.stderr.trim().to_owned(),
        }),
    }
}

/// Describes `cwd`: its git root (if inside a work tree) and whether it is on a Windows drive.
pub fn work_location(sys: &System, cwd: &Path) -> WorkLocation {
    let cwd_arg = cwd.to_string_lossy();
    let git_root = run_ok(
        sys,
        "git",
        &["-C", &cwd_arg, "rev-parse", "--show-toplevel"],
        GIT_TIMEOUT,
    )
    .ok()
    .filter(|root| !root.is_empty())
    .map(PathBuf::from);

    WorkLocation {
        cwd: cwd.to_path_buf(),
        git_root,
        on_windows_mount: is_windows_drive_mount(cwd),
    }
}

/// `/mnt/<letter>` or below. Assumes the default automount root (`/mnt`).
fn is_windows_drive_mount(path: &Path) -> bool {
    let mut parts = path.components().skip(1); // skip `/`
    let under_mnt = parts.next().is_some_and(|c| c.as_os_str() == "mnt");
    let drive = parts.next().and_then(|c| c.as_os_str().to_str());
    under_mnt && drive.is_some_and(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::CommandOutput;
    use crate::testing::{FakeFs, FakeRunner, fake_system};

    const REPO: &str = "/home/user/proj";
    const AUTOCRLF: &str = "git -C /home/user/proj config --show-origin --get core.autocrlf";
    const EOL: &str = "git -C /home/user/proj config --get core.eol";

    fn exit(code: i32, stderr: &str) -> CommandOutput {
        CommandOutput::from_bytes(Some(code), b"", stderr.as_bytes())
    }

    fn sys(runner: FakeRunner) -> System {
        fake_system(FakeFs::new(), runner)
    }

    #[test]
    fn reads_autocrlf_with_origin_and_eol() {
        let runner = FakeRunner::new()
            .with_stdout(AUTOCRLF, "file:/home/user/.gitconfig\ttrue\n")
            .with_stdout(EOL, "lf\n");

        let probed = git_settings(&sys(runner), Path::new(REPO));

        assert_eq!(
            probed,
            Probed::Ok(GitSettings {
                autocrlf: Some("true".into()),
                eol: Some("lf".into()),
                origin: Some("file:/home/user/.gitconfig".into()),
            })
        );
    }

    #[test]
    fn unset_keys_are_none() {
        // `git config --get` exits 1 when the key is not set.
        let runner = FakeRunner::new()
            .with_output(AUTOCRLF, exit(1, ""))
            .with_output(EOL, exit(1, ""));

        let probed = git_settings(&sys(runner), Path::new(REPO));

        assert_eq!(
            probed,
            Probed::Ok(GitSettings {
                autocrlf: None,
                eol: None,
                origin: None,
            })
        );
    }

    #[test]
    fn missing_git_is_unavailable() {
        let probed = git_settings(&sys(FakeRunner::new()), Path::new(REPO));

        assert!(matches!(probed, Probed::Unavailable { .. }));
    }

    #[test]
    fn other_git_failures_are_unavailable_with_stderr() {
        let runner = FakeRunner::new()
            .with_output(AUTOCRLF, exit(3, "error: invalid config file"))
            .with_output(EOL, exit(1, ""));

        let Probed::Unavailable { reason } = git_settings(&sys(runner), Path::new(REPO)) else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("invalid config file"), "{reason}");
    }

    #[test]
    fn work_tree_root_is_found() {
        let runner = FakeRunner::new().with_stdout(
            "git -C /home/user/proj/src rev-parse --show-toplevel",
            "/home/user/proj\n",
        );

        let loc = work_location(&sys(runner), Path::new("/home/user/proj/src"));

        assert_eq!(
            loc,
            WorkLocation {
                cwd: "/home/user/proj/src".into(),
                git_root: Some("/home/user/proj".into()),
                on_windows_mount: false,
            }
        );
    }

    #[test]
    fn outside_a_work_tree_has_no_git_root() {
        let runner = FakeRunner::new().with_output(
            "git -C /tmp rev-parse --show-toplevel",
            exit(128, "fatal: not a git repository"),
        );

        let loc = work_location(&sys(runner), Path::new("/tmp"));

        assert_eq!(loc.git_root, None);
    }

    #[test]
    fn missing_git_means_no_git_root() {
        let loc = work_location(&sys(FakeRunner::new()), Path::new("/home/user"));

        assert_eq!(loc.git_root, None);
    }

    #[test]
    fn windows_drive_mounts_are_detected() {
        for (path, expected) in [
            ("/mnt/c/Users/user/proj", true),
            ("/mnt/d/work", true),
            ("/mnt/c", true),
            ("/home/user/proj", false),
            ("/mnt/wsl/shared", false),
            ("/mnt/wslg", false),
            ("/mnt", false),
        ] {
            let loc = work_location(&sys(FakeRunner::new()), Path::new(path));

            assert_eq!(loc.on_windows_mount, expected, "{path}");
        }
    }

    #[test]
    #[ignore = "runs the real git"]
    fn real_system_git() {
        let sys = System::real();
        let cwd = std::env::current_dir().unwrap();

        let settings = git_settings(&sys, &cwd);
        let loc = work_location(&sys, &cwd);

        eprintln!("{settings:?}\n{loc:?}");
        assert!(matches!(settings, Probed::Ok(_)));
        assert!(
            loc.git_root.is_some(),
            "tests run inside the wsl-doctor repo"
        );
        assert!(!loc.on_windows_mount);
    }
}
