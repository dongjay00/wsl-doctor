//! The journal is not trusted: anyone who can write it as the user could
//! otherwise make `undo` write any file or change any git key under `sudo`.
//! Before a fix from the journal is undone or judged, every step must be one
//! that a V1 fix writes. Keep this in step with `fixes/`.

use std::path::PathBuf;

use probe::{Probed, System};

use crate::error::RemedyError;
use crate::journal::Journal;
use crate::plan::{GitScope, Step};

/// Refuses fix `id` unless every step is one wsl-doctor writes. Asks Windows
/// for the profile only if there is a file step.
pub(crate) fn check_steps(
    id: u64,
    steps: &[Step],
    sys: &System,
    journal: &Journal,
) -> Result<(), RemedyError> {
    let mut profile = None;
    for step in steps {
        if let Err(reason) = check_step(step, sys, &mut profile) {
            return Err(RemedyError::UntrustedJournal {
                id,
                reason,
                journal: journal.path(),
            });
        }
    }
    Ok(())
}

fn check_step(
    step: &Step,
    sys: &System,
    profile: &mut Option<Result<PathBuf, String>>,
) -> Result<(), String> {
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
                (GitScope::Local, Some(repo)) if repo.is_absolute() => Ok(()),
                (GitScope::Local, _) => {
                    Err("a local git step needs an absolute repository path".into())
                }
                (_, Some(_)) => Err("only a local git step names a repository".into()),
                (_, None) => Ok(()),
            }
        }
        // wslconfig-memory: only `.wslconfig` in the current Windows profile.
        Step::EditFile { path, .. } => {
            let profile = profile.get_or_insert_with(|| match probe::windows_profile(sys) {
                Probed::Ok(dir) => Ok(dir.join(".wslconfig")),
                Probed::Unavailable { reason } => Err(reason),
            });
            match profile {
                Ok(wslconfig) if path == wslconfig => Ok(()),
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
        Step::DropCaches => Ok(()),
    }
}
