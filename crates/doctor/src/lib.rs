//! WSL2 checks for wsl-doctor.
//!
//! Every check is a pure function of a [`probe::StaticSnapshot`]: this crate
//! never reads files, runs commands, or changes anything.

mod checks;
mod finding;
pub mod render;
mod report;

pub use checks::{
    Check, GitAutocrlf, InteropLatency, MntCRepo, Outcome, PageCache, SwapUsage, VhdxBloat,
    WslconfigMemory, all_checks,
};
pub use finding::{Evidence, EvidenceValue, Finding, Fix, Severity, unavailable_reason};
pub use report::Report;

/// Runs every check over `snapshot`.
pub fn run_all(snapshot: &probe::StaticSnapshot) -> Report {
    Report {
        findings: all_checks().iter().map(|c| c.run(snapshot)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::healthy_snapshot;

    #[test]
    fn run_all_runs_every_check_in_order() {
        let report = run_all(&healthy_snapshot());

        let ids: Vec<_> = report.findings.iter().map(|f| f.check_id).collect();
        let expected: Vec<_> = all_checks().iter().map(|c| c.id()).collect();
        assert_eq!(ids, expected);
    }

    /// The report order; `swap-usage` sits with the other memory check, and
    /// `interop-latency`, which explains the others, comes last.
    #[test]
    fn the_checks_and_their_order() {
        let ids: Vec<_> = all_checks().iter().map(|c| c.id()).collect();

        assert_eq!(
            ids,
            [
                "mnt-c-repo",
                "page-cache",
                "swap-usage",
                "wslconfig-memory",
                "git-autocrlf",
                "vhdx-bloat",
                "interop-latency"
            ]
        );
    }

    #[test]
    fn outside_wsl2_windows_side_checks_are_unknown_and_nothing_panics() {
        use probe::{Probed, WslEnv};
        fn off<T>() -> Probed<T> {
            Probed::Unavailable {
                reason: "Windows interop not available (not WSL2, or interop disabled)".into(),
            }
        }
        // What probe produces on plain Linux or WSL1.
        let snapshot = probe::StaticSnapshot {
            env: WslEnv {
                is_wsl2: false,
                interop_enabled: false,
                distro_name: None,
                kernel_release: "6.8.0-45-generic".into(),
            },
            windows_profile: off(),
            wslconfig: Probed::Unavailable {
                reason: "Windows profile directory unavailable".into(),
            },
            vhdx: off(),
            ..healthy_snapshot()
        };

        let report = run_all(&snapshot);

        let severity = |id: &str| {
            report
                .findings
                .iter()
                .find(|f| f.check_id == id)
                .map(|f| f.severity)
        };
        for id in ["wslconfig-memory", "vhdx-bloat"] {
            assert_eq!(severity(id), Some(Severity::Unknown), "{id}");
        }
        // The healthy fixture's cache is small, so page-cache needs no .wslconfig.
        for id in ["mnt-c-repo", "page-cache", "git-autocrlf"] {
            assert_eq!(severity(id), Some(Severity::Ok), "{id}");
        }
        assert_eq!(report.exit_code(), 3, "incomplete: some checks are Unknown");
        let en = render::render_text(&report, render::Lang::En);
        let ko = render::render_text(&report, render::Lang::Ko);
        assert_eq!(en.matches("could not check").count(), 2, "{en}");
        assert_eq!(ko.matches("확인할 수 없음").count(), 2, "{ko}");
        assert!(render::render_json(&report, &snapshot).is_ok());
    }

    #[test]
    fn checks_and_rendering_take_well_under_ten_milliseconds() {
        let snapshot = healthy_snapshot();
        let started = std::time::Instant::now();

        let report = run_all(&snapshot);
        let _ = render::render_text(&report, render::Lang::Ko);
        let _ = render::render_json(&report, &snapshot).unwrap();

        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(10),
            "{elapsed:?}"
        );
    }

    #[test]
    fn healthy_snapshot_has_no_warnings() {
        let report = run_all(&healthy_snapshot());

        assert!(
            report.findings.iter().all(|f| f.severity == Severity::Ok),
            "{:#?}",
            report.findings
        );
        assert_eq!(report.exit_code(), 0);
    }
}
