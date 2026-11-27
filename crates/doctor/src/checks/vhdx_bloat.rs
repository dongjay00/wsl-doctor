use probe::{Probed, StaticSnapshot};

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Severity, unavailable_reason};

const GIB: u64 = 1 << 30;
/// Warn when the disk file is at least this much larger than the space in use…
const MIN_SLACK: u64 = 20 * GIB;
/// …and at least this many times the space in use (as a fraction: 3/2 = 1.5×).
const MIN_RATIO: (u64, u64) = (3, 2);

/// `ext4.vhdx` grows as files are written but never shrinks by itself, so after
/// deleting data the Windows-side file can be far larger than what WSL uses.
pub struct VhdxBloat;

const EVIDENCE: &[&str] = &["vhdx_file_size", "root_disk_used", "slack", "ratio"];

impl Check for VhdxBloat {
    fn id(&self) -> &'static str {
        "vhdx-bloat"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "bloated",
                evidence: EVIDENCE,
            },
            Outcome {
                name: "ok",
                evidence: EVIDENCE,
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let (Probed::Ok(vhdx), Probed::Ok(disk)) = (&snapshot.vhdx, &snapshot.root_disk) else {
            let reason = unavailable_reason(&snapshot.vhdx)
                .or_else(|| unavailable_reason(&snapshot.root_disk))
                .unwrap_or_default();
            return Finding::unknown(self.id(), reason);
        };
        let (file, used) = (vhdx.file_size, disk.used);
        let slack = file.saturating_sub(used);
        // Integer comparison (file / used >= 3/2) avoids float rounding at the boundary.
        let (num, den) = MIN_RATIO;
        let ratio_met = u128::from(file) * u128::from(den) >= u128::from(used) * u128::from(num);
        let bloated = slack >= MIN_SLACK && ratio_met;

        let finding = if bloated {
            // No fix: the WSL docs describe no way to shrink a VHD (see SPEC-doctor-fix-kinds).
            Finding::new(self.id(), Severity::Warn).outcome("bloated")
        } else {
            Finding::new(self.id(), Severity::Ok)
        };
        finding
            .evidence("vhdx_file_size", EvidenceValue::Bytes(file))
            .evidence("root_disk_used", EvidenceValue::Bytes(used))
            .evidence("slack", EvidenceValue::Bytes(slack))
            // Shown only; `max(1)` keeps it finite when nothing is in use.
            .evidence(
                "ratio",
                EvidenceValue::Ratio(file as f64 / used.max(1) as f64),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::{DiskUsage, Probed, VhdxInfo};

    fn sizes(file_size: u64, used: u64) -> StaticSnapshot {
        StaticSnapshot {
            vhdx: Probed::Ok(VhdxInfo {
                path: "/mnt/c/x/ext4.vhdx".into(),
                file_size,
            }),
            root_disk: Probed::Ok(DiskUsage {
                total: 1000 * GIB,
                used,
                available: 500 * GIB,
            }),
            ..healthy_snapshot()
        }
    }

    fn severity(file_size: u64, used: u64) -> Severity {
        VhdxBloat.run(&sizes(file_size, used)).severity
    }

    #[test]
    fn this_machine_is_bloated() {
        // 2026-11-27: 151.5 GiB file, 91.5 GiB used.
        let f = VhdxBloat.run(&sizes(162_636_234_752, 98_250_000_000));

        assert_eq!(f.severity, Severity::Warn);
        assert_eq!(f.outcome, "bloated");
        assert_eq!(f.fix, Fix::None, "no documented way to shrink a VHD");
    }

    #[test]
    fn slack_boundary_at_20_gib_with_a_high_ratio() {
        // used 10 GiB, so the ratio is far above 1.5 and only slack decides.
        let used = 10 * GIB;
        assert_eq!(severity(used + MIN_SLACK - 1, used), Severity::Ok);
        assert_eq!(severity(used + MIN_SLACK, used), Severity::Warn);
        assert_eq!(severity(used + MIN_SLACK + 1, used), Severity::Warn);
    }

    #[test]
    fn ratio_boundary_at_one_and_a_half_with_large_slack() {
        // used 100 GiB, so slack is far above 20 GiB and only the ratio decides.
        let used = 100 * GIB;
        assert_eq!(severity(150 * GIB - 1, used), Severity::Ok);
        assert_eq!(severity(150 * GIB, used), Severity::Warn);
        assert_eq!(severity(150 * GIB + 1, used), Severity::Warn);
    }

    #[test]
    fn one_condition_alone_is_not_enough() {
        // ratio 2.5 but slack only 15 GiB
        assert_eq!(severity(25 * GIB, 10 * GIB), Severity::Ok);
        // slack 50 GiB but ratio only 1.25
        assert_eq!(severity(250 * GIB, 200 * GIB), Severity::Ok);
    }

    #[test]
    fn file_smaller_than_used_space_is_ok() {
        assert_eq!(severity(50 * GIB, 60 * GIB), Severity::Ok);
    }

    #[test]
    fn evidence_has_sizes_slack_and_ratio() {
        let f = VhdxBloat.run(&sizes(150 * GIB, 100 * GIB));

        let get = |k: &str| {
            f.evidence
                .iter()
                .find(|e| e.key == k)
                .map(|e| e.value.clone())
        };
        assert_eq!(get("vhdx_file_size"), Some(EvidenceValue::Bytes(150 * GIB)));
        assert_eq!(get("root_disk_used"), Some(EvidenceValue::Bytes(100 * GIB)));
        assert_eq!(get("slack"), Some(EvidenceValue::Bytes(50 * GIB)));
        assert_eq!(get("ratio"), Some(EvidenceValue::Ratio(1.5)));
    }

    #[test]
    fn zero_used_space_does_not_divide_by_zero() {
        let f = VhdxBloat.run(&sizes(30 * GIB, 0));

        assert_eq!(f.severity, Severity::Warn);
        let ratio = f
            .evidence
            .iter()
            .find(|e| e.key == "ratio")
            .map(|e| e.value.clone());
        assert!(
            matches!(ratio, Some(EvidenceValue::Ratio(r)) if r.is_finite()),
            "{ratio:?}"
        );
    }

    #[test]
    fn unavailable_vhdx_or_disk_is_unknown_with_the_first_reason() {
        let no_vhdx = StaticSnapshot {
            vhdx: Probed::Unavailable {
                reason: "`powershell.exe` timeout after 3s".into(),
            },
            ..healthy_snapshot()
        };
        let no_disk = StaticSnapshot {
            root_disk: Probed::Unavailable {
                reason: "failed to read /".into(),
            },
            ..healthy_snapshot()
        };

        let f = VhdxBloat.run(&no_vhdx);
        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("`powershell.exe` timeout after 3s")
        );
        assert_eq!(
            VhdxBloat.run(&no_disk).unknown_reason.as_deref(),
            Some("failed to read /")
        );
    }

    #[test]
    fn every_finding_matches_the_declared_outcomes() {
        for (file, used) in [(150 * GIB, 100 * GIB), (50 * GIB, 60 * GIB), (30 * GIB, 0)] {
            assert_declared(&VhdxBloat, &VhdxBloat.run(&sizes(file, used)));
        }
    }
}
