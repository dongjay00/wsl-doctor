//! Applying a plan: check the current state, record `pending`, change, record the outcome.

use std::path::Path;
use std::time::Duration;

use probe::System;

use crate::error::RemedyError;
use crate::exec::Executor;
use crate::fixes::git_autocrlf::{SYSTEM_ENV, SYSTEM_FILE};
use crate::journal::{Event, EventKind, Journal, now};
use crate::plan::{GitScope, Plan, Step};

/// A fix that was applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub id: u64,
}

/// Applies `plan`. Order: refuse if a fix is pending → check every step's
/// current state → record `pending` (the backup) → change → record `applied`
/// (or `failed`). If anything fails before the change, nothing was changed.
pub fn apply(
    plan: &Plan,
    sys: &System,
    exec: &dyn Executor,
    journal: &Journal,
) -> Result<Applied, RemedyError> {
    if let Some(id) = journal.pending()? {
        return Err(RemedyError::Pending { id });
    }
    for step in &plan.steps {
        check_before(step, sys)?;
    }
    let id = journal.next_id()?;
    journal.append(&Event {
        id,
        event: EventKind::Pending,
        time: now(),
        check_id: Some(plan.check_id.to_owned()),
        undoable: Some(plan.undoable),
        steps: plan.steps.clone(),
    })?;
    let outcome = plan.steps.iter().try_for_each(|step| change(step, exec));
    let event = if outcome.is_ok() {
        EventKind::Applied
    } else {
        EventKind::Failed
    };
    let recorded = journal.append(&Event {
        id,
        event,
        time: now(),
        check_id: None,
        undoable: None,
        steps: Vec::new(),
    });
    // Report both facts when the record fails: what the change did, and that
    // the journal still says `pending` (the next run judges it again).
    match (outcome, recorded) {
        (Ok(()), Ok(())) => Ok(Applied { id }),
        (Err(err), Ok(())) => Err(err),
        (Ok(()), Err(not_recorded)) => Err(RemedyError::AppliedNotRecorded {
            id,
            reason: not_recorded.to_string(),
            journal: journal.path(),
        }),
        (Err(err), Err(not_recorded)) => Err(RemedyError::FailedNotRecorded {
            id,
            error: err.to_string(),
            reason: not_recorded.to_string(),
            journal: journal.path(),
        }),
    }
}

/// Refuses if the current state is not what the step expects to change.
pub(crate) fn check_before(step: &Step, sys: &System) -> Result<(), RemedyError> {
    match step {
        Step::SetGitConfig {
            scope,
            repo,
            key,
            from,
            ..
        } => {
            let found = current_git_value(sys, *scope, repo.as_deref(), key)?;
            if found.as_deref() != from.as_deref() {
                return Err(RemedyError::Changed {
                    what: format!("git config {key}"),
                    expected: from.clone(),
                    found,
                });
            }
            Ok(())
        }
        Step::EditFile { path, before, .. } => {
            let found = current_file(sys, path)?;
            if found.as_deref() != before.as_deref() {
                return Err(changed_file(path, before.as_deref(), found.as_deref()));
            }
            Ok(())
        }
        Step::DropCaches => Ok(()), // no earlier state to compare
    }
}

/// The current contents of `path` (`None`: it does not exist). Read-only.
pub(crate) fn current_file(sys: &System, path: &Path) -> Result<Option<String>, RemedyError> {
    match sys.fs.read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(RemedyError::Read(format!("{}: {err}", path.display()))),
    }
}

/// A `Changed` error for a file; contents are summarised, not dumped.
pub(crate) fn changed_file(
    path: &Path,
    expected: Option<&str>,
    found: Option<&str>,
) -> RemedyError {
    let describe = |c: Option<&str>| c.map(|c| format!("{} bytes", c.len()));
    RemedyError::Changed {
        what: path.display().to_string(),
        expected: describe(expected),
        found: describe(found),
    }
}

/// Makes the change for one step.
fn change(step: &Step, exec: &dyn Executor) -> Result<(), RemedyError> {
    match step {
        Step::SetGitConfig {
            scope,
            repo,
            key,
            to,
            ..
        } => run(exec, &git_set_args(*scope, repo.as_deref(), key, Some(to))),
        Step::EditFile { path, after, .. } => {
            exec.write_file_atomic(path, after)
                .map_err(|source| RemedyError::Write {
                    path: path.clone(),
                    source,
                })
        }
        Step::DropCaches => {
            // Write dirty pages first so dropping frees as much as possible.
            run(exec, &["sync".into()])?;
            run(
                exec,
                &["sudo".into(), "sysctl".into(), "vm.drop_caches=1".into()],
            )
        }
    }
}

/// `git … config --<scope> <key> <value>` (or `--unset <key>` when `value` is
/// `None`), prefixed with `sudo` for the system scope and then run in `/`
/// (`-C /`), so git as root looks at no repository in the current directory.
pub(crate) fn git_set_args(
    scope: GitScope,
    repo: Option<&Path>,
    key: &str,
    value: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if scope == GitScope::System {
        args.push("sudo".into());
    }
    args.push("git".into());
    match (scope, repo) {
        (GitScope::Local, Some(repo)) => {
            args.extend(["-C".into(), repo.to_string_lossy().into_owned()]);
        }
        (GitScope::System, _) => args.extend(["-C".into(), "/".into()]),
        _ => {}
    }
    args.extend(["config".into(), scope_flag(scope).into()]);
    match value {
        Some(value) => args.extend([key.into(), value.into()]),
        None => args.extend(["--unset".into(), key.into()]),
    }
    args
}

fn scope_flag(scope: GitScope) -> &'static str {
    match scope {
        GitScope::System => "--system",
        GitScope::Global => "--global",
        GitScope::Local => "--local",
    }
}

/// Runs `argv[0]` with the rest as arguments; a non-zero exit is an error.
pub(crate) fn run(exec: &dyn Executor, argv: &[String]) -> Result<(), RemedyError> {
    let (program, args) = argv.split_first().ok_or(RemedyError::EmptyCommand)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let status = exec
        .run_interactive(program, &args)
        .map_err(|source| RemedyError::Spawn {
            program: program.clone(),
            source,
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(RemedyError::CommandFailed {
            program: program.clone(),
            code: status.code(),
        })
    }
}

/// The current value of a git config key in `scope` (read-only; exit 1 = not
/// set). With a scope flag git reads that scope's files only and does not
/// follow `[include]`s (the default for `--global` etc.; checked with git 2.43),
/// so this is the value the fix itself wrote or found. The system value is read
/// from /etc/gitconfig, the file `sudo git config --system` writes, and only
/// while the user's git reads that file too (else `GitSystemEnv`).
pub(crate) fn current_git_value(
    sys: &System,
    scope: GitScope,
    repo: Option<&Path>,
    key: &str,
) -> Result<Option<String>, RemedyError> {
    let repo_arg = repo.map(|r| r.to_string_lossy().into_owned());
    let mut args: Vec<&str> = Vec::new();
    match (scope, repo_arg.as_deref()) {
        (GitScope::Local, Some(repo)) => args.extend(["-C", repo, "config", "--local"]),
        // The file `sudo git config --system` writes, checked as when planning.
        (GitScope::System, _) => {
            if let Some(var) = SYSTEM_ENV.into_iter().find(|v| sys.env.var(v).is_some()) {
                return Err(RemedyError::GitSystemEnv { var });
            }
            args.extend(["config", "--file", SYSTEM_FILE]);
        }
        _ => args.extend(["config", scope_flag(scope)]),
    }
    args.extend(["--get", key]);
    let out = sys
        .runner
        .run("git", &args, GIT_TIMEOUT)
        .map_err(|err| RemedyError::Read(err.to_string()))?;
    match out.status {
        Some(0) => Ok(Some(out.stdout.trim_end_matches(['\r', '\n']).to_owned())),
        Some(1) => Ok(None),
        status => Err(RemedyError::Read(format!(
            "`git config` exited with {status:?}: {}",
            out.stderr.trim()
        ))),
    }
}

const GIT_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::EventKind;
    use crate::testing::{ExecCall, FakeExecutor};
    use probe::CommandOutput;
    use probe::testing::{FakeFs, FakeRunner, fake_system};

    const GLOBAL_GET: &str = "git config --global --get core.autocrlf";

    fn git_plan(scope: GitScope, repo: Option<&str>) -> Plan {
        Plan {
            check_id: "git-autocrlf",
            steps: vec![Step::SetGitConfig {
                scope,
                repo: repo.map(Into::into),
                key: "core.autocrlf".into(),
                from: Some("true".into()),
                to: "input".into(),
            }],
            needs_sudo: scope == GitScope::System,
            needs_wsl_restart: false,
            undoable: true,
        }
    }

    fn sys(runner: FakeRunner) -> System {
        fake_system(FakeFs::new(), runner)
    }

    fn run(program: &str, args: &[&str]) -> ExecCall {
        ExecCall::Run {
            program: program.into(),
            args: args.iter().map(|a| (*a).into()).collect(),
        }
    }

    #[test]
    fn global_fix_records_pending_then_changes_then_records_applied() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::new();
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "true\n");

        let applied = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap();

        assert_eq!(
            exec.calls(),
            vec![run(
                "git",
                &["config", "--global", "core.autocrlf", "input"]
            )]
        );
        let events = journal.events().unwrap();
        assert_eq!(
            events.iter().map(|e| (e.id, e.event)).collect::<Vec<_>>(),
            vec![
                (applied.id, EventKind::Pending),
                (applied.id, EventKind::Applied)
            ]
        );
        assert_eq!(
            events[0].steps,
            git_plan(GitScope::Global, None).steps,
            "the backup"
        );
        assert_eq!(events[0].check_id.as_deref(), Some("git-autocrlf"));
    }

    #[test]
    fn local_and_system_scopes_use_the_right_commands() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let runner = FakeRunner::new()
            .with_stdout("git -C /repo config --local --get core.autocrlf", "true\n")
            .with_stdout(
                "git config --file /etc/gitconfig --get core.autocrlf",
                "true\n",
            );

        let local = FakeExecutor::new();
        apply(
            &git_plan(GitScope::Local, Some("/repo")),
            &sys(runner.clone()),
            &local,
            &journal,
        )
        .unwrap();
        let system = FakeExecutor::new();
        apply(
            &git_plan(GitScope::System, None),
            &sys(runner),
            &system,
            &journal,
        )
        .unwrap();

        assert_eq!(
            local.calls(),
            vec![run(
                "git",
                &["-C", "/repo", "config", "--local", "core.autocrlf", "input"]
            )]
        );
        assert_eq!(
            system.calls(),
            vec![run(
                "sudo",
                &[
                    "git",
                    "-C",
                    "/",
                    "config",
                    "--system",
                    "core.autocrlf",
                    "input"
                ]
            )]
        );
    }

    /// `sudo git` runs in `/`, so no repository's config (or hooks setup)
    /// in the current directory is looked at as root; undo uses the same args.
    #[test]
    fn a_system_git_command_runs_in_the_root_directory() {
        assert_eq!(
            git_set_args(GitScope::System, None, "core.autocrlf", None),
            [
                "sudo",
                "git",
                "-C",
                "/",
                "config",
                "--system",
                "--unset",
                "core.autocrlf"
            ]
        );
        assert_eq!(
            git_set_args(GitScope::Global, None, "core.autocrlf", Some("true")),
            ["git", "config", "--global", "core.autocrlf", "true"]
        );
    }

    #[test]
    fn a_value_changed_since_planning_stops_before_any_change() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::new();
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "false\n");

        let err = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap_err();

        assert!(matches!(err, RemedyError::Changed { .. }), "{err}");
        assert!(exec.calls().is_empty());
        assert!(
            journal.events().unwrap().is_empty(),
            "nothing recorded either"
        );
    }

    #[test]
    fn a_value_removed_since_planning_is_also_a_change() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::new();
        let runner =
            FakeRunner::new().with_output(GLOBAL_GET, CommandOutput::from_bytes(Some(1), b"", b""));

        let err = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap_err();

        assert!(
            matches!(err, RemedyError::Changed { found: None, .. }),
            "{err}"
        );
        assert!(exec.calls().is_empty());
    }

    /// Runs commands with `code`, and makes the journal read-only first, so
    /// the record after the change fails.
    struct LocksJournal {
        journal: std::path::PathBuf,
        code: i32,
    }

    impl Executor for LocksJournal {
        fn write_file_atomic(&self, _: &Path, _: &str) -> std::io::Result<()> {
            unreachable!("git steps only")
        }
        fn remove_file(&self, _: &Path) -> std::io::Result<()> {
            unreachable!("git steps only")
        }
        fn run_interactive(
            &self,
            _: &str,
            _: &[&str],
        ) -> std::io::Result<std::process::ExitStatus> {
            use std::os::unix::fs::PermissionsExt;
            use std::os::unix::process::ExitStatusExt;
            let read_only = std::fs::Permissions::from_mode(0o400);
            std::fs::set_permissions(&self.journal, read_only)?;
            Ok(std::process::ExitStatus::from_raw(self.code << 8))
        }
    }

    fn apply_then_lose_the_record(code: i32) -> (RemedyError, Journal, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = LocksJournal {
            journal: journal.path(),
            code,
        };
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "true\n");

        let err = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap_err();
        (err, journal, tmp)
    }

    #[test]
    fn an_applied_fix_whose_record_fails_says_it_was_applied() {
        if crate::testing::permissions_do_not_bind(
            "an_applied_fix_whose_record_fails_says_it_was_applied",
        ) {
            return;
        }
        let (err, journal, _tmp) = apply_then_lose_the_record(0);

        assert!(
            matches!(err, RemedyError::AppliedNotRecorded { id: 1, .. }),
            "{err}"
        );
        assert!(err.to_string().contains("was applied"), "{err}");
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Pending), "left for the next run");
    }

    #[test]
    fn a_failed_change_whose_record_fails_keeps_both_reasons() {
        if crate::testing::permissions_do_not_bind(
            "a_failed_change_whose_record_fails_keeps_both_reasons",
        ) {
            return;
        }
        let (err, _journal, _tmp) = apply_then_lose_the_record(1);

        assert!(
            matches!(err, RemedyError::FailedNotRecorded { id: 1, .. }),
            "{err}"
        );
        let text = err.to_string();
        assert!(
            text.contains("exit code Some(1)"),
            "the change error: {text}"
        );
        assert!(
            text.contains("could not record"),
            "the journal error: {text}"
        );
    }

    #[test]
    fn if_the_journal_cannot_be_written_nothing_is_changed() {
        if crate::testing::permissions_do_not_bind(
            "if_the_journal_cannot_be_written_nothing_is_changed",
        ) {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let exec = FakeExecutor::new();
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "true\n");

        let result = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        );

        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            matches!(result, Err(RemedyError::Journal { .. })),
            "{result:?}"
        );
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn an_empty_command_line_runs_nothing_and_is_an_internal_error() {
        let exec = FakeExecutor::new();

        let err = super::run(&exec, &[]).unwrap_err();

        assert!(matches!(err, RemedyError::EmptyCommand), "{err}");
        assert!(err.to_string().contains("internal error"), "{err}");
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn a_pending_fix_blocks_a_new_one() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        journal
            .append(&crate::journal::Event {
                id: 7,
                event: EventKind::Pending,
                time: 1,
                check_id: Some("git-autocrlf".into()),
                undoable: Some(true),
                steps: vec![],
            })
            .unwrap();
        let exec = FakeExecutor::new();
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "true\n");

        let err = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap_err();

        assert!(matches!(err, RemedyError::Pending { id: 7 }), "{err}");
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn a_failing_command_is_recorded_as_failed_not_left_pending() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::exiting_with(1);
        let runner = FakeRunner::new().with_stdout(GLOBAL_GET, "true\n");

        let err = apply(
            &git_plan(GitScope::Global, None),
            &sys(runner),
            &exec,
            &journal,
        )
        .unwrap_err();

        assert!(
            matches!(err, RemedyError::CommandFailed { code: Some(1), .. }),
            "{err}"
        );
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Failed));
        assert_eq!(journal.pending().unwrap(), None);
    }
}
