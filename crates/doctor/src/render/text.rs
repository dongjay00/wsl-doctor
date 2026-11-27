//! Plain-text report for terminals (no colour; safe to pipe).

use std::borrow::Cow;

use super::catalog::message;
use super::lang::Lang;
use crate::finding::{EvidenceValue, Finding, Severity};
use crate::report::Report;

const GIB: f64 = (1u64 << 30) as f64;

/// Formats one evidence value for humans: GiB with one decimal, ratios with
/// two decimals and an `x`, percentages as whole numbers.
pub fn format_value(value: &EvidenceValue) -> String {
    match value {
        EvidenceValue::Bytes(bytes) => format!("{:.1} GiB", *bytes as f64 / GIB),
        EvidenceValue::Percent(p) => format!("{p:.0}%"),
        EvidenceValue::Ratio(r) => format!("{r:.2}x"),
        EvidenceValue::Text(text) => escape_control(text).into_owned(),
        EvidenceValue::Bool(b) => b.to_string(),
    }
}

/// Renders `report` as text: Warn, then Info, Unknown, Ok, then a summary line.
pub fn render_text(report: &Report, lang: Lang) -> String {
    let mut out = String::new();
    for severity in Severity::DISPLAY_ORDER {
        for finding in report.findings.iter().filter(|f| f.severity == severity) {
            render_finding(&mut out, finding, lang);
        }
    }
    out.push('\n');
    out.push_str(&summary_line(
        report.count(Severity::Warn),
        report.count(Severity::Info),
        report.count(Severity::Unknown),
        report.count(Severity::Ok),
        lang,
    ));
    out.push('\n');
    out
}

const INDENT: &str = "        ";

fn render_finding(out: &mut String, finding: &Finding, lang: Lang) {
    let label = match finding.severity {
        Severity::Ok => "OK",
        Severity::Info => "INFO",
        Severity::Warn => "WARN",
        Severity::Unknown => "UNKNOWN",
    };
    let head = format!("{label:<8}{:<18}", finding.check_id);
    if finding.severity == Severity::Unknown {
        let reason = finding.unknown_reason.as_deref().unwrap_or("");
        out.push_str(&format!("{head}{}\n", unknown_text(reason, lang)));
        return;
    }
    match message(finding.check_id, finding.outcome, lang) {
        Some(msg) => {
            out.push_str(&format!("{head}{}\n", fill(msg.summary, finding)));
            let (evidence_label, action_label) = match lang {
                Lang::En => ("evidence: ", "action:   "),
                Lang::Ko => ("근거: ", "조치: "),
            };
            if let Some(evidence) = msg.evidence {
                out.push_str(&format!(
                    "{INDENT}{evidence_label}{}\n",
                    fill(evidence, finding)
                ));
            }
            if let Some(action) = msg.action {
                out.push_str(&format!(
                    "{INDENT}{action_label}{}\n",
                    fill(action, finding)
                ));
            }
        }
        // No catalog entry: show the raw outcome rather than nothing (or a panic).
        None => out.push_str(&format!("{head}{}\n", finding.outcome)),
    }
}

/// Replaces each `{key}` with the formatted evidence value in a single pass, so
/// text inside a value is never expanded again. Unknown keys stay as written.
fn fill(template: &str, finding: &Finding) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let key = &after[..close];
            let e = finding.evidence.iter().find(|e| e.key == key)?;
            Some((format_value(&e.value), close))
        });
        match value {
            Some((text, close)) => {
                out.push_str(&text);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Makes system-sourced text safe for a terminal: newlines, tabs and other
/// control characters (C0, DEL, C1) become visible escapes such as `\n` or
/// `\x1b`, so they cannot move the cursor, start an escape sequence, or break
/// the one-line layout.
pub fn escape_control(text: &str) -> Cow<'_, str> {
    if !text.chars().any(char::is_control) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

fn unknown_text(reason: &str, lang: Lang) -> String {
    let reason = escape_control(reason);
    match lang {
        Lang::En => format!("could not check: {reason}"),
        Lang::Ko => format!("확인할 수 없음: {reason}"),
    }
}

fn summary_line(warn: usize, info: usize, unknown: usize, ok: usize, lang: Lang) -> String {
    match lang {
        Lang::En => {
            let warnings = if warn == 1 { "warning" } else { "warnings" };
            format!("{warn} {warnings}, {info} info, {unknown} unknown, {ok} ok")
        }
        Lang::Ko => format!("경고 {warn}개, 정보 {info}개, 확인 불가 {unknown}개, 정상 {ok}개"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::Fix;

    #[test]
    fn bytes_are_shown_in_gib_with_one_decimal() {
        assert_eq!(
            format_value(&EvidenceValue::Bytes(162_636_234_752)),
            "151.5 GiB"
        );
        assert_eq!(format_value(&EvidenceValue::Bytes(0)), "0.0 GiB");
    }

    #[test]
    fn percent_is_a_whole_number_and_ratio_has_two_decimals() {
        assert_eq!(format_value(&EvidenceValue::Percent(37.6)), "38%");
        assert_eq!(format_value(&EvidenceValue::Ratio(1.6584)), "1.66x");
    }

    #[test]
    fn control_characters_in_text_evidence_are_shown_escaped() {
        // An OSC sequence (set window title) followed by a newline.
        let value = EvidenceValue::Text("a\x1b]0;x\x07\nb\tc\rd\u{7f}\u{9b}".into());

        assert_eq!(format_value(&value), r"a\x1b]0;x\x07\nb\tc\rd\x7f\x9b");
    }

    #[test]
    fn ordinary_text_including_korean_is_unchanged() {
        let value = EvidenceValue::Text("/home/사용자/proj (x) {y}".into());

        assert_eq!(format_value(&value), "/home/사용자/proj (x) {y}");
    }

    #[test]
    fn unknown_reasons_cannot_inject_control_sequences_or_lines() {
        let report = Report {
            findings: vec![Finding::unknown(
                "git-autocrlf",
                "`git` exited with Some(128): fatal: bad\n\x1b[31mred",
            )],
        };

        let text = render_text(&report, Lang::En);

        assert!(!text.contains('\x1b'), "{text:?}");
        assert!(text.contains(r"fatal: bad\n\x1b[31mred"), "{text}");
        assert_eq!(text.lines().count(), 3, "finding, blank, summary: {text}");
    }

    #[test]
    fn text_and_bool_are_shown_as_is() {
        assert_eq!(format_value(&EvidenceValue::Text("input".into())), "input");
        assert_eq!(format_value(&EvidenceValue::Bool(true)), "true");
    }

    fn sample_report() -> Report {
        Report {
            findings: vec![
                Finding::new("git-autocrlf", Severity::Ok),
                Finding::unknown("vhdx-bloat", "`powershell.exe` timeout after 3s"),
                Finding::new("mnt-c-repo", Severity::Info)
                    .outcome("on-windows-drive")
                    .evidence("cwd", EvidenceValue::Text("/mnt/c/Users/user".into())),
                Finding::new("git-autocrlf", Severity::Warn)
                    .outcome("autocrlf-true")
                    .evidence("autocrlf", EvidenceValue::Text("true".into()))
                    .evidence(
                        "origin",
                        EvidenceValue::Text("file:/home/user/.gitconfig".into()),
                    )
                    .fix(Fix::InWsl),
            ],
        }
    }

    #[test]
    fn english_report_layout() {
        insta::assert_snapshot!(render_text(&sample_report(), Lang::En));
    }

    #[test]
    fn korean_report_layout() {
        insta::assert_snapshot!(render_text(&sample_report(), Lang::Ko));
    }

    #[test]
    fn findings_are_shown_warn_info_unknown_ok() {
        let text = render_text(&sample_report(), Lang::En);

        let at = |label: &str| {
            text.lines()
                .position(|l| l.starts_with(label))
                .unwrap_or_else(|| panic!("no {label} line in {text}"))
        };
        assert!(at("WARN") < at("INFO"), "{text}");
        assert!(at("INFO") < at("UNKNOWN"), "{text}");
        assert!(at("UNKNOWN") < at("OK"), "{text}");
    }

    #[test]
    fn unknown_shows_the_reason_instead_of_a_summary() {
        let text = render_text(&sample_report(), Lang::En);

        assert!(
            text.contains("could not check: `powershell.exe` timeout after 3s"),
            "{text}"
        );
    }

    #[test]
    fn summary_line_counts_each_severity() {
        let text = render_text(&sample_report(), Lang::En);

        assert!(
            text.trim_end()
                .ends_with("1 warning, 1 info, 1 unknown, 1 ok"),
            "{text}"
        );
    }

    #[test]
    fn placeholders_inside_evidence_values_are_not_expanded_again() {
        // Evidence can carry outside text (e.g. a git config path); it must be shown verbatim.
        let finding = Finding::new("x", Severity::Warn)
            .evidence("autocrlf", EvidenceValue::Text("{origin}".into()))
            .evidence("origin", EvidenceValue::Text("/etc/gitconfig".into()));

        assert_eq!(
            fill("{autocrlf} / {origin}", &finding),
            "{origin} / /etc/gitconfig"
        );
    }

    #[test]
    fn unknown_placeholders_and_lone_braces_stay_as_written() {
        let finding = Finding::new("x", Severity::Ok).evidence("a", EvidenceValue::Bool(true));

        assert_eq!(fill("{a} {b} { } {", &finding), "true {b} { } {");
    }

    #[test]
    fn a_missing_catalog_entry_falls_back_instead_of_panicking() {
        let report = Report {
            findings: vec![Finding::new("no-such-check", Severity::Info).outcome("odd")],
        };

        let text = render_text(&report, Lang::En);

        assert!(text.contains("no-such-check"), "{text}");
        assert!(text.contains("odd"), "{text}");
    }
}
