//! cockpit — the wsl-doctor TUI: live resources and checks, with fixes run
//! through remedy's own flow (see `spec/SPEC-cockpit.md`).
//!
//! [`app`] holds the state, [`view`] draws it, and [`runtime`] is the only
//! part that touches the terminal.

pub mod app;
pub mod live;
pub mod runtime;
#[cfg(test)]
mod testing;
mod text;
pub mod view;

use std::io::{self, BufRead, Write};

use doctor::render::Lang;

use app::App;
pub use runtime::Request;
use runtime::{
    Console, DoctorThread, Handover, Restore, Services, TerminalEvents, TerminalScreen, run_loop,
};

/// Runs the TUI until the user quits. The caller checks that stdin and stdout
/// are terminals. For `f` and `u` the TUI steps aside and calls `flow` on the
/// plain terminal; it runs remedy's own fix or undo flow and returns its exit
/// code. `flush_input` drops keys typed before a question there (the binary:
/// `tcflush`), called right before each answer is read. Returns the exit code.
pub fn run(
    lang: Lang,
    flush_input: &mut dyn FnMut(),
    flow: &mut dyn FnMut(Request) -> i32,
) -> io::Result<i32> {
    // Raw mode, alternate screen, and a panic hook that restores both.
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(err) => {
            ratatui::restore(); // undo whatever part of the setup succeeded
            return Err(err);
        }
    };
    // ratatui's hook restores the terminal; the check thread must not trigger it.
    std::panic::set_hook(runtime::without_check_panics(std::panic::take_hook()));
    let mut screen = TerminalScreen;
    let mut restore = Restore::new(&mut screen);
    let mut app = App::new(lang);
    let mut handover = Handover {
        screen: restore.screen(),
        console: &mut PlainConsole { flush_input },
        flow,
    };
    run_loop(
        &mut app,
        &mut |app: &App, full| {
            if full {
                // The screen was left and cleared on resume, so ratatui's copy
                // of it is stale. A new Terminal starts from a blank copy;
                // `Terminal::clear` would ask the terminal for the cursor
                // position, which not every terminal answers.
                terminal =
                    ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(io::stdout()))?;
            }
            terminal.draw(|frame| view::draw(frame, app)).map(|_| ())
        },
        &mut TerminalEvents::new(),
        &mut RealServices {
            sys: probe::System::real(),
            checks: DoctorThread::new(
                std::sync::Arc::new(probe::System::real),
                std::env::current_dir()
                    .map_err(|err| format!("current directory unavailable: {err}")),
                runtime::local_time,
            ),
        },
        &mut handover,
    )
}

/// stdin and stdout while the TUI is away.
struct PlainConsole<'a> {
    flush_input: &'a mut dyn FnMut(),
}

impl Console for PlainConsole<'_> {
    fn say(&mut self, line: &str) {
        let mut out = io::stdout().lock();
        // Nowhere to report a failed write to the terminal itself.
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }

    fn ask(&mut self, prompt: &str) -> io::Result<String> {
        ask_on(
            &mut io::stdout().lock(),
            &mut io::stdin().lock(),
            self.flush_input,
            prompt,
        )
    }
}

/// Shows `prompt`, drops anything typed before it showed, then reads one
/// line: only what is typed after the question is the answer.
fn ask_on(
    out: &mut dyn Write,
    input: &mut dyn BufRead,
    flush_input: &mut dyn FnMut(),
    prompt: &str,
) -> io::Result<String> {
    write!(out, "{prompt}")?;
    out.flush()?;
    flush_input();
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line)
}

/// The real system.
struct RealServices {
    sys: probe::System,
    checks: DoctorThread,
}

impl Services for RealServices {
    fn live(&mut self, prev: Option<&probe::CpuSample>) -> live::LiveData {
        live::collect(&self.sys, prev)
    }

    fn start_doctor(&mut self, generation: u64) {
        self.checks.start(generation);
    }

    fn doctor_done(&mut self) -> Option<app::DoctorDone> {
        self.checks.poll()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Log = Rc<RefCell<Vec<String>>>;

    /// Logs what is written (and flushed) to the terminal.
    struct Out(Log);
    impl Write for Out {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0
                .borrow_mut()
                .push(format!("write {}", String::from_utf8_lossy(buf)));
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Logs the moment the answer is read.
    struct In(Log, &'static [u8]);
    impl io::Read for In {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.borrow_mut().push("read".into());
            let n = self.1.len().min(buf.len());
            buf[..n].copy_from_slice(&self.1[..n]);
            self.1 = &self.1[n..];
            Ok(n)
        }
    }

    /// Spec hardening-2 D7: keys typed before a question shows (while the TUI
    /// was away) are dropped; the flush comes after the prompt, before the read.
    #[test]
    fn a_question_drops_typed_ahead_input_after_showing_the_prompt() {
        let log = Log::default();
        let flush_log = Rc::clone(&log);
        let mut flush_input = move || flush_log.borrow_mut().push("flush".into());
        let mut input = io::BufReader::new(In(Rc::clone(&log), b"8GB\n"));

        let answer = ask_on(
            &mut Out(Rc::clone(&log)),
            &mut input,
            &mut flush_input,
            "Memory limit: ",
        )
        .unwrap();

        assert_eq!(answer, "8GB\n");
        assert_eq!(
            log.borrow()[..3],
            ["write Memory limit: ", "flush", "read"],
            "{:?}",
            log.borrow()
        );
    }
}
