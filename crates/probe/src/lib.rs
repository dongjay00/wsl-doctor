//! Read-only system probes for wsl-doctor.
//!
//! Every probe reads through [`System`] (filesystem, command runner, environment)
//! so tests can substitute a fake system. Nothing in this crate changes system state.

mod cpu;
mod disk;
mod env;
mod error;
mod git;
mod live;
mod memory;
mod process;
mod snapshot;
mod sys;
mod vhdx;
mod windows;
mod wslconfig;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use cpu::{CpuSample, cpu_sample, parse_cpu_stat};
pub use disk::{DiskUsage, root_disk};
pub use env::{WslEnv, wsl_env};
pub use error::{ProbeError, Probed};
pub use git::{GitSettings, WorkLocation, git_settings, work_location};
pub use live::{LiveSnapshot, live_snapshot};
pub use memory::{MemInfo, memory, parse_meminfo};
pub use process::{DEFAULT_TOP_N, ProcInfo, top_processes};
pub use snapshot::{StaticSnapshot, static_snapshot};
pub use sys::{
    CommandOutput, CommandRunner, Env, Fs, FsStats, InteropCall, InteropCalls, InteropLog, RealEnv,
    RealFs, RealRunner, System,
};
pub use vhdx::{VhdxInfo, vhdx};
pub use windows::windows_profile;
pub use wslconfig::{WslConfig, wslconfig};
