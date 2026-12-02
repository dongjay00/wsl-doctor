use std::path::PathBuf;
use std::time::Duration;

use crate::error::{ProbeError, Probed};
use crate::sys::{InteropCall, System};

const STEP_TIMEOUT: Duration = Duration::from_secs(2);

/// The Windows user profile directory as a WSL path, e.g. `/mnt/c/Users/<name>`.
///
/// Runs `cmd.exe /d /v:on /c echo !USERPROFILE!`, converts the result with
/// `wslpath -u`, and checks that the directory exists.
///
/// Delayed expansion (`!VAR!`) keeps cmd metacharacters such as `&` in the value
/// from being run as commands, and prints a `!` inside the value verbatim. Output
/// that is garbled (U+FFFD from a non-UTF-8 console code page), multi-line, or the
/// literal `!USERPROFILE!` (variable unset) is rejected, as is a converted path
/// that does not exist — `wslpath` converts any string without checking it.
pub fn windows_profile(sys: &System) -> Probed<PathBuf> {
    profile(sys).into()
}

/// `%USERPROFILE%` through cmd.exe: program, then arguments. `/d` skips the
/// AutoRun commands in the registry, which could print anything first.
pub(crate) const PROFILE_QUERY: [&str; 5] = ["cmd.exe", "/d", "/v:on", "/c", "echo !USERPROFILE!"];

fn profile(sys: &System) -> Result<PathBuf, ProbeError> {
    let [program, args @ ..] = PROFILE_QUERY;
    let win_path = run_ok(sys, program, &args, STEP_TIMEOUT)?;
    let looks_wrong = win_path.is_empty()
        || win_path == "!USERPROFILE!"
        || win_path.contains('\u{FFFD}')
        || win_path.contains(['\r', '\n']);
    if looks_wrong {
        return Err(ProbeError::UnexpectedOutput {
            what: "%USERPROFILE%",
            output: win_path,
        });
    }
    let path = to_wsl_path(sys, &win_path)?;
    if !sys.fs.exists(&path) {
        return Err(ProbeError::UnexpectedOutput {
            what: "Windows profile directory (missing)",
            output: path.display().to_string(),
        });
    }
    Ok(path)
}

/// Converts a Windows path (`C:\...`) to a WSL path with `wslpath -u`. Only
/// a drive (`X:\`) or UNC (`\\`) path is passed on: anything else, such as
/// a value starting with `-`, could be read by `wslpath` as an option.
pub(crate) fn to_wsl_path(sys: &System, win_path: &str) -> Result<PathBuf, ProbeError> {
    let drive =
        matches!(win_path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic());
    if !drive && !win_path.starts_with(r"\\") {
        return Err(ProbeError::UnexpectedOutput {
            what: "Windows path (expected X:\\ or \\\\)",
            output: win_path.to_owned(),
        });
    }
    run_ok(sys, "wslpath", &["-u", win_path], STEP_TIMEOUT).map(PathBuf::from)
}

/// Runs a command that must exit 0 and returns its trimmed stdout.
pub(crate) fn run_ok(
    sys: &System,
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, ProbeError> {
    let out = if program.ends_with(".exe") {
        // A call into Windows: time it for the interop record.
        let started = (sys.clock)();
        let result = sys.runner.run(program, args, timeout);
        let elapsed = (sys.clock)().saturating_sub(started);
        // A program that could not start (e.g. not on PATH) gave no answer.
        if !matches!(result, Err(ProbeError::Spawn { .. })) {
            sys.interop_log.record(InteropCall {
                program: program.to_owned(),
                elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                timed_out: matches!(result, Err(ProbeError::Timeout { .. })),
            });
        }
        result?
    } else {
        sys.runner.run(program, args, timeout)?
    };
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

    const ECHO: &str = "cmd.exe /d /v:on /c echo !USERPROFILE!";
    const WSLPATH: &str = r"wslpath -u C:\Users\user";
    const PROFILE: &str = "/mnt/c/Users/user";

    #[test]
    fn converts_windows_profile_to_wsl_path() {
        // cmd.exe prints CRLF line endings.
        let runner = FakeRunner::new()
            .with_stdout(ECHO, "C:\\Users\\user\r\n")
            .with_stdout(WSLPATH, "/mnt/c/Users/user\n");
        let fs = FakeFs::new().with_dir(PROFILE);

        let probed = windows_profile(&fake_system(fs, runner));

        assert_eq!(probed, Probed::Ok(PathBuf::from(PROFILE)));
    }

    #[test]
    fn cmd_metacharacters_in_the_value_are_passed_on_as_data() {
        // With delayed expansion cmd.exe prints the value verbatim; it must reach
        // wslpath as one argument.
        let value = r"C:\Users\Tom&Jerry";
        let runner = FakeRunner::new()
            .with_stdout(ECHO, &format!("{value}\r\n"))
            .with_stdout(&format!("wslpath -u {value}"), "/mnt/c/Users/Tom&Jerry");
        let fs = FakeFs::new().with_dir("/mnt/c/Users/Tom&Jerry");

        let probed = windows_profile(&fake_system(fs, runner));

        assert_eq!(probed, Probed::Ok(PathBuf::from("/mnt/c/Users/Tom&Jerry")));
    }

    /// `wslpath` would read a value starting with `-` as an option; only a
    /// drive (`X:\`) or UNC (`\\`) path is converted.
    #[test]
    fn only_a_drive_or_unc_path_is_given_to_wslpath() {
        for value in [
            "-a",
            "-u",
            "/etc",
            "Users\\user",
            "\\Users\\user",
            "\\x",
            "C:",
            "C:/Users",
            "1:\\x",
            "",
        ] {
            let runner = FakeRunner::new();

            let err = to_wsl_path(&fake_system(FakeFs::new(), runner.clone()), value).unwrap_err();

            assert!(
                matches!(err, ProbeError::UnexpectedOutput { .. }),
                "{value:?}: {err}"
            );
            assert!(runner.calls().is_empty(), "{value:?}: {:?}", runner.calls());
        }
        for value in [r"C:\Users\user", r"d:\x", r"\\wsl$\x"] {
            let runner = FakeRunner::new().with_stdout(&format!("wslpath -u {value}"), "/x\n");

            assert_eq!(
                to_wsl_path(&fake_system(FakeFs::new(), runner), value).unwrap(),
                PathBuf::from("/x"),
                "{value}"
            );
        }
    }

    #[test]
    fn garbled_encoding_is_unavailable_without_converting() {
        // A non-UTF-8 console code page (e.g. CP949) yields U+FFFD after lossy decoding.
        let runner = FakeRunner::new().with_stdout(ECHO, "C:\\Users\\\u{FFFD}\u{FFFD}\r\n");

        let probed = windows_profile(&fake_system(FakeFs::new(), runner.clone()));

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert_eq!(runner.calls(), vec![ECHO], "wslpath must not run");
    }

    #[test]
    fn multi_line_output_is_unavailable() {
        let runner = FakeRunner::new().with_stdout(ECHO, "C:\\Users\\user\r\nINJECTED\r\n");

        let probed = windows_profile(&fake_system(FakeFs::new(), runner.clone()));

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert_eq!(runner.calls(), vec![ECHO], "wslpath must not run");
    }

    #[test]
    fn converted_path_that_does_not_exist_is_unavailable() {
        // wslpath converts any string without checking the path exists.
        let runner = FakeRunner::new()
            .with_stdout(ECHO, "C:\\Users\\user\r\n")
            .with_stdout(WSLPATH, "/mnt/c/Users/user\n");

        let Probed::Unavailable { reason } = windows_profile(&fake_system(FakeFs::new(), runner))
        else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains(PROFILE), "{reason}");
        assert!(reason.contains("unexpected output"), "{reason}");
        assert!(reason.contains("missing"), "{reason}");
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
    fn exclamation_marks_inside_a_real_path_are_accepted() {
        // Delayed expansion prints a `!` that is part of the value verbatim, and
        // `!` is legal in Windows user names.
        let runner = FakeRunner::new()
            .with_stdout(ECHO, "C:\\Users\\Hey!\r\n")
            .with_stdout(r"wslpath -u C:\Users\Hey!", "/mnt/c/Users/Hey!\n");
        let fs = FakeFs::new().with_dir("/mnt/c/Users/Hey!");

        let probed = windows_profile(&fake_system(fs, runner));

        assert_eq!(probed, Probed::Ok(PathBuf::from("/mnt/c/Users/Hey!")));
    }

    #[test]
    fn unexpanded_variable_is_unavailable() {
        // cmd.exe echoes the literal text when the variable is not set.
        let runner = FakeRunner::new().with_stdout(ECHO, "!USERPROFILE!\r\n");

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
