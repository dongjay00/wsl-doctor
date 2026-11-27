use std::path::PathBuf;
use std::time::Duration;

use crate::error::{ProbeError, Probed};
use crate::sys::System;

const STEP_TIMEOUT: Duration = Duration::from_secs(2);

/// The Windows user profile directory as a WSL path, e.g. `/mnt/c/Users/<name>`.
///
/// Runs `cmd.exe /c echo %USERPROFILE%` and converts the result with `wslpath -u`.
pub fn windows_profile(sys: &System) -> Probed<PathBuf> {
    profile(sys).into()
}

fn profile(sys: &System) -> Result<PathBuf, ProbeError> {
    let win_path = run_ok(sys, "cmd.exe", &["/c", "echo %USERPROFILE%"], STEP_TIMEOUT)?;
    if win_path.is_empty() || win_path.contains('%') {
        return Err(ProbeError::UnexpectedOutput {
            what: "%USERPROFILE%",
            output: win_path,
        });
    }
    to_wsl_path(sys, &win_path)
}

/// Converts a Windows path (`C:\...`) to a WSL path with `wslpath -u`.
pub(crate) fn to_wsl_path(sys: &System, win_path: &str) -> Result<PathBuf, ProbeError> {
    run_ok(sys, "wslpath", &["-u", win_path], STEP_TIMEOUT).map(PathBuf::from)
}

/// Runs a command that must exit 0 and returns its trimmed stdout.
pub(crate) fn run_ok(
    sys: &System,
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, ProbeError> {
    let out = sys.runner.run(program, args, timeout)?;
    if !out.success() {
        return Err(ProbeError::CommandFailed {
            program: program.to_owned(),
            status: out.status,
            stderr: out.stderr.trim().to_owned(),
        });
    }
    Ok(out.stdout.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::CommandOutput;
    use crate::testing::{FakeFs, FakeRunner, fake_system};

    const ECHO: &str = "cmd.exe /c echo %USERPROFILE%";
    const WSLPATH: &str = r"wslpath -u C:\Users\user";

    #[test]
    fn converts_windows_profile_to_wsl_path() {
        // cmd.exe prints CRLF line endings.
        let runner = FakeRunner::new()
            .with_stdout(ECHO, "C:\\Users\\user\r\n")
            .with_stdout(WSLPATH, "/mnt/c/Users/user\n");

        let probed = windows_profile(&fake_system(FakeFs::new(), runner));

        assert_eq!(probed, Probed::Ok(PathBuf::from("/mnt/c/Users/user")));
    }

    #[test]
    fn timeout_makes_profile_unavailable_with_reason() {
        let runner = FakeRunner::new().with_timeout(ECHO);

        let Probed::Unavailable { reason } = windows_profile(&fake_system(FakeFs::new(), runner))
        else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("timeout"), "{reason}");
    }

    #[test]
    fn unexpanded_variable_is_unavailable() {
        // cmd.exe echoes the literal text when the variable is not set.
        let runner = FakeRunner::new().with_stdout(ECHO, "%USERPROFILE%\r\n");

        let probed = windows_profile(&fake_system(FakeFs::new(), runner.clone()));

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert_eq!(runner.calls(), vec![ECHO], "wslpath must not run");
    }

    #[test]
    fn failing_wslpath_is_unavailable() {
        let runner = FakeRunner::new()
            .with_stdout(ECHO, "C:\\Users\\user\r\n")
            .with_output(
                WSLPATH,
                CommandOutput::from_bytes(Some(1), b"", b"wslpath: bad path"),
            );

        let Probed::Unavailable { reason } = windows_profile(&fake_system(FakeFs::new(), runner))
        else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("bad path"), "{reason}");
    }

    #[test]
    #[ignore = "calls the real cmd.exe and wslpath"]
    fn real_system_windows_profile() {
        let probed = windows_profile(&System::real());

        let Probed::Ok(path) = probed else {
            panic!("expected Ok, got {probed:?}");
        };
        assert!(path.starts_with("/mnt/"), "{}", path.display());
        assert!(path.is_dir());
    }
}
