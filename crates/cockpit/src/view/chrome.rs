//! The frame around every tab: title and tabs on top, key hints at the bottom.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;

use doctor::render::escape_control;

use super::MIN_SIZE;
use crate::app::{App, Tab};
use crate::text;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if area.width < MIN_SIZE.0 || area.height < MIN_SIZE.1 {
        super::wrapped(frame, text::too_small(app.lang), true, area);
        return;
    }
    let [top, body, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);
    // The status gets what the tabs leave (at most half the line); when the
    // Windows delay does not fit, a shorter form is shown.
    let room = usize::from(area.width)
        .saturating_sub(tabs_line(app).width())
        .min(usize::from(area.width / 2));
    let status = status(app, room);
    let [tabs, status_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(
            u16::try_from(status.width())
                .unwrap_or(u16::MAX)
                .min(area.width / 2),
        ),
    ])
    .areas(top);
    frame.render_widget(tabs_line(app), tabs);
    frame.render_widget(status, status_area);
    draw_body(frame, app, body);
    let bottom_line = match &app.notice {
        Some(notice) => Line::styled(
            format!(" {}", text::notice(app.lang, notice)),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        None => Line::from(format!(" {}", text::key_hints(app.lang, app.tab))),
    };
    frame.render_widget(bottom_line, bottom);
}

fn tabs_line(app: &App) -> Line<'static> {
    let tab = |n: u8, tab: Tab, name: &str| {
        if app.tab == tab {
            Span::styled(
                format!("[{n} {name}]"),
                Style::default().add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )
        } else {
            Span::raw(format!(" {n} {name} "))
        }
    };
    Line::from(vec![
        Span::styled(
            " wsl-doctor ",
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        tab(1, Tab::Live, text::tab_live(app.lang)),
        Span::raw(" "),
        tab(2, Tab::Doctor, text::tab_doctor(app.lang)),
    ])
}

/// The Doctor run's state, shown at the right of the top line on every tab;
/// after a run, also how long Windows took to answer (or that it did not).
fn status(app: &App, room: usize) -> Line<'static> {
    let doctor = &app.doctor;
    let lang = app.lang;
    let shown = if doctor.running {
        text::checking(lang).to_owned()
    } else if let Some(reason) = &doctor.error {
        text::check_failed(lang, &escape_control(reason))
    } else if let Some(report) = &doctor.report {
        let checked = text::checked(lang, doctor.checked_at.as_deref());
        let plain = Line::from(format!("{checked} "));
        let Some((delay, style)) = windows_delay(report, lang) else {
            return plain;
        };
        let full = Line::from(vec![
            Span::raw(format!("{checked} · ")),
            Span::styled(delay.clone(), style),
            Span::raw(" "),
        ]);
        // Short of room, a timeout matters more than the time of the check.
        return if full.width() <= room {
            full
        } else if style != Style::default() {
            Line::from(vec![Span::styled(delay, style), Span::raw(" ")])
        } else {
            plain
        };
    } else {
        String::new()
    };
    Line::from(format!("{shown} "))
}

/// `Windows 0.5s` from the run's `interop-latency` finding, or `Windows timed
/// out` marked like an Unknown finding; `None` when no Windows call was made.
fn windows_delay(report: &doctor::Report, lang: doctor::render::Lang) -> Option<(String, Style)> {
    let finding = report
        .findings
        .iter()
        .find(|f| f.check_id == "interop-latency")?;
    match finding.outcome {
        "timed-out" => Some((
            text::windows_timed_out(lang).to_owned(),
            Style::default().fg(super::doctor::severity_colour(doctor::Severity::Unknown)),
        )),
        "slow" | "ok" => {
            let slowest = finding.evidence.iter().find(|e| e.key == "slowest_ms")?;
            let delay = doctor::render::format_value(&slowest.value);
            Some((format!("Windows {delay}"), Style::default()))
        }
        _ => None,
    }
}

fn draw_body(frame: &mut Frame, app: &App, area: Rect) {
    let title = match app.tab {
        Tab::Live => text::tab_live(app.lang),
        Tab::Doctor => text::tab_doctor(app.lang),
    };
    let block = Block::bordered().title(format!(" {title} "));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match app.tab {
        Tab::Live => super::live::draw(frame, app, inner),
        Tab::Doctor => super::doctor::draw(frame, app, inner),
    }
}

#[cfg(test)]
mod tests {
    use doctor::render::Lang;

    use super::*;
    use crate::view::testing::render;

    #[test]
    fn the_live_tab_frame_in_english() {
        insta::assert_snapshot!(render(&App::new(Lang::En), 80, 24).backend());
    }

    #[test]
    fn the_doctor_tab_frame_in_korean() {
        let mut app = App::new(Lang::Ko);
        app.tab = Tab::Doctor;

        insta::assert_snapshot!(render(&app, 80, 24).backend());
    }

    #[test]
    fn the_key_hints_list_only_the_keys_of_the_current_tab() {
        for lang in Lang::ALL {
            let hints = |tab| {
                let mut app = App::new(lang);
                app.tab = tab;
                let shown = render(&app, 80, 24).backend().to_string();
                shown.lines().last().unwrap_or_default().to_owned()
            };
            let (live, doctor) = (hints(Tab::Live), hints(Tab::Doctor));

            for key in ["↑↓", "f "] {
                assert!(!live.contains(key), "{lang:?} Live: {live}");
                assert!(doctor.contains(key), "{lang:?} Doctor: {doctor}");
            }
            for key in ["1/2", "u ", "r ", "q "] {
                assert!(live.contains(key), "{lang:?} Live: {live}");
                assert!(doctor.contains(key), "{lang:?} Doctor: {doctor}");
            }
        }
    }

    #[test]
    fn a_small_terminal_shows_only_a_notice() {
        for (w, h) in [(59, 16), (60, 15)] {
            for lang in Lang::ALL {
                let terminal = render(&App::new(lang), w, h);
                let shown = terminal.backend().to_string();
                let first = shown.lines().next().unwrap_or_default();
                assert!(
                    first.contains(&text::too_small(lang).chars().take(10).collect::<String>()),
                    "{w}x{h} {lang:?}: {shown}"
                );
                assert!(!shown.contains("wsl-doctor"), "{w}x{h}: {shown}");
            }
        }
    }

    #[test]
    fn the_minimum_size_shows_the_full_screen() {
        let shown = render(&App::new(Lang::En), 60, 16).backend().to_string();

        assert!(shown.contains("wsl-doctor"), "{shown}");
        assert!(!shown.contains("too small"), "{shown}");
    }

    #[test]
    fn the_too_small_notice_in_both_languages() {
        insta::assert_snapshot!(format!(
            "{}\n{}",
            render(&App::new(Lang::En), 40, 10).backend(),
            render(&App::new(Lang::Ko), 40, 10).backend()
        ));
    }

    #[test]
    fn a_notice_replaces_the_key_hints() {
        use crate::app::{Action, NoFix, Notice, Outcome};
        let notices = [
            Notice::NoFix {
                check_id: Some("vhdx-bloat"),
                why: NoFix::NotFixable,
            },
            Notice::NoFix {
                check_id: Some("git-autocrlf"),
                why: NoFix::AlreadyOk,
            },
            Notice::NoFix {
                check_id: Some("page-cache"),
                why: NoFix::Unknown,
            },
            Notice::NoFix {
                check_id: Some("x"),
                why: NoFix::Checking,
            },
            Notice::NoFix {
                check_id: None,
                why: NoFix::NoResults,
            },
            Notice::Flow {
                action: Action::Fix {
                    check_id: "wslconfig-memory".into(),
                    needs_memory: true,
                },
                outcome: Outcome::Done,
            },
            Notice::Flow {
                action: Action::Undo,
                outcome: Outcome::Declined,
            },
            Notice::Flow {
                action: Action::Undo,
                outcome: Outcome::Failed,
            },
            Notice::Flow {
                action: Action::Undo,
                outcome: Outcome::Cancelled,
            },
            Notice::Flow {
                action: Action::Undo,
                outcome: Outcome::NotRun,
            },
        ];
        let mut shown = String::new();
        for lang in Lang::ALL {
            for notice in &notices {
                let mut app = App::new(lang);
                app.notice = Some(notice.clone());
                let screen = render(&app, 80, 16).backend().to_string();
                shown.push_str(screen.lines().last().unwrap_or_default());
                shown.push('\n');
            }
        }
        insta::assert_snapshot!(shown);
    }

    /// The Doctor tab after a run whose `interop-latency` finding is
    /// `finding` (spec interop-latency D).
    fn checked_with(lang: Lang, finding: Option<doctor::Finding>) -> App {
        let mut app = App::new(lang);
        app.tab = Tab::Doctor;
        let mut report = crate::testing::report();
        report.findings.extend(finding);
        app.doctor.report = Some(report);
        app.doctor.checked_at = Some("14:02:31".into());
        app
    }

    fn interop(outcome: &'static str, slowest_ms: u64) -> doctor::Finding {
        use doctor::{EvidenceValue, Finding, Severity};
        let severity = if outcome == "ok" {
            Severity::Ok
        } else {
            Severity::Info
        };
        Finding::new("interop-latency", severity)
            .outcome(outcome)
            .evidence(
                "slowest_program",
                EvidenceValue::Text("powershell.exe".into()),
            )
            .evidence("slowest_ms", EvidenceValue::Millis(slowest_ms))
            .evidence("calls", EvidenceValue::Count(2))
            .evidence(
                "timeouts",
                EvidenceValue::Count(u64::from(outcome == "timed-out")),
            )
    }

    /// The status reads doctor's real `interop-latency` result (its outcome
    /// and evidence names), not only the hand-made findings above.
    #[test]
    fn the_status_follows_the_real_interop_check() {
        use probe::testing::{FakeFs, FakeRunner, fake_system};
        use probe::{InteropCall, InteropCalls};

        let status = |calls: Vec<InteropCall>| {
            let sys = fake_system(FakeFs::new(), FakeRunner::new());
            let snapshot = probe::StaticSnapshot {
                interop: InteropCalls { calls },
                ..probe::static_snapshot(&sys, std::path::Path::new("/"))
            };
            let mut app = checked_with(Lang::En, None);
            app.doctor.report = Some(doctor::run_all(&snapshot));
            let screen = render(&app, 80, 24);
            let text = screen.backend().to_string();
            text.lines().next().unwrap_or_default().to_owned()
        };
        let call = |elapsed_ms, timed_out| InteropCall {
            program: "powershell.exe".into(),
            elapsed_ms,
            timed_out,
        };

        let top = status(vec![call(60, false), call(2000, true)]);
        assert!(top.contains("Windows timed out"), "{top}");
        let top = status(vec![call(60, false), call(1720, false)]);
        assert!(top.contains("Windows 1.7s"), "{top}");
        let top = status(Vec::new());
        assert!(!top.contains("Windows"), "{top}");
    }

    /// The top line shows how long Windows took, or that it timed out;
    /// nothing when no Windows call was made (or no such finding).
    #[test]
    fn the_status_shows_the_windows_delay() {
        use doctor::{Finding, Severity};
        let mut shown = String::new();
        for lang in Lang::ALL {
            for finding in [
                Some(interop("ok", 544)),
                Some(interop("slow", 1720)),
                Some(interop("timed-out", 3010)),
                Some(Finding::new("interop-latency", Severity::Ok).outcome("not-used")),
                None,
            ] {
                let screen = render(&checked_with(lang, finding), 80, 24);
                shown.push_str(
                    screen
                        .backend()
                        .to_string()
                        .lines()
                        .next()
                        .unwrap_or_default(),
                );
                shown.push('\n');
            }
        }
        insta::assert_snapshot!(shown);
    }

    /// At the smallest size the full status does not fit next to the tabs:
    /// a timeout is shown alone, a delay is left out, the tabs stay whole.
    #[test]
    fn a_narrow_screen_keeps_the_tabs_and_the_timeout() {
        let mut shown = String::new();
        for lang in Lang::ALL {
            for finding in [interop("timed-out", 3010), interop("ok", 544)] {
                let screen = render(&checked_with(lang, Some(finding)), 60, 16);
                shown.push_str(
                    screen
                        .backend()
                        .to_string()
                        .lines()
                        .next()
                        .unwrap_or_default(),
                );
                shown.push('\n');
            }
        }
        insta::assert_snapshot!(shown);
    }

    /// A timeout is marked like an Unknown finding.
    #[test]
    fn a_windows_timeout_is_marked_in_the_unknown_colour() {
        let screen = render(
            &checked_with(Lang::En, Some(interop("timed-out", 3010))),
            80,
            24,
        );
        let buffer = screen.backend().buffer();
        let line: String = (0..80).map(|x| buffer[(x, 0)].symbol()).collect();
        let at = line.find("timed out").unwrap() as u16;

        assert_eq!(buffer[(at, 0)].fg, ratatui::style::Color::DarkGray);
        let plain = line.find("checked").unwrap() as u16;
        assert_ne!(buffer[(plain, 0)].fg, ratatui::style::Color::DarkGray);
    }
}
