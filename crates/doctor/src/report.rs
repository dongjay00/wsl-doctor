use crate::finding::{Finding, Severity};

/// All findings of one run, in check order.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    /// `1` if any finding is `Warn`, otherwise `0`. Info and Unknown are not failures.
    pub fn exit_code(&self) -> i32 {
        i32::from(self.count(Severity::Warn) > 0)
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
    fn info_and_unknown_exit_zero() {
        assert_eq!(
            report(&[Severity::Ok, Severity::Info, Severity::Unknown]).exit_code(),
            0
        );
    }

    #[test]
    fn empty_report_exits_zero() {
        assert_eq!(report(&[]).exit_code(), 0);
    }
}
