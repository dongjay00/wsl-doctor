use std::path::Path;

use crate::error::{ProbeError, Probed};
use crate::sys::{FsStats, System};

/// Usage of the root filesystem, in bytes. Matches `df -B1 /`:
/// `used = total - free` (free includes root-reserved blocks), and
/// `available` is what unprivileged users can still write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DiskUsage {
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

impl From<FsStats> for DiskUsage {
    fn from(st: FsStats) -> Self {
        let bytes = |blocks: u64| blocks.saturating_mul(st.fragment_size);
        Self {
            total: bytes(st.blocks),
            used: bytes(st.blocks.saturating_sub(st.blocks_free)),
            available: bytes(st.blocks_available),
        }
    }
}

/// `statvfs("/")` as [`DiskUsage`].
pub fn root_disk(sys: &System) -> Probed<DiskUsage> {
    let root = Path::new("/");
    sys.fs
        .statvfs(root)
        .map(DiskUsage::from)
        .map_err(|source| ProbeError::Io {
            path: root.to_path_buf(),
            source,
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFs;

    // Real `stat -f /` values from the development machine (2026-11-27).
    const REAL: FsStats = FsStats {
        fragment_size: 4096,
        blocks: 263_940_717,
        blocks_free: 240_047_791,
        blocks_available: 226_621_923,
    };

    #[test]
    fn converts_blocks_to_bytes_like_df() {
        let usage = DiskUsage::from(REAL);

        assert_eq!(usage.total, 263_940_717 * 4096);
        assert_eq!(usage.used, (263_940_717 - 240_047_791) * 4096);
        assert_eq!(usage.available, 226_621_923 * 4096);
    }

    #[test]
    fn used_is_total_minus_free_not_minus_available() {
        let usage = DiskUsage::from(FsStats {
            fragment_size: 1024,
            blocks: 100,
            blocks_free: 30,
            blocks_available: 20,
        });

        assert_eq!(usage.used, 70 * 1024);
        assert_eq!(usage.available, 20 * 1024);
    }

    #[test]
    fn inconsistent_counts_do_not_underflow() {
        let usage = DiskUsage::from(FsStats {
            fragment_size: 4096,
            blocks: 10,
            blocks_free: 11,
            blocks_available: 11,
        });

        assert_eq!(usage.used, 0);
    }

    #[test]
    fn root_disk_uses_statvfs_of_root() {
        let sys = FakeFs::new().with_statvfs("/", REAL).into_system();

        assert_eq!(root_disk(&sys), Probed::Ok(DiskUsage::from(REAL)));
    }

    #[test]
    fn statvfs_failure_is_unavailable() {
        let sys = FakeFs::new().into_system();

        let Probed::Unavailable { reason } = root_disk(&sys) else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains('/'), "{reason}");
    }

    #[test]
    #[ignore = "calls the real statvfs and df"]
    fn real_system_root_disk_matches_df() {
        let Probed::Ok(usage) = root_disk(&System::real()) else {
            panic!("root_disk unavailable");
        };
        let df = std::process::Command::new("df")
            .args(["-B1", "--output=size,used,avail", "/"])
            .output()
            .unwrap();
        let text = String::from_utf8(df.stdout).unwrap();
        let nums: Vec<u64> = text
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();

        eprintln!("probe {usage:?}\ndf    {nums:?}");
        let within_1pct = |a: u64, b: u64| a.abs_diff(b) <= b / 100;
        assert!(within_1pct(usage.total, nums[0]));
        assert!(within_1pct(usage.used, nums[1]));
        assert!(within_1pct(usage.available, nums[2]));
    }
}
