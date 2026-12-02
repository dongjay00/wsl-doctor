//! The journal is not trusted: anyone who can write it as the user could
//! otherwise make `undo` write any file or change any git key under `sudo`.
//! Before a fix from the journal is undone or judged, every step must be one
//! that a V1 fix writes. Keep this in step with `fixes/`.
//!
//! What is checked is also what is used: the steps come back with the file
//! path wsl-doctor computed, not the journal's spelling of it.

use std::path::PathBuf;

use probe::{Probed, System};

use crate::error::RemedyError;
use crate::journal::{Event, EventKind, Journal};
use crate::plan::{GitScope, Step};

/// Refuses the fix recorded in `fix` (its `pending` event) unless it has the
/// shape its fix writes and every step is one wsl-doctor writes, and returns
/// the steps to use. Asks Windows for the profile only if there is a file step.
pub(crate) fn check_steps(
    fix: &Event,
    sys: &System,
    journal: &Journal,
) -> Result<Vec<Step>, RemedyError> {
    let refuse = |reason| RemedyError::UntrustedJournal {
        id: fix.id,
        reason,
        journal: journal.path(),
    };
    check_shape(fix).map_err(refuse)?;
    // A file step is checked against the Windows profile. Not knowing it
    // (an interop stall) says nothing about the journal: refuse for now.
    let mut profile = None;
    if fix.steps.iter().any(|s| matches!(s, Step::EditFile { .. })) {
        match probe::windows_profile(sys) {
            Probed::Ok(dir) => profile = Some(Ok(dir.join(".wslconfig"))),
            Probed::Unavailable { reason } => {
                return Err(RemedyError::CannotCheckNow {
                    id: fix.id,
                    reason: format!(
                        "the Windows profile is unknown ({reason}), so the file it edits cannot be checked"
                    ),
                });
            }
        }
    }
    fix.steps
        .iter()
        .map(|step| check_step(step, sys, &mut profile).map_err(refuse))
        .collect()
}

/// Each fix writes one fixed shape (see `fixes/`): `git-autocrlf` one git
/// step, `wslconfig-memory` one file step (both undoable), `page-cache` one
/// cache drop (not undoable). Anything else under any label is refused.
/// `undo` and the judging of an interrupted fix still handle several steps on
/// purpose: that is a property of the fix kinds, checked here, not of them.
fn check_shape(fix: &Event) -> Result<(), String> {
    let Some(check_id) = fix.check_id.as_deref() else {
        return Err("it names no fix".into());
    };
    let fits = match (check_id, fix.steps.as_slice()) {
        ("git-autocrlf", [Step::SetGitConfig { .. }])
        | ("wslconfig-memory", [Step::EditFile { .. }]) => fix.undoable == Some(true),
        ("page-cache", [Step::DropCaches]) => fix.undoable == Some(false),
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(format!(
            "its {} step(s) are not what the {check_id:?} fix writes",
            fix.steps.len()
        ))
    }
}

/// The `pending` record of fix `id`. 0.1.0 never reuses an id, so a second
/// one is refused rather than picking either.
pub(crate) fn pending_record<'a>(
    events: &'a [Event],
    id: u64,
    journal: &Journal,
) -> Result<Option<&'a Event>, RemedyError> {
    let mut records = events
        .iter()
        .filter(|e| e.id == id && e.event == EventKind::Pending);
    let first = records.next();
    if records.next().is_some() {
        return Err(RemedyError::UntrustedJournal {
            id,
            reason: "it has more than one pending record".into(),
            journal: journal.path(),
        });
    }
    Ok(first)
}

/// The step to use, or why it is not one wsl-doctor writes.
fn check_step(
    step: &Step,
    sys: &System,
    profile: &mut Option<Result<PathBuf, String>>,
) -> Result<Step, String> {
    match step {
        // git-autocrlf: `true` (any case) becomes `input`, nothing else.
        Step::SetGitConfig {
            scope,
            repo,
            key,
            from,
            to,
        } => {
            if key != "core.autocrlf" {
                return Err(format!("it changes the git key `{key}`"));
            }
            if to != "input"
                || !from
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            {
                return Err(format!("it changes core.autocrlf from {from:?} to {to:?}"));
            }
            match (scope, repo) {
                (GitScope::Local, Some(repo)) if repo.is_absolute() => Ok(step.clone()),
                (GitScope::Local, _) => {
                    Err("a local git step needs an absolute repository path".into())
                }
                (_, Some(_)) => Err("only a local git step names a repository".into()),
                (_, None) => Ok(step.clone()),
            }
        }
        // wslconfig-memory: only `.wslconfig` in the current Windows profile.
        Step::EditFile {
            path,
            before,
            after,
        } => {
            let profile = profile.get_or_insert_with(|| match probe::windows_profile(sys) {
                Probed::Ok(dir) => Ok(dir.join(".wslconfig")),
                Probed::Unavailable { reason } => Err(reason),
            });
            match profile {
                Ok(wslconfig) if path == wslconfig => {
                    crate::fixes::wslconfig_memory::check_recorded_edit(before.as_deref(), after)?;
                    Ok(Step::EditFile {
                        path: wslconfig.clone(),
                        before: before.clone(),
                        after: after.clone(),
                    })
                }
                Ok(wslconfig) => Err(format!(
                    "it edits {}, not {}",
                    path.display(),
                    wslconfig.display()
                )),
                Err(reason) => Err(format!(
                    "the Windows profile is unknown ({reason}), so the file it edits cannot be checked"
                )),
            }
        }
        // page-cache: nothing to restore; undo skips it anyway.
        Step::DropCaches => Ok(Step::DropCaches),
    }
}
