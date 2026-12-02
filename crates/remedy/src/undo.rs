//! Undoing the most recent undoable fix, only if nothing changed since.

use std::collections::BTreeMap;

use probe::System;

use crate::apply::{changed_file, current_file, current_git_value, git_set_args, run};
use crate::error::RemedyError;
use crate::exec::Executor;
use crate::journal::{Event, EventKind, Journal, now};
use crate::plan::Step;
use crate::validate::{check_steps, pending_record};

/// The fix `undo` would revert. `steps` are the original steps; undo performs
/// the reverse of each, in reverse order. Only [`plan_undo`] makes one, so
/// `undo` only ever runs steps that were checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoPlan {
    pub(crate) id: u64,
    pub(crate) check_id: String,
    pub(crate) steps: Vec<Step>,
    pub(crate) skipped: Vec<(u64, String)>,
}

impl UndoPlan {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn check_id(&self) -> &str {
        &self.check_id
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Newer applied fixes that cannot be undone (e.g. dropped caches),
    /// skipped to reach this one: `(id, check_id)`.
    pub fn skipped(&self) -> &[(u64, String)] {
        &self.skipped
    }
}

/// Picks the newest applied, undoable fix that has not been undone, if its
/// steps are ones wsl-doctor writes (`sys` gives the Windows profile for a
/// file step).
pub fn plan_undo(journal: &Journal, sys: &System) -> Result<UndoPlan, RemedyError> {
    if let Some(id) = journal.pending()? {
        return Err(RemedyError::Pending { id });
    }
    // Per fix: the last event (where it is now); `pending_record` is what it was.
    let events = journal.events()?;
    let mut last: BTreeMap<u64, EventKind> = BTreeMap::new();
    for event in &events {
        last.insert(event.id, event.event);
    }
    let mut skipped = Vec::new();
    for (id, kind) in last.iter().rev() {
        if *kind != EventKind::Applied {
            continue;
        }
        let Some(fix) = pending_record(&events, *id, journal)? else {
            continue; // an `applied` with no `pending`: nothing to restore from
        };
        let check_id = fix.check_id.clone().unwrap_or_default();
        if fix.undoable != Some(true) {
            skipped.push((*id, check_id));
            continue;
        }
        let steps = check_steps(fix, sys, journal)?;
        return Ok(UndoPlan {
            id: *id,
            check_id,
            steps,
            skipped,
        });
    }
    Err(RemedyError::NothingToUndo)
}

/// What `undo` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undone {
    /// Put every step back.
    Reverted,
    /// Every step was already back to how it was before the fix (an earlier
    /// undo whose record was lost); only `undone` was recorded.
    AlreadyReverted,
}

/// Reverts `plan` if every step's current state is still what the fix wrote,
/// then records `undone`. If every step is already back to before, records
/// `undone` without running anything. Stops without changing anything otherwise.
pub fn undo(
    plan: &UndoPlan,
    sys: &System,
    exec: &dyn Executor,
    journal: &Journal,
) -> Result<Undone, RemedyError> {
    if let Some(id) = journal.pending()? {
        return Err(RemedyError::Pending { id });
    }
    if all_back_to_before(&plan.steps, sys)? {
        journal.append(&undone(plan.id))?;
        return Ok(Undone::AlreadyReverted);
    }
    for step in &plan.steps {
        check_still_ours(step, sys)?;
    }
    for step in plan.steps.iter().rev() {
        revert(step, exec)?;
    }
    journal
        .append(&undone(plan.id))
        .map_err(|err| RemedyError::UndoneNotRecorded {
            id: plan.id,
            journal: journal.path(),
            reason: err.to_string(),
        })?;
    Ok(Undone::Reverted)
}

fn undone(id: u64) -> Event {
    Event {
        id,
        event: EventKind::Undone,
        time: now(),
        check_id: None,
        undoable: None,
        steps: Vec::new(),
    }
}

/// Whether every step reads as it did before the fix. Strict on purpose: a
/// `true` here records `undone` without running anything.
fn all_back_to_before(steps: &[Step], sys: &System) -> Result<bool, RemedyError> {
    for step in steps {
        let before = match step {
            Step::SetGitConfig {
                scope,
                repo,
                key,
                from,
                ..
            } => current_git_value(sys, *scope, repo.as_deref(), key)? == *from,
            // A file the fix created counts as gone only if its folder is
            // there: an unmounted /mnt/c hides the file without removing it.
            Step::EditFile { path, before, .. } => {
                let folder_there = path.parent().is_some_and(|dir| sys.fs.exists(dir));
                current_file(sys, path)? == *before && (before.is_some() || folder_there)
            }
            Step::DropCaches => false,
        };
        if !before {
            return Ok(false);
        }
    }
    Ok(!steps.is_empty())
}

/// Refuses unless the current state is exactly what the fix wrote.
pub(crate) fn check_still_ours(step: &Step, sys: &System) -> Result<(), RemedyError> {
    match step {
        Step::SetGitConfig {
            scope,
            repo,
            key,
            to,
            ..
        } => {
            let found = current_git_value(sys, *scope, repo.as_deref(), key)?;
            if found.as_deref() != Some(to.as_str()) {
                return Err(RemedyError::Changed {
                    what: format!("git config {key}"),
                    expected: Some(to.clone()),
                    found,
                });
            }
            Ok(())
        }
        Step::EditFile { path, after, .. } => {
            let found = current_file(sys, path)?;
            if found.as_deref() != Some(after.as_str()) {
                return Err(changed_file(path, Some(after), found.as_deref()));
            }
            Ok(())
        }
        Step::DropCaches => Err(RemedyError::CannotUndo("dropping the page cache")),
    }
}

/// Puts back the state from before the step.
fn revert(step: &Step, exec: &dyn Executor) -> Result<(), RemedyError> {
    match step {
        Step::SetGitConfig {
            scope,
            repo,
            key,
            from,
            ..
        } => run(
            exec,
            &git_set_args(*scope, repo.as_deref(), key, from.as_deref()),
        ),
        Step::EditFile { path, before, .. } => {
            let result = match before {
                Some(text) => exec.write_file_atomic(path, text),
                None => exec.remove_file(path), // the fix created it
            };
            result.map_err(|source| RemedyError::Write {
                path: path.clone(),
                source,
            })
        }
        Step::DropCaches => Err(RemedyError::CannotUndo("dropping the page cache")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::apply;
    use crate::journal::{Event, EventKind};
    use crate::plan::{GitScope, Plan};
    use crate::testing::{ExecCall, FakeExecutor};
    use probe::CommandOutput;
    use probe::testing::{FakeEnv, FakeFs, FakeRunner, fake_system};

    const GLOBAL_GET: &str = "git config --global --get core.autocrlf";

    fn git_plan(from: Option<&str>) -> Plan {
        Plan {
            check_id: "git-autocrlf",
            steps: vec![Step::SetGitConfig {
                scope: GitScope::Global,
                repo: None,
                key: "core.autocrlf".into(),
                from: from.map(Into::into),
                to: "input".into(),
            }],
            needs_sudo: false,
            needs_wsl_restart: false,
            undoable: true,
        }
    }

    /// A system whose global core.autocrlf currently reads `value`.
    fn git_reads(value: Option<&str>) -> System {
        let runner = match value {
            Some(v) => FakeRunner::new().with_stdout(GLOBAL_GET, &format!("{v}\n")),
            None => FakeRunner::new()
                .with_output(GLOBAL_GET, CommandOutput::from_bytes(Some(1), b"", b"")),
        };
        fake_system(FakeFs::new(), runner)
    }

    const WSLCONFIG: &str = "/mnt/c/Users/u/.wslconfig";

    /// The fix's own edit of `before`: `[wsl2] memory=8GB`.
    fn file_plan(before: Option<&str>) -> Plan {
        let after = crate::wslconfig_edit::set_value(before.unwrap_or(""), "wsl2", "memory", "8GB");
        Plan {
            check_id: "wslconfig-memory",
            steps: vec![Step::EditFile {
                path: WSLCONFIG.into(),
                before: before.map(Into::into),
                after,
            }],
            needs_sudo: false,
            needs_wsl_restart: true,
            undoable: true,
        }
    }

    /// Applies `plan` on a system where the file holds `before`, then undoes
    /// it on `now`.
    fn undo_file(
        plan: &Plan,
        before: Option<&str>,
        now: FakeFs,
    ) -> (
        Result<Undone, RemedyError>,
        Journal,
        FakeExecutor,
        tempfile::TempDir,
    ) {
        let (tmp, journal) = journal();
        let fs = match before {
            Some(text) => FakeFs::new().with_file(WSLCONFIG, text),
            None => FakeFs::new().with_dir("/mnt/c/Users/u"),
        };
        apply(
            plan,
            &fake_system(fs, FakeRunner::new()),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        let exec = FakeExecutor::new();
        let result = undo(
            &plan_undo(&journal, &with_profile()).unwrap(),
            &fake_system(now, FakeRunner::new()),
            &exec,
            &journal,
        );
        (result, journal, exec, tmp)
    }

    #[test]
    fn a_file_already_back_to_its_old_contents_is_only_recorded() {
        let old = "[wsl2]\nswap=0\n";
        let (result, journal, exec, _tmp) = undo_file(
            &file_plan(Some(old)),
            Some(old),
            FakeFs::new().with_file(WSLCONFIG, old),
        );

        assert_eq!(result.unwrap(), Undone::AlreadyReverted);
        assert!(exec.calls().is_empty());
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Undone));
    }

    #[test]
    fn a_created_file_that_is_gone_counts_as_reverted_only_if_its_folder_is_there() {
        let (there, _, _, _t1) = undo_file(
            &file_plan(None),
            None,
            FakeFs::new().with_dir("/mnt/c/Users/u"),
        );
        // /mnt/c not mounted: the file cannot be seen, not known to be gone.
        let (unmounted, journal, exec, _t2) = undo_file(&file_plan(None), None, FakeFs::new());

        assert_eq!(there.unwrap(), Undone::AlreadyReverted);
        assert!(
            matches!(unmounted, Err(RemedyError::Changed { .. })),
            "{unmounted:?}"
        );
        assert!(exec.calls().is_empty());
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Applied), "nothing recorded");
    }

    fn run(program: &str, args: &[&str]) -> ExecCall {
        ExecCall::Run {
            program: program.into(),
            args: args.iter().map(|a| (*a).into()).collect(),
        }
    }

    fn journal() -> (tempfile::TempDir, Journal) {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        (tmp, journal)
    }

    // --- The journal is not trusted (spec 0.2 A) ---

    const PROFILE_WIN: &str = r"C:\Users\u";
    const PROFILE: &str = "/mnt/c/Users/u";

    /// A system whose Windows profile is /mnt/c/Users/u.
    fn with_profile() -> System {
        fake_system(
            FakeFs::new().with_dir(PROFILE),
            FakeRunner::new().with_windows_profile(PROFILE_WIN, PROFILE),
        )
    }

    /// Writes fix #1 as `pending` with `steps` (JSON) and then `applied`,
    /// exactly as a journal line on disk.
    fn journal_with(check_id: &str, steps: &str) -> (tempfile::TempDir, Journal) {
        let (tmp, journal) = journal();
        let lines = format!(
            "{{\"id\":1,\"event\":\"pending\",\"time\":1,\"check_id\":\"{check_id}\",\"undoable\":true,\"steps\":[{steps}]}}\n{{\"id\":1,\"event\":\"applied\",\"time\":2}}\n"
        );
        std::fs::write(journal.path(), lines).unwrap();
        (tmp, journal)
    }

    /// The step shapes 0.1.0 writes, as they are on disk, are still accepted.
    #[test]
    fn journals_written_by_0_1_0_are_accepted() {
        let git = [
            r#"{"kind":"set_git_config","scope":"global","repo":null,"key":"core.autocrlf","from":"true","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"system","repo":null,"key":"core.autocrlf","from":"TRUE","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"local","repo":"/home/u/proj","key":"core.autocrlf","from":"True","to":"input"}"#,
        ];
        for step in git {
            let (_tmp, journal) = journal_with("git-autocrlf", step);
            assert!(plan_undo(&journal, &with_profile()).is_ok(), "{step}");
        }
        // As 0.1.0 writes them: a new file with a memory limit, and reclaim
        // set to gradual in an existing file.
        for (before, after) in [
            ("null", r#""[wsl2]\r\nmemory=8GB\r\n""#),
            (
                r#""[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=disabled\r\n""#,
                r#""[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=gradual\r\n""#,
            ),
        ] {
            let step = format!(
                r#"{{"kind":"edit_file","path":"{PROFILE}/.wslconfig","before":{before},"after":{after}}}"#
            );
            let (_tmp, journal) = journal_with("wslconfig-memory", &step);
            assert!(plan_undo(&journal, &with_profile()).is_ok(), "{step}");
        }
    }

    #[test]
    fn a_git_step_wsl_doctor_never_writes_is_refused() {
        let forged = [
            r#"{"kind":"set_git_config","scope":"system","repo":null,"key":"core.fsmonitor","from":"true","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"global","repo":null,"key":"core.autocrlf","from":"true","to":"/tmp/x"}"#,
            r#"{"kind":"set_git_config","scope":"global","repo":null,"key":"core.autocrlf","from":"false","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"global","repo":null,"key":"core.autocrlf","from":null,"to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"local","repo":"proj","key":"core.autocrlf","from":"true","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"local","repo":null,"key":"core.autocrlf","from":"true","to":"input"}"#,
            r#"{"kind":"set_git_config","scope":"global","repo":"/home/u","key":"core.autocrlf","from":"true","to":"input"}"#,
        ];
        for step in forged {
            let (_tmp, journal) = journal_with("git-autocrlf", step);

            let err = plan_undo(&journal, &with_profile()).unwrap_err();

            assert!(
                matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
                "{step}: {err}"
            );
            assert!(
                err.to_string()
                    .contains(&journal.path().display().to_string())
            );
        }
    }

    #[test]
    fn a_file_step_outside_the_profile_wslconfig_is_refused() {
        for path in [
            "/home/u/.bashrc",
            "/mnt/c/Users/other/.wslconfig",
            "/mnt/c/Users/u/.wslconfig.bak",
        ] {
            let step =
                format!(r#"{{"kind":"edit_file","path":"{path}","before":"x","after":"y"}}"#);
            let (_tmp, journal) = journal_with("wslconfig-memory", &step);

            let err = plan_undo(&journal, &with_profile()).unwrap_err();

            assert!(
                matches!(err, RemedyError::UntrustedJournal { .. }),
                "{path}: {err}"
            );
        }
    }

    /// A `.wslconfig` step from the journal must be exactly the fix's edit
    /// of `before`: only `autoMemoryReclaim=gradual` and a valid `memory`.
    /// Then undo (which runs only while the file equals `after`) can change
    /// nothing but those two lines.
    #[test]
    fn a_wslconfig_step_with_other_contents_is_refused() {
        let step = |before: Option<&str>, after: &str| {
            serde_json::to_string(&Step::EditFile {
                path: format!("{PROFILE}/.wslconfig").into(),
                before: before.map(Into::into),
                after: after.into(),
            })
            .unwrap()
        };
        let big = format!("[wsl2]\r\n{}memory=8GB\r\n", "# padding\r\n".repeat(6000));
        let forged = [
            // Another key added.
            step(
                Some("[wsl2]\r\nmemory=8GB\r\n"),
                "[wsl2]\r\nmemory=4GB\r\nkernel=C:\\k\r\n",
            ),
            // Another line removed.
            step(
                Some("[wsl2]\r\nswap=0\r\nmemory=8GB\r\n"),
                "[wsl2]\r\nmemory=4GB\r\n",
            ),
            // Reclaim set to something other than `gradual`.
            step(
                Some("[experimental]\r\nautoMemoryReclaim=disabled\r\n"),
                "[experimental]\r\nautoMemoryReclaim=dropCache\r\n",
            ),
            // A memory value the fix never writes.
            step(
                Some("[wsl2]\r\nmemory=8GB\r\n"),
                "[wsl2]\r\nmemory=08GB\r\n",
            ),
            step(
                Some("[wsl2]\r\nmemory=8GB\r\n"),
                "[wsl2]\r\nmemory=2048GB\r\n",
            ),
            // A new file with more than the fix writes.
            step(None, "[wsl2]\r\nmemory=8GB\r\nkernel=C:\\k\r\n"),
            // Too large (over 64 KiB), even if the edit itself is right.
            step(Some(&big), &big.replace("memory=8GB", "memory=4GB")),
            // A line hidden after a lone CR in the old value: the fix's edit
            // replaces the whole line, so this `after` is the fix's own edit
            // of `before` — but undo would bring `kernel=` back.
            step(
                Some("[wsl2]\r\nmemory=1GB\rkernel=C:\\k\r\n"),
                "[wsl2]\r\nmemory=4GB\r\n",
            ),
            // Other control characters in either text.
            step(
                Some("[wsl2]\r\nmemory=8GB\x1b[2K\r\n"),
                "[wsl2]\r\nmemory=4GB\r\n",
            ),
            step(
                Some("[wsl2]\r\nmemory=8GB\r\n"),
                "[wsl2]\r\nmemory=4GB\r\n\x00",
            ),
        ];
        for steps in forged {
            let (_tmp, journal) = journal_with("wslconfig-memory", &steps);

            let err = plan_undo(&journal, &with_profile()).unwrap_err();

            assert!(
                matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
                "{err}"
            );
        }
        // The same shape with the fix's own edit is accepted.
        let (_tmp, journal) = journal_with(
            "wslconfig-memory",
            &step(Some("[wsl2]\r\nmemory=8GB\r\n"), "[wsl2]\r\nmemory=4GB\r\n"),
        );
        assert!(plan_undo(&journal, &with_profile()).is_ok());
    }

    /// Without the profile (an interop stall) the path cannot be judged.
    /// That is a passing condition, not a sign of a tampered journal.
    #[test]
    fn a_file_step_is_refused_while_the_profile_is_unknown() {
        let step = format!(
            r#"{{"kind":"edit_file","path":"{PROFILE}/.wslconfig","before":null,"after":"y"}}"#
        );
        let (_tmp, journal) = journal_with("wslconfig-memory", &step);
        let no_profile = fake_system(
            FakeFs::new(),
            FakeRunner::new().with_timeout("cmd.exe /d /v:on /c echo !USERPROFILE!"),
        );

        let err = plan_undo(&journal, &no_profile).unwrap_err();

        assert!(
            matches!(err, RemedyError::CannotCheckNow { id: 1, .. }),
            "{err}"
        );
        let text = err.to_string();
        assert!(text.contains("Windows profile"), "{text}");
        assert!(text.contains("try again"), "{text}");
        assert!(!text.contains("not one wsl-doctor writes"), "{text}");
    }

    /// Each fix writes one fixed shape: one git step, one file step, or one
    /// cache drop that cannot be undone. Valid-looking steps under another
    /// label, or more of them, are refused.
    #[test]
    fn steps_that_do_not_match_the_fix_they_claim_are_refused() {
        let git = r#"{"kind":"set_git_config","scope":"local","repo":"/home/u/a","key":"core.autocrlf","from":"true","to":"input"}"#;
        let file = format!(
            r#"{{"kind":"edit_file","path":"{PROFILE}/.wslconfig","before":null,"after":"y"}}"#
        );
        let cases = [
            ("page-cache", git.to_owned()),
            ("git-autocrlf", format!("{git},{git}")),
            ("git-autocrlf", file.clone()),
            ("git-autocrlf", String::new()),
            ("wslconfig-memory", git.to_owned()),
            ("wslconfig-memory", format!("{file},{git}")),
            ("something-else", git.to_owned()),
        ];
        for (check_id, steps) in cases {
            let (_tmp, journal) = journal_with(check_id, &steps);

            let err = plan_undo(&journal, &with_profile()).unwrap_err();

            assert!(
                matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
                "{check_id} [{steps}]: {err}"
            );
        }
    }

    /// 0.1.0 never reuses an id, so a second `pending` for one is forged
    /// (and judging the first while undoing the last would disagree).
    #[test]
    fn a_fix_with_two_pending_records_is_refused() {
        let (_tmp, journal) = journal();
        let git = |repo: &str| {
            format!(
                r#"{{"id":1,"event":"pending","time":1,"check_id":"git-autocrlf","undoable":true,"steps":[{{"kind":"set_git_config","scope":"local","repo":"{repo}","key":"core.autocrlf","from":"true","to":"input"}}]}}"#
            )
        };
        let applied = r#"{"id":1,"event":"applied","time":2}"#;
        let lines = format!("{}\n{applied}\n{}\n{applied}\n", git("/a"), git("/b"));
        std::fs::write(journal.path(), lines).unwrap();

        let err = plan_undo(&journal, &with_profile()).unwrap_err();

        assert!(
            matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
            "{err}"
        );
        assert!(err.to_string().contains("more than one"), "{err}");
    }

    /// The step is checked against the profile's `.wslconfig`, then that
    /// path, not the journal's spelling of it, is shown and used.
    #[test]
    fn the_undo_plan_uses_the_wslconfig_path_it_computed() {
        for spelling in [
            "/mnt/c/Users/u/./.wslconfig",
            "/mnt/c//Users/u/.wslconfig",
            "/mnt/c/Users/u/.wslconfig/",
        ] {
            let step = format!(
                r#"{{"kind":"edit_file","path":"{spelling}","before":null,"after":"[wsl2]\r\nmemory=8GB\r\n"}}"#
            );
            let (_tmp, journal) = journal_with("wslconfig-memory", &step);

            let plan = plan_undo(&journal, &with_profile()).unwrap();

            let Step::EditFile { path, .. } = &plan.steps()[0] else {
                panic!("{:?}", plan.steps());
            };
            assert_eq!(
                path.as_os_str(),
                std::ffi::OsStr::new("/mnt/c/Users/u/.wslconfig"),
                "{spelling}"
            );
        }
    }

    // --- System scope: `sudo git config --system` writes /etc/gitconfig ---

    const SYSTEM_GET: &str = "git config --file /etc/gitconfig --get core.autocrlf";
    const SYSTEM_STEP: &str = r#"{"kind":"set_git_config","scope":"system","repo":null,"key":"core.autocrlf","from":"true","to":"input"}"#;

    /// The value is read from the file `sudo git` writes, not from whatever
    /// system file the user's git reads.
    #[test]
    fn a_system_undo_reads_etc_gitconfig() {
        let (_tmp, journal) = journal_with("git-autocrlf", SYSTEM_STEP);
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        let runner = FakeRunner::new().with_stdout(SYSTEM_GET, "input\n");
        let exec = FakeExecutor::new();

        undo(
            &plan,
            &fake_system(FakeFs::new(), runner.clone()),
            &exec,
            &journal,
        )
        .unwrap();

        assert_eq!(
            exec.calls(),
            vec![run(
                "sudo",
                &[
                    "git",
                    "-C",
                    "/",
                    "config",
                    "--system",
                    "core.autocrlf",
                    "true"
                ]
            )]
        );
        assert!(
            runner.calls().iter().all(|c| c == SYSTEM_GET),
            "{:?}",
            runner.calls()
        );
    }

    /// As when planning: with these set, the user's git and `sudo git`
    /// disagree about the system file, so nothing is judged or changed.
    #[test]
    fn a_system_undo_is_refused_while_git_is_pointed_at_another_system_file() {
        let (_tmp, journal) = journal_with("git-autocrlf", SYSTEM_STEP);
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        for var in ["GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM"] {
            let sys = System {
                env: Box::new(FakeEnv::new().with_var(var, "1")),
                ..fake_system(
                    FakeFs::new(),
                    FakeRunner::new().with_stdout(SYSTEM_GET, "input\n"),
                )
            };
            let exec = FakeExecutor::new();

            let err = undo(&plan, &sys, &exec, &journal).unwrap_err();

            assert!(
                matches!(err, RemedyError::GitSystemEnv { .. }),
                "{var}: {err}"
            );
            assert!(err.to_string().contains(var), "{err}");
            assert!(exec.calls().is_empty(), "{var}");
        }
    }

    /// A git-only undo never asks Windows for the profile.
    #[test]
    fn a_git_undo_does_not_ask_windows() {
        let (_tmp, journal) = journal_with(
            "git-autocrlf",
            r#"{"kind":"set_git_config","scope":"global","repo":null,"key":"core.autocrlf","from":"true","to":"input"}"#,
        );
        let runner = FakeRunner::new();

        plan_undo(&journal, &fake_system(FakeFs::new(), runner.clone())).unwrap();

        assert!(runner.calls().is_empty(), "{:?}", runner.calls());
    }

    #[test]
    fn apply_then_undo_restores_the_value_as_written() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("TRUE")),
            &git_reads(Some("TRUE")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();

        let plan = plan_undo(&journal, &with_profile()).unwrap();
        let exec = FakeExecutor::new();
        undo(&plan, &git_reads(Some("input")), &exec, &journal).unwrap();

        assert_eq!(
            exec.calls(),
            vec![run("git", &["config", "--global", "core.autocrlf", "TRUE"])]
        );
    }

    #[test]
    fn undo_unsets_a_value_that_did_not_exist_before() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(None),
            &git_reads(None),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();

        // No V1 fix records an unset value, so plan_undo refuses this journal;
        // `undo` itself still knows how to revert one.
        let undo_plan = UndoPlan {
            id: 1,
            check_id: "git-autocrlf".into(),
            steps: git_plan(None).steps,
            skipped: vec![],
        };
        let exec = FakeExecutor::new();
        undo(&undo_plan, &git_reads(Some("input")), &exec, &journal).unwrap();

        assert_eq!(
            exec.calls(),
            vec![run(
                "git",
                &["config", "--global", "--unset", "core.autocrlf"]
            )]
        );
    }

    #[test]
    fn a_value_changed_since_the_fix_is_not_overwritten() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        let exec = FakeExecutor::new();

        let err = undo(&plan, &git_reads(Some("false")), &exec, &journal).unwrap_err();

        assert!(matches!(err, RemedyError::Changed { .. }), "{err}");
        assert!(exec.calls().is_empty());
        assert_eq!(
            plan_undo(&journal, &with_profile()).unwrap().id,
            plan.id,
            "still undoable later"
        );
    }

    #[test]
    fn an_undone_fix_is_not_undone_twice() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        undo(
            &plan_undo(&journal, &with_profile()).unwrap(),
            &git_reads(Some("input")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();

        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Undone));
        assert!(matches!(
            plan_undo(&journal, &with_profile()),
            Err(RemedyError::NothingToUndo)
        ));
    }

    #[test]
    fn a_revert_whose_record_fails_says_it_was_undone() {
        if crate::testing::permissions_do_not_bind("a_revert_whose_record_fails_says_it_was_undone")
        {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        let read_only = std::fs::Permissions::from_mode(0o400);
        std::fs::set_permissions(journal.path(), read_only).unwrap();
        let exec = FakeExecutor::new();

        let err = undo(&plan, &git_reads(Some("input")), &exec, &journal).unwrap_err();

        assert!(
            matches!(err, RemedyError::UndoneNotRecorded { id, .. } if id == plan.id),
            "{err}"
        );
        assert!(err.to_string().contains("was undone"), "{err}");
        assert_eq!(exec.calls().len(), 1, "the revert ran");
    }

    #[test]
    fn a_fix_already_back_to_before_is_only_recorded() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        let exec = FakeExecutor::new();

        // The revert ran earlier, but its `undone` was never written.
        let done = undo(&plan, &git_reads(Some("true")), &exec, &journal).unwrap();

        assert_eq!(done, Undone::AlreadyReverted);
        assert!(exec.calls().is_empty(), "nothing run");
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Undone));
    }

    #[test]
    fn a_fix_only_partly_back_to_before_is_refused() {
        let (_tmp, journal) = journal();
        let wslconfig = format!("{PROFILE}/.wslconfig");
        let file_step = Step::EditFile {
            path: wslconfig.clone().into(),
            before: Some("old".into()),
            after: "new".into(),
        };
        let plan = Plan {
            steps: vec![git_plan(Some("true")).steps[0].clone(), file_step],
            ..git_plan(Some("true"))
        };
        // core.autocrlf reads `git`, .wslconfig holds `file`.
        let reads = |git: &str, file: &str| {
            let runner = FakeRunner::new().with_stdout(GLOBAL_GET, &format!("{git}\n"));
            fake_system(FakeFs::new().with_file(&wslconfig, file), runner)
        };
        apply(&plan, &reads("true", "old"), &FakeExecutor::new(), &journal).unwrap();
        // No V1 fix writes two steps (`plan_undo` refuses one), so the plan
        // is made here to test undoing two.
        let undo_plan = UndoPlan {
            id: 1,
            check_id: "git-autocrlf".into(),
            steps: plan.steps.clone(),
            skipped: vec![],
        };
        let exec = FakeExecutor::new();

        // git is back to before, the file is still what the fix wrote.
        let err = undo(&undo_plan, &reads("true", "new"), &exec, &journal).unwrap_err();

        assert!(matches!(err, RemedyError::Changed { .. }), "{err}");
        assert!(exec.calls().is_empty());
        let last = journal.events().unwrap().last().map(|e| e.event);
        assert_eq!(last, Some(EventKind::Applied), "nothing recorded");
    }

    #[test]
    fn nothing_to_undo_in_an_empty_journal_or_after_failures() {
        let (_tmp, journal) = journal();
        assert!(matches!(
            plan_undo(&journal, &with_profile()),
            Err(RemedyError::NothingToUndo)
        ));

        let _ = apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::exiting_with(1),
            &journal,
        );
        assert!(
            matches!(
                plan_undo(&journal, &with_profile()),
                Err(RemedyError::NothingToUndo)
            ),
            "failed fixes changed nothing"
        );
    }

    #[test]
    fn newer_fixes_that_cannot_be_undone_are_skipped_and_reported() {
        let (_tmp, journal) = journal();
        let applied = apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        for event in [EventKind::Pending, EventKind::Applied] {
            journal
                .append(&Event {
                    id: applied.id + 1,
                    event,
                    time: 1,
                    check_id: (event == EventKind::Pending).then(|| "page-cache".into()),
                    undoable: (event == EventKind::Pending).then_some(false),
                    steps: vec![],
                })
                .unwrap();
        }

        let plan = plan_undo(&journal, &with_profile()).unwrap();

        assert_eq!(plan.id, applied.id);
        assert_eq!(
            plan.skipped,
            vec![(applied.id + 1, "page-cache".to_owned())]
        );
    }

    #[test]
    fn a_fix_recorded_without_an_undoable_flag_is_not_undone() {
        // Our own records always carry the flag; a hand-edited journal may not.
        let (_tmp, journal) = journal();
        for event in [EventKind::Pending, EventKind::Applied] {
            journal
                .append(&Event {
                    id: 1,
                    event,
                    time: 1,
                    check_id: (event == EventKind::Pending).then(|| "git-autocrlf".into()),
                    undoable: None,
                    steps: git_plan(Some("true")).steps,
                })
                .unwrap();
        }

        let err = plan_undo(&journal, &with_profile()).unwrap_err();

        assert!(matches!(err, RemedyError::NothingToUndo), "{err}");
    }

    #[test]
    fn a_pending_fix_blocks_undo() {
        let (_tmp, journal) = journal();
        journal
            .append(&Event {
                id: 3,
                event: EventKind::Pending,
                time: 1,
                check_id: Some("git-autocrlf".into()),
                undoable: Some(true),
                steps: vec![],
            })
            .unwrap();

        assert!(matches!(
            plan_undo(&journal, &with_profile()),
            Err(RemedyError::Pending { id: 3 })
        ));
    }

    /// `undo` checks again itself: a fix may start between `plan_undo` and
    /// the `y` (another terminal), and callers need not go through the CLI.
    #[test]
    fn undo_itself_refuses_while_a_fix_is_pending() {
        let (_tmp, journal) = journal();
        apply(
            &git_plan(Some("true")),
            &git_reads(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        let plan = plan_undo(&journal, &with_profile()).unwrap();
        journal
            .append(&Event {
                id: plan.id + 1,
                event: EventKind::Pending,
                time: 1,
                check_id: Some("git-autocrlf".into()),
                undoable: Some(true),
                steps: vec![],
            })
            .unwrap();
        let exec = FakeExecutor::new();

        let err = undo(&plan, &git_reads(Some("input")), &exec, &journal).unwrap_err();

        assert!(
            matches!(err, RemedyError::Pending { id } if id == plan.id + 1),
            "{err}"
        );
        assert!(exec.calls().is_empty());
    }
}
