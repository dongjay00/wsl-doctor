//! Fake system implementations for tests (enable the `testing` feature from other crates).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::sys::{Fs, System};

/// In-memory filesystem: path → contents, or path → error kind.
#[derive(Default)]
pub struct FakeFs {
    files: HashMap<PathBuf, Result<String, io::ErrorKind>>,
}

impl FakeFs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_file(mut self, path: impl Into<PathBuf>, contents: impl Into<String>) -> Self {
        self.files.insert(path.into(), Ok(contents.into()));
        self
    }

    pub fn with_error(mut self, path: impl Into<PathBuf>, kind: io::ErrorKind) -> Self {
        self.files.insert(path.into(), Err(kind));
        self
    }

    pub fn into_system(self) -> System {
        System { fs: Box::new(self) }
    }
}

impl Fs for FakeFs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        match self.files.get(path) {
            Some(Ok(contents)) => Ok(contents.clone()),
            Some(Err(kind)) => Err(io::Error::from(*kind)),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
}
