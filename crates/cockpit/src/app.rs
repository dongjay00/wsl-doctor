//! The TUI's state and how events change it. No I/O: the runtime feeds events
//! in and carries out the returned [`Effect`]s.

use doctor::render::Lang;
use doctor::{Finding, Report, Severity};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Collect Live data and send it back as [`Event::Live`].
    RefreshLive,
    /// Run the checks off the UI thread and send back [`Event::Doctor`] with
    /// this generation.
    StartDoctor(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub tab: Tab,
    pub lang: Lang,
    /// The latest Live data; `None` until the first collection.
    pub live: Option<LiveData>,
    pub doctor: DoctorState,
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
            doctor: DoctorState::default(),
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
            app.live = Some(*data);
            return Vec::new();
        }
        Event::Doctor(done) => {
            doctor_done(app, *done);
            return Vec::new();
        }
    };
    match key {
        Key::Char('q') | Key::Esc | Key::CtrlC => return vec![Effect::Quit],
        Key::Char('r') => return start_doctor(app),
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
}
