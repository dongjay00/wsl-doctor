//! The only part that touches the terminal: the event loop, entering and
//! leaving the TUI screen, and restoring the terminal on every way out.

use std::io;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{self, Action, App, DoctorDone, Effect, Event, Key, Outcome, update};
use crate::live::LiveData;
use crate::text;

/// How long to wait for a key before drawing again.
const POLL: Duration = Duration::from_millis(250);

/// How often the Live tab refreshes.
pub const TICK: Duration = Duration::from_secs(1);

/// Hands the terminal over to the TUI and back.
pub trait Screen {
    /// Gives the terminal back: raw mode off, alternate screen left.
    fn suspend(&mut self) -> io::Result<()>;
    /// Takes the terminal for the TUI again, on a blank screen.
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
    /// Drops input that arrived while the TUI was away (e.g. the Enter that
    /// brought it back), so it is not taken as keys.
    fn drain(&mut self) -> io::Result<()>;
}

/// The plain terminal while the TUI is away.
pub trait Console {
    /// Prints one line.
    fn say(&mut self, line: &str);
    /// Prints `prompt` and reads one line.
    fn ask(&mut self, prompt: &str) -> io::Result<String>;
}

/// What remedy is asked to run, with the user's answers filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `wsl-doctor fix <check_id> [--memory <memory>]`, never `--dry-run`.
    Fix {
        check_id: String,
        memory: Option<String>,
    },
    /// `wsl-doctor undo`.
    Undo,
}

/// Everything needed to step aside for remedy's flow. `flow` runs the
/// request on the plain terminal and returns remedy's exit code.
pub struct Handover<'a> {
    pub screen: &'a mut dyn Screen,
    pub console: &'a mut dyn Console,
    pub flow: &'a mut dyn FnMut(Request) -> i32,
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

    /// The guarded screen, for suspending and resuming in between.
    pub fn screen(&mut self) -> &mut dyn Screen {
        &mut *self.screen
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
/// so keys are handled while a run is in progress. `draw`'s flag asks for a
/// full redraw (after the TUI was away). Returns the exit code.
pub fn run_loop(
    app: &mut App,
    draw: &mut dyn FnMut(&App, bool) -> io::Result<()>,
    events: &mut dyn Events,
    services: &mut dyn Services,
    handover: &mut Handover<'_>,
) -> io::Result<i32> {
    let mut effects = app::start(app);
    let mut full = false;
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
                    Effect::Suspend(action) => {
                        let outcome = hand_over(&action, app.lang, handover);
                        handover.screen.resume()?;
                        events.drain()?;
                        full = true;
                        effects.extend(update(app, Event::Resumed { action, outcome }));
                    }
                }
            }
        }
        draw(app, std::mem::take(&mut full))?;
        if let Some(event) = events.next(POLL)? {
            effects = update(app, event);
        }
    }
}

/// Steps aside for remedy: suspend the TUI, ask for a memory limit if the
/// fix needs one, run the flow, and wait for Enter. Nothing runs unless the
/// terminal was handed over. The caller resumes in every case.
fn hand_over(action: &Action, lang: doctor::render::Lang, h: &mut Handover<'_>) -> Outcome {
    if h.screen.suspend().is_err() {
        return Outcome::NotRun;
    }
    let outcome = match request(action, lang, h.console) {
        Some(request) => Outcome::from_code((h.flow)(request)),
        None => Outcome::Cancelled,
    };
    // A failed read (stdin closed) still returns to the TUI.
    let _ = h.console.ask(text::press_enter(lang));
    outcome
}

/// The request for `action`; `None` if the user gave no memory limit.
fn request(
    action: &Action,
    lang: doctor::render::Lang,
    console: &mut dyn Console,
) -> Option<Request> {
    let Action::Fix {
        check_id,
        needs_memory,
    } = action
    else {
        return Some(Request::Undo);
    };
    let memory = if *needs_memory {
        let answer = console.ask(text::memory_prompt(lang)).unwrap_or_default();
        let answer = answer.trim();
        if answer.is_empty() {
            console.say(text::cancelled(lang));
            return None;
        }
        Some(answer.to_owned())
    } else {
        None
    };
    // remedy collects a fresh snapshot first, which can take seconds.
    console.say(text::checking_now(lang));
    Some(Request::Fix {
        check_id: check_id.clone(),
        memory,
    })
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
        let wait = match self.wait(Instant::now(), timeout) {
            Wait::Tick => return Ok(Some(Event::Tick)),
            Wait::Key(wait) => wait,
        };
        if !event::poll(wait)? {
            return Ok(None);
        }
        Ok(match event::read()? {
            event::Event::Key(key) => key_from(key).map(Event::Key),
            _ => None,
        })
    }

    fn drain(&mut self) -> io::Result<()> {
        while event::poll(Duration::ZERO)? {
            event::read()?;
        }
        Ok(())
    }
}

/// What [`TerminalEvents::next`] does at a given moment.
#[derive(Debug, PartialEq, Eq)]
enum Wait {
    Tick,
    /// Wait this long for a key.
    Key(Duration),
}

impl TerminalEvents {
    /// The tick if it is due at `now`, the next one then a full [`TICK`]
    /// later (missed ticks are skipped, not fired in a burst); otherwise how
    /// long to wait for a key.
    fn wait(&mut self, now: Instant, timeout: Duration) -> Wait {
        match key_wait(now, self.next_tick, timeout) {
            Some(wait) => Wait::Key(wait),
            None => {
                self.next_tick = now + TICK;
                Wait::Tick
            }
        }
    }
}

/// How long to wait for a key: `None` when the tick is due now, otherwise
/// `timeout` cut short so the tick is not late.
fn key_wait(now: Instant, next_tick: Instant, timeout: Duration) -> Option<Duration> {
    (now < next_tick).then(|| timeout.min(next_tick - now))
}

/// Builds a [`probe::System`] inside the check thread (`System` is not `Send`).
pub type MakeSystem = Arc<dyn Fn() -> probe::System + Send + Sync>;

/// Runs checks on their own thread. Only the latest run is answered: `start`
/// drops the previous run's channel. The app starts a run while another is in
/// progress only after a fix or undo; the superseded thread may still finish
/// in the background (read-only), and its result goes nowhere.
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
            .name(CHECK_THREAD.into())
            .spawn(move || {
                let result = cwd.and_then(|cwd| {
                    std::panic::catch_unwind(AssertUnwindSafe(|| {
                        doctor::run_all(&probe::static_snapshot(&make_system(), &cwd))
                    }))
                    .map_err(|panic| stopped(Some(&*panic)))
                });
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
                result: Err(stopped(None)),
                finished_at: None,
            },
        };
        self.pending = None;
        Some(done)
    }
}

/// The name of the thread that runs the checks.
pub const CHECK_THREAD: &str = "wsl-doctor-check";

/// Why a run ended without a report: the thread died, with its panic message
/// when there is one.
fn stopped(panic: Option<&(dyn std::any::Any + Send)>) -> String {
    let message = panic.and_then(|p| {
        p.downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
    });
    match message {
        Some(message) => format!("the checks stopped unexpectedly: {message}"),
        None => "the checks stopped unexpectedly".into(),
    }
}

/// A panic hook.
pub type PanicHook = Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync>;

/// Wraps `hook` so a panic on the check thread skips it. The TUI's hook
/// (ratatui's) restores the terminal and prints the message, which is right
/// when the TUI dies but not when only the check thread does: the TUI keeps
/// running and shows the failure itself.
pub fn without_check_panics(hook: PanicHook) -> PanicHook {
    Box::new(move |info| {
        if thread::current().name() != Some(CHECK_THREAD) {
            hook(info);
        }
    })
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
        use ratatui::crossterm::{cursor, execute};
        ratatui::try_restore()?;
        // ratatui hides the cursor while it draws; the prompts need it. The
        // first draw after `resume` hides it again.
        execute!(io::stdout(), cursor::Show)
    }

    fn resume(&mut self) -> io::Result<()> {
        use ratatui::crossterm::{execute, terminal};
        terminal::enable_raw_mode()?;
        execute!(
            io::stdout(),
            terminal::EnterAlternateScreen,
            terminal::Clear(terminal::ClearType::All)
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use doctor::render::Lang;

    use super::*;
    use crate::app::{Notice, Tab};

    /// Everything the fakes did, in order.
    type Log = Rc<RefCell<Vec<String>>>;

    fn note(log: &Log, entry: impl Into<String>) {
        log.borrow_mut().push(entry.into());
    }

    /// Records each call; `suspend` fails if `fail_suspend`.
    struct FakeScreen {
        log: Log,
        fail_suspend: bool,
        fail_resume: bool,
    }

    impl FakeScreen {
        fn new(log: &Log) -> Self {
            Self {
                log: Rc::clone(log),
                fail_suspend: false,
                fail_resume: false,
            }
        }
    }

    impl Screen for FakeScreen {
        fn suspend(&mut self) -> io::Result<()> {
            note(&self.log, "suspend");
            if self.fail_suspend {
                return Err(io::Error::other("no terminal"));
            }
            Ok(())
        }
        fn resume(&mut self) -> io::Result<()> {
            note(&self.log, "resume");
            if self.fail_resume {
                return Err(io::Error::other("terminal gone"));
            }
            Ok(())
        }
    }

    /// Records what it printed; answers each question from `answers`, then
    /// with an empty line. The answer [`READ_FAILS`] is a failed read.
    struct FakeConsole {
        log: Log,
        answers: VecDeque<String>,
    }

    impl Console for FakeConsole {
        fn say(&mut self, line: &str) {
            note(&self.log, format!("say {line}"));
        }
        fn ask(&mut self, prompt: &str) -> io::Result<String> {
            note(&self.log, format!("ask {prompt}"));
            match self.answers.pop_front() {
                Some(answer) if answer == READ_FAILS => Err(io::Error::other("stdin closed")),
                answer => Ok(answer.unwrap_or_else(|| "\n".into())),
            }
        }
    }

    const READ_FAILS: &str = "<read fails>";

    /// Plays back a script; `None` entries are quiet polls. Fails when it
    /// runs out. Records drains in `log`.
    struct Script {
        events: VecDeque<Option<Event>>,
        log: Log,
    }

    impl Events for Script {
        fn next(&mut self, _timeout: Duration) -> io::Result<Option<Event>> {
            self.events
                .pop_front()
                .ok_or_else(|| io::Error::other("script ran out"))
        }
        fn drain(&mut self) -> io::Result<()> {
            note(&self.log, "drain");
            Ok(())
        }
    }

    fn script(events: &[Option<Key>]) -> Script {
        Script {
            events: events.iter().map(|k| k.map(Event::Key)).collect(),
            log: Log::default(),
        }
    }

    /// `run_loop` with fakes that are never asked to hand over.
    fn run_plain(
        app: &mut App,
        draw: &mut dyn FnMut(&App) -> io::Result<()>,
        events: &mut dyn Events,
        services: &mut dyn Services,
    ) -> io::Result<i32> {
        let log = Log::default();
        let mut screen = FakeScreen::new(&log);
        let mut console = FakeConsole {
            log: Rc::clone(&log),
            answers: VecDeque::new(),
        };
        let mut handover = Handover {
            screen: &mut screen,
            console: &mut console,
            flow: &mut |_| panic!("no flow expected"),
        };
        run_loop(
            app,
            &mut |app, _| draw(app),
            events,
            services,
            &mut handover,
        )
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

        let code = run_plain(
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

        let r = run_plain(
            &mut app,
            &mut |_: &App| Err(io::Error::other("gone")),
            &mut events,
            &mut FakeServices::default(),
        );

        assert_eq!(r.unwrap_err().to_string(), "gone");
    }

    #[test]
    fn the_terminal_is_restored_on_return_error_and_panic() {
        let log = Log::default();

        // Normal return and error return.
        for fail in [false, true] {
            let mut screen = FakeScreen::new(&log);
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
        let mut screen = FakeScreen::new(&log);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _restore = Restore::new(&mut screen);
            panic!("boom");
        }));

        assert!(caught.is_err());
        assert_eq!(*log.borrow(), vec!["suspend"; 3]);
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
        let mut events = Script {
            events: [
                Some(Event::Tick),
                None,
                Some(Event::Tick),
                Some(Event::Key(Key::Esc)),
            ]
            .into_iter()
            .collect(),
            log: Log::default(),
        };
        let mut first_draw_had_data = None;

        run_plain(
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

    /// After a stall (a slow draw, a suspended terminal) one tick fires and
    /// the next is a full tick later: missed ticks are not fired in a burst.
    #[test]
    fn missed_ticks_are_skipped() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut events = TerminalEvents {
            next_tick: t0 + TICK,
        };
        let stalled = t0 + TICK * 5 + ms(500);

        assert_eq!(events.wait(stalled, ms(250)), Wait::Tick);
        assert_eq!(events.wait(stalled, ms(250)), Wait::Key(ms(250)));
        assert_eq!(
            events.wait(stalled + TICK - ms(1), ms(250)),
            Wait::Key(ms(1))
        );
        assert_eq!(events.wait(stalled + TICK, ms(250)), Wait::Tick);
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

        let code = run_plain(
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

        run_plain(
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

    /// After a fix or undo the app starts a new run while the old one is
    /// stuck (an interop stall). The new run must be the one answered, or the
    /// tab shows "checking…" for good.
    #[test]
    fn a_new_run_supersedes_one_still_in_progress() {
        use probe::testing::{FakeFs, FakeRunner, fake_system};
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let (release, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let make: MakeSystem = Arc::new(move || {
            if seen.fetch_add(1, SeqCst) == 0 {
                let _ = gate.lock().unwrap().recv(); // the first run stalls
            }
            fake_system(FakeFs::new(), FakeRunner::new())
        });
        let mut checks = DoctorThread::new(make, Ok("/home/u".into()), || None);

        checks.start(1);
        let until = Instant::now() + Duration::from_secs(5);
        while calls.load(SeqCst) == 0 {
            assert!(Instant::now() < until, "the first run never started");
            thread::sleep(Duration::from_millis(1));
        }
        checks.start(2);
        let done = wait(&mut checks);
        release.send(()).unwrap();
        thread::sleep(Duration::from_millis(50));

        assert_eq!(done.generation, 2);
        assert!(
            checks.poll().is_none(),
            "the stalled run's answer goes nowhere"
        );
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
        let reason = done.result.unwrap_err();
        assert!(
            reason.starts_with("the checks stopped unexpectedly"),
            "{reason}"
        );
        assert!(
            reason.contains("check thread panics on purpose"),
            "{reason}"
        );
    }

    /// The thread can also die outside the checks (here: reading the clock),
    /// without sending anything. That too ends the run instead of leaving the
    /// tab "checking…" for good.
    #[test]
    fn a_check_thread_that_dies_without_answering_ends_the_run() {
        let mut checks = DoctorThread::new(fake_system(), Ok("/home/u".into()), || {
            panic!("clock panics on purpose")
        });

        checks.start(4);
        let done = wait(&mut checks);

        assert_eq!(done.generation, 4);
        let reason = done.result.unwrap_err();
        assert!(
            reason.starts_with("the checks stopped unexpectedly"),
            "{reason}"
        );
        assert!(checks.poll().is_none(), "answered once");
    }

    #[test]
    fn a_formatted_panic_message_is_kept_and_an_odd_one_is_left_out() {
        let formatted: Box<dyn std::any::Any + Send> = Box::new(format!("bad {}", 1));
        let odd: Box<dyn std::any::Any + Send> = Box::new(7_u8);

        assert_eq!(
            stopped(Some(&*formatted)),
            "the checks stopped unexpectedly: bad 1"
        );
        assert_eq!(stopped(Some(&*odd)), "the checks stopped unexpectedly");
    }

    /// A panic hook is process-wide; only this test sets one.
    #[test]
    fn a_panic_on_the_check_thread_leaves_the_terminal_hook_alone() {
        use std::sync::Mutex;
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let before = std::panic::take_hook();
        // Installed in one step, so no other test's panic sees half of it.
        std::panic::set_hook(without_check_panics(Box::new(|_| {
            let name = thread::current().name().unwrap_or("").to_owned();
            SEEN.lock().unwrap().push(name);
        })));

        for name in [CHECK_THREAD, "another"] {
            let joined = thread::Builder::new()
                .name(name.into())
                .spawn(|| panic!("on purpose"))
                .unwrap()
                .join();
            assert!(joined.is_err());
        }
        std::panic::set_hook(before);

        let seen = SEEN.lock().unwrap();
        assert!(seen.iter().any(|n| n == "another"), "{seen:?}");
        assert!(!seen.iter().any(|n| n == CHECK_THREAD), "{seen:?}");
    }

    #[test]
    fn only_a_clock_time_is_accepted_from_date() {
        assert!(is_clock_time("14:02:31"));
        for odd in ["", "14:02", "14:02:31 ", "14-02-31", "\x1b[2J0:00"] {
            assert!(!is_clock_time(odd), "{odd:?}");
        }
    }

    // --- Handing over to remedy ---

    /// What one run of the loop did.
    struct Run {
        /// The fakes' calls, then `start <generation>` for each check run.
        log: Vec<String>,
        /// For each draw: full redraw, and the notice shown.
        draws: Vec<(bool, Option<Notice>)>,
    }

    /// Runs the loop on the Doctor tab, with `report` as the first check's
    /// result, presses `keys`, then `q`. The flow logs its request and
    /// returns `code`; the console answers with `answers`.
    fn hand_over_with(
        report: doctor::Report,
        keys: &[Key],
        answers: &[&str],
        code: i32,
        fail_suspend: bool,
    ) -> Run {
        let screen = |log: &Log| FakeScreen {
            fail_suspend,
            ..FakeScreen::new(log)
        };
        let (run, result) = hand_over_on(report, keys, answers, code, screen);
        result.unwrap();
        run
    }

    /// `hand_over_with` on the screen `screen` makes, returning the loop's
    /// result instead of expecting success.
    fn hand_over_on(
        report: doctor::Report,
        keys: &[Key],
        answers: &[&str],
        code: i32,
        screen: impl Fn(&Log) -> FakeScreen,
    ) -> (Run, io::Result<i32>) {
        let log = Log::default();
        let mut app = App::new(Lang::En);
        app.tab = Tab::Doctor;
        let mut services = FakeServices {
            finish: Some(DoctorDone {
                generation: 1,
                result: Ok(report),
                finished_at: None,
            }),
            ..FakeServices::default()
        };
        let mut screen = screen(&log);
        let mut console = FakeConsole {
            log: Rc::clone(&log),
            answers: answers.iter().map(|a| a.to_string()).collect(),
        };
        let flow_log = Rc::clone(&log);
        let mut flow = |request: Request| {
            note(&flow_log, format!("flow {request:?}"));
            code
        };
        let mut handover = Handover {
            screen: &mut screen,
            console: &mut console,
            flow: &mut flow,
        };
        let mut events = Script {
            events: keys
                .iter()
                .chain([&Key::Char('q')])
                .map(|k| Some(Event::Key(*k)))
                .collect(),
            log: Rc::clone(&log),
        };
        let mut draws = Vec::new();

        let result = run_loop(
            &mut app,
            &mut |app, full| {
                draws.push((full, app.notice.clone()));
                Ok(())
            },
            &mut events,
            &mut services,
            &mut handover,
        );

        let mut log = log.borrow().clone();
        log.extend(services.started.iter().map(|g| format!("start {g}")));
        (Run { log, draws }, result)
    }

    fn fix_request(check_id: &str, memory: Option<&str>) -> String {
        format!(
            "flow {:?}",
            Request::Fix {
                check_id: check_id.into(),
                memory: memory.map(Into::into),
            }
        )
    }

    const ENTER: &str = "ask Press Enter to return to wsl-doctor…";

    /// `report()` with wslconfig-memory reporting no memory limit (Info).
    fn no_memory_limit() -> doctor::Report {
        use doctor::{Finding, Fix, Severity};
        let mut report = crate::testing::report();
        report.findings[2] = Finding::new("wslconfig-memory", Severity::Warn)
            .outcome("no-memory-limit")
            .fix(Fix::InWsl);
        report
    }

    #[test]
    fn f_steps_aside_runs_the_fix_and_checks_again() {
        let run = hand_over_with(crate::testing::report(), &[Key::Char('f')], &[], 0, false);

        assert_eq!(
            run.log,
            [
                "suspend".to_string(),
                "say Checking…".into(),
                fix_request("wslconfig-memory", None),
                ENTER.into(),
                "resume".into(),
                "drain".into(),
                "start 1".into(),
                "start 2".into(),
            ]
        );
        let done = Notice::Flow {
            action: Action::Fix {
                check_id: "wslconfig-memory".into(),
                needs_memory: false,
            },
            outcome: Outcome::Done,
        };
        assert_eq!(
            run.draws,
            [(false, None), (true, Some(done))],
            "a full redraw with the outcome after coming back"
        );
    }

    #[test]
    fn the_exit_code_becomes_the_outcome() {
        for (code, outcome) in [(1, Outcome::Declined), (2, Outcome::Failed)] {
            let run = hand_over_with(
                crate::testing::report(),
                &[Key::Char('u')],
                &[],
                code,
                false,
            );

            assert_eq!(
                run.draws[1].1,
                Some(Notice::Flow {
                    action: Action::Undo,
                    outcome
                })
            );
            assert!(run.log.contains(&"resume".to_string()), "{:?}", run.log);
        }
    }

    #[test]
    fn undo_runs_without_checking_first() {
        let run = hand_over_with(crate::testing::report(), &[Key::Char('u')], &[], 0, false);

        assert_eq!(run.log[..3], ["suspend", "flow Undo", ENTER]);
    }

    #[test]
    fn a_missing_memory_limit_is_asked_for_and_passed_on() {
        let run = hand_over_with(no_memory_limit(), &[Key::Char('f')], &[" 8GB \n"], 0, false);

        assert_eq!(
            run.log[..5],
            [
                "suspend".to_string(),
                "ask Memory limit for WSL (e.g. 8GB; empty to cancel): ".into(),
                "say Checking…".into(),
                fix_request("wslconfig-memory", Some("8GB")),
                ENTER.into(),
            ]
        );
    }

    #[test]
    fn an_empty_memory_limit_runs_nothing() {
        let run = hand_over_with(no_memory_limit(), &[Key::Char('f')], &["\n"], 0, false);

        assert_eq!(
            run.log[..6],
            [
                "suspend",
                "ask Memory limit for WSL (e.g. 8GB; empty to cancel): ",
                "say Cancelled; nothing was changed.",
                ENTER,
                "resume",
                "drain",
            ]
        );
        assert!(matches!(
            run.draws[1].1,
            Some(Notice::Flow {
                outcome: Outcome::Cancelled,
                ..
            })
        ));
    }

    /// A failed read is no answer: nothing is made up and run, and the TUI
    /// still comes back.
    #[test]
    fn a_failed_memory_prompt_read_cancels_and_still_returns() {
        let run = hand_over_with(
            no_memory_limit(),
            &[Key::Char('f')],
            &[READ_FAILS],
            0,
            false,
        );

        assert!(
            !run.log.iter().any(|l| l.starts_with("flow")),
            "{:?}",
            run.log
        );
        assert!(run.log.contains(&"resume".to_string()), "{:?}", run.log);
        assert!(run.log.contains(&"drain".to_string()), "{:?}", run.log);
        assert!(matches!(
            run.draws[1].1,
            Some(Notice::Flow {
                outcome: Outcome::Cancelled,
                ..
            })
        ));
    }

    /// If the TUI cannot take the terminal back, the loop ends with that
    /// error (the caller's `Restore` puts the terminal right) instead of
    /// drawing into a terminal it does not hold.
    #[test]
    fn a_failed_resume_ends_the_loop_with_the_error() {
        let screen = |log: &Log| FakeScreen {
            fail_resume: true,
            ..FakeScreen::new(log)
        };

        let (run, result) =
            hand_over_on(crate::testing::report(), &[Key::Char('u')], &[], 0, screen);

        assert_eq!(result.unwrap_err().to_string(), "terminal gone");
        assert_eq!(run.log[..4], ["suspend", "flow Undo", ENTER, "resume"]);
        assert!(!run.log.contains(&"drain".to_string()), "{:?}", run.log);
        assert_eq!(run.draws.len(), 1, "nothing drawn after the failed resume");
    }

    #[test]
    fn without_the_terminal_nothing_runs() {
        let run = hand_over_with(crate::testing::report(), &[Key::Char('u')], &[], 0, true);

        assert_eq!(run.log[..3], ["suspend", "resume", "drain"]);
        assert!(
            !run.log.iter().any(|l| l.starts_with("flow")),
            "{:?}",
            run.log
        );
        assert!(matches!(
            run.draws[1].1,
            Some(Notice::Flow {
                outcome: Outcome::NotRun,
                ..
            })
        ));
    }
}
