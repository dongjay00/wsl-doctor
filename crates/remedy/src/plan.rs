use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use doctor::{Finding, Severity};
use probe::{StaticSnapshot, System};

use crate::fixes;

/// What a fix would change. Building a plan never changes anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub check_id: &'static str,
    pub steps: Vec<Step>,
    pub needs_sudo: bool,
    /// `.wslconfig` changes take effect only after `wsl --shutdown` (run by the user).
    pub needs_wsl_restart: bool,
    pub undoable: bool,
}

/// One change. Each step carries the state it expects to find, so apply and
/// undo can refuse when something changed in between. Stored in the journal,
/// where it doubles as the backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    SetGitConfig {
        scope: GitScope,
        /// The repository, for `Local` scope.
        repo: Option<PathBuf>,
        key: String,
        from: Option<String>,
        to: String,
    },
    /// `before: None` means the file does not exist yet.
    EditFile {
        path: PathBuf,
        before: Option<String>,
        after: String,
    },
    DropCaches,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitScope {
    System,
    Global,
    Local,
}

/// Why no plan was made. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The check finds nothing this fix would change.
    NothingToFix,
    /// The check could not decide; the reason comes from probe.
    Unknown(String),
    /// The fix needs a value the user did not give (e.g. `--memory`).
    NeedsValue(&'static str),
    /// There is no fix for this check (or no such check), or this case is out of scope.
    NotSupported(String),
    InvalidValue(String),
}

/// User choices for a fix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixOptions {
    /// `--memory`, for `wslconfig-memory`.
    pub memory: Option<String>,
}

/// Plans the fix for `check_id`. Re-runs the check on `snapshot`; may read more
/// from `sys` (e.g. which git config scope holds a value), never writes.
pub fn plan(
    check_id: &str,
    snapshot: &StaticSnapshot,
    sys: &System,
    options: &FixOptions,
) -> Result<Plan, Refusal> {
    if !FIXABLE.contains(&check_id) {
        return Err(Refusal::NotSupported(format!(
            "there is no fix for `{check_id}`"
        )));
    }
    // Bad arguments are refused before anything else, even when there is nothing to fix.
    if let Some(memory) = &options.memory {
        if check_id != "wslconfig-memory" {
            return Err(Refusal::InvalidValue(format!(
                "--memory applies only to wslconfig-memory, not `{check_id}`"
            )));
        }
        fixes::wslconfig_memory::parse_memory(memory)?;
    }
    let Some(finding) = finding(check_id, snapshot) else {
        return Err(Refusal::NotSupported(format!(
            "no check named `{check_id}`"
        )));
    };
    if finding.severity == Severity::Unknown {
        // Without a judgment there is nothing safe to change.
        return Err(Refusal::Unknown(finding.unknown_reason.unwrap_or_default()));
    }
    match (check_id, finding.outcome) {
        ("git-autocrlf", "autocrlf-true") => fixes::git_autocrlf::plan(snapshot, sys),
        ("wslconfig-memory", outcome @ ("reclaim-disabled" | "no-memory-limit")) => {
            fixes::wslconfig_memory::plan(outcome, snapshot, sys, options)
        }
        ("page-cache", "large-cache") => Err(Refusal::NotSupported(format!(
            "the `{check_id}` fix is not implemented yet"
        ))),
        _ => Err(Refusal::NothingToFix),
    }
}

/// Checks that have a fix in V1.
const FIXABLE: [&str; 3] = ["git-autocrlf", "page-cache", "wslconfig-memory"];

/// Runs the doctor check `check_id` on `snapshot`.
pub(crate) fn finding(check_id: &str, snapshot: &StaticSnapshot) -> Option<Finding> {
    doctor::all_checks()
        .into_iter()
        .find(|c| c.id() == check_id)
        .map(|c| c.run(snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use probe::testing::{FakeFs, FakeRunner, fake_system};
    use probe::{
        CommandOutput, DiskUsage, GitSettings, MemInfo, Probed, VhdxInfo, WorkLocation, WslConfig,
        WslEnv,
    };

    const GIB: u64 = 1 << 30;
    const REPO: &str = "/home/user/proj";

    fn snapshot(autocrlf: Option<&str>) -> StaticSnapshot {
        StaticSnapshot {
            env: WslEnv {
                is_wsl2: true,
                interop_enabled: true,
                distro_name: Some("Ubuntu-24.04".into()),
                kernel_release: "6.18.33.2-microsoft-standard-WSL2".into(),
            },
            memory: Probed::Ok(MemInfo {
                total: 12 * GIB,
                available: 8 * GIB,
                free: 6 * GIB,
                cached: GIB,
                buffers: 0,
                swap_total: 0,
                swap_free: 0,
                sreclaimable: 0,
            }),
            root_disk: Probed::Ok(DiskUsage {
                total: 1000 * GIB,
                used: 100 * GIB,
                available: 850 * GIB,
            }),
            windows_profile: Probed::Ok("/mnt/c/Users/user".into()),
            wslconfig: Probed::Ok(Some(WslConfig::parse("[wsl2]\nmemory=8GB\n"))),
            vhdx: Probed::Ok(VhdxInfo {
                path: "/mnt/c/x/ext4.vhdx".into(),
                file_size: 110 * GIB,
            }),
            git: Probed::Ok(GitSettings {
                autocrlf: autocrlf.map(Into::into),
                eol: None,
                origin: autocrlf.map(|_| "file:/home/user/.gitconfig".into()),
            }),
            work_location: WorkLocation {
                cwd: REPO.into(),
                git_root: Some(REPO.into()),
                on_windows_mount: false,
            },
        }
    }

    const SCOPE_QUERY: &str = "git -C /home/user/proj config --show-scope --get core.autocrlf";

    fn runner_with_scope(scope_line: &str) -> FakeRunner {
        FakeRunner::new().with_stdout(SCOPE_QUERY, scope_line)
    }

    fn plan_for(id: &str, snap: &StaticSnapshot, runner: FakeRunner) -> Result<Plan, Refusal> {
        plan(
            id,
            snap,
            &fake_system(FakeFs::new(), runner),
            &FixOptions::default(),
        )
    }

    #[test]
    fn global_autocrlf_true_plans_setting_input_globally() {
        let p = plan_for(
            "git-autocrlf",
            &snapshot(Some("true")),
            runner_with_scope("global\ttrue\n"),
        )
        .unwrap();

        assert_eq!(
            p,
            Plan {
                check_id: "git-autocrlf",
                steps: vec![Step::SetGitConfig {
                    scope: GitScope::Global,
                    repo: None,
                    key: "core.autocrlf".into(),
                    from: Some("true".into()),
                    to: "input".into(),
                }],
                needs_sudo: false,
                needs_wsl_restart: false,
                undoable: true,
            }
        );
    }

    #[test]
    fn system_scope_needs_sudo() {
        let p = plan_for(
            "git-autocrlf",
            &snapshot(Some("true")),
            runner_with_scope("system\ttrue\n"),
        )
        .unwrap();

        assert!(p.needs_sudo);
        assert!(matches!(
            p.steps[0],
            Step::SetGitConfig {
                scope: GitScope::System,
                repo: None,
                ..
            }
        ));
    }

    #[test]
    fn local_scope_targets_the_repository() {
        let p = plan_for(
            "git-autocrlf",
            &snapshot(Some("TRUE")),
            runner_with_scope("local\tTRUE\n"),
        )
        .unwrap();

        assert!(!p.needs_sudo);
        let Step::SetGitConfig {
            scope, repo, from, ..
        } = &p.steps[0]
        else {
            panic!("expected SetGitConfig");
        };
        assert_eq!(*scope, GitScope::Local);
        assert_eq!(repo.as_deref(), Some(std::path::Path::new(REPO)));
        assert_eq!(
            from.as_deref(),
            Some("TRUE"),
            "the value as written, for the undo check"
        );
    }

    #[test]
    fn worktree_or_command_scope_is_not_supported() {
        for scope in ["worktree\ttrue\n", "command\ttrue\n"] {
            let r = plan_for(
                "git-autocrlf",
                &snapshot(Some("true")),
                runner_with_scope(scope),
            );

            assert!(
                matches!(r, Err(Refusal::NotSupported(_))),
                "{scope:?}: {r:?}"
            );
        }
    }

    #[test]
    fn a_failing_scope_query_is_unknown_and_nothing_else_runs() {
        let runner = FakeRunner::new().with_output(
            SCOPE_QUERY,
            CommandOutput::from_bytes(Some(129), b"", b"error: unknown option `show-scope'"),
        );

        let r = plan_for("git-autocrlf", &snapshot(Some("true")), runner.clone());

        assert!(
            matches!(&r, Err(Refusal::Unknown(reason)) if reason.contains("show-scope")),
            "{r:?}"
        );
        assert_eq!(runner.calls(), vec![SCOPE_QUERY]);
    }

    #[test]
    fn planning_runs_only_the_read_only_scope_query() {
        let runner = runner_with_scope("global\ttrue\n");

        plan_for("git-autocrlf", &snapshot(Some("true")), runner.clone()).unwrap();

        assert_eq!(runner.calls(), vec![SCOPE_QUERY]);
    }

    #[test]
    fn ok_finding_means_nothing_to_fix_and_no_command_runs() {
        let runner = FakeRunner::new();

        let r = plan_for("git-autocrlf", &snapshot(Some("input")), runner.clone());

        assert_eq!(r, Err(Refusal::NothingToFix));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn unknown_finding_is_refused_with_its_reason() {
        let snap = StaticSnapshot {
            git: Probed::Unavailable {
                reason: "`git` timeout after 2s".into(),
            },
            ..snapshot(None)
        };

        let r = plan_for("git-autocrlf", &snap, FakeRunner::new());

        assert_eq!(r, Err(Refusal::Unknown("`git` timeout after 2s".into())));
    }

    #[test]
    fn a_bad_memory_value_is_refused_even_when_there_is_nothing_to_fix() {
        let options = FixOptions {
            memory: Some("lots".into()),
        };

        let r = plan(
            "wslconfig-memory",
            &snapshot(None),
            &fake_system(FakeFs::new(), FakeRunner::new()),
            &options,
        );

        assert!(matches!(r, Err(Refusal::InvalidValue(_))), "{r:?}");
    }

    #[test]
    fn memory_is_refused_for_other_checks() {
        let options = FixOptions {
            memory: Some("8GB".into()),
        };

        let r = plan(
            "git-autocrlf",
            &snapshot(Some("true")),
            &fake_system(FakeFs::new(), runner_with_scope("global\ttrue\n")),
            &options,
        );

        assert!(matches!(r, Err(Refusal::InvalidValue(_))), "{r:?}");
    }

    #[test]
    fn checks_without_a_fix_and_unknown_ids_are_not_supported() {
        for id in ["vhdx-bloat", "mnt-c-repo", "no-such-check"] {
            let r = plan_for(id, &snapshot(None), FakeRunner::new());

            assert!(matches!(r, Err(Refusal::NotSupported(_))), "{id}: {r:?}");
        }
    }
}
