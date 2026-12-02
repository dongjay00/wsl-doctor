//! Append-only record of fixes. Each line is one event; a fix's state is the
//! last event with its id. The `pending` event carries the steps, which hold
//! the before/after state and so double as the backup.

use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::RemedyError;
use crate::plan::Step;

const FILE: &str = "journal.jsonl";

/// The largest journal read: far above any real one, small enough to read
/// into memory without thinking twice.
const MAX_JOURNAL: u64 = 4 * 1024 * 1024;

/// The state directory: `$XDG_STATE_HOME/wsl-doctor`, else
/// `$HOME/.local/state/wsl-doctor`. A relative value of either is ignored
/// (XDG Base Directory spec): it would depend on the current directory.
pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    let absolute = |v: &&str| Path::new(v).is_absolute();
    match (xdg_state_home.filter(absolute), home.filter(absolute)) {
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
        open_dir(dir, euid())?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|source| RemedyError::Journal {
                path: dir.to_owned(),
                source,
            })?;
        open_dir(dir, euid())?;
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

    /// Every event, in order. Fails on the first unreadable line, and on a
    /// journal over [`MAX_JOURNAL`] bytes (not read).
    pub fn events(&self) -> Result<Vec<Event>, RemedyError> {
        self.events_up_to(MAX_JOURNAL)
    }

    /// [`events`](Self::events) with `limit` in bytes. Reads at most one byte
    /// past it, so a file that grows meanwhile is not read whole either.
    fn events_up_to(&self, limit: u64) -> Result<Vec<Event>, RemedyError> {
        use std::io::Read;
        let Some(file) = self.open_file(Access::Read, &mut || {})? else {
            return Ok(Vec::new());
        };
        let io_error = |source| RemedyError::Journal {
            path: self.path(),
            source,
        };
        let on_disk = file.metadata().map_err(io_error)?.len();
        let too_large = |size| RemedyError::JournalTooLarge {
            path: self.path(),
            size,
            limit,
        };
        // Already too large on disk: not read at all.
        if on_disk > limit {
            return Err(too_large(on_disk));
        }
        // Bytes first, so a limit inside a multi-byte character is still
        // "too large" (the file may have grown since `metadata`).
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        let read = bytes.len() as u64;
        if read > limit {
            return Err(too_large(on_disk.max(read)));
        }
        let text = String::from_utf8(bytes)
            .map_err(|err| io_error(std::io::Error::new(std::io::ErrorKind::InvalidData, err)))?;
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
        self.append_with(event, &mut || {})
    }

    /// `append`, running `between` after the directory is checked and before
    /// the journal is opened in it (tests swap the directory there).
    fn append_with(&self, event: &Event, between: &mut dyn FnMut()) -> Result<(), RemedyError> {
        let path = self.path();
        let err = |source| RemedyError::Journal {
            path: path.clone(),
            source,
        };
        let mut line = serde_json::to_string(event).map_err(|e| err(std::io::Error::other(e)))?;
        line.push('\n');
        let Some(mut file) = self.open_file(Access::Append, between)? else {
            return Err(err(std::io::ErrorKind::NotFound.into()));
        };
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

    /// Opens the journal inside the checked, opened state directory (`openat`),
    /// so the directory checked is the one used, never following a link and
    /// only if it is a regular file. `None` if the directory or (for reading)
    /// the file does not exist.
    fn open_file(
        &self,
        access: Access,
        between: &mut dyn FnMut(),
    ) -> Result<Option<File>, RemedyError> {
        use rustix::fs::{FileType, Mode, OFlags};
        use rustix::io::Errno;
        let path = self.path();
        let refuse = |reason: &str| RemedyError::UnsafeState {
            path: path.clone(),
            reason: reason.into(),
        };
        let Some(dir) = open_dir(&self.dir, euid())? else {
            return Ok(None);
        };
        between();
        // NONBLOCK: opening a FIFO must not wait for its other end.
        let common = OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let flags = match access {
            Access::Read => common | OFlags::RDONLY,
            // A new file is private: the steps may hold .wslconfig contents.
            Access::Append => common | OFlags::WRONLY | OFlags::APPEND | OFlags::CREATE,
        };
        let fd = match rustix::fs::openat(&dir, FILE, flags, Mode::from_raw_mode(0o600)) {
            Ok(fd) => fd,
            Err(Errno::NOENT) if access == Access::Read => return Ok(None),
            Err(Errno::LOOP) => return Err(refuse("it is a symbolic link")),
            Err(Errno::ISDIR | Errno::NXIO) => return Err(refuse("it is not a regular file")),
            Err(err) => {
                return Err(RemedyError::Journal {
                    path,
                    source: err.into(),
                });
            }
        };
        let stat = rustix::fs::fstat(&fd).map_err(|err| RemedyError::Journal {
            path: path.clone(),
            source: err.into(),
        })?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(refuse("it is not a regular file"));
        }
        Ok(Some(File::from(fd)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Append,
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

/// Opens the state directory itself and refuses one others could have
/// planted or can change: a symbolic link, not a directory, owned by another
/// user than `euid`, or writable by group or others. The checks read the
/// opened directory (`fstat`), and callers open the journal through the
/// returned descriptor, so the path cannot be swapped in between. `None` if
/// the directory does not exist (nothing there).
fn open_dir(dir: &Path, euid: u32) -> Result<Option<OwnedFd>, RemedyError> {
    use rustix::fs::{Mode, OFlags};
    use rustix::io::Errno;
    let refuse = |reason: String| RemedyError::UnsafeState {
        path: dir.to_owned(),
        reason,
    };
    let io_error = |err: Errno| RemedyError::Journal {
        path: dir.to_owned(),
        source: err.into(),
    };
    // PATH: no read permission needed, only a handle to check and open from.
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = match rustix::fs::open(dir, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        // Refused either way; `lstat` only words the reason (with PATH, a
        // link at `dir` is opened as itself and fails DIRECTORY).
        Err(Errno::LOOP | Errno::NOTDIR) => {
            let link = std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink());
            return Err(refuse(if link {
                "it is a symbolic link".into()
            } else {
                "it is not a directory".into()
            }));
        }
        Err(err) => return Err(io_error(err)),
    };
    let stat = rustix::fs::fstat(&fd).map_err(io_error)?;
    if stat.st_uid != euid {
        return Err(refuse(format!(
            "it is owned by user {}, not by you ({euid})",
            stat.st_uid
        )));
    }
    let mode = stat.st_mode & 0o7777;
    if mode & 0o022 != 0 {
        return Err(refuse(format!(
            "group or others can write to it (mode {:o})",
            mode & 0o777
        )));
    }
    Ok(Some(fd))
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

    /// Like `XDG_STATE_HOME`: a relative `HOME` would put the journal under
    /// whatever the current directory is.
    #[test]
    fn a_relative_home_is_ignored() {
        assert_eq!(state_dir(None, Some("rel/home")), None);
        assert_eq!(state_dir(Some("rel/state"), Some("rel/home")), None);
        assert_eq!(
            state_dir(Some("/x"), Some("rel/home")),
            Some("/x/wsl-doctor".into())
        );
    }

    /// A FIFO would hang the read; a directory is not a journal either.
    #[test]
    fn a_journal_that_is_not_a_regular_file_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let fifo_dir = tmp.path().join("fifo");
        let fifo = Journal::open(&fifo_dir).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(fifo.path())
            .status()
            .unwrap();
        assert!(made.success());
        let dir_dir = tmp.path().join("dir");
        let dir = Journal::open(&dir_dir).unwrap();
        std::fs::create_dir(dir.path()).unwrap();

        for journal in [&fifo, &dir] {
            let errors = [
                journal.events().unwrap_err(),
                journal.append(&event(1)).unwrap_err(),
            ];
            for err in errors {
                assert!(matches!(err, RemedyError::UnsafeState { .. }), "{err}");
                assert!(err.to_string().contains("not a regular file"), "{err}");
            }
        }
    }

    /// The directory is checked once, opened, and the journal opened inside
    /// that opened directory: swapping the path for a link in between does
    /// not redirect the write.
    #[test]
    fn the_directory_checked_is_the_directory_written() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        let journal = Journal::open(&dir).unwrap();
        journal.append(&event(1)).unwrap();
        let moved = tmp.path().join("moved");
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();

        journal
            .append_with(&event(2), &mut || {
                std::fs::rename(&dir, &moved).unwrap();
                std::os::unix::fs::symlink(&elsewhere, &dir).unwrap();
            })
            .unwrap();

        assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
        assert_eq!(
            Journal::at(&moved).events().unwrap(),
            vec![event(1), event(2)]
        );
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

        let err = open_dir(tmp.path(), mine + 1).unwrap_err();

        assert!(matches!(err, RemedyError::UnsafeState { .. }), "{err}");
        assert!(err.to_string().contains("owned by"), "{err}");
        assert!(open_dir(tmp.path(), mine).unwrap().is_some());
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

    /// A journal larger than the limit is not read into memory; one at the
    /// limit is read as before. (A small limit stands in for 4 MiB.)
    #[test]
    fn a_journal_over_the_size_limit_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let line = format!("{}\n", serde_json::to_string(&event(1)).unwrap());
        std::fs::write(journal.path(), &line).unwrap();
        let size = line.len() as u64;

        assert_eq!(journal.events_up_to(size).unwrap(), vec![event(1)]);
        let just_over = journal.events_up_to(size - 1).unwrap_err();
        let err = journal.events_up_to(10).unwrap_err();

        assert!(matches!(just_over, RemedyError::JournalTooLarge { .. }));

        assert!(
            matches!(err, RemedyError::JournalTooLarge { size: s, .. } if s == size),
            "{err}"
        );
        assert!(err.to_string().contains("journal.jsonl"), "{err}");
    }

    /// The limit can fall inside a multi-byte character (Korean text copied
    /// into a step): still "too large", not a decoding error.
    #[test]
    fn a_limit_inside_a_multibyte_character_is_still_too_large() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        std::fs::write(journal.path(), "가나다\n").unwrap(); // 3 bytes each

        let err = journal.events_up_to(4).unwrap_err();

        assert!(
            matches!(err, RemedyError::JournalTooLarge { size: 10, .. }),
            "{err}"
        );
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
