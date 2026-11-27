//! `git-autocrlf`: set `core.autocrlf` to `input` in the scope that holds `true`.

use std::time::Duration;

use probe::{StaticSnapshot, System};

use crate::plan::{GitScope, Plan, Refusal, Step};

const KEY: &str = "core.autocrlf";
const GIT_TIMEOUT: Duration = Duration::from_secs(2);

/// Plans the fix for an `autocrlf-true` finding: asks git which scope holds the
/// value (read-only), and plans to set it to `input` there.
pub(crate) fn plan(snapshot: &StaticSnapshot, sys: &System) -> Result<Plan, Refusal> {
    let loc = &snapshot.work_location;
    let cwd = loc.cwd.to_string_lossy();
    let out = sys
        .runner
        .run(
            "git",
            &["-C", &cwd, "config", "--show-scope", "--get", KEY],
            GIT_TIMEOUT,
        )
        .map_err(|err| Refusal::Unknown(err.to_string()))?;
    if !out.success() {
        return Err(Refusal::Unknown(format!(
            "`git config --show-scope` exited with {:?}: {}",
            out.status,
            out.stderr.trim()
        )));
    }
    // `<scope>\t<value>`
    let line = out.stdout.trim_end_matches(['\r', '\n']);
    let (scope, value) = line.split_once('\t').unwrap_or((line, ""));
    if !value.eq_ignore_ascii_case("true") {
        // Changed since the snapshot; nothing to do now.
        return Err(Refusal::NothingToFix);
    }
    let (scope, repo) = match scope {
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
    Ok(Plan {
        check_id: "git-autocrlf",
        needs_sudo: scope == GitScope::System,
        steps: vec![Step::SetGitConfig {
            scope,
            repo,
            key: KEY.to_owned(),
            from: Some(value.to_owned()),
            to: "input".to_owned(),
        }],
        needs_wsl_restart: false,
        undoable: true,
    })
}
