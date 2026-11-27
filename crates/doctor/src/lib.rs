//! WSL2 checks for wsl-doctor.
//!
//! Every check is a pure function of a [`probe::StaticSnapshot`]: this crate
//! never reads files, runs commands, or changes anything.

mod checks;
mod finding;
pub mod render;
mod report;

pub use checks::{
    Check, GitAutocrlf, MntCRepo, Outcome, PageCache, VhdxBloat, WslconfigMemory, all_checks,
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
