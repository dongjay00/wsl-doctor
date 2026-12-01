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
/// code. Returns the exit code.
pub fn run(lang: Lang, flow: &mut dyn FnMut(Request) -> i32) -> io::Result<i32> {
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
        console: &mut PlainConsole,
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
struct PlainConsole;

impl Console for PlainConsole {
    fn say(&mut self, line: &str) {
        let mut out = io::stdout().lock();
        // Nowhere to report a failed write to the terminal itself.
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }

    fn ask(&mut self, prompt: &str) -> io::Result<String> {
        let mut out = io::stdout().lock();
        write!(out, "{prompt}")?;
        out.flush()?;
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        Ok(line)
    }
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
