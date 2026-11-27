use std::io;
use std::path::Path;

/// Filesystem access used by every probe. Real or fake.
pub trait Fs: Send + Sync {
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
}

/// The real filesystem.
pub struct RealFs;

impl Fs for RealFs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }
}

/// Handle to the system being probed.
pub struct System {
    pub fs: Box<dyn Fs>,
}

impl System {
    pub fn real() -> Self {
        Self {
            fs: Box::new(RealFs),
        }
    }
}
