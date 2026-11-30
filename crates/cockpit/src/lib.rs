//! cockpit — the wsl-doctor TUI: live resources and checks, with fixes run
//! through remedy's own flow (see `spec/SPEC-cockpit.md`).
//!
//! [`app`] holds the state, [`view`] draws it, and [`runtime`] is the only
//! part that touches the terminal.

pub mod app;
pub mod live;
pub mod runtime;
mod text;
pub mod view;

use std::io;

use doctor::render::Lang;

use app::App;
use runtime::{Restore, Services, TerminalEvents, TerminalScreen, run_loop};

/// Runs the TUI until the user quits. The caller checks that stdin and stdout
/// are terminals. Returns the exit code.
pub fn run(lang: Lang) -> io::Result<i32> {
    // Raw mode, alternate screen, and a panic hook that restores both.
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(err) => {
            ratatui::restore(); // undo whatever part of the setup succeeded
            return Err(err);
        }
    };
    let mut screen = TerminalScreen;
    let _restore = Restore::new(&mut screen);
    let mut app = App::new(lang);
    run_loop(
        &mut app,
        &mut |app: &App| terminal.draw(|frame| view::draw(frame, app)).map(|_| ()),
        &mut TerminalEvents::new(),
        &mut RealServices {
            sys: probe::System::real(),
        },
    )
}

/// The real system.
struct RealServices {
    sys: probe::System,
}

impl Services for RealServices {
    fn live(&mut self, prev: Option<&probe::CpuSample>) -> live::LiveData {
        live::collect(&self.sys, prev)
    }
}
