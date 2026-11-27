//! Read-only system probes for wsl-doctor.
//!
//! Every probe reads through the [`Fs`] trait so tests can substitute a fake system.
//! Nothing in this crate changes system state.

mod error;
mod memory;
mod sys;
mod windows;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use error::{ProbeError, Probed};
pub use memory::{MemInfo, memory, parse_meminfo};
pub use sys::{CommandOutput, CommandRunner, Fs, RealFs, RealRunner, System};
pub use windows::windows_profile;
