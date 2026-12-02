use crate::finding::{Finding, Severity};

/// All findings of one run, in check order.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    /// `1` if any finding is `Warn`; otherwise `3` if any is `Unknown` (the
    /// results are incomplete, e.g. Windows did not answer); otherwise `0`.
    /// Info is not a failure. (`2` is the binary's own failure.)
    pub fn exit_code(&self) -> i32 {
        if self.count(Severity::Warn) > 0 {
            1
        } else if self.count(Severity::Unknown) > 0 {
            3
        } else {
            0
        }
    }

    /// How many findings have `severity`.
    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == severity)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(severities: &[Severity]) -> Report {
        Report {
            findings: severities.iter().map(|&s| Finding::new("x", s)).collect(),
        }
    }

    #[test]
    fn any_warn_exits_one() {
        assert_eq!(report(&[Severity::Ok, Severity::Warn]).exit_code(), 1);
    }

    #[test]
    fn info_alone_exits_zero() {
        assert_eq!(report(&[Severity::Ok, Severity::Info]).exit_code(), 0);
    }

    /// Spec interop-latency C: something could not be checked, so the
    /// results are incomplete; a warning still wins.
    #[test]
    fn unknown_without_a_warning_exits_three() {
        assert_eq!(
            report(&[Severity::Ok, Severity::Info, Severity::Unknown]).exit_code(),
            3
        );
        assert_eq!(report(&[Severity::Unknown, Severity::Warn]).exit_code(), 1);
    }

    #[test]
    fn empty_report_exits_zero() {
        assert_eq!(report(&[]).exit_code(), 0);
    }
}
