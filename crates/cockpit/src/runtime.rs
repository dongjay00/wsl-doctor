//! The only part that touches the terminal: the event loop, entering and
//! leaving the TUI screen, and restoring the terminal on every way out.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{self, App, DoctorDone, Effect, Event, Key, update};
use crate::live::LiveData;

/// How long to wait for a key before drawing again.
const POLL: Duration = Duration::from_millis(250);

/// How often the Live tab refreshes.
pub const TICK: Duration = Duration::from_secs(1);

/// Hands the terminal over to the TUI and back.
pub trait Screen {
    /// Gives the terminal back: raw mode off, alternate screen left.
    fn suspend(&mut self) -> io::Result<()>;
    /// Takes the terminal for the TUI again.
    fn resume(&mut self) -> io::Result<()>;
}

/// What the runtime asks of the system. Real or fake.
pub trait Services {
    /// Collects Live data; `prev` is the last tick's CPU sample.
    fn live(&mut self, prev: Option<&probe::CpuSample>) -> LiveData;
    /// Starts a check run off the UI thread; it must not block.
    fn start_doctor(&mut self, generation: u64);
    /// The finished run, once it has arrived.
    fn doctor_done(&mut self) -> Option<DoctorDone>;
}

/// Where events come from: the terminal, or a script in tests.
pub trait Events {
    /// The next event, or `None` if nothing arrived within `timeout`.
    fn next(&mut self, timeout: Duration) -> io::Result<Option<Event>>;
}

/// Suspends `screen` when dropped, so the terminal is restored on every exit
/// path: a normal return, an error, or a panic unwinding through it.
pub struct Restore<'a> {
    screen: &'a mut dyn Screen,
}

impl<'a> Restore<'a> {
    pub fn new(screen: &'a mut dyn Screen) -> Self {
        Self { screen }
    }
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        // Nowhere to report a failure here; the panic hook (or the shell) is the fallback.
        let _ = self.screen.suspend();
    }
}

/// Draws, waits for an event, applies it and carries out its effects; until
/// an effect says to quit. Live data is collected once before the first draw,
/// and the first check run starts. Check results are picked up every loop,
/// so keys are handled while a run is in progress. Returns the exit code.
pub fn run_loop(
    app: &mut App,
    draw: &mut dyn FnMut(&App) -> io::Result<()>,
    events: &mut dyn Events,
    services: &mut dyn Services,
) -> io::Result<i32> {
    let mut effects = app::start(app);
    loop {
        if let Some(done) = services.doctor_done() {
            effects.extend(update(app, Event::Doctor(Box::new(done))));
        }
        while !effects.is_empty() {
            for effect in std::mem::take(&mut effects) {
                match effect {
                    Effect::Quit => return Ok(0),
                    Effect::RefreshLive => {
                        let prev = app.live.as_ref().and_then(LiveData::cpu_sample);
                        let data = services.live(prev);
                        effects.extend(update(app, Event::Live(Box::new(data))));
                    }
                    Effect::StartDoctor(generation) => services.start_doctor(generation),
                }
            }
        }
        draw(app)?;
        if let Some(event) = events.next(POLL)? {
            effects = update(app, event);
        }
    }
}

/// Decodes a terminal key press; `None` for releases and keys we do not use.
pub(crate) fn key_from(event: KeyEvent) -> Option<Key> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    Some(match event.code {
        KeyCode::Char('c') if ctrl => Key::CtrlC,
        KeyCode::Char(_) if ctrl => return None,
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Esc => Key::Esc,
        _ => return None,
    })
}

/// The real terminal's events, plus a [`Event::Tick`] every [`TICK`].
/// Resizes need no event: every loop draws anew.
pub struct TerminalEvents {
    next_tick: Instant,
}

impl TerminalEvents {
    /// The first tick is one [`TICK`] away (the loop collects once at start).
    pub fn new() -> Self {
        Self {
            next_tick: Instant::now() + TICK,
        }
    }
}

impl Default for TerminalEvents {
    fn default() -> Self {
        Self::new()
    }
}

impl Events for TerminalEvents {
    fn next(&mut self, timeout: Duration) -> io::Result<Option<Event>> {
        let now = Instant::now();
        let Some(wait) = key_wait(now, self.next_tick, timeout) else {
            // Skip missed ticks instead of firing them in a burst.
            self.next_tick = now + TICK;
            return Ok(Some(Event::Tick));
        };
        if !event::poll(wait)? {
            return Ok(None);
        }
        Ok(match event::read()? {
            event::Event::Key(key) => key_from(key).map(Event::Key),
            _ => None,
        })
    }
}

/// How long to wait for a key: `None` when the tick is due now, otherwise
/// `timeout` cut short so the tick is not late.
fn key_wait(now: Instant, next_tick: Instant, timeout: Duration) -> Option<Duration> {
    (now < next_tick).then(|| timeout.min(next_tick - now))
}

/// Builds a [`probe::System`] inside the check thread (`System` is not `Send`).
pub type MakeSystem = Arc<dyn Fn() -> probe::System + Send + Sync>;

/// Runs checks on their own thread, one run at a time (the app does not
/// start another while one is in progress).
pub struct DoctorThread {
    make_system: MakeSystem,
    /// Where `mnt-c-repo` looks; `Err` if the current directory is unknown.
    cwd: Result<PathBuf, String>,
    /// The wall-clock time, `HH:MM:SS`.
    clock: fn() -> Option<String>,
    pending: Option<(u64, Receiver<DoctorDone>)>,
}

impl DoctorThread {
    pub fn new(
        make_system: MakeSystem,
        cwd: Result<PathBuf, String>,
        clock: fn() -> Option<String>,
    ) -> Self {
        Self {
            make_system,
            cwd,
            clock,
            pending: None,
        }
    }

    /// Starts a run whose result carries `generation`. Never blocks.
    pub fn start(&mut self, generation: u64) {
        let (tx, rx) = mpsc::channel();
        let make_system = Arc::clone(&self.make_system);
        let cwd = self.cwd.clone();
        let clock = self.clock;
        let spawned = thread::Builder::new()
            .name("wsl-doctor-check".into())
            .spawn(move || {
                let result =
                    cwd.map(|cwd| doctor::run_all(&probe::static_snapshot(&make_system(), &cwd)));
                // The UI may be gone already; nothing to do then.
                let _ = tx.send(DoctorDone {
                    generation,
                    result,
                    finished_at: clock(),
                });
            });
        if let Err(err) = spawned {
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(DoctorDone {
                generation,
                result: Err(format!("could not start the checks: {err}")),
                finished_at: None,
            });
            self.pending = Some((generation, rx));
            return;
        }
        self.pending = Some((generation, rx));
    }

    /// The finished run, if it has arrived. A run whose thread died without
    /// an answer ends as an error, so the app does not wait forever.
    pub fn poll(&mut self) -> Option<DoctorDone> {
        let (generation, rx) = self.pending.as_ref()?;
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => DoctorDone {
                generation: *generation,
                result: Err("the checks stopped unexpectedly".into()),
                finished_at: None,
            },
        };
        self.pending = None;
        Some(done)
    }
}

/// The local wall-clock time from `date`, which knows the time zone
/// (std does not). Run on the check thread only.
pub fn local_time() -> Option<String> {
    let out = std::process::Command::new("date")
        .arg("+%H:%M:%S")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let time = text.trim();
    (out.status.success() && is_clock_time(time)).then(|| time.to_owned())
}

/// `HH:MM:SS` and nothing else, so odd output never reaches the screen.
fn is_clock_time(text: &str) -> bool {
    text.len() == 8
        && text.bytes().enumerate().all(|(i, b)| match i {
            2 | 5 => b == b':',
            _ => b.is_ascii_digit(),
        })
}

/// The real terminal.
pub struct TerminalScreen;

impl Screen for TerminalScreen {
    fn suspend(&mut self) -> io::Result<()> {
        ratatui::try_restore()
    }

    fn resume(&mut self) -> io::Result<()> {
        use ratatui::crossterm::{execute, terminal};
        terminal::enable_raw_mode()?;
        execute!(io::stdout(), terminal::EnterAlternateScreen)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use doctor::render::Lang;

    use super::*;
    use crate::app::Tab;

    /// Records each call, in order.
    struct FakeScreen(Rc<RefCell<Vec<&'static str>>>);

    impl Screen for FakeScreen {
        fn suspend(&mut self) -> io::Result<()> {
            self.0.borrow_mut().push("suspend");
            Ok(())
        }
        fn resume(&mut self) -> io::Result<()> {
            self.0.borrow_mut().push("resume");
            Ok(())
        }
    }

    /// Plays back a script; `None` entries are quiet polls. Fails when it runs out.
    struct Script(VecDeque<Option<Event>>);

    impl Events for Script {
        fn next(&mut self, _timeout: Duration) -> io::Result<Option<Event>> {
            self.0
                .pop_front()
                .ok_or_else(|| io::Error::other("script ran out"))
        }
    }

    fn script(events: &[Option<Key>]) -> Script {
        Script(events.iter().map(|k| k.map(Event::Key)).collect())
    }

    /// Hands out sample Live data and records each `prev` it was given.
    /// Check runs never finish unless `finish` holds one.
    #[derive(Default)]
    struct FakeServices {
        prevs: Vec<Option<probe::CpuSample>>,
        started: Vec<u64>,
        finish: Option<DoctorDone>,
    }

    impl Services for FakeServices {
        fn live(&mut self, prev: Option<&probe::CpuSample>) -> LiveData {
            self.prevs.push(prev.cloned());
            crate::live::tests_support::sample()
        }
        fn start_doctor(&mut self, generation: u64) {
            self.started.push(generation);
        }
        fn doctor_done(&mut self) -> Option<DoctorDone> {
            self.finish.take()
        }
    }

    #[test]
    fn the_loop_draws_handles_keys_and_quits_with_zero() {
        let mut app = App::new(Lang::En);
        let mut draws = Vec::new();
        let mut events = script(&[None, Some(Key::Tab), Some(Key::Char('q'))]);

        let code = run_loop(
            &mut app,
            &mut |app: &App| {
                draws.push(app.tab);
                Ok(())
            },
            &mut events,
            &mut FakeServices::default(),
        )
        .unwrap();

        assert_eq!(code, 0);
        assert_eq!(draws, vec![Tab::Live, Tab::Live, Tab::Doctor]);
    }

    #[test]
    fn a_failed_draw_ends_the_loop_with_the_error() {
        let mut app = App::new(Lang::En);
        let mut events = script(&[]);

        let r = run_loop(
            &mut app,
            &mut |_: &App| Err(io::Error::other("gone")),
            &mut events,
            &mut FakeServices::default(),
        );

        assert_eq!(r.unwrap_err().to_string(), "gone");
    }

    #[test]
    fn the_terminal_is_restored_on_return_error_and_panic() {
        let log = Rc::new(RefCell::new(Vec::new()));

        // Normal return and error return.
        for fail in [false, true] {
            let mut screen = FakeScreen(Rc::clone(&log));
            let r: io::Result<()> = (|| {
                let _restore = Restore::new(&mut screen);
                if fail {
                    return Err(io::Error::other("x"));
                }
                Ok(())
            })();
            assert_eq!(r.is_err(), fail);
        }
        // Panic.
        let mut screen = FakeScreen(Rc::clone(&log));
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _restore = Restore::new(&mut screen);
            panic!("boom");
        }));

        assert!(caught.is_err());
        assert_eq!(*log.borrow(), vec!["suspend", "suspend", "suspend"]);
    }

    #[test]
    fn key_presses_are_decoded_and_releases_ignored() {
        let press = |code, modifiers| KeyEvent::new(code, modifiers);
        let none = KeyModifiers::NONE;

        assert_eq!(
            key_from(press(KeyCode::Char('q'), none)),
            Some(Key::Char('q'))
        );
        assert_eq!(
            key_from(press(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Key::CtrlC)
        );
        assert_eq!(
            key_from(press(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            key_from(press(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(Key::BackTab)
        );
        assert_eq!(key_from(press(KeyCode::Esc, none)), Some(Key::Esc));
        assert_eq!(key_from(press(KeyCode::F(1), none)), None);
        let mut release = press(KeyCode::Char('q'), none);
        release.kind = KeyEventKind::Release;
        assert_eq!(key_from(release), None);
    }

    #[test]
    fn live_data_is_collected_before_the_first_draw_and_on_each_tick() {
        let mut app = App::new(Lang::En);
        let mut services = FakeServices::default();
        let mut events = Script(
            [
                Some(Event::Tick),
                None,
                Some(Event::Tick),
                Some(Event::Key(Key::Esc)),
            ]
            .into_iter()
            .collect(),
        );
        let mut first_draw_had_data = None;

        run_loop(
            &mut app,
            &mut |app: &App| {
                first_draw_had_data.get_or_insert(app.live.is_some());
                Ok(())
            },
            &mut events,
            &mut services,
        )
        .unwrap();

        assert_eq!(first_draw_had_data, Some(true));
        let sample = crate::live::tests_support::sample();
        let cpu = sample.cpu_sample().cloned();
        assert_eq!(
            services.prevs,
            vec![None, cpu, cpu],
            "each tick passes the last sample on"
        );
    }

    #[test]
    fn the_key_wait_ends_when_the_tick_is_due() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;

        assert_eq!(key_wait(t0, t0 + ms(1000), ms(250)), Some(ms(250)));
        assert_eq!(
            key_wait(t0, t0 + ms(100), ms(250)),
            Some(ms(100)),
            "never past the tick"
        );
        assert_eq!(
            key_wait(t0 + ms(1000), t0 + ms(1000), ms(250)),
            None,
            "due exactly now"
        );
        assert_eq!(
            key_wait(t0 + ms(1500), t0 + ms(1000), ms(250)),
            None,
            "overdue"
        );
    }

    #[test]
    fn keys_are_handled_while_the_checks_never_finish() {
        let mut app = App::new(Lang::En);
        let mut services = FakeServices::default();
        let mut tabs = Vec::new();
        let mut events = script(&[Some(Key::Tab), Some(Key::Down), Some(Key::Char('q'))]);

        let code = run_loop(
            &mut app,
            &mut |app: &App| {
                tabs.push(app.tab);
                Ok(())
            },
            &mut events,
            &mut services,
        )
        .unwrap();

        assert_eq!(code, 0);
        assert_eq!(services.started, vec![1], "one run, started at once");
        assert_eq!(tabs, vec![Tab::Live, Tab::Doctor, Tab::Doctor]);
        assert!(app.doctor.running);
    }

    #[test]
    fn a_finished_run_reaches_the_app() {
        let mut app = App::new(Lang::En);
        let mut services = FakeServices {
            finish: Some(DoctorDone {
                generation: 1,
                result: Ok(crate::testing::report()),
                finished_at: None,
            }),
            ..FakeServices::default()
        };
        let mut seen = Vec::new();
        let mut events = script(&[None, Some(Key::Char('r')), Some(Key::Esc)]);

        run_loop(
            &mut app,
            &mut |app: &App| {
                seen.push(app.doctor.report.is_some());
                Ok(())
            },
            &mut events,
            &mut services,
        )
        .unwrap();

        // The answer is picked up before the first draw.
        assert_eq!(seen, vec![true, true, true]);
        assert_eq!(services.started, vec![1, 2], "r started another run");
    }

    /// Waits up to five seconds for the thread's answer.
    fn wait(thread: &mut DoctorThread) -> DoctorDone {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(done) = thread.poll() {
                return done;
            }
            assert!(Instant::now() < until, "no answer from the check thread");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn fake_system() -> MakeSystem {
        use probe::testing::{FakeFs, FakeRunner, fake_system};
        Arc::new(|| fake_system(FakeFs::new(), FakeRunner::new()))
    }

    #[test]
    fn the_check_thread_runs_every_check_and_answers_once() {
        let mut checks = DoctorThread::new(fake_system(), Ok("/home/u".into()), || {
            Some("14:02:31".into())
        });
        assert!(checks.poll().is_none(), "nothing started yet");

        checks.start(7);
        let done = wait(&mut checks);

        assert_eq!(done.generation, 7);
        assert_eq!(done.finished_at.as_deref(), Some("14:02:31"));
        let report = done.result.unwrap();
        assert_eq!(report.findings.len(), doctor::all_checks().len());
        assert!(checks.poll().is_none(), "answered once");
    }

    #[test]
    fn without_a_current_directory_the_run_fails_with_the_reason() {
        let mut checks = DoctorThread::new(fake_system(), Err("cwd gone".into()), || None);

        checks.start(1);

        assert_eq!(wait(&mut checks).result, Err("cwd gone".into()));
    }

    #[test]
    fn a_check_thread_that_dies_ends_the_run_with_an_error() {
        let mut checks = DoctorThread::new(
            Arc::new(|| panic!("check thread panics on purpose")),
            Ok("/".into()),
            || None,
        );

        checks.start(3);
        let done = wait(&mut checks);

        assert_eq!(done.generation, 3);
        assert!(done.result.is_err());
    }

    #[test]
    fn only_a_clock_time_is_accepted_from_date() {
        assert!(is_clock_time("14:02:31"));
        for odd in ["", "14:02", "14:02:31 ", "14-02-31", "\x1b[2J0:00"] {
            assert!(!is_clock_time(odd), "{odd:?}");
        }
    }
}
