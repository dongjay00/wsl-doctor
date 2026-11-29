//! `page-cache`: drop the page cache once. Nothing to restore, so it cannot be undone.

use crate::plan::{Plan, Step};

/// Plans the fix for a `large-cache` finding.
pub(crate) fn plan() -> Plan {
    Plan {
        check_id: "page-cache",
        steps: vec![Step::DropCaches],
        needs_sudo: true,
        needs_wsl_restart: false,
        undoable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::apply;
    use crate::journal::Journal;
    use crate::testing::{ExecCall, FakeExecutor};
    use crate::undo::{UndoPlan, undo};
    use probe::testing::{FakeFs, FakeRunner, fake_system};

    fn sys() -> probe::System {
        fake_system(FakeFs::new(), FakeRunner::new())
    }

    #[test]
    fn the_plan_drops_caches_with_sudo_and_cannot_be_undone() {
        let p = plan();

        assert_eq!(p.check_id, "page-cache");
        assert_eq!(p.steps, vec![Step::DropCaches]);
        assert!(p.needs_sudo && !p.undoable && !p.needs_wsl_restart);
    }

    #[test]
    fn applying_runs_sync_then_sysctl_as_argument_lists() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::new();

        apply(&plan(), &sys(), &exec, &journal).unwrap();

        assert_eq!(
            exec.calls(),
            vec![
                ExecCall::Run {
                    program: "sync".into(),
                    args: vec![],
                },
                ExecCall::Run {
                    program: "sudo".into(),
                    args: vec!["sysctl".into(), "vm.drop_caches=1".into()],
                },
            ]
        );
    }

    #[test]
    fn a_failed_sync_stops_before_sysctl() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::exiting_with(1);

        let err = apply(&plan(), &sys(), &exec, &journal).unwrap_err();

        assert!(
            matches!(err, crate::RemedyError::CommandFailed { .. }),
            "{err}"
        );
        assert_eq!(exec.calls().len(), 1);
    }

    #[test]
    fn a_hand_edited_record_marking_it_undoable_is_still_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let exec = FakeExecutor::new();
        let forged = UndoPlan {
            id: 1,
            check_id: "page-cache".into(),
            steps: vec![Step::DropCaches],
            skipped: vec![],
        };

        let err = undo(&forged, &sys(), &exec, &journal).unwrap_err();

        assert!(matches!(err, crate::RemedyError::CannotUndo(_)), "{err}");
        assert!(exec.calls().is_empty());
    }
}
