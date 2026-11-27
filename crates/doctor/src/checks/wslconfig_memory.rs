use probe::{Probed, StaticSnapshot, WslConfig};

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Fix, Severity};

/// The reclaim setting's value as written. The WSL docs place it under
/// `[experimental]` only; a copy under `[wsl2]` is ignored rather than guessed at.
fn reclaim_value(config: &WslConfig) -> Option<&str> {
    config.get("experimental", "autoMemoryReclaim")
}

/// Without automatic memory reclaim WSL holds on to cached memory instead of
/// returning it to Windows; without a `memory` limit it may take up to half of
/// Windows memory.
pub struct WslconfigMemory;

/// `true` only when `.wslconfig` explicitly disables automatic memory reclaim.
///
/// Per the WSL docs the setting lives in `[experimental]`, the default is
/// `dropCache`, and unknown values act like `dropCache` — so only `disabled`
/// turns it off. The docs give no case rule, so the value is compared ignoring case.
pub(crate) fn reclaim_disabled(config: &WslConfig) -> bool {
    reclaim_value(config).is_some_and(|v| v.eq_ignore_ascii_case("disabled"))
}

impl Check for WslconfigMemory {
    fn id(&self) -> &'static str {
        "wslconfig-memory"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "reclaim-disabled",
                evidence: &["reclaim"],
            },
            Outcome {
                name: "no-memory-limit",
                evidence: &[],
            },
            Outcome {
                name: "ok",
                evidence: &["memory"],
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let config = match &snapshot.wslconfig {
            Probed::Ok(config) => config.as_ref(),
            Probed::Unavailable { reason } => return Finding::unknown(self.id(), reason),
        };
        // No file at all: reclaim keeps its default (on), and there is no memory limit.
        let Some(config) = config else {
            return no_memory_limit(self.id());
        };
        if reclaim_disabled(config) {
            let value = reclaim_value(config).unwrap_or("disabled");
            return Finding::new(self.id(), Severity::Warn)
                .outcome("reclaim-disabled")
                .evidence("reclaim", EvidenceValue::Text(value.to_owned()))
                .fix(Fix::WindowsScript);
        }
        // An empty `memory=` is ignored by WSL (the default applies), so it is no limit.
        match config.get("wsl2", "memory").filter(|m| !m.is_empty()) {
            Some(memory) => Finding::new(self.id(), Severity::Ok)
                .evidence("memory", EvidenceValue::Text(memory.to_owned())),
            None => no_memory_limit(self.id()),
        }
    }
}

fn no_memory_limit(id: &'static str) -> Finding {
    Finding::new(id, Severity::Info)
        .outcome("no-memory-limit")
        .fix(Fix::WindowsScript)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::Probed;

    /// The development machine's real `.wslconfig` (no autoMemoryReclaim, memory=12GB).
    const THIS_MACHINE: &str = include_str!("../../../probe/tests/fixtures/wslconfig.ini");

    fn with_config(text: &str) -> StaticSnapshot {
        StaticSnapshot {
            wslconfig: Probed::Ok(Some(WslConfig::parse(text))),
            ..healthy_snapshot()
        }
    }

    fn evidence(f: &Finding, key: &str) -> Option<EvidenceValue> {
        f.evidence
            .iter()
            .find(|e| e.key == key)
            .map(|e| e.value.clone())
    }

    #[test]
    fn only_an_explicit_disabled_turns_reclaim_off() {
        for (text, disabled) in [
            ("[experimental]\nautoMemoryReclaim=disabled\n", true),
            ("[experimental]\nautoMemoryReclaim=Disabled\n", true),
            // Only [experimental] counts; the docs do not place this key under [wsl2].
            ("[wsl2]\nautoMemoryReclaim=disabled\n", false),
            ("[experimental]\nautoMemoryReclaim=gradual\n", false),
            ("[experimental]\nautoMemoryReclaim=dropCache\n", false),
            ("[experimental]\nautoMemoryReclaim=something-else\n", false),
            ("[experimental]\nautoMemoryReclaim=\n", false),
            ("[wsl2]\nmemory=8GB\n", false),
        ] {
            assert_eq!(
                reclaim_disabled(&WslConfig::parse(text)),
                disabled,
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_reclaim_key_under_wsl2_is_ignored() {
        let text = "[wsl2]\nmemory=8GB\nautoMemoryReclaim=disabled\n";

        let f = WslconfigMemory.run(&with_config(text));

        assert_eq!(
            f.severity,
            Severity::Ok,
            "WSL reads this key from [experimental] only"
        );
    }

    #[test]
    fn an_empty_memory_value_counts_as_no_limit() {
        let f = WslconfigMemory.run(&with_config("[wsl2]\nmemory=\n"));

        assert_eq!(f.severity, Severity::Info);
        assert_eq!(f.outcome, "no-memory-limit");
    }

    #[test]
    fn disabled_reclaim_is_a_warning_with_the_value_as_evidence() {
        let f = WslconfigMemory.run(&with_config(
            "[wsl2]\nmemory=8GB\n[experimental]\nautoMemoryReclaim=disabled\n",
        ));

        assert_eq!(f.severity, Severity::Warn);
        assert_eq!(f.outcome, "reclaim-disabled");
        assert_eq!(
            evidence(&f, "reclaim"),
            Some(EvidenceValue::Text("disabled".into()))
        );
        assert_eq!(f.fix, Fix::WindowsScript);
    }

    #[test]
    fn disabled_reclaim_takes_priority_over_a_missing_memory_limit() {
        let f = WslconfigMemory.run(&with_config("[experimental]\nautoMemoryReclaim=disabled\n"));

        assert_eq!(f.outcome, "reclaim-disabled");
    }

    #[test]
    fn missing_memory_limit_is_info() {
        let f = WslconfigMemory.run(&with_config("[experimental]\nautoMemoryReclaim=gradual\n"));

        assert_eq!(f.severity, Severity::Info);
        assert_eq!(f.outcome, "no-memory-limit");
        assert_eq!(f.fix, Fix::WindowsScript);
    }

    #[test]
    fn a_missing_wslconfig_file_is_info_because_reclaim_defaults_on() {
        let snapshot = StaticSnapshot {
            wslconfig: Probed::Ok(None),
            ..healthy_snapshot()
        };

        let f = WslconfigMemory.run(&snapshot);

        assert_eq!(f.severity, Severity::Info);
        assert_eq!(f.outcome, "no-memory-limit");
    }

    #[test]
    fn this_machines_config_is_ok() {
        let f = WslconfigMemory.run(&with_config(THIS_MACHINE));

        assert_eq!(f.severity, Severity::Ok);
        assert_eq!(
            evidence(&f, "memory"),
            Some(EvidenceValue::Text("12GB".into()))
        );
        assert_eq!(f.fix, Fix::None);
    }

    #[test]
    fn unavailable_wslconfig_is_unknown() {
        let snapshot = StaticSnapshot {
            wslconfig: Probed::Unavailable {
                reason: "Windows profile directory unavailable".into(),
            },
            ..healthy_snapshot()
        };

        let f = WslconfigMemory.run(&snapshot);

        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(
            f.unknown_reason.as_deref(),
            Some("Windows profile directory unavailable")
        );
    }

    #[test]
    fn every_finding_matches_the_declared_outcomes() {
        for text in [
            "[experimental]\nautoMemoryReclaim=disabled\n",
            "[experimental]\nautoMemoryReclaim=gradual\n",
            THIS_MACHINE,
        ] {
            assert_declared(&WslconfigMemory, &WslconfigMemory.run(&with_config(text)));
        }
        let no_file = StaticSnapshot {
            wslconfig: Probed::Ok(None),
            ..healthy_snapshot()
        };
        assert_declared(&WslconfigMemory, &WslconfigMemory.run(&no_file));
    }
}
