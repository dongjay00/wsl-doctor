//! Drawing the [`App`](crate::app::App). Pure: reads the state, writes a frame.

mod chrome;
mod doctor;
mod live;

pub use chrome::draw;

/// Below this size (columns, rows) only a notice is shown.
pub const MIN_SIZE: (u16, u16) = (60, 16);

#[cfg(test)]
pub(crate) mod testing {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::app::App;

    /// Draws `app` on a `width`x`height` test terminal.
    pub(crate) fn render(app: &App, width: u16, height: u16) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| super::draw(frame, app)).unwrap();
        terminal
    }
}
