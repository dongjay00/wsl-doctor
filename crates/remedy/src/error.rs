use std::io;
use std::path::PathBuf;

/// Why `apply` or `undo` stopped. When it stops before a change, nothing was changed.
#[derive(Debug, thiserror::Error)]
pub enum RemedyError {
    /// The current state is not what the plan expected; changing it now would
    /// overwrite someone else's change.
    #[error("{what} changed since the plan was made (expected {expected:?}, found {found:?})")]
    Changed {
        what: String,
        expected: Option<String>,
        found: Option<String>,
    },
    /// A previous fix was interrupted; a person must check its state first.
    #[error(
        "fix #{id} was interrupted (still pending in the journal); check it before running another"
    )]
    Pending { id: u64 },
    /// An interrupted fix whose current state matches neither what it found
    /// nor what it wrote; a person must look.
    #[error(
        "fix #{id} was interrupted and its state cannot be told ({reason}); check it by hand (journal: {})",
        journal.display()
    )]
    Unresolved {
        id: u64,
        reason: String,
        journal: PathBuf,
    },
    /// The state or the journal changed between judging an interrupted fix
    /// and recording it (another wsl-doctor may be running that fix).
    #[error(
        "fix #{id} changed while you were being asked; nothing was recorded. Run the command again"
    )]
    JudgmentChanged { id: u64 },
    /// A fix in the journal that wsl-doctor never writes (edited by hand or
    /// by someone else). Nothing was run or judged.
    #[error(
        "fix #{id} in the journal is not one wsl-doctor writes: {reason}; nothing was run. Check the journal: {}",
        journal.display()
    )]
    UntrustedJournal {
        id: u64,
        reason: String,
        journal: PathBuf,
    },
    /// The user's git reads another system file than the one `sudo git config
    /// --system` writes, so the system value cannot be judged. Nothing was run.
    #[error(
        "{var} is set, but `sudo git config --system` writes /etc/gitconfig; unset {var} and run the command again"
    )]
    GitSystemEnv { var: &'static str },
    /// A step from the journal could not be checked right now (the Windows
    /// profile is unknown, e.g. during an interop stall). Nothing was run.
    #[error("cannot check fix #{id} right now: {reason}; nothing was run, try again in a moment")]
    CannotCheckNow { id: u64, reason: String },
    /// The journal is larger than any real one (a fix records at most two
    /// 64 KiB `.wslconfig` texts); it is not read. Nothing was run.
    #[error(
        "the journal at {} is too large ({size} bytes, over {limit} bytes); nothing was run. Check it, or move it away to start a new one",
        path.display()
    )]
    JournalTooLarge {
        path: PathBuf,
        size: u64,
        limit: u64,
    },
    /// The state directory or journal file could have been planted or be
    /// changed by someone else. Nothing was read or changed.
    #[error("{} is not safe to use: {reason}; nothing was changed", path.display())]
    UnsafeState { path: PathBuf, reason: String },
    #[error("journal line {line} cannot be read: {reason}")]
    CorruptJournal { line: usize, reason: String },
    #[error("cannot write the journal at {path}: {source}")]
    Journal {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("`{program}` failed with exit code {code:?}")]
    CommandFailed { program: String, code: Option<i32> },
    #[error("cannot run `{program}`: {source}")]
    Spawn {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("cannot read the current state: {0}")]
    Read(String),
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The change was made, but `applied` could not be recorded; the fix is
    /// still pending in the journal and is judged again by the next run.
    #[error(
        "fix #{id} was applied, but the journal could not record it ({reason}); the next fix or undo will check it again (journal: {})",
        journal.display()
    )]
    AppliedNotRecorded {
        id: u64,
        reason: String,
        journal: PathBuf,
    },
    /// The change failed, and `failed` could not be recorded either.
    #[error(
        "fix #{id} failed ({error}), and the journal could not record it ({reason}); the next fix or undo will check it again (journal: {})",
        journal.display()
    )]
    FailedNotRecorded {
        id: u64,
        error: String,
        reason: String,
        journal: PathBuf,
    },
    /// The fix was reverted, but `undone` could not be recorded.
    #[error(
        "fix #{id} was undone, but the journal could not record it ({reason}); the next undo will record it (journal: {})",
        journal.display()
    )]
    UndoneNotRecorded {
        id: u64,
        reason: String,
        journal: PathBuf,
    },
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("{0} cannot be undone")]
    CannotUndo(&'static str),
    /// A step produced no command line; a bug in wsl-doctor, not the system.
    #[error("internal error: a step produced an empty command line")]
    EmptyCommand,
}
