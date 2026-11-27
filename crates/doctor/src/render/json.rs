//! Machine-readable report. Takes no language: the output never depends on locale.

use probe::StaticSnapshot;
use serde::Serialize;

use crate::finding::{Finding, Severity};
use crate::report::Report;

#[derive(Serialize)]
struct JsonReport<'a> {
    findings: &'a [Finding],
    summary: Summary,
    snapshot: &'a StaticSnapshot,
}

#[derive(Serialize)]
struct Summary {
    warn: usize,
    info: usize,
    unknown: usize,
    ok: usize,
}

/// Renders `report` and the `snapshot` it came from as pretty-printed JSON:
/// `{"findings": [...], "summary": {...}, "snapshot": {...}}`.
pub fn render_json(report: &Report, snapshot: &StaticSnapshot) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&JsonReport {
        findings: &report.findings,
        summary: Summary {
            warn: report.count(Severity::Warn),
            info: report.count(Severity::Info),
            unknown: report.count(Severity::Unknown),
            ok: report.count(Severity::Ok),
        },
        snapshot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{all_checks, healthy_snapshot};
    use crate::finding::{EvidenceValue, Finding, Fix, Severity};
    use crate::render::{Lang, message};

    fn sample_report() -> Report {
        Report {
            findings: vec![
                Finding::new("vhdx-bloat", Severity::Warn)
                    .outcome("bloated")
                    .evidence("vhdx_file_size", EvidenceValue::Bytes(162_636_234_752))
                    .evidence("root_disk_used", EvidenceValue::Bytes(98_123_481_088))
                    .evidence("ratio", EvidenceValue::Ratio(1.66))
                    .fix(Fix::WindowsScript),
                Finding::new("page-cache", Severity::Info)
                    .outcome("large-cache")
                    .evidence("cache_percent", EvidenceValue::Percent(38.0))
                    .evidence("reclaim_enabled", EvidenceValue::Bool(false))
                    .fix(Fix::InWsl),
                Finding::new("git-autocrlf", Severity::Ok)
                    .evidence("autocrlf", EvidenceValue::Text("input".into())),
                Finding::unknown("mnt-c-repo", "`git` timeout after 2s"),
            ],
        }
    }

    fn json_value() -> serde_json::Value {
        serde_json::from_str(&render_json(&sample_report(), &healthy_snapshot()).unwrap()).unwrap()
    }

    #[test]
    fn json_shape() {
        // The raw text, so the snapshot shows the real key order.
        insta::assert_snapshot!(render_json(&sample_report(), &healthy_snapshot()).unwrap());
    }

    #[test]
    fn severity_and_fix_are_snake_case_and_evidence_is_an_object() {
        let json = json_value();
        let warn = &json["findings"][0];

        assert_eq!(warn["severity"], "warn");
        assert_eq!(warn["fix"], "windows_script");
        assert_eq!(warn["evidence"]["vhdx_file_size"], 162_636_234_752u64);
        assert_eq!(warn["evidence"]["ratio"], 1.66);
        assert_eq!(json["findings"][1]["evidence"]["reclaim_enabled"], false);
        assert_eq!(
            json["findings"][3]["unknown_reason"],
            "`git` timeout after 2s"
        );
    }

    #[test]
    fn evidence_keys_keep_the_order_the_check_added_them() {
        let text = render_json(&sample_report(), &healthy_snapshot()).unwrap();

        let a = text.find("vhdx_file_size").unwrap();
        let b = text.find("root_disk_used").unwrap();
        let c = text.find("\"ratio\"").unwrap();
        assert!(a < b && b < c);
    }

    #[test]
    fn summary_counts_each_severity() {
        let json = json_value();

        assert_eq!(
            json["summary"],
            serde_json::json!({"warn": 1, "info": 1, "unknown": 1, "ok": 1})
        );
    }

    #[test]
    fn snapshot_is_embedded_as_probe_serializes_it() {
        let snapshot = healthy_snapshot();
        let json = json_value();

        assert_eq!(json["snapshot"], serde_json::to_value(&snapshot).unwrap());
    }

    #[test]
    fn json_contains_no_human_text_in_any_language() {
        let report = crate::run_all(&healthy_snapshot());
        let text = render_json(&report, &healthy_snapshot()).unwrap();

        for check in all_checks() {
            for outcome in check.outcomes() {
                for lang in Lang::ALL {
                    if let Some(msg) = message(check.id(), outcome.name, lang) {
                        assert!(
                            !text.contains(msg.summary),
                            "{lang:?} text in JSON: {}",
                            msg.summary
                        );
                    }
                }
            }
        }
    }
}
