use probe::StaticSnapshot;

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Severity};

/// A Windows call this slow or slower (ms) counts as slow: well above what
/// they take normally (on the development PC `cmd.exe` ~60 ms,
/// `powershell.exe` ~530 ms) and close to the 2–3 s timeouts.
const SLOW_MS: u64 = 1500;

/// How the calls into Windows went while the snapshot was taken. Not a
/// problem to fix but how far the other results can be trusted: a timed-out
/// call leaves its checks Unknown (and `check` then exits 3). Never a warning.
pub struct InteropLatency;

const EVIDENCE: &[&str] = &["slowest_program", "slowest_ms", "calls", "timeouts"];

impl Check for InteropLatency {
    fn id(&self) -> &'static str {
        "interop-latency"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "timed-out",
                evidence: EVIDENCE,
            },
            Outcome {
                name: "slow",
                evidence: EVIDENCE,
            },
            Outcome {
                name: "ok",
                evidence: EVIDENCE,
            },
            Outcome {
                name: "not-used",
                evidence: &[],
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let calls = &snapshot.interop.calls;
        // The first of the slowest, so equal times name the earlier call.
        let Some(slowest) = calls
            .iter()
            .reduce(|a, b| if b.elapsed_ms > a.elapsed_ms { b } else { a })
        else {
            return Finding::new(self.id(), Severity::Ok).outcome("not-used");
        };
        let timeouts = calls.iter().filter(|c| c.timed_out).count() as u64;
        let finding = if timeouts > 0 {
            Finding::new(self.id(), Severity::Info).outcome("timed-out")
        } else if slowest.elapsed_ms >= SLOW_MS {
            Finding::new(self.id(), Severity::Info).outcome("slow")
        } else {
            Finding::new(self.id(), Severity::Ok)
        };
        finding
            .evidence(
                "slowest_program",
                EvidenceValue::Text(slowest.program.clone()),
            )
            .evidence("slowest_ms", EvidenceValue::Millis(slowest.elapsed_ms))
            .evidence("calls", EvidenceValue::Count(calls.len() as u64))
            .evidence("timeouts", EvidenceValue::Count(timeouts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::{InteropCall, InteropCalls, StaticSnapshot};

    fn call(program: &str, elapsed_ms: u64, timed_out: bool) -> InteropCall {
        InteropCall {
            program: program.into(),
            elapsed_ms,
            timed_out,
        }
    }

    fn run(calls: Vec<InteropCall>) -> crate::finding::Finding {
        let f = InteropLatency.run(&StaticSnapshot {
            interop: InteropCalls { calls },
            ..healthy_snapshot()
        });
        assert_declared(&InteropLatency, &f);
        f
    }

    #[test]
    fn slow_from_one_and_a_half_seconds() {
        let at = |ms| {
            run(vec![
                call("cmd.exe", 60, false),
                call("powershell.exe", ms, false),
            ])
        };

        assert_eq!(at(1499).outcome, "ok");
        assert_eq!(at(1500).outcome, "slow");
        assert_eq!(at(1501).outcome, "slow");
    }

    #[test]
    fn a_timeout_is_reported_even_when_fast_otherwise() {
        let f = run(vec![
            call("cmd.exe", 2000, true),
            call("powershell.exe", 500, false),
        ]);

        assert_eq!(f.outcome, "timed-out");
    }

    /// Information about the results, not a problem to fix: never a warning.
    #[test]
    fn everything_is_info_or_ok_without_a_fix() {
        let timed_out = run(vec![call("cmd.exe", 2000, true)]);
        let slow = run(vec![call("cmd.exe", 1600, false)]);
        let ok = run(vec![call("cmd.exe", 60, false)]);

        assert_eq!(
            (timed_out.severity, timed_out.fix),
            (Severity::Info, Fix::None)
        );
        assert_eq!((slow.severity, slow.fix), (Severity::Info, Fix::None));
        assert_eq!(ok.severity, Severity::Ok);
    }

    #[test]
    fn no_windows_call_is_not_used() {
        let f = run(vec![]);

        assert_eq!((f.outcome, f.severity), ("not-used", Severity::Ok));
        assert!(f.evidence.is_empty());
    }

    #[test]
    fn evidence_names_the_slowest_call_and_counts() {
        let f = run(vec![
            call("cmd.exe", 2000, true),
            call("powershell.exe", 3000, true),
            call("cmd.exe", 70, false),
        ]);
        let get = |k: &str| {
            f.evidence
                .iter()
                .find(|e| e.key == k)
                .map(|e| e.value.clone())
        };

        assert_eq!(
            get("slowest_program"),
            Some(EvidenceValue::Text("powershell.exe".into()))
        );
        assert_eq!(get("slowest_ms"), Some(EvidenceValue::Millis(3000)));
        assert_eq!(get("calls"), Some(EvidenceValue::Count(3)));
        assert_eq!(get("timeouts"), Some(EvidenceValue::Count(2)));
    }

    /// This PC on 2026-12-02: cmd.exe 107 ms, powershell.exe 544 ms.
    #[test]
    fn this_machine_is_ok() {
        let f = run(vec![
            call("cmd.exe", 107, false),
            call("powershell.exe", 544, false),
        ]);

        assert_eq!(f.outcome, "ok");
    }
}
