use probe::{Probed, StaticSnapshot};

use super::wslconfig_memory::reclaim_disabled;
use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Fix, Severity, unavailable_reason};

/// Warn when cache takes at least this share of WSL memory (as a fraction: 30/100)…
const MIN_SHARE: (u64, u64) = (30, 100);

/// …and automatic reclaim is disabled: then Linux keeps the page cache and the
/// WSL VM does not give that memory back to Windows.
pub struct PageCache;

/// Always present. `reclaim_enabled` is added too whenever the reclaim state is known
/// (always for `large-cache`; for `ok` it is unknown if .wslconfig was unreadable).
const EVIDENCE: &[&str] = &["cache_bytes", "memory_total", "cache_percent"];
const LARGE_CACHE_EVIDENCE: &[&str] = &[
    "cache_bytes",
    "memory_total",
    "cache_percent",
    "reclaim_enabled",
];

impl Check for PageCache {
    fn id(&self) -> &'static str {
        "page-cache"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "large-cache",
                evidence: LARGE_CACHE_EVIDENCE,
            },
            Outcome {
                name: "ok",
                evidence: EVIDENCE,
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let mem = match &snapshot.memory {
            Probed::Ok(mem) => mem,
            Probed::Unavailable { reason } => return Finding::unknown(self.id(), reason),
        };
        let cache = mem
            .cached
            .saturating_add(mem.buffers)
            .saturating_add(mem.sreclaimable);
        // Integer comparison (cache / total >= 30/100) avoids float rounding at the boundary.
        let (num, den) = MIN_SHARE;
        let large = u128::from(cache) * u128::from(den) >= u128::from(mem.total) * u128::from(num);

        // `None` when .wslconfig is unreadable: we do not guess the reclaim state.
        let reclaim_on = match &snapshot.wslconfig {
            Probed::Ok(Some(config)) => Some(!reclaim_disabled(config)),
            Probed::Ok(None) => Some(true), // no file: the default (dropCache) applies
            Probed::Unavailable { .. } => None,
        };
        let finding = match (large, reclaim_on) {
            (true, Some(false)) => Finding::new(self.id(), Severity::Warn)
                .outcome("large-cache")
                .fix(Fix::InWsl),
            // A large cache is only a problem if reclaim is off, which we cannot tell.
            (true, None) => {
                let reason = unavailable_reason(&snapshot.wslconfig).unwrap_or_default();
                return Finding::unknown(self.id(), reason);
            }
            // Small cache, or reclaim on: fine either way.
            _ => Finding::new(self.id(), Severity::Ok),
        };
        let finding = finding
            .evidence("cache_bytes", EvidenceValue::Bytes(cache))
            .evidence("memory_total", EvidenceValue::Bytes(mem.total))
            // Shown only; `max(1)` keeps it finite if total is 0.
            .evidence(
                "cache_percent",
                EvidenceValue::Percent(cache as f64 * 100.0 / mem.total.max(1) as f64),
            );
        match reclaim_on {
            Some(on) => finding.evidence("reclaim_enabled", EvidenceValue::Bool(on)),
            None => finding,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::{MemInfo, Probed, WslConfig};

    const GIB: u64 = 1 << 30;
    const DISABLED: &str = "[experimental]\nautoMemoryReclaim=disabled\n";

    /// `cache` split over Cached/Buffers/SReclaimable to prove all three count.
    fn snapshot(total: u64, cache: u64, wslconfig: Option<&str>) -> StaticSnapshot {
        StaticSnapshot {
            memory: Probed::Ok(MemInfo {
                total,
                available: total / 2,
                free: 0,
                cached: cache - cache / 4 - cache / 8,
                buffers: cache / 8,
                swap_total: 0,
                swap_free: 0,
                sreclaimable: cache / 4,
            }),
            wslconfig: Probed::Ok(wslconfig.map(WslConfig::parse)),
            ..healthy_snapshot()
        }
    }

    fn severity(total: u64, cache: u64, wslconfig: Option<&str>) -> Severity {
        PageCache.run(&snapshot(total, cache, wslconfig)).severity
    }

    #[test]
    fn thirty_percent_boundary_when_reclaim_is_disabled() {
        let total = 100 * GIB;
        assert_eq!(severity(total, 30 * GIB - 1, Some(DISABLED)), Severity::Ok);
        assert_eq!(severity(total, 30 * GIB, Some(DISABLED)), Severity::Warn);
        assert_eq!(
            severity(total, 30 * GIB + 1, Some(DISABLED)),
            Severity::Warn
        );
    }

    #[test]
    fn large_cache_is_fine_when_reclaim_is_on() {
        let total = 100 * GIB;
        for wslconfig in [
            Some("[experimental]\nautoMemoryReclaim=gradual\n"),
            Some("[wsl2]\nmemory=8GB\n"),
            None,
        ] {
            assert_eq!(
                severity(total, 90 * GIB, wslconfig),
                Severity::Ok,
                "{wslconfig:?}"
            );
        }
    }

    #[test]
    fn this_machine_is_ok() {
        // 2026-11-27: 11.7 GiB total, 4.4 GiB cache (38%), reclaim at its default.
        let config = include_str!("../../../probe/tests/fixtures/wslconfig.ini");
        let f = PageCache.run(&snapshot(12_249_708 * 1024, 4_700_000_000, Some(config)));

        assert_eq!(f.severity, Severity::Ok);
    }

    #[test]
    fn warning_is_fixable_in_wsl_with_cache_evidence() {
        let f = PageCache.run(&snapshot(100 * GIB, 40 * GIB, Some(DISABLED)));

        assert_eq!(f.outcome, "large-cache");
        assert_eq!(f.fix, Fix::InWsl);
        let get = |k: &str| {
            f.evidence
                .iter()
                .find(|e| e.key == k)
                .map(|e| e.value.clone())
        };
        assert_eq!(get("cache_bytes"), Some(EvidenceValue::Bytes(40 * GIB)));
        assert_eq!(get("memory_total"), Some(EvidenceValue::Bytes(100 * GIB)));
        assert_eq!(get("cache_percent"), Some(EvidenceValue::Percent(40.0)));
        assert_eq!(get("reclaim_enabled"), Some(EvidenceValue::Bool(false)));
    }

    #[test]
    fn zero_total_memory_does_not_divide_by_zero() {
        let f = PageCache.run(&StaticSnapshot {
            memory: Probed::Ok(MemInfo {
                total: 0,
                available: 0,
                free: 0,
                cached: 0,
                buffers: 0,
                swap_total: 0,
                swap_free: 0,
                sreclaimable: 0,
            }),
            ..snapshot(GIB, GIB, Some(DISABLED))
        });

        let pct = f
            .evidence
            .iter()
            .find(|e| e.key == "cache_percent")
            .map(|e| e.value.clone());
        assert!(
            matches!(pct, Some(EvidenceValue::Percent(p)) if p.is_finite()),
            "{pct:?}"
        );
    }

    #[test]
    fn unavailable_memory_is_unknown() {
        let no_memory = StaticSnapshot {
            memory: Probed::Unavailable {
                reason: "failed to read /proc/meminfo".into(),
            },
            ..healthy_snapshot()
        };

        let f = PageCache.run(&no_memory);

        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("failed to read /proc/meminfo")
        );
    }

    #[test]
    fn large_cache_with_unavailable_wslconfig_is_unknown() {
        let snapshot = StaticSnapshot {
            wslconfig: Probed::Unavailable {
                reason: "Windows profile directory unavailable".into(),
            },
            ..snapshot(100 * GIB, 40 * GIB, None)
        };

        let f = PageCache.run(&snapshot);

        assert_eq!(
            f.severity,
            Severity::Unknown,
            "reclaim state decides, and it is unknown"
        );
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("Windows profile directory unavailable")
        );
    }

    #[test]
    fn small_cache_is_ok_even_when_wslconfig_is_unavailable() {
        // Below 30% the reclaim setting cannot change the result.
        let snapshot = StaticSnapshot {
            wslconfig: Probed::Unavailable {
                reason: "Windows profile directory unavailable".into(),
            },
            ..snapshot(100 * GIB, 10 * GIB, None)
        };

        let f = PageCache.run(&snapshot);

        assert_eq!(f.severity, Severity::Ok);
        assert_declared(&PageCache, &f);
    }

    #[test]
    fn every_finding_matches_the_declared_outcomes() {
        for (cache, cfg) in [
            (40 * GIB, Some(DISABLED)),
            (10 * GIB, Some(DISABLED)),
            (90 * GIB, None),
        ] {
            assert_declared(&PageCache, &PageCache.run(&snapshot(100 * GIB, cache, cfg)));
        }
    }
}
