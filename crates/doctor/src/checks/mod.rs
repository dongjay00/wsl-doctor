//! The V1 checks. Each is a pure function of a [`StaticSnapshot`].

mod git_autocrlf;
mod interop_latency;
mod mnt_c_repo;
mod page_cache;
mod swap_usage;
mod vhdx_bloat;
mod wslconfig_memory;

pub use git_autocrlf::GitAutocrlf;
pub use interop_latency::InteropLatency;
pub use mnt_c_repo::MntCRepo;
pub use page_cache::PageCache;
pub use swap_usage::SwapUsage;
pub use vhdx_bloat::VhdxBloat;
pub use wslconfig_memory::WslconfigMemory;

use probe::StaticSnapshot;

use crate::finding::Finding;

/// One diagnosis over a snapshot. Must not touch the system.
pub trait Check {
    /// Stable kebab-case id, e.g. `"vhdx-bloat"`.
    fn id(&self) -> &'static str;
    /// Every outcome `run` can produce (besides the generic `"unknown"`), with the
    /// evidence keys always present for it. Message templates may use only those keys.
    fn outcomes(&self) -> &'static [Outcome];
    fn run(&self, snapshot: &StaticSnapshot) -> Finding;
}

/// A declared outcome of a check and the evidence keys it always carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub name: &'static str,
    pub evidence: &'static [&'static str],
}

/// Asserts that `finding` matches what `check` declares in [`Check::outcomes`].
#[cfg(test)]
pub(crate) fn assert_declared(check: &dyn Check, finding: &Finding) {
    assert_eq!(finding.check_id, check.id());
    if finding.outcome == "unknown" {
        return;
    }
    let declared = check
        .outcomes()
        .iter()
        .find(|o| o.name == finding.outcome)
        .unwrap_or_else(|| panic!("{}: undeclared outcome {:?}", check.id(), finding.outcome));
    for key in declared.evidence {
        assert!(
            finding.evidence.iter().any(|e| e.key == *key),
            "{}/{}: declared evidence {key:?} missing",
            check.id(),
            finding.outcome
        );
    }
}

/// Every check, in report order.
pub fn all_checks() -> Vec<Box<dyn Check>> {
    vec![
        Box::new(MntCRepo),
        Box::new(PageCache),
        Box::new(SwapUsage),
        Box::new(WslconfigMemory),
        Box::new(GitAutocrlf),
        Box::new(VhdxBloat),
        Box::new(InteropLatency),
    ]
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
        interop: Default::default(),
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
            "[wsl2]\nmemory=8GB\n[experimental]\nautoMemoryReclaim=gradual\n",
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
