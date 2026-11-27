use probe::{Probed, StaticSnapshot};

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Fix, Severity};

/// `core.autocrlf = true` inside WSL converts files to CRLF on checkout,
/// which breaks shell scripts and other LF-only files.
pub struct GitAutocrlf;

impl Check for GitAutocrlf {
    fn id(&self) -> &'static str {
        "git-autocrlf"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "autocrlf-true",
                evidence: &["autocrlf", "origin"],
            },
            Outcome {
                name: "ok",
                evidence: &[],
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let git = match &snapshot.git {
            Probed::Ok(git) => git,
            Probed::Unavailable { reason } => return Finding::unknown(self.id(), reason),
        };
        match git.autocrlf.as_deref() {
            Some(value) if value.eq_ignore_ascii_case("true") => {
                // The message names where the setting comes from, so `origin` is always present.
                let origin = git.origin.as_deref().unwrap_or("git config");
                Finding::new(self.id(), Severity::Warn)
                    .outcome("autocrlf-true")
                    .evidence("autocrlf", EvidenceValue::Text(value.to_owned()))
                    .evidence("origin", EvidenceValue::Text(origin.to_owned()))
                    .fix(Fix::InWsl)
            }
            Some(value) => Finding::new(self.id(), Severity::Ok)
                .evidence("autocrlf", EvidenceValue::Text(value.to_owned())),
            None => Finding::new(self.id(), Severity::Ok),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::healthy_snapshot;
    use probe::GitSettings;

    fn with_autocrlf(value: Option<&str>) -> StaticSnapshot {
        StaticSnapshot {
            git: Probed::Ok(GitSettings {
                autocrlf: value.map(Into::into),
                eol: None,
                origin: value.map(|_| "file:/home/user/.gitconfig".into()),
            }),
            ..healthy_snapshot()
        }
    }

    #[test]
    fn autocrlf_true_is_a_warning_fixable_in_wsl() {
        let f = GitAutocrlf.run(&with_autocrlf(Some("true")));

        assert_eq!(f.check_id, "git-autocrlf");
        assert_eq!(f.severity, Severity::Warn);
        assert_eq!(f.outcome, "autocrlf-true");
        assert_eq!(f.fix, Fix::InWsl);
    }

    #[test]
    fn autocrlf_true_is_case_insensitive() {
        assert_eq!(
            GitAutocrlf.run(&with_autocrlf(Some("TRUE"))).severity,
            Severity::Warn
        );
    }

    #[test]
    fn warning_carries_value_and_origin_as_evidence() {
        let f = GitAutocrlf.run(&with_autocrlf(Some("true")));

        let get = |k: &str| f.evidence.iter().find(|e| e.key == k).map(|e| &e.value);
        assert_eq!(get("autocrlf"), Some(&EvidenceValue::Text("true".into())));
        assert_eq!(
            get("origin"),
            Some(&EvidenceValue::Text("file:/home/user/.gitconfig".into()))
        );
    }

    #[test]
    fn warning_always_names_an_origin_even_if_git_did_not_report_one() {
        let snapshot = StaticSnapshot {
            git: Probed::Ok(GitSettings {
                autocrlf: Some("true".into()),
                eol: None,
                origin: None,
            }),
            ..healthy_snapshot()
        };

        let f = GitAutocrlf.run(&snapshot);

        let origin = f
            .evidence
            .iter()
            .find(|e| e.key == "origin")
            .map(|e| &e.value);
        assert_eq!(origin, Some(&EvidenceValue::Text("git config".into())));
    }

    #[test]
    fn every_finding_matches_the_declared_outcomes() {
        for value in [
            Some("true"),
            Some("TRUE"),
            Some("input"),
            Some("false"),
            None,
        ] {
            crate::checks::assert_declared(&GitAutocrlf, &GitAutocrlf.run(&with_autocrlf(value)));
        }
    }

    #[test]
    fn input_false_and_unset_are_ok() {
        for value in [Some("input"), Some("false"), None] {
            let f = GitAutocrlf.run(&with_autocrlf(value));

            assert_eq!(f.severity, Severity::Ok, "{value:?}");
            assert_eq!(f.outcome, "ok");
            assert_eq!(f.fix, Fix::None);
        }
    }

    #[test]
    fn unavailable_git_is_unknown_with_the_probe_reason() {
        let snapshot = StaticSnapshot {
            git: Probed::Unavailable {
                reason: "cannot run `git`: No such file or directory".into(),
            },
            ..healthy_snapshot()
        };

        let f = GitAutocrlf.run(&snapshot);

        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("cannot run `git`: No such file or directory")
        );
    }
}
