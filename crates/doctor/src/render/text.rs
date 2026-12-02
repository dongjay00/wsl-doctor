//! Plain-text report for terminals (no colour; safe to pipe).

use std::borrow::Cow;

use super::catalog::message;
use super::lang::Lang;
use crate::finding::{EvidenceValue, Finding, Severity};
use crate::report::Report;

const GIB: f64 = (1u64 << 30) as f64;

/// Formats one evidence value for humans: GiB with one decimal, ratios with
/// two decimals and an `x`, percentages as whole numbers, times in seconds
/// cut to a tenth.
pub fn format_value(value: &EvidenceValue) -> String {
    match value {
        EvidenceValue::Bytes(bytes) => format!("{:.1} GiB", *bytes as f64 / GIB),
        EvidenceValue::Percent(p) => format!("{p:.0}%"),
        EvidenceValue::Ratio(r) => format!("{r:.2}x"),
        EvidenceValue::Text(text) => escape_control(text).into_owned(),
        EvidenceValue::Bool(b) => b.to_string(),
        // Cut to a tenth, not rounded, so 1.45–1.49 s never shows as 1.5s.
        EvidenceValue::Millis(ms) => format!("{}.{}s", ms / 1000, ms % 1000 / 100),
        EvidenceValue::Count(n) => n.to_string(),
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
    out.push_str(&summary_line(report, lang));
    out.push('\n');
    out
}

/// One finding's text for people, with `{key}` placeholders filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingText {
    pub summary: String,
    pub evidence: Option<String>,
    pub action: Option<String>,
}

/// The text `render_text` shows for `finding`: for Unknown, the escaped reason
/// as the summary; without a catalog entry, the raw outcome.
pub fn finding_text(finding: &Finding, lang: Lang) -> FindingText {
    if finding.severity == Severity::Unknown {
        let reason = finding.unknown_reason.as_deref().unwrap_or("");
        return FindingText {
            summary: unknown_text(reason, lang),
            evidence: None,
            action: None,
        };
    }
    match message(finding.check_id, finding.outcome, lang) {
        Some(msg) => FindingText {
            summary: fill(msg.summary, finding),
            evidence: msg.evidence.map(|e| fill(e, finding)),
            action: msg.action.map(|a| fill(a, finding)),
        },
        // No catalog entry: show the raw outcome rather than nothing (or a panic).
        None => FindingText {
            summary: finding.outcome.to_owned(),
            evidence: None,
            action: None,
        },
    }
}

/// `1 warning, 0 info, 0 unknown, 4 ok` (or Korean): the last line of `render_text`.
pub fn summary_line(report: &Report, lang: Lang) -> String {
    summary_counts(
        report.count(Severity::Warn),
        report.count(Severity::Info),
        report.count(Severity::Unknown),
        report.count(Severity::Ok),
        lang,
    )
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
    let text = finding_text(finding, lang);
    out.push_str(&format!("{head}{}\n", text.summary));
    let (evidence_label, action_label) = match lang {
        Lang::En => ("evidence: ", "action:   "),
        Lang::Ko => ("근거: ", "조치: "),
    };
    if let Some(evidence) = text.evidence {
        out.push_str(&format!("{INDENT}{evidence_label}{evidence}\n"));
    }
    if let Some(action) = text.action {
        out.push_str(&format!("{INDENT}{action_label}{action}\n"));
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
/// the one-line layout. Invisible characters ([`INVISIBLE`]: bidi controls,
/// zero-width and other format characters, Hangul fillers, variation
/// selectors) become `\u{...}`, so text cannot read differently from what it
/// is. A BOM is kept as the first character, where callers handle it.
pub fn escape_control(text: &str) -> Cow<'_, str> {
    let needs_escape = |(i, c): (usize, char)| c.is_control() || is_invisible(i, c);
    if !text.char_indices().any(needs_escape) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for (i, c) in text.char_indices() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            c if is_invisible(i, c) => out.push_str(&format!("\\u{{{:x}}}", u32::from(c))),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// Characters that show nothing (or change how the text around them shows):
/// every format character (Unicode 15.0 general category Cf — bidi controls,
/// zero-width joiners and spaces, tag characters, ...), plus the Hangul
/// fillers and the variation selectors, which are not Cf but render empty.
/// Sorted, non-overlapping, inclusive.
const INVISIBLE: &[(char, char)] = &[
    ('\u{00AD}', '\u{00AD}'),
    ('\u{0600}', '\u{0605}'),
    ('\u{061C}', '\u{061C}'),
    ('\u{06DD}', '\u{06DD}'),
    ('\u{070F}', '\u{070F}'),
    ('\u{0890}', '\u{0891}'),
    ('\u{08E2}', '\u{08E2}'),
    ('\u{115F}', '\u{1160}'),
    ('\u{180E}', '\u{180E}'),
    ('\u{200B}', '\u{200F}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206F}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{FFF9}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0001}', '\u{E0001}'),
    ('\u{E0020}', '\u{E007F}'),
    ('\u{E0100}', '\u{E01EF}'),
];

/// An [`INVISIBLE`] character at byte `i`; a BOM only past byte `0`.
fn is_invisible(i: usize, c: char) -> bool {
    if c == '\u{feff}' {
        return i > 0;
    }
    INVISIBLE
        .binary_search_by(|&(first, last)| {
            if last < c {
                std::cmp::Ordering::Less
            } else if first > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn unknown_text(reason: &str, lang: Lang) -> String {
    let reason = escape_control(reason);
    match lang {
        Lang::En => format!("could not check: {reason}"),
        Lang::Ko => format!("확인할 수 없음: {reason}"),
    }
}

fn summary_counts(warn: usize, info: usize, unknown: usize, ok: usize, lang: Lang) -> String {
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
    fn times_and_counts_are_shown_plainly() {
        assert_eq!(format_value(&EvidenceValue::Millis(544)), "0.5s");
        assert_eq!(format_value(&EvidenceValue::Millis(1500)), "1.5s");
        assert_eq!(format_value(&EvidenceValue::Millis(10_049)), "10.0s");
        assert_eq!(format_value(&EvidenceValue::Count(3)), "3");
    }

    /// Times are cut, not rounded: below the 1.5 s line of `interop-latency`
    /// never reads as 1.5s.
    #[test]
    fn times_are_cut_to_a_tenth() {
        assert_eq!(format_value(&EvidenceValue::Millis(1499)), "1.4s");
        assert_eq!(format_value(&EvidenceValue::Millis(99)), "0.0s");
        assert_eq!(format_value(&EvidenceValue::Millis(568)), "0.5s");
    }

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

    /// Bidi controls can make text read differently from what it is (e.g. a
    /// path shown reversed); zero-width ones hide characters. A BOM is kept
    /// only as the first character, where the callers handle it.
    #[test]
    fn bidi_and_zero_width_characters_are_shown_escaped() {
        assert_eq!(
            escape_control("a\u{202e}b\u{202a}\u{2066}\u{2069}c"),
            r"a\u{202e}b\u{202a}\u{2066}\u{2069}c"
        );
        assert_eq!(
            escape_control("x\u{200b}\u{200f}\u{feff}y"),
            r"x\u{200b}\u{200f}\u{feff}y"
        );
        assert_eq!(escape_control("\u{feff}[wsl2]"), "\u{feff}[wsl2]");
        // Only byte 0 is the start: right after one character it is escaped.
        assert_eq!(escape_control("a\u{feff}b"), r"a\u{feff}b");
        assert_eq!(escape_control("\u{feff}\u{feff}"), "\u{feff}\\u{feff}");
        // Neighbours of the escaped ranges are left alone.
        assert_eq!(
            escape_control("\u{2029}\u{202f}\u{2065}\u{2070}\u{2010}"),
            "\u{2029}\u{202f}\u{2065}\u{2070}\u{2010}"
        );
    }

    /// Spec hardening-2 A1: every format character (Unicode 15.0 category
    /// Cf, checked against Python's `unicodedata`), the Hangul fillers and
    /// the variation selectors. Written out here apart from the code's
    /// table, so a typo in either shows.
    const SPEC_INVISIBLE: [(u32, u32); 26] = [
        (0x00AD, 0x00AD),
        (0x0600, 0x0605),
        (0x061C, 0x061C),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x115F, 0x1160),
        (0x180E, 0x180E),
        (0x200B, 0x200F),
        (0x202A, 0x202E),
        (0x2060, 0x2064),
        (0x2066, 0x206F),
        (0x3164, 0x3164),
        (0xFE00, 0xFE0F),
        (0xFEFF, 0xFEFF),
        (0xFFA0, 0xFFA0),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0001, 0xE0001),
        (0xE0020, 0xE007F),
        (0xE0100, 0xE01EF),
    ];

    #[test]
    fn every_invisible_range_is_escaped_at_both_ends_and_not_beyond() {
        let listed = |c: u32| SPEC_INVISIBLE.iter().any(|&(a, b)| (a..=b).contains(&c));
        for &(first, last) in &SPEC_INVISIBLE {
            for c in [first, last] {
                let ch = char::from_u32(c).unwrap();
                // After `x`, so a U+FEFF is not the first character.
                assert_eq!(
                    escape_control(&format!("x{ch}")),
                    format!("x\\u{{{c:x}}}"),
                    "U+{c:04X}"
                );
            }
            for c in [first - 1, last + 1] {
                let Some(ch) = char::from_u32(c).filter(|ch| !ch.is_control()) else {
                    continue;
                };
                if listed(c) {
                    continue;
                }
                let text = format!("x{ch}");
                assert_eq!(escape_control(&text), text, "U+{c:04X} is not escaped");
            }
        }
    }

    /// The code's table is the spec's list, in order (binary search needs it
    /// sorted and non-overlapping).
    #[test]
    fn the_invisible_table_is_the_spec_list_in_order() {
        let table: Vec<(u32, u32)> = INVISIBLE
            .iter()
            .map(|&(a, b)| (u32::from(a), u32::from(b)))
            .collect();

        assert_eq!(table, SPEC_INVISIBLE);
        assert!(
            table.windows(2).all(|w| w[0].1 < w[1].0),
            "sorted, no overlap"
        );
    }

    /// Hangul text, including the jamo next to the fillers, is unchanged.
    #[test]
    fn hangul_text_next_to_the_fillers_is_unchanged() {
        for text in [
            "사용자 한글",
            "\u{1100}\u{1161}",
            "\u{3163}\u{3165}",
            "\u{ff9f}\u{ffa1}",
        ] {
            assert_eq!(escape_control(text), text);
        }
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

    /// `interop-latency` as shown, each outcome in both languages.
    #[test]
    fn interop_latency_lines_in_both_languages() {
        use crate::checks::{Check, InteropLatency, healthy_snapshot};
        use probe::{InteropCall, InteropCalls, StaticSnapshot};
        let run = |calls: &[(&str, u64, bool)]| {
            InteropLatency.run(&StaticSnapshot {
                interop: InteropCalls {
                    calls: calls
                        .iter()
                        .map(|&(program, elapsed_ms, timed_out)| InteropCall {
                            program: program.into(),
                            elapsed_ms,
                            timed_out,
                        })
                        .collect(),
                },
                ..healthy_snapshot()
            })
        };
        let report = Report {
            findings: vec![
                run(&[("cmd.exe", 2004, true), ("powershell.exe", 3010, true)]),
                run(&[("cmd.exe", 80, false), ("powershell.exe", 1720, false)]),
                run(&[("cmd.exe", 107, false), ("powershell.exe", 544, false)]),
                run(&[]),
            ],
        };

        insta::assert_snapshot!(format!(
            "{}\n{}",
            render_text(&report, Lang::En),
            render_text(&report, Lang::Ko)
        ));
    }

    /// `swap-usage` as shown: each outcome's summary, evidence and action
    /// filled from its evidence, in both languages.
    #[test]
    fn swap_usage_lines_in_both_languages() {
        use crate::checks::{Check, SwapUsage, healthy_snapshot};
        use probe::{MemInfo, Probed, StaticSnapshot};
        const GIB: u64 = 1 << 30;
        let run = |used: u64, available: u64| {
            SwapUsage.run(&StaticSnapshot {
                memory: Probed::Ok(MemInfo {
                    total: 12 * GIB,
                    available,
                    free: 0,
                    cached: 0,
                    buffers: 0,
                    swap_total: 8 * GIB,
                    swap_free: 8 * GIB - used,
                    sreclaimable: 0,
                }),
                ..healthy_snapshot()
            })
        };
        let report = Report {
            findings: vec![run(6 * GIB, GIB), run(3 * GIB, 6 * GIB), run(0, 6 * GIB)],
        };

        insta::assert_snapshot!(format!(
            "{}\n{}",
            render_text(&report, Lang::En),
            render_text(&report, Lang::Ko)
        ));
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

    #[test]
    fn finding_text_fills_the_summary_evidence_and_action() {
        let warn = &sample_report().findings[3];

        let en = finding_text(warn, Lang::En);
        let ko = finding_text(warn, Lang::Ko);

        let msg = message("git-autocrlf", "autocrlf-true", Lang::En).unwrap();
        assert_eq!(en.summary, fill(msg.summary, warn));
        assert_eq!(en.evidence, msg.evidence.map(|e| fill(e, warn)));
        assert_eq!(en.action, msg.action.map(|a| fill(a, warn)));
        assert!(
            en.evidence
                .as_deref()
                .unwrap()
                .contains("file:/home/user/.gitconfig")
        );
        assert_ne!(ko.summary, en.summary);
    }

    #[test]
    fn finding_text_of_an_unknown_is_the_escaped_reason() {
        let finding = Finding::unknown("vhdx-bloat", "timeout\n\x1b[31m");

        let en = finding_text(&finding, Lang::En);
        let ko = finding_text(&finding, Lang::Ko);

        assert_eq!(en.summary, r"could not check: timeout\n\x1b[31m");
        assert_eq!(ko.summary, r"확인할 수 없음: timeout\n\x1b[31m");
        assert_eq!((en.evidence, en.action), (None, None));
    }

    #[test]
    fn finding_text_without_a_catalog_entry_is_the_outcome() {
        let finding = Finding::new("no-such-check", Severity::Info).outcome("odd");

        let text = finding_text(&finding, Lang::En);

        assert_eq!(text.summary, "odd");
        assert_eq!((text.evidence, text.action), (None, None));
    }

    #[test]
    fn summary_line_of_a_report_matches_the_text_output() {
        let report = sample_report();

        for lang in Lang::ALL {
            let text = render_text(&report, lang);
            assert_eq!(
                text.lines().last(),
                Some(summary_line(&report, lang).as_str())
            );
        }
        assert_eq!(
            summary_line(&report, Lang::En),
            "1 warning, 1 info, 1 unknown, 1 ok"
        );
    }
}
