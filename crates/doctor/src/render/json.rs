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
    use crate::checks::healthy_snapshot;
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
                    .fix(Fix::None),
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
        assert_eq!(warn["fix"], "none");
        assert_eq!(json["findings"][1]["fix"], "in_wsl");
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

    /// A snapshot on which every check warns, so every non-ok message is exercised.
    fn troubled_snapshot() -> StaticSnapshot {
        use probe::{DiskUsage, GitSettings, MemInfo, Probed, VhdxInfo, WorkLocation, WslConfig};
        const GIB: u64 = 1 << 30;
        StaticSnapshot {
            memory: Probed::Ok(MemInfo {
                total: 10 * GIB,
                // Under a tenth available, with 3 of 4 GiB swap in use.
                available: GIB / 2,
                free: 0,
                cached: 5 * GIB,
                buffers: 0,
                swap_total: 4 * GIB,
                swap_free: GIB,
                sreclaimable: 0,
            }),
            root_disk: Probed::Ok(DiskUsage {
                total: 1000 * GIB,
                used: 50 * GIB,
                available: 900 * GIB,
            }),
            wslconfig: Probed::Ok(Some(WslConfig::parse(
                "[experimental]\nautoMemoryReclaim=disabled\n",
            ))),
            vhdx: Probed::Ok(VhdxInfo {
                path: "/mnt/c/x/ext4.vhdx".into(),
                file_size: 200 * GIB,
            }),
            git: Probed::Ok(GitSettings {
                autocrlf: Some("true".into()),
                eol: None,
                origin: Some("file:/home/user/.gitconfig".into()),
            }),
            work_location: WorkLocation {
                cwd: "/mnt/c/src/app".into(),
                git_root: Some("/mnt/c/src/app".into()),
                on_windows_mount: true,
            },
            interop: probe::InteropCalls {
                calls: vec![probe::InteropCall {
                    program: "powershell.exe".into(),
                    elapsed_ms: 3000,
                    timed_out: true,
                }],
            },
            ..healthy_snapshot()
        }
    }

    /// The literal parts of a template between `{placeholders}` that are long
    /// enough to be distinctive.
    fn literal_fragments(template: &str) -> Vec<&str> {
        template
            .split(['{', '}'])
            .step_by(2)
            .map(str::trim)
            .filter(|part| part.chars().count() >= 12)
            .collect()
    }

    #[test]
    fn every_check_warns_on_the_troubled_snapshot() {
        let report = crate::run_all(&troubled_snapshot());

        // interop-latency is never a warning (it says how far the others can
        // be trusted); here it reports the timed-out call.
        for f in report
            .findings
            .iter()
            .filter(|f| f.check_id != "interop-latency")
        {
            assert_eq!(
                f.severity,
                Severity::Warn,
                "{}: {:?}",
                f.check_id,
                f.outcome
            );
        }
    }

    #[test]
    fn interop_latency_reports_the_timed_out_call_on_the_troubled_snapshot() {
        let report = crate::run_all(&troubled_snapshot());

        let f = report
            .findings
            .iter()
            .find(|f| f.check_id == "interop-latency");
        assert_eq!(
            f.map(|f| (f.severity, f.outcome)),
            Some((Severity::Info, "timed-out"))
        );
    }

    #[test]
    fn json_contains_no_human_text_in_any_language() {
        for snapshot in [healthy_snapshot(), troubled_snapshot()] {
            let report = crate::run_all(&snapshot);
            let json = render_json(&report, &snapshot).unwrap();

            for f in &report.findings {
                for lang in Lang::ALL {
                    let Some(msg) = message(f.check_id, f.outcome, lang) else {
                        continue;
                    };
                    for template in [Some(msg.summary), msg.evidence, msg.action]
                        .into_iter()
                        .flatten()
                    {
                        for fragment in literal_fragments(template) {
                            assert!(
                                !json.contains(fragment),
                                "{lang:?} text in JSON: {fragment:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn literal_fragments_skip_placeholders_and_short_parts() {
        assert_eq!(
            literal_fragments("The WSL disk file is {slack} larger than the space in use."),
            ["The WSL disk file is", "larger than the space in use."]
        );
        assert!(literal_fragments("file {a}, used {b}").is_empty());
    }
}
