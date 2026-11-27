//! The V1 checks. Each is a pure function of a [`StaticSnapshot`].

mod git_autocrlf;

pub use git_autocrlf::GitAutocrlf;

use probe::StaticSnapshot;

use crate::finding::Finding;

/// One diagnosis over a snapshot. Must not touch the system.
pub trait Check {
    /// Stable kebab-case id, e.g. `"vhdx-bloat"`.
    fn id(&self) -> &'static str;
    fn run(&self, snapshot: &StaticSnapshot) -> Finding;
}

/// Every V1 check, in report order.
pub fn all_checks() -> Vec<Box<dyn Check>> {
    vec![Box::new(GitAutocrlf)]
}

/// A snapshot where every probe item is available and healthy. Tests change
/// only the fields they care about.
#[cfg(test)]
pub(crate) fn healthy_snapshot() -> StaticSnapshot {
    use probe::{
        DiskUsage, GitSettings, MemInfo, Probed, VhdxInfo, WorkLocation, WslConfig, WslEnv,
    };
    const GIB: u64 = 1 << 30;
    StaticSnapshot {
        env: WslEnv {
            is_wsl2: true,
            interop_enabled: true,
            distro_name: Some("Ubuntu-24.04".into()),
            kernel_release: "6.18.33.2-microsoft-standard-WSL2".into(),
        },
        memory: Probed::Ok(MemInfo {
            total: 12 * GIB,
            available: 8 * GIB,
            free: 6 * GIB,
            cached: GIB,
            buffers: 0,
            swap_total: 8 * GIB,
            swap_free: 8 * GIB,
            sreclaimable: 0,
        }),
        root_disk: Probed::Ok(DiskUsage {
            total: 1000 * GIB,
            used: 100 * GIB,
            available: 850 * GIB,
        }),
        windows_profile: Probed::Ok("/mnt/c/Users/user".into()),
        wslconfig: Probed::Ok(Some(WslConfig::parse(
            "[wsl2]\nmemory=8GB\nautoMemoryReclaim=gradual\n",
        ))),
        vhdx: Probed::Ok(VhdxInfo {
            path: "/mnt/c/Users/user/AppData/Local/wsl/x/ext4.vhdx".into(),
            file_size: 110 * GIB,
        }),
        git: Probed::Ok(GitSettings {
            autocrlf: None,
            eol: None,
            origin: None,
        }),
        work_location: WorkLocation {
            cwd: "/home/user/proj".into(),
            git_root: Some("/home/user/proj".into()),
            on_windows_mount: false,
        },
    }
}
