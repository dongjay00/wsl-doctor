use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{what}: missing required key `{key}`")]
    MissingKey {
        what: &'static str,
        key: &'static str,
    },
    #[error("{what}: cannot parse line `{line}`")]
    Parse { what: &'static str, line: String },
    #[error("cannot run `{program}`: {source}")]
    Spawn {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("`{program}` timeout after {after:?}")]
    Timeout { program: String, after: Duration },
    #[error("`{program}` exited with {status:?}: {stderr}")]
    CommandFailed {
        program: String,
        status: Option<i32>,
        stderr: String,
    },
    #[error("{what}: unexpected output `{output}`")]
    UnexpectedOutput { what: &'static str, output: String },
    #[error("not available: {0}")]
    NotApplicable(String),
}

/// Outcome of a single probe. One unavailable item never fails a whole snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed<T> {
    Ok(T),
    Unavailable { reason: String },
}

impl<T> From<Result<T, ProbeError>> for Probed<T> {
    fn from(result: Result<T, ProbeError>) -> Self {
        match result {
            Ok(value) => Probed::Ok(value),
            Err(err) => Probed::Unavailable {
                reason: err.to_string(),
            },
        }
    }
}
