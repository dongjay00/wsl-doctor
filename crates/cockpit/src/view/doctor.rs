//! The Doctor tab: the findings, the selected one in full, and the summary.

use doctor::render::{Lang, escape_control, finding_text, summary_line};
use doctor::{Finding, Fix, Severity};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, HighlightSpacing, List, ListItem, ListState, Padding};

use crate::app::{App, ordered};
use crate::text;

/// From this inner width on, the list and the details sit side by side.
const SIDE_BY_SIDE: u16 = 100;

pub(super) fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let lang = app.lang;
    let doctor = &app.doctor;
    let Some(report) = &doctor.report else {
        let shown = match &doctor.error {
            Some(reason) if !doctor.running => text::check_failed(lang, &escape_control(reason)),
            _ => text::checking(lang).to_owned(),
        };
        super::wrapped(frame, shown, false, area);
        return;
    };
    let findings = ordered(report);
    let [main, _, summary] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let (list, details) = if area.width >= SIDE_BY_SIDE {
        let [list, details] =
            Layout::horizontal([Constraint::Percentage(50), Constraint::Min(0)]).areas(main);
        // A line between the two, then a space.
        let divider = Block::new()
            .borders(Borders::LEFT)
            .padding(Padding::left(1));
        let inner = divider.inner(details);
        frame.render_widget(divider, details);
        (list, inner)
    } else {
        let rows = u16::try_from(findings.len()).unwrap_or(u16::MAX);
        let [list, _, details] = Layout::vertical([
            Constraint::Length(rows),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(main);
        (list, details)
    };
    draw_list(frame, &findings, doctor.selected, lang, list);
    if let Some(finding) = findings.get(doctor.selected) {
        draw_details(frame, finding, app, details);
    }
    frame.render_widget(Line::from(summary_line(report, lang)), summary);
}

fn label(severity: Severity) -> &'static str {
    match severity {
        Severity::Ok => "OK",
        Severity::Info => "INFO",
        Severity::Warn => "WARN",
        Severity::Unknown => "UNKNOWN",
    }
}

pub(super) fn severity_colour(severity: Severity) -> Color {
    match severity {
        Severity::Ok => Color::Green,
        Severity::Info => Color::Blue,
        Severity::Warn => Color::Yellow,
        Severity::Unknown => Color::DarkGray,
    }
}

/// What the `[f]` mark shows: a fix `wsl-doctor fix` would offer.
fn fixable(finding: &Finding) -> bool {
    finding.fix == Fix::InWsl && matches!(finding.severity, Severity::Warn | Severity::Info)
}

/// One row per finding: `> [f] WARN    check-id          summary`.
fn draw_list(frame: &mut Frame, findings: &[&Finding], selected: usize, lang: Lang, area: Rect) {
    let items: Vec<ListItem> = findings
        .iter()
        .map(|f| {
            let mark = if fixable(f) { "[f] " } else { "    " };
            let summary = finding_text(f, lang).summary;
            ListItem::new(Line::from(vec![
                Span::raw(mark),
                Span::styled(
                    format!("{:<8}", label(f.severity)),
                    Style::default().fg(severity_colour(f.severity)),
                ),
                Span::raw(format!("{:<18}", f.check_id)),
                Span::raw(summary),
            ]))
        })
        .collect();
    // The `>` keeps the selection visible without colour or reverse video.
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ")
        .highlight_spacing(HighlightSpacing::Always);
    let mut state = ListState::default().with_selected(Some(selected));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_details(frame: &mut Frame, finding: &Finding, app: &App, area: Rect) {
    let lang = app.lang;
    let text = finding_text(finding, lang);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                format!("{} ", label(finding.severity)),
                Style::default()
                    .fg(severity_colour(finding.severity))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                finding.check_id,
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(text.summary),
    ];
    if let Some(evidence) = text.evidence {
        lines.push(Line::from(format!(
            "{}{evidence}",
            text::evidence_label(lang)
        )));
    }
    if let Some(action) = text.action {
        lines.push(Line::from(format!("{}{action}", text::action_label(lang))));
    }
    if fixable(finding) {
        lines.push(Line::from(""));
        lines.push(Line::from(text::fixable(lang)));
    }
    super::wrapped(frame, Text::from(lines), false, area);
}

#[cfg(test)]
mod tests {
    use doctor::render::Lang;

    use crate::app::{App, Tab};
    use crate::testing::{SHOWN, report};
    use crate::view::testing::render;

    /// On the Doctor tab, the first run finished at 14:02:31, `selected` chosen.
    fn checked(lang: Lang, selected: usize) -> App {
        let mut app = App::new(lang);
        app.tab = Tab::Doctor;
        app.doctor.report = Some(report());
        app.doctor.checked_at = Some("14:02:31".into());
        app.doctor.generation = 1;
        app.doctor.selected = selected;
        app
    }

    fn both(make: impl Fn(Lang) -> App, w: u16, h: u16) -> String {
        Lang::ALL
            .iter()
            .map(|&lang| render(&make(lang), w, h).backend().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn before_the_first_run_finishes() {
        insta::assert_snapshot!(both(
            |lang| {
                let mut app = App::new(lang);
                app.tab = Tab::Doctor;
                app.doctor.running = true;
                app
            },
            80,
            16
        ));
    }

    #[test]
    fn mixed_results_stacked() {
        insta::assert_snapshot!(both(|lang| checked(lang, 0), 80, 24));
    }

    #[test]
    fn mixed_results_side_by_side() {
        insta::assert_snapshot!(both(|lang| checked(lang, 1), 120, 20));
    }

    #[test]
    fn an_unknown_finding_selected_shows_its_reason_escaped() {
        let unknown = SHOWN.iter().position(|id| *id == "page-cache").unwrap();

        let shown = both(|lang| checked(lang, unknown), 80, 24);

        assert!(!shown.contains('\x1b'), "{shown}");
        assert!(shown.contains("\\x1b[31m"), "{shown}");
        insta::assert_snapshot!(shown);
    }

    #[test]
    fn while_checking_again_the_last_results_stay() {
        insta::assert_snapshot!(both(
            |lang| {
                let mut app = checked(lang, 0);
                app.doctor.running = true;
                app
            },
            80,
            24
        ));
    }

    #[test]
    fn a_failed_first_run_shows_why() {
        insta::assert_snapshot!(both(
            |lang| {
                let mut app = App::new(lang);
                app.tab = Tab::Doctor;
                app.doctor.error = Some("current directory unavailable\n: gone".into());
                app
            },
            80,
            16
        ));
    }

    #[test]
    fn a_failed_run_after_a_report_shows_the_escaped_reason_on_top() {
        let mut app = checked(Lang::En, 0);
        app.doctor.error = Some("x\x1b[2Jy".into());

        let shown = render(&app, 80, 24).backend().to_string();
        let top = shown.lines().next().unwrap();

        assert!(top.contains("check failed: x\\x1b[2Jy"), "{top}");
        assert!(shown.contains("git-autocrlf"), "the last results stay");
    }

    #[test]
    fn the_status_shows_on_the_live_tab_too() {
        let mut app = checked(Lang::En, 0);
        app.tab = Tab::Live;

        let shown = render(&app, 80, 24).backend().to_string();

        assert!(
            shown.lines().next().unwrap().contains("checked 14:02:31"),
            "{shown}"
        );
    }

    #[test]
    fn the_smallest_terminal_still_draws_every_part() {
        for lang in Lang::ALL {
            let shown = render(&checked(lang, 4), 60, 16).backend().to_string();
            assert!(shown.contains("git-autocrlf"), "{shown}");
        }
    }

    /// ratatui 0.30's word wrap can put a double-width character in the last
    /// free cell, so it spills one cell into whatever is to its right.
    #[test]
    fn wrapped_korean_never_covers_the_right_border() {
        let border_intact = |app: &App, w: u16, h: u16| {
            let shown = render(app, w, h);
            let buf = shown.backend().buffer();
            // Between the box's top and bottom edges.
            for y in 2..h - 2 {
                assert_eq!(
                    buf[(w - 1, y)].symbol(),
                    "│",
                    "row {y} at width {w}\n{}",
                    shown.backend()
                );
            }
        };
        for w in 60..=130 {
            for selected in 0..SHOWN.len() {
                border_intact(&checked(Lang::Ko, selected), w, 24);
            }
            let mut failed = App::new(Lang::Ko);
            failed.tab = Tab::Doctor;
            failed.doctor.error = Some("가".repeat(200));
            border_intact(&failed, w, 16);
        }
    }

    #[test]
    fn only_a_warn_or_info_with_an_in_wsl_fix_is_marked() {
        use doctor::{Finding, Fix, Severity};
        let with = |severity, fix| Finding::new("x", severity).fix(fix);

        assert!(super::fixable(&with(Severity::Warn, Fix::InWsl)));
        assert!(super::fixable(&with(Severity::Info, Fix::InWsl)));
        assert!(!super::fixable(&with(Severity::Ok, Fix::InWsl)));
        assert!(!super::fixable(&with(Severity::Unknown, Fix::InWsl)));
        assert!(!super::fixable(&with(Severity::Warn, Fix::None)));
    }
}
