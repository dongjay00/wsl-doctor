//! Drawing the [`App`](crate::app::App). Pure: reads the state, writes a frame.

mod chrome;
mod doctor;
mod live;

pub use chrome::draw;

/// Below this size (columns, rows) only a notice is shown.
pub const MIN_SIZE: (u16, u16) = (60, 16);

/// Draws `text` wrapped to `area`, one column narrower. ratatui 0.30's word
/// wrap can put a double-width character (Korean) in the last free cell, where
/// it spills one cell to the right; the spare column takes the spill instead
/// of a border.
fn wrapped<'a>(
    frame: &mut ratatui::Frame,
    text: impl Into<ratatui::text::Text<'a>>,
    trim: bool,
    area: ratatui::layout::Rect,
) {
    use ratatui::widgets::{Paragraph, Wrap};
    let area = ratatui::layout::Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim }), area);
}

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
