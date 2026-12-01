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

/// The state directory: `$XDG_STATE_HOME/wsl-doctor`, else
/// `$HOME/.local/state/wsl-doctor`. A relative `XDG_STATE_HOME` is invalid
/// (XDG Base Directory spec) and ignored.
pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    match (
        xdg_state_home.filter(|v| Path::new(v).is_absolute()),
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
        check_dir(dir, euid())?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|source| RemedyError::Journal {
                path: dir.to_owned(),
                source,
            })?;
        check_dir(dir, euid())?;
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
        check_dir(&self.dir, euid())?;
        let path = self.path();
        let read = no_follow(OpenOptions::new().read(true))
            .open(&path)
            .and_then(|mut file| {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut file, &mut text).map(|_| text)
            });
        let text = match read {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(file_error(path, source)),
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
        check_dir(&self.dir, euid())?;
        let path = self.path();
        let err = |source| RemedyError::Journal {
            path: path.clone(),
            source,
        };
        let mut line = serde_json::to_string(event).map_err(|e| err(std::io::Error::other(e)))?;
        line.push('\n');
        let mut file = no_follow(
            OpenOptions::new().create(true).append(true).mode(0o600), // a new file is private; the steps may hold .wslconfig contents
        )
        .open(&path)
        .map_err(|source| file_error(path.clone(), source))?;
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

/// The effective user: the state directory must belong to it.
fn euid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Refuses a state directory others could have planted or can change: a
/// symbolic link, not a directory, owned by another user than `euid`, or
/// writable by group or others. A missing directory is fine (nothing there).
fn check_dir(dir: &Path, euid: u32) -> Result<(), RemedyError> {
    use std::os::unix::fs::MetadataExt;
    let refuse = |reason: String| RemedyError::UnsafeState {
        path: dir.to_owned(),
        reason,
    };
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(RemedyError::Journal {
                path: dir.to_owned(),
                source,
            });
        }
    };
    if meta.file_type().is_symlink() {
        return Err(refuse("it is a symbolic link".into()));
    }
    if !meta.is_dir() {
        return Err(refuse("it is not a directory".into()));
    }
    if meta.uid() != euid {
        return Err(refuse(format!(
            "it is owned by user {}, not by you ({euid})",
            meta.uid()
        )));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(refuse(format!(
            "group or others can write to it (mode {:o})",
            meta.mode() & 0o777
        )));
    }
    Ok(())
}

/// `O_NOFOLLOW` for `custom_flags`. The flag is a small positive bit, so the
/// conversion is exact; the assertion makes the compiler check that.
const NO_FOLLOW: i32 = {
    let bits = rustix::fs::OFlags::NOFOLLOW.bits();
    assert!(bits > 0 && bits <= i32::MAX as u32);
    bits as i32
};

/// Opens without following a symbolic link at the last path component.
fn no_follow(options: &mut OpenOptions) -> &mut OpenOptions {
    options.custom_flags(NO_FOLLOW)
}

/// A journal file error; a link (refused by `no_follow`) is reported as such.
fn file_error(path: PathBuf, source: std::io::Error) -> RemedyError {
    if source.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) {
        RemedyError::UnsafeState {
            path,
            reason: "it is a symbolic link".into(),
        }
    } else {
        RemedyError::Journal { path, source }
    }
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

    /// The XDG spec: a relative value is invalid and ignored.
    #[test]
    fn a_relative_xdg_state_home_is_ignored() {
        assert_eq!(
            state_dir(Some("rel/state"), Some("/home/u")),
            Some("/home/u/.local/state/wsl-doctor".into())
        );
        assert_eq!(state_dir(Some("rel/state"), None), None);
    }

    fn event(id: u64) -> Event {
        Event {
            id,
            event: EventKind::Pending,
            time: 1,
            check_id: Some("git-autocrlf".into()),
            undoable: Some(true),
            steps: vec![],
        }
    }

    /// Every way in (create, read, append) refuses `dir`, and nothing is
    /// written under it.
    fn assert_refused(dir: &Path) {
        let journal = Journal::at(dir);
        let errors = [
            Journal::open(dir).err(),
            journal.events().err(),
            journal.append(&event(1)).err(),
        ];
        for err in errors {
            assert!(
                matches!(err, Some(RemedyError::UnsafeState { .. })),
                "{err:?}"
            );
        }
    }

    #[test]
    fn a_state_directory_that_is_a_link_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = tmp.path().join("state");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        assert_refused(&link);
        let err = Journal::open(&link).err().unwrap();
        assert!(err.to_string().contains("symbolic link"), "{err}");
        assert!(
            std::fs::read_dir(&real).unwrap().next().is_none(),
            "nothing written"
        );
    }

    #[test]
    fn a_state_directory_others_can_write_to_is_refused() {
        for mode in [0o777, 0o770, 0o702] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("state");
            std::fs::create_dir(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();

            assert_refused(&dir);
            assert!(!dir.join(FILE).exists(), "{mode:o}: nothing written");
        }
    }

    #[test]
    fn a_state_directory_owned_by_someone_else_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mine = rustix::process::geteuid().as_raw();

        let err = check_dir(tmp.path(), mine + 1).unwrap_err();

        assert!(matches!(err, RemedyError::UnsafeState { .. }), "{err}");
        assert!(err.to_string().contains("owned by"), "{err}");
        check_dir(tmp.path(), mine).unwrap();
    }

    #[test]
    fn a_journal_file_that_is_a_link_is_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        let journal = Journal::open(&dir).unwrap();
        let target = tmp.path().join("target");
        std::fs::write(&target, "keep\n").unwrap();
        std::os::unix::fs::symlink(&target, journal.path()).unwrap();

        let read = journal.events().unwrap_err();
        let write = journal.append(&event(1)).unwrap_err();

        assert!(matches!(read, RemedyError::UnsafeState { .. }), "{read}");
        assert!(matches!(write, RemedyError::UnsafeState { .. }), "{write}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep\n");
    }

    /// A private directory made by 0.1.0 (or by `open`) keeps working.
    #[test]
    fn a_private_state_directory_is_used_as_before() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        let journal = Journal::open(&dir).unwrap();

        journal.append(&event(1)).unwrap();

        assert_eq!(journal.events().unwrap(), vec![event(1)]);
        assert_eq!(
            Journal::at(&tmp.path().join("missing")).events().unwrap(),
            vec![]
        );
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
