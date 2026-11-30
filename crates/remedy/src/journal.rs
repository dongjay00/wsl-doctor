//! Append-only record of fixes. Each line is one event; a fix's state is the
//! last event with its id. The `pending` event carries the steps, which hold
//! the before/after state and so double as the backup.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::RemedyError;
use crate::plan::Step;

const FILE: &str = "journal.jsonl";

/// The state directory: `$XDG_STATE_HOME/wsl-doctor`, else `$HOME/.local/state/wsl-doctor`.
pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    match (
        xdg_state_home.filter(|v| !v.is_empty()),
        home.filter(|v| !v.is_empty()),
    ) {
        (Some(xdg), _) => Some(Path::new(xdg).join("wsl-doctor")),
        (None, Some(home)) => Some(Path::new(home).join(".local/state/wsl-doctor")),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Pending,
    Applied,
    Failed,
    Undone,
}

/// One journal line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub event: EventKind,
    /// Seconds since the Unix epoch.
    pub time: u64,
    /// Set on `pending` events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoable: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// The journal in a state directory.
pub struct Journal {
    dir: PathBuf,
}

impl Journal {
    /// Opens (creating with mode 0700 if needed) the journal in `dir`.
    pub fn open(dir: &Path) -> Result<Self, RemedyError> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|source| RemedyError::Journal {
                path: dir.to_owned(),
                source,
            })?;
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    /// The journal in `dir`, without creating anything (for previews and
    /// reads: a missing directory just means an empty journal).
    pub fn at(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
        }
    }

    /// Every event, in order. Fails on the first unreadable line.
    pub fn events(&self) -> Result<Vec<Event>, RemedyError> {
        let text = match std::fs::read_to_string(self.path()) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(RemedyError::Journal {
                    path: self.path(),
                    source,
                });
            }
        };
        text.lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(i, line)| {
                serde_json::from_str(line).map_err(|err| RemedyError::CorruptJournal {
                    line: i + 1,
                    reason: err.to_string(),
                })
            })
            .collect()
    }

    /// Appends one event and flushes it to disk.
    pub fn append(&self, event: &Event) -> Result<(), RemedyError> {
        let path = self.path();
        let err = |source| RemedyError::Journal {
            path: path.clone(),
            source,
        };
        let mut line = serde_json::to_string(event).map_err(|e| err(std::io::Error::other(e)))?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600) // a new file is private; the steps may hold .wslconfig contents
            .open(&path)
            .map_err(err)?;
        // A file created by an older version (or by hand) is made private too.
        let private = std::fs::Permissions::from_mode(0o600);
        if file.metadata().map_err(err)?.permissions().mode() & 0o777 != 0o600 {
            file.set_permissions(private).map_err(err)?;
        }
        file.write_all(line.as_bytes()).map_err(err)?;
        file.sync_all().map_err(err)
    }

    /// The id of a fix whose last event is `pending`, if any.
    pub fn pending(&self) -> Result<Option<u64>, RemedyError> {
        Ok(pending_in(&self.events()?))
    }

    /// The next unused id.
    pub fn next_id(&self) -> Result<u64, RemedyError> {
        Ok(self.events()?.iter().map(|e| e.id).max().unwrap_or(0) + 1)
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(FILE)
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The fix in `events` whose last event is `pending`, if any.
pub(crate) fn pending_in(events: &[Event]) -> Option<u64> {
    let mut last: std::collections::BTreeMap<u64, EventKind> = Default::default();
    for e in events {
        last.insert(e.id, e.event);
    }
    last.into_iter()
        .find(|(_, kind)| *kind == EventKind::Pending)
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::GitScope;

    fn pending(id: u64) -> Event {
        Event {
            id,
            event: EventKind::Pending,
            time: 1,
            check_id: Some("git-autocrlf".into()),
            undoable: Some(true),
            steps: vec![Step::SetGitConfig {
                scope: GitScope::Global,
                repo: None,
                key: "core.autocrlf".into(),
                from: Some("true".into()),
                to: "input".into(),
            }],
        }
    }

    fn done(id: u64, event: EventKind) -> Event {
        Event {
            id,
            event,
            time: 2,
            check_id: None,
            undoable: None,
            steps: vec![],
        }
    }

    #[test]
    fn state_dir_prefers_xdg_state_home() {
        assert_eq!(
            state_dir(Some("/x"), Some("/home/u")),
            Some("/x/wsl-doctor".into())
        );
        assert_eq!(
            state_dir(None, Some("/home/u")),
            Some("/home/u/.local/state/wsl-doctor".into())
        );
        assert_eq!(
            state_dir(Some(""), Some("/home/u")),
            Some("/home/u/.local/state/wsl-doctor".into())
        );
        assert_eq!(state_dir(None, None), None);
    }

    #[test]
    fn open_creates_a_private_directory() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state/wsl-doctor");

        Journal::open(&dir).unwrap();

        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn the_journal_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();

        journal.append(&pending(1)).unwrap();

        let mode = std::fs::metadata(journal.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn an_existing_world_readable_journal_is_made_private_on_the_next_write() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        std::fs::write(journal.path(), "").unwrap();
        std::fs::set_permissions(journal.path(), std::fs::Permissions::from_mode(0o644)).unwrap();

        journal.append(&pending(1)).unwrap();

        let mode = std::fs::metadata(journal.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn events_round_trip_in_order_including_steps() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();

        journal.append(&pending(1)).unwrap();
        journal.append(&done(1, EventKind::Applied)).unwrap();

        assert_eq!(
            journal.events().unwrap(),
            vec![pending(1), done(1, EventKind::Applied)]
        );
    }

    #[test]
    fn an_empty_or_missing_journal_has_no_events_and_starts_at_one() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();

        assert!(journal.events().unwrap().is_empty());
        assert_eq!(journal.next_id().unwrap(), 1);
        assert_eq!(journal.pending().unwrap(), None);
    }

    #[test]
    fn pending_is_a_fix_whose_last_event_is_pending() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        journal.append(&pending(1)).unwrap();
        journal.append(&done(1, EventKind::Applied)).unwrap();
        journal.append(&pending(2)).unwrap();

        assert_eq!(journal.pending().unwrap(), Some(2));
        assert_eq!(journal.next_id().unwrap(), 3);
    }

    #[test]
    fn an_unreadable_line_is_reported_with_its_number() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        journal.append(&pending(1)).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(journal.path())
            .unwrap()
            .write_all(b"{not json\n")
            .unwrap();

        let err = journal.events().unwrap_err();

        assert!(
            matches!(err, RemedyError::CorruptJournal { line: 2, .. }),
            "{err}"
        );
    }
}
