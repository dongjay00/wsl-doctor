use probe::{Probed, StaticSnapshot};

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Severity};

/// Swap counts as heavily used from this share of it (25/100)…
const MIN_SWAP_SHARE: (u64, u64) = (25, 100);
/// …and at least this much, so a tiny swap file does not count.
const MIN_SWAP_USED: u64 = 512 * 1024 * 1024;
/// Memory is short below this share of it available (10/100).
const SHORT_MEMORY_SHARE: (u64, u64) = (10, 100);

/// Warn when WSL is short of memory and leans on swap; Info when much swap is
/// in use but memory is available again (pages stay in swap after pressure).
/// Read-only: there is no fix, only advice.
pub struct SwapUsage;

const EVIDENCE: &[&str] = &[
    "swap_used",
    "swap_total",
    "swap_percent",
    "memory_available",
    "memory_total",
];

impl Check for SwapUsage {
    fn id(&self) -> &'static str {
        "swap-usage"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "memory-pressure",
                evidence: EVIDENCE,
            },
            Outcome {
                name: "swap-in-use",
                evidence: EVIDENCE,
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
        // A free count above the total (a torn read) means nothing in use.
        let used = mem.swap_total.saturating_sub(mem.swap_free);
        // Integer comparisons, as in page-cache: no rounding at the boundaries.
        let at_least = |part: u64, whole: u64, (num, den): (u64, u64)| {
            u128::from(part) * u128::from(den) >= u128::from(whole) * u128::from(num)
        };
        let heavy = used >= MIN_SWAP_USED && at_least(used, mem.swap_total, MIN_SWAP_SHARE);
        let short = !at_least(mem.available, mem.total, SHORT_MEMORY_SHARE);
        let finding = match (heavy, short) {
            (true, true) => Finding::new(self.id(), Severity::Warn).outcome("memory-pressure"),
            (true, false) => Finding::new(self.id(), Severity::Info).outcome("swap-in-use"),
            (false, _) => Finding::new(self.id(), Severity::Ok),
        };
        finding
            .evidence("swap_used", EvidenceValue::Bytes(used))
            .evidence("swap_total", EvidenceValue::Bytes(mem.swap_total))
            // Shown only; `max(1)` keeps it finite without swap.
            .evidence(
                "swap_percent",
                EvidenceValue::Percent(used as f64 * 100.0 / mem.swap_total.max(1) as f64),
            )
            .evidence("memory_available", EvidenceValue::Bytes(mem.available))
            .evidence("memory_total", EvidenceValue::Bytes(mem.total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::{MemInfo, Probed, StaticSnapshot};

    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;

    /// Swap `used` of `swap`, `available` of `total` memory.
    fn snapshot(swap: u64, used: u64, total: u64, available: u64) -> StaticSnapshot {
        StaticSnapshot {
            memory: Probed::Ok(MemInfo {
                total,
                available,
                free: available / 2,
                cached: 0,
                buffers: 0,
                swap_total: swap,
                swap_free: swap.saturating_sub(used),
                sreclaimable: 0,
            }),
            ..healthy_snapshot()
        }
    }

    fn outcome(swap: u64, used: u64, total: u64, available: u64) -> &'static str {
        let f = SwapUsage.run(&snapshot(swap, used, total, available));
        assert_declared(&SwapUsage, &f);
        f.outcome
    }

    /// Plenty of memory left (half), so heavy swap use is past pressure.
    const ROOMY: (u64, u64) = (100 * GIB, 50 * GIB);
    /// Little memory left (5%).
    const TIGHT: (u64, u64) = (100 * GIB, 5 * GIB);

    #[test]
    fn swap_counts_from_a_quarter_of_it() {
        let (total, available) = TIGHT;
        let swap = 8 * GIB;
        assert_eq!(outcome(swap, 2 * GIB - 1, total, available), "ok");
        assert_eq!(outcome(swap, 2 * GIB, total, available), "memory-pressure");
        assert_eq!(
            outcome(swap, 2 * GIB + 1, total, available),
            "memory-pressure"
        );
    }

    #[test]
    fn swap_counts_only_from_512_mib() {
        // A quarter of 1 GiB is 256 MiB: the 512 MiB floor decides.
        let (total, available) = TIGHT;
        assert_eq!(outcome(GIB, 512 * MIB - 1, total, available), "ok");
        assert_eq!(outcome(GIB, 512 * MIB, total, available), "memory-pressure");
    }

    #[test]
    fn pressure_is_less_than_a_tenth_of_memory_available() {
        let (swap, used, total) = (8 * GIB, 4 * GIB, 100 * GIB);
        assert_eq!(outcome(swap, used, total, 10 * GIB - 1), "memory-pressure");
        assert_eq!(outcome(swap, used, total, 10 * GIB), "swap-in-use");
        assert_eq!(outcome(swap, used, total, 10 * GIB + 1), "swap-in-use");
    }

    #[test]
    fn severities_and_no_fix() {
        let (total, available) = TIGHT;
        let warn = SwapUsage.run(&snapshot(8 * GIB, 4 * GIB, total, available));
        let (total, available) = ROOMY;
        let info = SwapUsage.run(&snapshot(8 * GIB, 4 * GIB, total, available));
        let ok = SwapUsage.run(&snapshot(8 * GIB, 0, total, available));

        assert_eq!((warn.severity, warn.fix), (Severity::Warn, Fix::None));
        assert_eq!((info.severity, info.fix), (Severity::Info, Fix::None));
        assert_eq!(ok.severity, Severity::Ok);
    }

    #[test]
    fn evidence_is_always_there() {
        let (total, available) = TIGHT;
        let f = SwapUsage.run(&snapshot(8 * GIB, 2 * GIB, total, available));
        let get = |k: &str| {
            f.evidence
                .iter()
                .find(|e| e.key == k)
                .map(|e| e.value.clone())
        };

        assert_eq!(get("swap_used"), Some(EvidenceValue::Bytes(2 * GIB)));
        assert_eq!(get("swap_total"), Some(EvidenceValue::Bytes(8 * GIB)));
        assert_eq!(get("swap_percent"), Some(EvidenceValue::Percent(25.0)));
        assert_eq!(get("memory_available"), Some(EvidenceValue::Bytes(5 * GIB)));
        assert_eq!(get("memory_total"), Some(EvidenceValue::Bytes(100 * GIB)));
    }

    /// No swap at all, or a free count above the total (a torn read):
    /// nothing in use, no division by zero, no panic.
    #[test]
    fn no_swap_or_odd_counts_are_ok() {
        let (total, available) = TIGHT;
        let none = SwapUsage.run(&snapshot(0, 0, total, available));
        let odd = SwapUsage.run(&StaticSnapshot {
            memory: Probed::Ok(MemInfo {
                total,
                available,
                free: 0,
                cached: 0,
                buffers: 0,
                swap_total: GIB,
                swap_free: 2 * GIB,
                sreclaimable: 0,
            }),
            ..healthy_snapshot()
        });
        let zero_memory = SwapUsage.run(&snapshot(8 * GIB, 4 * GIB, 0, 0));

        assert_eq!(none.outcome, "ok");
        let pct = none.evidence.iter().find(|e| e.key == "swap_percent");
        assert_eq!(
            pct.map(|e| e.value.clone()),
            Some(EvidenceValue::Percent(0.0))
        );
        assert_eq!(odd.outcome, "ok");
        assert_declared(&SwapUsage, &zero_memory);
    }

    #[test]
    fn unreadable_memory_is_unknown_with_the_reason() {
        let f = SwapUsage.run(&StaticSnapshot {
            memory: Probed::Unavailable {
                reason: "cannot read /proc/meminfo".into(),
            },
            ..healthy_snapshot()
        });

        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("cannot read /proc/meminfo")
        );
    }

    /// This PC on 2026-12-02: 8 GiB swap, none used, 7.3 of 11.7 GiB free.
    #[test]
    fn this_machine_is_ok() {
        assert_eq!(
            outcome(8 * GIB, 0, 12_249_712 * 1024, 7_666_172 * 1024),
            "ok"
        );
    }
}
