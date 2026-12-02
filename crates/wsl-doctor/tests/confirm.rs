//! The `[y/N]` of `fix` in a real pseudo-terminal. Everything a fix could
//! touch is temporary: git reads `GIT_CONFIG_GLOBAL`, the journal goes to a
//! temporary `XDG_STATE_HOME`.

// Test-only crate: helpers outside #[test] functions may unwrap too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::in_pty;

const BIN: &str = env!("CARGO_BIN_EXE_wsl-doctor");

/// A temporary global git config with `core.autocrlf = true`, so
/// `fix git-autocrlf` has something to fix; plus a state directory.
struct Setup {
    dir: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
        Self { dir }
    }

    /// `env … wsl-doctor fix git-autocrlf`, run from the temporary directory.
    fn fix(&self) -> String {
        let d = self.dir.path().display();
        format!(
            "cd '{d}' && env GIT_CONFIG_GLOBAL='{d}/gitconfig' XDG_STATE_HOME='{d}/state' '{BIN}' fix git-autocrlf"
        )
    }

    fn gitconfig(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("gitconfig")).unwrap()
    }
}

/// A `y` typed before the preview (here: while `sleep` runs, so it waits in
/// the terminal's input queue) is dropped; the answer typed after the
/// question is the one that counts.
#[test]
#[ignore = "runs the binary in a pseudo-terminal"]
fn a_yes_typed_before_the_question_is_dropped() {
    let setup = Setup::new();

    // y once `sleep` has started, n once the question shows.
    let (code, log) = in_pty(
        &format!("echo typing-now; sleep 2; {}", setup.fix()),
        &[("typing-now", b"y\r"), ("Apply? [y/N]", b"n\r")],
    );

    let text = String::from_utf8_lossy(&log);
    assert!(text.contains("Apply? [y/N]"), "{text}");
    assert_eq!(code, Some(1), "declined, not applied: {text}");
    assert!(setup.gitconfig().contains("autocrlf = true"), "unchanged");
}

/// From a subfolder of a repository whose `.git/config` sets core.autocrlf
/// twice, the fix is refused before the preview (git would refuse to
/// overwrite it after the `y`). Real git, temporary config, `--dry-run`.
#[test]
#[ignore = "runs the binary and git in a temporary repository"]
fn a_duplicate_local_value_is_refused_from_a_subfolder() {
    let setup = Setup::new();
    let d = setup.dir.path();
    std::fs::write(d.join("gitconfig"), "").unwrap();
    let repo = d.join("repo");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", d.join("gitconfig"))
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    };
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    git(&["init", "-q"]);
    git(&["config", "--local", "core.autocrlf", "true"]);
    git(&["config", "--local", "--add", "core.autocrlf", "true"]);

    let out = std::process::Command::new(BIN)
        .args(["fix", "git-autocrlf", "--dry-run"])
        .current_dir(repo.join("sub"))
        .env("GIT_CONFIG_GLOBAL", d.join("gitconfig"))
        .env("XDG_STATE_HOME", d.join("state"))
        .output()
        .unwrap();

    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(2), "{text}");
    assert!(text.contains("more than once"), "{text}");
}

/// The user must see the preview: with stdout going to a file, nothing is
/// asked and nothing changes.
#[test]
#[ignore = "runs the binary in a pseudo-terminal"]
fn without_a_terminal_on_stdout_nothing_is_asked() {
    let setup = Setup::new();
    let out = setup.dir.path().join("out");

    let (code, _) = in_pty(
        &format!("{} > '{}' 2>&1", setup.fix(), out.display()),
        &[("", b"y\r")],
    );

    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(code, Some(2), "{text}");
    assert!(text.contains("needs a terminal"), "{text}");
    assert!(!text.contains("Apply?"), "{text}");
    assert!(setup.gitconfig().contains("autocrlf = true"), "unchanged");
}
