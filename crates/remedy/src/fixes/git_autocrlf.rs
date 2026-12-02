//! `git-autocrlf`: set `core.autocrlf` to `input` in the scope that holds `true`.

use std::time::Duration;

use probe::{StaticSnapshot, System};

use crate::plan::{GitScope, Plan, Refusal, Step};

const KEY: &str = "core.autocrlf";
const GIT_TIMEOUT: Duration = Duration::from_secs(2);

/// Plans the fix for an `autocrlf-true` finding: asks git which scope and file
/// hold the value (read-only), and plans to set it to `input` there. Refuses
/// when that file is not the one `git config --<scope>` writes.
pub(crate) fn plan(snapshot: &StaticSnapshot, sys: &System) -> Result<Plan, Refusal> {
    let loc = &snapshot.work_location;
    let cwd = loc.cwd.to_string_lossy();
    // `<scope>\0<origin>\0<value>`, NUL-separated (`-z`)
    // Unset since the snapshot: nothing to do now.
    let found = query(sys, &cwd, false)?.ok_or(Refusal::NothingToFix)?;
    let mut parts = found.splitn(3, '\0');
    let (scope, origin, value) = (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
    );
    if !value.eq_ignore_ascii_case("true") {
        // Changed since the snapshot; nothing to do now.
        return Err(Refusal::NothingToFix);
    }
    let file = origin.strip_prefix("file:").unwrap_or(origin);
    let (git_scope, repo) = match scope {
        "system" => (GitScope::System, None),
        "global" => (GitScope::Global, None),
        "local" => (
            GitScope::Local,
            Some(loc.git_root.clone().unwrap_or_else(|| loc.cwd.clone())),
        ),
        other => {
            return Err(Refusal::NotSupported(format!(
                "`{KEY}` is set in the `{other}` scope, which wsl-doctor does not change"
            )));
        }
    };
    // Without includes, the same answer means the value is set directly in a
    // file of that scope, not pulled in through an [include].
    if query(sys, &cwd, true)?.as_deref() != Some(found.as_str()) {
        return Err(Refusal::NotSupported(format!(
            "`{KEY}` is set in {file} through an [include]; change it there yourself (wsl-doctor changes only the file `git config --{scope}` writes)"
        )));
    }
    match git_scope {
        GitScope::Global => check_global_file(sys, file)?,
        GitScope::System => check_system_file(sys, file)?,
        GitScope::Local => {}
    }
    check_single_value(sys, &cwd, git_scope, file)?;
    Ok(Plan {
        check_id: "git-autocrlf",
        needs_sudo: git_scope == GitScope::System,
        steps: vec![Step::SetGitConfig {
            scope: git_scope,
            repo,
            key: KEY.to_owned(),
            from: Some(value.to_owned()),
            to: "input".to_owned(),
        }],
        needs_wsl_restart: false,
        undoable: true,
    })
}

/// `git -C <cwd> config --show-scope --show-origin -z [--no-includes] --get`;
/// `None` when the key is not set. With `-z` the origin path is printed as is;
/// otherwise git quotes paths with non-ASCII bytes or `"`.
fn query(sys: &System, cwd: &str, no_includes: bool) -> Result<Option<String>, Refusal> {
    let mut args = vec!["-C", cwd, "config", "--show-scope", "--show-origin", "-z"];
    if no_includes {
        args.push("--no-includes");
    }
    args.extend(["--get", KEY]);
    let out = sys
        .runner
        .run("git", &args, GIT_TIMEOUT)
        .map_err(|err| Refusal::Unknown(err.to_string()))?;
    match out.status {
        Some(0) => Ok(Some(out.stdout.trim_end_matches('\0').to_owned())),
        Some(1) => Ok(None),
        status => Err(Refusal::Unknown(format!(
            "`git config --show-scope` exited with {status:?}: {}",
            out.stderr.trim()
        ))),
    }
}

/// `git config <key> <value>` refuses to overwrite a key set more than once in
/// the file, so such a fix would fail only after the preview and `y`. A local
/// value is counted with `--local`: git prints its origin as `.git/config`
/// relative to the work tree root, which is wrong from a subfolder. The value
/// was just found, so a file that now holds none is unknown, not fine.
fn check_single_value(sys: &System, cwd: &str, scope: GitScope, file: &str) -> Result<(), Refusal> {
    let mut args = vec!["-C", cwd, "config"];
    match scope {
        GitScope::Local => args.push("--local"),
        _ => args.extend(["--file", file]),
    }
    args.extend(["-z", "--get-all", KEY]);
    let out = sys
        .runner
        .run("git", &args, GIT_TIMEOUT)
        .map_err(|err| Refusal::Unknown(err.to_string()))?;
    let count = match out.status {
        Some(0) => out.stdout.matches('\0').count(),
        status => {
            return Err(Refusal::Unknown(format!(
                "`git config --get-all` exited with {status:?}: {}",
                out.stderr.trim()
            )));
        }
    };
    if count > 1 {
        return Err(Refusal::NotSupported(format!(
            "`{KEY}` is set more than once ({count} times) in {file}; keep one line there yourself, then run the fix again"
        )));
    }
    Ok(())
}

/// `git config --global` writes `~/.gitconfig` when it exists (otherwise the
/// XDG file), unless `GIT_CONFIG_GLOBAL` names the only global file.
fn check_global_file(sys: &System, file: &str) -> Result<(), Refusal> {
    if sys.env.var("GIT_CONFIG_GLOBAL").is_some() {
        return Ok(());
    }
    let Some(home) = sys.env.var("HOME") else {
        return Err(Refusal::NotSupported(
            "HOME is not set, so the global git config file is unknown".into(),
        ));
    };
    let gitconfig = std::path::Path::new(&home).join(".gitconfig");
    if sys.fs.exists(&gitconfig) && std::path::Path::new(file) != gitconfig {
        return Err(Refusal::NotSupported(format!(
            "`{KEY}` is set in {file}, but `git config --global` writes {}; change it in {file} yourself",
            gitconfig.display()
        )));
    }
    Ok(())
}

/// The file `sudo git config --system` writes: `sudo` drops the variables that
/// move or switch off the system file, so it is always this one.
pub(crate) const SYSTEM_FILE: &str = "/etc/gitconfig";

/// The variables that move or switch off the system file for the user's git
/// but not for `sudo git`.
pub(crate) const SYSTEM_ENV: [&str; 2] = ["GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM"];

/// A system value is fixed only where `sudo git config --system` writes it.
fn check_system_file(sys: &System, file: &str) -> Result<(), Refusal> {
    for var in SYSTEM_ENV {
        if sys.env.var(var).is_some() {
            return Err(Refusal::NotSupported(format!(
                "{var} is set, but `sudo` drops it and `sudo git config --system` writes {SYSTEM_FILE}; change `{KEY}` in {file} yourself"
            )));
        }
    }
    if std::path::Path::new(file) != std::path::Path::new(SYSTEM_FILE) {
        return Err(Refusal::NotSupported(format!(
            "`{KEY}` is set in {file}, but `sudo git config --system` writes {SYSTEM_FILE}; change it in {file} yourself"
        )));
    }
    Ok(())
}
