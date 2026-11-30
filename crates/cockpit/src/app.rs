//! The TUI's state and how events change it. No I/O: the runtime feeds events
//! in and carries out the returned [`Effect`]s.

use doctor::render::Lang;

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
}

/// Something only the runtime can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Collect Live data and send it back as [`Event::Live`].
    RefreshLive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub tab: Tab,
    pub lang: Lang,
    /// The latest Live data; `None` until the first collection.
    pub live: Option<LiveData>,
}

impl App {
    pub fn new(lang: Lang) -> Self {
        Self {
            tab: Tab::Live,
            lang,
            live: None,
        }
    }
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
    };
    match key {
        Key::Char('q') | Key::Esc | Key::CtrlC => return vec![Effect::Quit],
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

        for key in [Key::Char('x'), Key::Char('Q'), Key::Up, Key::Down] {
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
}
