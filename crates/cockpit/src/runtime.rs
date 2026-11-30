//! The only part that touches the terminal: the event loop, entering and
//! leaving the TUI screen, and restoring the terminal on every way out.

use std::io;
use std::time::Duration;

use ratatui::crossterm::event::{self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{App, Effect, Event, Key, update};

/// How long to wait for a key before drawing again.
const POLL: Duration = Duration::from_millis(250);

/// Hands the terminal over to the TUI and back.
pub trait Screen {
    /// Gives the terminal back: raw mode off, alternate screen left.
    fn suspend(&mut self) -> io::Result<()>;
    /// Takes the terminal for the TUI again.
    fn resume(&mut self) -> io::Result<()>;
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

/// Draws, waits for an event, applies it; until an effect says to quit.
/// Returns the exit code.
pub fn run_loop(
    app: &mut App,
    draw: &mut dyn FnMut(&App) -> io::Result<()>,
    events: &mut dyn Events,
) -> io::Result<i32> {
    loop {
        draw(app)?;
        let Some(event) = events.next(POLL)? else {
            continue;
        };
        if update(app, event).contains(&Effect::Quit) {
            return Ok(0);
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

/// The real terminal's events. Resizes need no event: every loop draws anew.
pub struct TerminalEvents;

impl Events for TerminalEvents {
    fn next(&mut self, timeout: Duration) -> io::Result<Option<Event>> {
        if !event::poll(timeout)? {
            return Ok(None);
        }
        Ok(match event::read()? {
            event::Event::Key(key) => key_from(key).map(Event::Key),
            _ => None,
        })
    }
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
}
