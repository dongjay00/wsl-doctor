//! Resolving an interrupted fix: one whose last journal event is `pending`
//! (e.g. Ctrl-C at a sudo prompt). Its current state is re-read and compared
//! with what it recorded; nothing is executed.

use probe::System;

use crate::apply::check_before;
use crate::error::RemedyError;
use crate::journal::{Event, EventKind, Journal, now, pending_in};
use crate::plan::Step;
use crate::undo::check_still_ours;
use crate::validate::{check_steps, pending_record};

/// What to record for an interrupted fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub id: u64,
    pub check_id: String,
    /// `Failed` (nothing was changed) or `Applied` (everything was).
    pub record: EventKind,
}

/// Judges the interrupted fix, if there is one. `Unresolved` if its state is
/// neither all-before nor all-after.
pub fn plan_resolve(journal: &Journal, sys: &System) -> Result<Option<Resolution>, RemedyError> {
    let events = journal.events()?;
    let Some(id) = pending_in(&events) else {
        return Ok(None);
    };
    let Some(fix) = pending_record(&events, id, journal)? else {
        return Ok(None); // `pending()` found it, so this does not happen
    };
    // Only a fix wsl-doctor writes is read back and judged.
    let steps = check_steps(fix, sys, journal)?;
    let record = judge_steps(id, &steps, sys, journal)?;
    Ok(Some(Resolution {
        id,
        check_id: fix.check_id.clone().unwrap_or_default(),
        record,
    }))
}

/// `Applied` if every step is as written, `Failed` if none was changed,
/// `Unresolved` otherwise. A cache drop leaves no state to compare; the other
/// steps decide.
fn judge_steps(
    id: u64,
    steps: &[Step],
    sys: &System,
    journal: &Journal,
) -> Result<EventKind, RemedyError> {
    let judged: Vec<&Step> = steps
        .iter()
        .filter(|s| !matches!(s, Step::DropCaches))
        .collect();
    // A state that cannot be judged at all is reported as such, not as a difference.
    let judge = |result: Result<(), RemedyError>| match result {
        Err(err @ RemedyError::GitSystemEnv { .. }) => Err(err),
        other => Ok(other.err()),
    };
    let mut all_written = !judged.is_empty();
    let mut first_difference = None;
    for step in &judged {
        all_written &= judge(check_still_ours(step, sys))?.is_none();
        if first_difference.is_none() {
            first_difference = judge(check_before(step, sys))?;
        }
    }
    match (all_written, first_difference) {
        (true, _) => Ok(EventKind::Applied),
        (false, None) => Ok(EventKind::Failed),
        (false, Some(err)) => Err(RemedyError::Unresolved {
            id,
            reason: err.to_string(),
            journal: journal.path(),
        }),
    }
}

/// Records the judgment as one event, after judging again: if the state or the
/// journal changed since `resolution` was made (for example while the user was
/// asked), nothing is recorded.
pub fn resolve(
    resolution: &Resolution,
    sys: &System,
    journal: &Journal,
) -> Result<(), RemedyError> {
    if plan_resolve(journal, sys)?.as_ref() != Some(resolution) {
        return Err(RemedyError::JudgmentChanged { id: resolution.id });
    }
    journal.append(&Event {
        id: resolution.id,
        event: resolution.record,
        time: now(),
        check_id: None,
        undoable: None,
        steps: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::GitScope;
    use crate::undo::plan_undo;
    use probe::CommandOutput;
    use probe::testing::{FakeEnv, FakeFs, FakeRunner, fake_system};

    const GLOBAL_GET: &str = "git config --global --get core.autocrlf";
    const PATH: &str = "/mnt/c/Users/user/.wslconfig";

    fn git_step() -> Step {
        Step::SetGitConfig {
            scope: GitScope::Global,
            repo: None,
            key: "core.autocrlf".into(),
            from: Some("true".into()),
            to: "input".into(),
        }
    }

    /// A system whose global core.autocrlf reads `value` and whose
    /// `.wslconfig` holds `file` (`None`: missing).
    fn sys(value: Option<&str>, file: Option<&str>) -> System {
        let runner = match value {
            Some(v) => FakeRunner::new().with_stdout(GLOBAL_GET, &format!("{v}\n")),
            None => FakeRunner::new()
                .with_output(GLOBAL_GET, CommandOutput::from_bytes(Some(1), b"", b"")),
        };
        let runner = runner.with_windows_profile(r"C:\Users\user", "/mnt/c/Users/user");
        let fs = match file {
            Some(text) => FakeFs::new().with_file(PATH, text),
            None => FakeFs::new(),
        };
        fake_system(fs.with_dir("/mnt/c/Users/user"), runner)
    }

    /// A journal whose fix #1 (`check_id`, `steps`) stopped after `pending`.
    fn interrupted(
        check_id: &str,
        undoable: bool,
        steps: Vec<Step>,
    ) -> (tempfile::TempDir, Journal) {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        journal
            .append(&Event {
                id: 1,
                event: EventKind::Pending,
                time: 1,
                check_id: Some(check_id.into()),
                undoable: Some(undoable),
                steps,
            })
            .unwrap();
        (tmp, journal)
    }

    /// An interrupted fix is judged only if it is something wsl-doctor
    /// writes; a forged one is not even read back.
    #[test]
    fn a_forged_interrupted_fix_is_refused_without_reading_its_target() {
        let forged = Step::SetGitConfig {
            scope: GitScope::System,
            repo: None,
            key: "core.fsmonitor".into(),
            from: Some("true".into()),
            to: "input".into(),
        };
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![forged]);
        let runner = FakeRunner::new();

        let err = plan_resolve(&journal, &fake_system(FakeFs::new(), runner.clone())).unwrap_err();

        assert!(
            matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
            "{err}"
        );
        assert!(runner.calls().is_empty(), "{:?}", runner.calls());
    }

    #[test]
    fn an_interrupted_fix_with_two_pending_records_is_refused() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);
        journal
            .append(&Event {
                id: 1,
                event: EventKind::Pending,
                time: 2,
                check_id: Some("git-autocrlf".into()),
                undoable: Some(true),
                steps: vec![git_step()],
            })
            .unwrap();

        let err = plan_resolve(&journal, &sys(Some("true"), None)).unwrap_err();

        assert!(
            matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
            "{err}"
        );
    }

    #[test]
    fn an_interrupted_system_fix_is_not_judged_while_git_reads_another_system_file() {
        let step = Step::SetGitConfig {
            scope: GitScope::System,
            repo: None,
            key: "core.autocrlf".into(),
            from: Some("true".into()),
            to: "input".into(),
        };
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![step]);
        let sys = System {
            env: Box::new(FakeEnv::new().with_var("GIT_CONFIG_SYSTEM", "/opt/x")),
            ..fake_system(
                FakeFs::new(),
                FakeRunner::new().with_stdout(
                    "git config --file /etc/gitconfig --get core.autocrlf",
                    "true\n",
                ),
            )
        };

        let err = plan_resolve(&journal, &sys).unwrap_err();

        assert!(matches!(err, RemedyError::GitSystemEnv { .. }), "{err}");
    }

    /// The `undoable` flag is part of a fix's shape: a cache drop is never
    /// undoable, the other fixes always are.
    #[test]
    fn an_interrupted_fix_with_the_wrong_undoable_flag_is_refused() {
        for (check_id, undoable, step) in [
            ("page-cache", true, Step::DropCaches),
            ("git-autocrlf", false, git_step()),
        ] {
            let (_tmp, journal) = interrupted(check_id, undoable, vec![step]);

            let err = plan_resolve(&journal, &sys(Some("true"), None)).unwrap_err();

            assert!(
                matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
                "{check_id}: {err}"
            );
        }
    }

    #[test]
    fn an_interrupted_wslconfig_fix_with_other_contents_is_not_judged() {
        let forged = Step::EditFile {
            path: PATH.into(),
            before: Some("[wsl2]\r\nmemory=8GB\r\n".into()),
            after: "[wsl2]\r\nmemory=8GB\r\nkernel=C:\\k\r\n".into(),
        };
        let (_tmp, journal) = interrupted("wslconfig-memory", true, vec![forged]);

        let err = plan_resolve(&journal, &sys(None, None)).unwrap_err();

        assert!(
            matches!(err, RemedyError::UntrustedJournal { id: 1, .. }),
            "{err}"
        );
    }

    #[test]
    fn without_an_interrupted_fix_there_is_nothing_to_resolve() {
        let tmp = tempfile::tempdir().unwrap();

        let r = plan_resolve(&Journal::at(tmp.path()), &sys(None, None)).unwrap();

        assert_eq!(r, None);
    }

    #[test]
    fn an_unchanged_state_is_recorded_as_failed() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);

        let now = sys(Some("true"), None);
        let r = plan_resolve(&journal, &now).unwrap().unwrap();
        resolve(&r, &now, &journal).unwrap();

        assert_eq!(
            (r.id, r.record, r.check_id.as_str()),
            (1, EventKind::Failed, "git-autocrlf")
        );
        assert_eq!(journal.pending().unwrap(), None);
        assert!(matches!(
            plan_undo(&journal, &sys(None, None)),
            Err(RemedyError::NothingToUndo)
        ));
    }

    #[test]
    fn a_fully_applied_state_is_recorded_as_applied_and_can_then_be_undone() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);

        let now = sys(Some("input"), None);
        let r = plan_resolve(&journal, &now).unwrap().unwrap();
        resolve(&r, &now, &journal).unwrap();

        assert_eq!(r.record, EventKind::Applied);
        assert_eq!(plan_undo(&journal, &sys(None, None)).unwrap().id, 1);
    }

    #[test]
    fn a_file_edit_is_judged_by_its_whole_contents() {
        let edit = Step::EditFile {
            path: PATH.into(),
            before: None,
            after: "[wsl2]\r\nmemory=8GB\r\n".into(),
        };
        let (_tmp, journal) = interrupted("wslconfig-memory", true, vec![edit]);

        let missing = plan_resolve(&journal, &sys(None, None)).unwrap().unwrap();
        let written = plan_resolve(&journal, &sys(None, Some("[wsl2]\r\nmemory=8GB\r\n")))
            .unwrap()
            .unwrap();
        let other = plan_resolve(&journal, &sys(None, Some("[wsl2]\r\nmemory=2GB\r\n")));

        assert_eq!(missing.record, EventKind::Failed);
        assert_eq!(written.record, EventKind::Applied);
        assert!(
            matches!(other, Err(RemedyError::Unresolved { id: 1, .. })),
            "{other:?}"
        );
    }

    #[test]
    fn a_state_changed_by_someone_else_is_not_guessed() {
        let (tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);

        let r = plan_resolve(&journal, &sys(Some("false"), None));

        let Err(err @ RemedyError::Unresolved { .. }) = r else {
            panic!("{r:?}");
        };
        assert!(
            err.to_string().contains(&tmp.path().display().to_string()),
            "{err}"
        );
        assert_eq!(journal.pending().unwrap(), Some(1), "nothing was recorded");
    }

    #[test]
    fn an_interrupted_cache_drop_is_recorded_as_failed() {
        let (_tmp, journal) = interrupted("page-cache", false, vec![Step::DropCaches]);

        let r = plan_resolve(&journal, &sys(None, None)).unwrap().unwrap();

        assert_eq!(r.record, EventKind::Failed);
    }

    #[test]
    fn a_half_written_fix_is_not_guessed() {
        let edit = Step::EditFile {
            path: PATH.into(),
            before: None,
            after: "[wsl2]\r\nmemory=8GB\r\n".into(),
        };
        // No V1 fix writes two steps (the journal check refuses one), so the
        // judging itself is tested with two.
        let steps = [git_step(), edit];
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![]);

        // The git value is as written, the file is still missing.
        let git_only = judge_steps(1, &steps, &sys(Some("input"), None), &journal);
        // The file is as written, the git value is still as before.
        let file_only = judge_steps(
            1,
            &steps,
            &sys(Some("true"), Some("[wsl2]\r\nmemory=8GB\r\n")),
            &journal,
        );

        assert!(
            matches!(git_only, Err(RemedyError::Unresolved { .. })),
            "{git_only:?}"
        );
        assert!(
            matches!(file_only, Err(RemedyError::Unresolved { .. })),
            "{file_only:?}"
        );
    }

    #[test]
    fn only_the_interrupted_fix_is_judged_not_an_earlier_one() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);
        let done = |id, event, check_id: Option<&str>, steps| Event {
            id,
            event,
            time: 1,
            check_id: check_id.map(Into::into),
            undoable: Some(true),
            steps,
        };
        journal
            .append(&done(1, EventKind::Applied, None, vec![]))
            .unwrap();
        let edit = Step::EditFile {
            path: PATH.into(),
            before: None,
            after: "[wsl2]\r\nmemory=8GB\r\n".into(),
        };
        journal
            .append(&done(
                2,
                EventKind::Pending,
                Some("wslconfig-memory"),
                vec![edit],
            ))
            .unwrap();

        // Fix #1 is as it wrote it; fix #2's file was never created.
        let r = plan_resolve(&journal, &sys(Some("input"), None))
            .unwrap()
            .unwrap();

        assert_eq!(
            (r.id, r.record, r.check_id.as_str()),
            (2, EventKind::Failed, "wslconfig-memory")
        );
    }

    #[test]
    fn the_judgment_is_made_again_before_it_is_recorded() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);
        let r = plan_resolve(&journal, &sys(Some("true"), None))
            .unwrap()
            .unwrap();
        assert_eq!(r.record, EventKind::Failed);

        // While the user was asked, the fix finished elsewhere (value written).
        let changed = resolve(&r, &sys(Some("input"), None), &journal);

        assert!(
            matches!(changed, Err(RemedyError::JudgmentChanged { id: 1 })),
            "{changed:?}"
        );
        assert_eq!(journal.pending().unwrap(), Some(1), "nothing was recorded");
    }

    #[test]
    fn a_fix_recorded_elsewhere_meanwhile_is_not_recorded_again() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);
        let r = plan_resolve(&journal, &sys(Some("true"), None))
            .unwrap()
            .unwrap();
        // Another wsl-doctor finished the fix and recorded it.
        journal
            .append(&Event {
                id: 1,
                event: EventKind::Applied,
                time: 2,
                check_id: None,
                undoable: None,
                steps: vec![],
            })
            .unwrap();

        let r2 = resolve(&r, &sys(Some("input"), None), &journal);

        assert!(
            matches!(r2, Err(RemedyError::JudgmentChanged { id: 1 })),
            "{r2:?}"
        );
        assert_eq!(journal.events().unwrap().len(), 2);
        assert_eq!(
            plan_undo(&journal, &sys(None, None)).unwrap().id,
            1,
            "still undoable"
        );
    }
}
