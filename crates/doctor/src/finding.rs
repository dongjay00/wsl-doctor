use probe::Probed;
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Ok,
    Info,
    Warn,
    /// A probe item the check needs was unavailable; nothing was judged.
    Unknown,
}

impl Severity {
    /// The order to show findings in: what needs attention first.
    /// Shared by the text report and the TUI.
    pub const DISPLAY_ORDER: [Severity; 4] = [
        Severity::Warn,
        Severity::Info,
        Severity::Unknown,
        Severity::Ok,
    ];
}

/// What kind of fix `remedy` can offer. `doctor` itself never changes anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    None,
    /// `remedy` can apply it from inside WSL (with preview, backup and undo).
    InWsl,
}

/// A measured value backing a finding, referenced by `key` from message templates.
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    pub key: &'static str,
    pub value: EvidenceValue,
}

/// Serializes as the bare value (number, string or boolean).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum EvidenceValue {
    Bytes(u64),
    /// 0–100.
    Percent(f64),
    /// A multiple, e.g. `1.66` for 1.66×.
    Ratio(f64),
    Text(String),
    Bool(bool),
    /// A duration in milliseconds.
    Millis(u64),
    /// How many of something.
    Count(u64),
}

/// The result of one check. Carries no human text: renderers look up
/// `(check_id, outcome)` in a message catalog.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub check_id: &'static str,
    pub severity: Severity,
    pub outcome: &'static str,
    /// JSON: an object `{key: value}` in the order the check added them.
    #[serde(serialize_with = "evidence_as_object")]
    pub evidence: Vec<Evidence>,
    pub fix: Fix,
    /// The probe's reason, verbatim, when `severity` is `Unknown`.
    pub unknown_reason: Option<String>,
}

impl Finding {
    /// A finding with outcome `"ok"`, no evidence and no fix; refine with the builder methods.
    pub fn new(check_id: &'static str, severity: Severity) -> Self {
        Self {
            check_id,
            severity,
            outcome: "ok",
            evidence: Vec::new(),
            fix: Fix::None,
            unknown_reason: None,
        }
    }

    /// The check could not run because a probe item was unavailable.
    pub fn unknown(check_id: &'static str, reason: &str) -> Self {
        Self {
            outcome: "unknown",
            unknown_reason: Some(reason.to_owned()),
            ..Self::new(check_id, Severity::Unknown)
        }
    }

    pub fn outcome(mut self, outcome: &'static str) -> Self {
        self.outcome = outcome;
        self
    }

    pub fn evidence(mut self, key: &'static str, value: EvidenceValue) -> Self {
        self.evidence.push(Evidence { key, value });
        self
    }

    pub fn fix(mut self, fix: Fix) -> Self {
        self.fix = fix;
        self
    }
}

fn evidence_as_object<S: Serializer>(
    evidence: &[Evidence],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(evidence.len()))?;
    for e in evidence {
        map.serialize_entry(e.key, &e.value)?;
    }
    map.end()
}

/// The reason of an unavailable probe item, if it is unavailable.
pub fn unavailable_reason<T>(probed: &Probed<T>) -> Option<&str> {
    match probed {
        Probed::Ok(_) => None,
        Probed::Unavailable { reason } => Some(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_order_puts_what_needs_attention_first() {
        assert_eq!(
            Severity::DISPLAY_ORDER,
            [
                Severity::Warn,
                Severity::Info,
                Severity::Unknown,
                Severity::Ok
            ]
        );
    }

    #[test]
    fn new_finding_defaults_to_ok_outcome_without_fix() {
        let f = Finding::new("x", Severity::Ok);

        assert_eq!(f.check_id, "x");
        assert_eq!(f.outcome, "ok");
        assert!(f.evidence.is_empty());
        assert_eq!(f.fix, Fix::None);
        assert_eq!(f.unknown_reason, None);
    }

    #[test]
    fn builder_sets_outcome_evidence_in_order_and_fix() {
        let f = Finding::new("x", Severity::Warn)
            .outcome("bad")
            .evidence("a", EvidenceValue::Bytes(1))
            .evidence("b", EvidenceValue::Bool(true))
            .fix(Fix::InWsl);

        assert_eq!(f.outcome, "bad");
        assert_eq!(
            f.evidence.iter().map(|e| e.key).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(f.fix, Fix::InWsl);
    }

    #[test]
    fn unknown_finding_keeps_the_reason_verbatim() {
        let f = Finding::unknown("x", "`git` timeout after 2s");

        assert_eq!(f.severity, Severity::Unknown);
        assert_eq!(f.outcome, "unknown");
        assert_eq!(f.unknown_reason.as_deref(), Some("`git` timeout after 2s"));
        assert_eq!(f.fix, Fix::None);
    }
}
