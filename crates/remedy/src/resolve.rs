//! Resolving an interrupted fix: one whose last journal event is `pending`
//! (e.g. Ctrl-C at a sudo prompt). Its current state is re-read and compared
//! with what it recorded; nothing is executed.

use probe::System;

use crate::apply::check_before;
use crate::error::RemedyError;
use crate::journal::{Event, EventKind, Journal, now};
use crate::plan::Step;
use crate::undo::check_still_ours;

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
    let Some(id) = journal.pending()? else {
        return Ok(None);
    };
    let events = journal.events()?;
    let Some(fix) = events
        .iter()
        .find(|e| e.id == id && e.event == EventKind::Pending)
    else {
        return Ok(None); // `pending()` found it, so this does not happen
    };
    // A cache drop leaves no state to compare; the other steps decide.
    let judged: Vec<&Step> = fix
        .steps
        .iter()
        .filter(|s| !matches!(s, Step::DropCaches))
        .collect();
    let all_written = !judged.is_empty() && judged.iter().all(|s| check_still_ours(s, sys).is_ok());
    let first_difference = judged.iter().find_map(|s| check_before(s, sys).err());
    let record = match (all_written, first_difference) {
        (true, _) => EventKind::Applied,
        (false, None) => EventKind::Failed,
        (false, Some(err)) => {
            return Err(RemedyError::Unresolved {
                id,
                reason: err.to_string(),
                journal: journal.path(),
            });
        }
    };
    Ok(Some(Resolution {
        id,
        check_id: fix.check_id.clone().unwrap_or_default(),
        record,
    }))
}

/// Records the judgment as one event.
pub fn resolve(resolution: &Resolution, journal: &Journal) -> Result<(), RemedyError> {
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
    use probe::testing::{FakeFs, FakeRunner, fake_system};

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
        let fs = match file {
            Some(text) => FakeFs::new().with_file(PATH, text),
            None => FakeFs::new(),
        };
        fake_system(fs, runner)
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

    #[test]
    fn without_an_interrupted_fix_there_is_nothing_to_resolve() {
        let tmp = tempfile::tempdir().unwrap();

        let r = plan_resolve(&Journal::at(tmp.path()), &sys(None, None)).unwrap();

        assert_eq!(r, None);
    }

    #[test]
    fn an_unchanged_state_is_recorded_as_failed() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);

        let r = plan_resolve(&journal, &sys(Some("true"), None))
            .unwrap()
            .unwrap();
        resolve(&r, &journal).unwrap();

        assert_eq!(
            (r.id, r.record, r.check_id.as_str()),
            (1, EventKind::Failed, "git-autocrlf")
        );
        assert_eq!(journal.pending().unwrap(), None);
        assert!(matches!(
            plan_undo(&journal),
            Err(RemedyError::NothingToUndo)
        ));
    }

    #[test]
    fn a_fully_applied_state_is_recorded_as_applied_and_can_then_be_undone() {
        let (_tmp, journal) = interrupted("git-autocrlf", true, vec![git_step()]);

        let r = plan_resolve(&journal, &sys(Some("input"), None))
            .unwrap()
            .unwrap();
        resolve(&r, &journal).unwrap();

        assert_eq!(r.record, EventKind::Applied);
        assert_eq!(plan_undo(&journal).unwrap().id, 1);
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
}
