//! The TUI's state and how events change it. No I/O: the runtime feeds events
//! in and carries out the returned [`Effect`]s.

use doctor::render::Lang;
use doctor::{Finding, Fix, Report, Severity};

use crate::live::LiveData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Live,
    Doctor,
}

/// A key press, already decoded from the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Tab,
    BackTab,
    Up,
    Down,
    Esc,
    CtrlC,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Key(Key),
    /// A second has passed: time to refresh the Live tab.
    Tick,
    /// Fresh Live data, collected by the runtime.
    Live(Box<LiveData>),
    /// A check run started by [`Effect::StartDoctor`] finished.
    Doctor(Box<DoctorDone>),
    /// The TUI is back after [`Effect::Suspend`].
    Resumed {
        action: Action,
        outcome: Outcome,
    },
}

/// What the TUI steps aside for: remedy's own fix or undo flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Fix {
        check_id: String,
        /// Ask for a memory limit first (`wslconfig-memory` without one).
        needs_memory: bool,
    },
    Undo,
}

/// How a suspended flow ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Exit code 0: done, or nothing to do.
    Done,
    /// Exit code 1: the user said no.
    Declined,
    /// Any other exit code: refused or failed.
    Failed,
    /// The user gave no memory limit; remedy was not run.
    Cancelled,
    /// The terminal could not be handed over; remedy was not run.
    NotRun,
}

impl Outcome {
    /// remedy's exit code (0 done, 1 declined, else failed).
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => Outcome::Done,
            1 => Outcome::Declined,
            _ => Outcome::Failed,
        }
    }
}

/// Why `f` did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoFix {
    /// A check run is in progress.
    Checking,
    /// There are no results to pick from.
    NoResults,
    Unknown,
    AlreadyOk,
    /// The check has no fix wsl-doctor can apply.
    NotFixable,
}

/// The one-line result shown instead of the key hints until the next key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    NoFix {
        check_id: Option<&'static str>,
        why: NoFix,
    },
    Flow {
        action: Action,
        outcome: Outcome,
    },
}

/// The end of one check run.
#[derive(Debug, Clone, PartialEq)]
pub struct DoctorDone {
    /// The number [`Effect::StartDoctor`] carried.
    pub generation: u64,
    /// The report, or why there is none.
    pub result: Result<Report, String>,
    /// Wall-clock time it finished, `HH:MM:SS`, if known.
    pub finished_at: Option<String>,
}

/// Something only the runtime can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Collect Live data and send it back as [`Event::Live`].
    RefreshLive,
    /// Run the checks off the UI thread and send back [`Event::Doctor`] with
    /// this generation.
    StartDoctor(u64),
    /// Hand the terminal to remedy's flow for `Action`, then come back with
    /// [`Event::Resumed`].
    Suspend(Action),
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub tab: Tab,
    pub lang: Lang,
    /// The latest Live data; `None` until the first collection.
    pub live: Option<LiveData>,
    /// Recent memory and CPU percentages for the Live graphs.
    pub history: crate::live::LiveHistory,
    pub doctor: DoctorState,
    /// The last action's result, shown until the next key.
    pub notice: Option<Notice>,
}

/// The Doctor tab: the last report and the run in progress.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DoctorState {
    /// The last report; kept while a new run is in progress or after one fails.
    pub report: Option<Report>,
    /// When `report` was made (`HH:MM:SS`), if known.
    pub checked_at: Option<String>,
    /// Why the last run failed; cleared by the next report.
    pub error: Option<String>,
    /// A run is in progress.
    pub running: bool,
    /// The generation of the latest run; results of older ones are dropped.
    pub generation: u64,
    /// Index into [`ordered`] of the report.
    pub selected: usize,
}

impl DoctorState {
    /// The selected finding, if there is a report.
    pub fn selected_finding(&self) -> Option<&Finding> {
        let report = self.report.as_ref()?;
        ordered(report).get(self.selected).copied()
    }
}

/// The findings in the order they are shown: [`Severity::DISPLAY_ORDER`],
/// check order within each severity (as `check` prints them).
pub fn ordered(report: &Report) -> Vec<&Finding> {
    Severity::DISPLAY_ORDER
        .iter()
        .flat_map(|s| report.findings.iter().filter(move |f| f.severity == *s))
        .collect()
}

impl App {
    pub fn new(lang: Lang) -> Self {
        Self {
            tab: Tab::Live,
            lang,
            live: None,
            history: crate::live::LiveHistory::default(),
            doctor: DoctorState::default(),
            notice: None,
        }
    }
}

/// What to do when the TUI starts: collect Live data and run the checks.
pub fn start(app: &mut App) -> Vec<Effect> {
    let mut effects = vec![Effect::RefreshLive];
    effects.extend(start_doctor(app));
    effects
}

/// Starts a check run unless one is in progress.
fn start_doctor(app: &mut App) -> Vec<Effect> {
    if app.doctor.running {
        return Vec::new();
    }
    app.doctor.running = true;
    app.doctor.generation += 1;
    vec![Effect::StartDoctor(app.doctor.generation)]
}

/// Takes in a finished run; results of an older run are dropped. The selection
/// stays on the same check if it is still there, else goes to the first.
fn doctor_done(app: &mut App, done: DoctorDone) {
    let doctor = &mut app.doctor;
    if done.generation != doctor.generation {
        return;
    }
    doctor.running = false;
    match done.result {
        Ok(report) => {
            let was = doctor.selected_finding().map(|f| f.check_id);
            doctor.selected = was
                .and_then(|id| ordered(&report).iter().position(|f| f.check_id == id))
                .unwrap_or(0);
            doctor.report = Some(report);
            doctor.checked_at = done.finished_at;
            doctor.error = None;
        }
        Err(reason) => doctor.error = Some(reason),
    }
}

/// `f`: the selected finding's fix, if it has one that can run now.
fn fix_selected(app: &mut App) -> Vec<Effect> {
    let finding = app.doctor.selected_finding();
    let why = match finding {
        _ if app.doctor.running => Some(NoFix::Checking),
        None => Some(NoFix::NoResults),
        Some(f) => match f.severity {
            Severity::Unknown => Some(NoFix::Unknown),
            Severity::Ok => Some(NoFix::AlreadyOk),
            Severity::Warn | Severity::Info if f.fix == Fix::InWsl => None,
            Severity::Warn | Severity::Info => Some(NoFix::NotFixable),
        },
    };
    let check_id = finding.map(|f| f.check_id);
    let needs_memory =
        finding.is_some_and(|f| f.check_id == "wslconfig-memory" && f.outcome == "no-memory-limit");
    match (why, check_id) {
        (None, Some(check_id)) => vec![Effect::Suspend(Action::Fix {
            check_id: check_id.to_owned(),
            needs_memory,
        })],
        (why, check_id) => {
            app.notice = Some(Notice::NoFix {
                check_id,
                why: why.unwrap_or(NoFix::NoResults),
            });
            Vec::new()
        }
    }
}

/// Back from a flow: show how it ended and check again. A run that was in
/// progress is superseded (it saw the state before the flow).
fn resumed(app: &mut App, action: Action, outcome: Outcome) -> Vec<Effect> {
    app.notice = Some(Notice::Flow { action, outcome });
    app.doctor.running = false;
    start_doctor(app)
}

/// Moves the Doctor selection by one, stopping at either end.
fn move_selection(app: &mut App, down: bool) {
    let doctor = &mut app.doctor;
    let Some(report) = &doctor.report else {
        return;
    };
    let last = ordered(report).len().saturating_sub(1);
    doctor.selected = if down {
        (doctor.selected + 1).min(last)
    } else {
        doctor.selected.saturating_sub(1)
    };
}

/// Applies `event` to `app` and returns what the runtime must do next.
pub fn update(app: &mut App, event: Event) -> Vec<Effect> {
    let key = match event {
        Event::Key(key) => key,
        Event::Tick => return vec![Effect::RefreshLive],
        Event::Live(data) => {
            app.history.push(&data);
            app.live = Some(*data);
            return Vec::new();
        }
        Event::Doctor(done) => {
            doctor_done(app, *done);
            return Vec::new();
        }
        Event::Resumed { action, outcome } => return resumed(app, action, outcome),
    };
    app.notice = None;
    match key {
        Key::Char('q') | Key::Esc | Key::CtrlC => return vec![Effect::Quit],
        Key::Char('r') => return start_doctor(app),
        Key::Char('f') if app.tab == Tab::Doctor => return fix_selected(app),
        Key::Char('u') => return vec![Effect::Suspend(Action::Undo)],
        Key::Up | Key::Char('k') if app.tab == Tab::Doctor => move_selection(app, false),
        Key::Down | Key::Char('j') if app.tab == Tab::Doctor => move_selection(app, true),
        Key::Char('1') => app.tab = Tab::Live,
        Key::Char('2') => app.tab = Tab::Doctor,
        Key::Tab | Key::BackTab => {
            // Two tabs: forward and back both switch.
            app.tab = match app.tab {
                Tab::Live => Tab::Doctor,
                Tab::Doctor => Tab::Live,
            };
        }
        _ => {}
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &mut App, key: Key) -> Vec<Effect> {
        update(app, Event::Key(key))
    }

    #[test]
    fn it_starts_on_the_live_tab() {
        assert_eq!(App::new(Lang::En).tab, Tab::Live);
    }

    #[test]
    fn number_keys_pick_a_tab() {
        let mut app = App::new(Lang::En);

        press(&mut app, Key::Char('2'));
        assert_eq!(app.tab, Tab::Doctor);
        press(&mut app, Key::Char('2'));
        assert_eq!(app.tab, Tab::Doctor, "picking the current tab keeps it");
        press(&mut app, Key::Char('1'));
        assert_eq!(app.tab, Tab::Live);
    }

    #[test]
    fn tab_and_shift_tab_switch_tabs() {
        let mut app = App::new(Lang::En);

        press(&mut app, Key::Tab);
        assert_eq!(app.tab, Tab::Doctor);
        press(&mut app, Key::Tab);
        assert_eq!(app.tab, Tab::Live);
        press(&mut app, Key::BackTab);
        assert_eq!(app.tab, Tab::Doctor);
    }

    #[test]
    fn q_esc_and_ctrl_c_quit() {
        for key in [Key::Char('q'), Key::Esc, Key::CtrlC] {
            let mut app = App::new(Lang::En);
            assert_eq!(press(&mut app, key), vec![Effect::Quit], "{key:?}");
        }
    }

    #[test]
    fn other_keys_change_nothing() {
        let mut app = App::new(Lang::En);

        for key in [
            Key::Char('x'),
            Key::Char('Q'),
            Key::Up,
            Key::Down,
            Key::Char('j'),
        ] {
            assert_eq!(press(&mut app, key), vec![]);
        }
        assert_eq!(app, App::new(Lang::En));
    }

    #[test]
    fn a_tick_asks_for_live_data_and_the_data_is_kept() {
        let mut app = App::new(Lang::En);

        assert_eq!(update(&mut app, Event::Tick), vec![Effect::RefreshLive]);

        let data = crate::live::tests_support::sample();
        assert_eq!(
            update(&mut app, Event::Live(Box::new(data.clone()))),
            vec![]
        );
        assert_eq!(app.live, Some(data));
    }

    #[test]
    fn live_data_is_added_to_the_history() {
        let mut app = App::new(Lang::En);
        let data = crate::live::tests_support::sample();

        update(&mut app, Event::Live(Box::new(data.clone())));
        update(&mut app, Event::Live(Box::new(data)));

        assert_eq!(app.history.memory(), [38, 38]);
        assert_eq!(app.history.cpu(), [12, 12]);
    }

    // --- Doctor ---

    use crate::testing::{SHOWN, report};

    fn done(generation: u64, result: Result<Report, String>) -> Event {
        Event::Doctor(Box::new(DoctorDone {
            generation,
            result,
            finished_at: Some("14:02:31".into()),
        }))
    }

    /// An app on the Doctor tab whose first run finished with `report()`.
    fn checked() -> App {
        let mut app = App::new(Lang::En);
        app.tab = Tab::Doctor;
        start(&mut app);
        update(&mut app, done(1, Ok(report())));
        app
    }

    fn selected(app: &App) -> Option<&'static str> {
        app.doctor.selected_finding().map(|f| f.check_id)
    }

    #[test]
    fn starting_collects_live_data_and_runs_the_checks() {
        let mut app = App::new(Lang::En);

        assert_eq!(
            start(&mut app),
            vec![Effect::RefreshLive, Effect::StartDoctor(1)]
        );
        assert!(app.doctor.running);
    }

    #[test]
    fn findings_are_shown_warn_info_unknown_ok() {
        let report = report();

        let ids: Vec<_> = ordered(&report).iter().map(|f| f.check_id).collect();

        assert_eq!(ids, SHOWN);
    }

    #[test]
    fn a_finished_run_is_kept_with_its_time() {
        let app = checked();

        assert!(!app.doctor.running);
        assert_eq!(app.doctor.report, Some(report()));
        assert_eq!(app.doctor.checked_at.as_deref(), Some("14:02:31"));
        assert_eq!(selected(&app), Some(SHOWN[0]));
    }

    #[test]
    fn r_starts_a_new_run_unless_one_is_in_progress() {
        let mut app = checked();

        assert_eq!(
            press(&mut app, Key::Char('r')),
            vec![Effect::StartDoctor(2)]
        );
        assert_eq!(press(&mut app, Key::Char('r')), vec![], "already running");
        assert_eq!(app.doctor.generation, 2);
    }

    #[test]
    fn r_works_on_the_live_tab_too() {
        let mut app = checked();
        app.tab = Tab::Live;

        assert_eq!(
            press(&mut app, Key::Char('r')),
            vec![Effect::StartDoctor(2)]
        );
    }

    #[test]
    fn the_result_of_an_older_run_is_dropped() {
        let mut app = checked();
        press(&mut app, Key::Char('r'));

        update(&mut app, done(1, Ok(Report { findings: vec![] })));

        assert!(app.doctor.running, "generation 2 is still running");
        assert_eq!(app.doctor.report, Some(report()));
    }

    #[test]
    fn keys_work_while_a_run_has_not_finished() {
        let mut app = App::new(Lang::En);
        start(&mut app);

        press(&mut app, Key::Tab);
        press(&mut app, Key::Down);
        assert_eq!(app.tab, Tab::Doctor);
        assert_eq!(press(&mut app, Key::Char('q')), vec![Effect::Quit]);
    }

    #[test]
    fn the_selection_moves_with_arrows_and_jk_and_stops_at_the_ends() {
        let mut app = checked();

        press(&mut app, Key::Up);
        assert_eq!(selected(&app), Some(SHOWN[0]), "stops at the top");
        press(&mut app, Key::Down);
        press(&mut app, Key::Char('j'));
        assert_eq!(selected(&app), Some(SHOWN[2]));
        press(&mut app, Key::Char('k'));
        assert_eq!(selected(&app), Some(SHOWN[1]));
        for _ in 0..10 {
            press(&mut app, Key::Down);
        }
        assert_eq!(selected(&app), Some(SHOWN[4]), "stops at the bottom");
    }

    #[test]
    fn the_selection_keys_do_nothing_on_the_live_tab() {
        let mut app = checked();
        app.tab = Tab::Live;

        press(&mut app, Key::Down);
        press(&mut app, Key::Char('j'));
        assert_eq!(app.doctor.selected, 0);

        app.doctor.selected = 2;
        press(&mut app, Key::Up);
        press(&mut app, Key::Char('k'));
        assert_eq!(app.doctor.selected, 2);
    }

    #[test]
    fn a_new_run_keeps_the_same_check_selected() {
        let mut app = checked();
        press(&mut app, Key::Down);
        press(&mut app, Key::Down); // mnt-c-repo
        press(&mut app, Key::Char('r'));
        // mnt-c-repo is now Ok, so it moves to the end of the list.
        let mut next = report();
        next.findings[4] = Finding::new("mnt-c-repo", Severity::Ok);

        update(&mut app, done(2, Ok(next)));

        assert_eq!(selected(&app), Some("mnt-c-repo"));
    }

    #[test]
    fn if_the_selected_check_is_gone_the_first_is_selected() {
        let mut app = checked();
        for _ in 0..4 {
            press(&mut app, Key::Down);
        }
        press(&mut app, Key::Char('r'));
        let mut next = report();
        next.findings.remove(0); // git-autocrlf

        update(&mut app, done(2, Ok(next)));

        assert_eq!(app.doctor.selected, 0);
    }

    #[test]
    fn a_failed_run_keeps_the_last_report_and_shows_why() {
        let mut app = checked();
        press(&mut app, Key::Char('r'));

        update(&mut app, done(2, Err("no current directory".into())));

        assert!(!app.doctor.running);
        assert_eq!(app.doctor.report, Some(report()));
        assert_eq!(app.doctor.error.as_deref(), Some("no current directory"));

        press(&mut app, Key::Char('r'));
        update(&mut app, done(3, Ok(report())));
        assert_eq!(app.doctor.error, None, "the next report clears it");
    }

    // --- f / u ---

    fn fix_of(check_id: &str, needs_memory: bool) -> Vec<Effect> {
        vec![Effect::Suspend(Action::Fix {
            check_id: check_id.into(),
            needs_memory,
        })]
    }

    /// `checked()` with `id` selected.
    fn on(id: &str) -> App {
        let mut app = checked();
        app.doctor.selected = SHOWN.iter().position(|s| *s == id).unwrap();
        app
    }

    #[test]
    fn f_on_a_fixable_warning_suspends_for_its_fix() {
        let mut app = on("wslconfig-memory");

        assert_eq!(
            press(&mut app, Key::Char('f')),
            fix_of("wslconfig-memory", false)
        );
        assert_eq!(app.notice, None);
    }

    #[test]
    fn f_on_an_info_with_a_fix_suspends_too() {
        let mut app = on("mnt-c-repo");
        let report = app.doctor.report.as_mut().unwrap();
        report.findings[4] = report.findings[4].clone().fix(Fix::InWsl);

        assert_eq!(press(&mut app, Key::Char('f')), fix_of("mnt-c-repo", false));
    }

    #[test]
    fn only_a_missing_memory_limit_asks_for_one() {
        let mut app = on("wslconfig-memory");
        let report = app.doctor.report.as_mut().unwrap();
        report.findings[2] = Finding::new("wslconfig-memory", Severity::Info)
            .outcome("no-memory-limit")
            .fix(Fix::InWsl);
        app.doctor.selected = 1; // Info is shown after the remaining Warn

        assert_eq!(
            press(&mut app, Key::Char('f')),
            fix_of("wslconfig-memory", true)
        );
    }

    #[test]
    fn f_says_why_when_there_is_nothing_it_can_run() {
        let cases = [
            ("vhdx-bloat", NoFix::NotFixable),
            ("git-autocrlf", NoFix::AlreadyOk),
            ("page-cache", NoFix::Unknown),
        ];
        for (id, why) in cases {
            let mut app = on(id);

            assert_eq!(press(&mut app, Key::Char('f')), vec![], "{id}");
            assert_eq!(
                app.notice,
                Some(Notice::NoFix {
                    check_id: Some(id),
                    why
                }),
                "{id}"
            );
        }
    }

    #[test]
    fn f_waits_for_a_run_in_progress() {
        let mut app = on("wslconfig-memory");
        press(&mut app, Key::Char('r'));

        assert_eq!(press(&mut app, Key::Char('f')), vec![]);
        assert_eq!(
            app.notice,
            Some(Notice::NoFix {
                check_id: Some("wslconfig-memory"),
                why: NoFix::Checking
            })
        );
    }

    #[test]
    fn f_without_results_says_so() {
        let mut app = App::new(Lang::En);
        app.tab = Tab::Doctor;

        assert_eq!(press(&mut app, Key::Char('f')), vec![]);
        assert_eq!(
            app.notice,
            Some(Notice::NoFix {
                check_id: None,
                why: NoFix::NoResults
            })
        );
    }

    #[test]
    fn f_does_nothing_on_the_live_tab() {
        let mut app = on("wslconfig-memory");
        app.tab = Tab::Live;

        assert_eq!(press(&mut app, Key::Char('f')), vec![]);
        assert_eq!(app.notice, None);
    }

    #[test]
    fn u_suspends_for_undo_from_either_tab_even_while_checking() {
        for tab in [Tab::Live, Tab::Doctor] {
            let mut app = App::new(Lang::En);
            app.tab = tab;
            start(&mut app);

            assert_eq!(
                press(&mut app, Key::Char('u')),
                vec![Effect::Suspend(Action::Undo)]
            );
        }
    }

    #[test]
    fn after_a_flow_its_result_shows_and_the_checks_run_again() {
        let mut app = checked();

        let effects = update(
            &mut app,
            Event::Resumed {
                action: Action::Undo,
                outcome: Outcome::Declined,
            },
        );

        assert_eq!(effects, vec![Effect::StartDoctor(2)]);
        assert_eq!(
            app.notice,
            Some(Notice::Flow {
                action: Action::Undo,
                outcome: Outcome::Declined
            })
        );
    }

    #[test]
    fn a_run_from_before_the_flow_is_superseded() {
        let mut app = checked();
        press(&mut app, Key::Char('r')); // generation 2, still running
        press(&mut app, Key::Char('u'));

        let effects = update(
            &mut app,
            Event::Resumed {
                action: Action::Undo,
                outcome: Outcome::Done,
            },
        );
        update(&mut app, done(2, Ok(Report { findings: vec![] })));

        assert_eq!(effects, vec![Effect::StartDoctor(3)]);
        assert_eq!(
            app.doctor.report,
            Some(report()),
            "generation 2 was dropped"
        );
        assert!(app.doctor.running);
    }

    #[test]
    fn the_notice_lasts_until_the_next_key() {
        let mut app = on("vhdx-bloat");
        press(&mut app, Key::Char('f'));
        assert!(app.notice.is_some());

        update(&mut app, Event::Tick);
        assert!(app.notice.is_some(), "a tick is not a key");
        press(&mut app, Key::Char('x'));
        assert_eq!(app.notice, None);
    }

    #[test]
    fn exit_codes_map_to_outcomes() {
        assert_eq!(Outcome::from_code(0), Outcome::Done);
        assert_eq!(Outcome::from_code(1), Outcome::Declined);
        assert_eq!(Outcome::from_code(2), Outcome::Failed);
        assert_eq!(Outcome::from_code(-1), Outcome::Failed);
    }
}
