//! The Live tab: memory, cache, swap, CPU and disk gauges, then the processes
//! using the most memory.

use doctor::EvidenceValue;
use doctor::render::{escape_control, format_value};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Cell, Gauge, Paragraph, RenderDirection, Row, Sparkline, Table};

use crate::app::App;
use crate::live::{self, LARGE_CACHE, Level, LiveData};
use crate::text;
use probe::{MemInfo, Probed};

/// Width of the label column ("Memory", "디스크 (/)").
const LABEL: u16 = 12;
/// Width of the figures column ("5.2 GiB / 15.6 GiB  ≥30%").
const FIGURES: u16 = 26;

/// The gauges, the blank line under them, and the least of the process list
/// (heading, column names, three processes) kept when graphs are added.
const GAUGES: u16 = 5;
const MIN_PROCESSES: u16 = 5;
/// The two graph rows and a blank line after them.
const GRAPHS: u16 = 3;

pub(super) fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let lang = app.lang;
    let Some(data) = &app.live else {
        frame.render_widget(Paragraph::new(text::collecting(lang)), area);
        return;
    };
    // The graphs only where three processes still fit below them, so the
    // smallest screens look as before.
    let graphs_height = if area.height >= GAUGES + 1 + GRAPHS + MIN_PROCESSES {
        GRAPHS
    } else {
        0
    };
    let [gauges, _, graphs, procs] = Layout::vertical([
        Constraint::Length(GAUGES),
        Constraint::Length(1),
        Constraint::Length(graphs_height),
        Constraint::Min(0),
    ])
    .areas(area);
    if graphs_height > 0 {
        let [memory_row, cpu_row, _] = Layout::vertical([Constraint::Length(1); 3]).areas(graphs);
        draw_graph(
            frame,
            memory_row,
            &text::memory_graph(lang),
            app.history.memory(),
            lang,
        );
        draw_graph(
            frame,
            cpu_row,
            &text::cpu_graph(lang),
            app.history.cpu(),
            lang,
        );
    }
    let rows: [Rect; 5] = Layout::vertical([Constraint::Length(1); 5]).areas(gauges);
    let memory = &data.snapshot.memory;
    let lines = [
        (
            text::memory(lang),
            with_mem(memory, |m| used_row(live::memory_used(m), m.total, "")),
        ),
        (text::cache(lang), with_mem(memory, cache_row)),
        (text::swap(lang), with_mem(memory, |m| swap_row(m, lang))),
        (text::cpu(lang), cpu_row(data)),
        (
            text::disk(lang),
            match &data.disk {
                Probed::Ok(d) => used_row(d.used, d.total, ""),
                Probed::Unavailable { reason } => Figure::Unavailable(reason.clone()),
            },
        ),
    ];
    for ((label, row), area) in lines.into_iter().zip(rows) {
        draw_row(frame, area, label, row, lang);
    }
    draw_processes(frame, data, lang, procs);
}

/// One gauge row, before drawing.
#[derive(Debug, Clone, PartialEq)]
enum Figure {
    Gauge { ratio: f64, figures: String },
    Text(String),
    Unavailable(String),
}

fn with_mem(memory: &Probed<MemInfo>, f: impl FnOnce(&MemInfo) -> Figure) -> Figure {
    match memory {
        Probed::Ok(m) => f(m),
        Probed::Unavailable { reason } => Figure::Unavailable(reason.clone()),
    }
}

fn gib(bytes: u64) -> String {
    format_value(&EvidenceValue::Bytes(bytes))
}

fn used_row(used: u64, total: u64, note: &str) -> Figure {
    Figure::Gauge {
        ratio: live::ratio(used, total),
        figures: format!("{} / {}{note}", gib(used), gib(total)),
    }
}

fn cache_row(m: &MemInfo) -> Figure {
    let cache = live::cache(m);
    let note = if live::ratio(cache, m.total) >= LARGE_CACHE {
        "  ≥30%"
    } else {
        ""
    };
    used_row(cache, m.total, note)
}

fn swap_row(m: &MemInfo, lang: doctor::render::Lang) -> Figure {
    match live::swap_used(m) {
        Some(used) => used_row(used, m.swap_total, ""),
        None => Figure::Text(text::no_swap(lang).into()),
    }
}

fn cpu_row(data: &LiveData) -> Figure {
    match (&data.snapshot.cpu, data.snapshot.cpu_usage) {
        (Probed::Unavailable { reason }, _) => Figure::Unavailable(reason.clone()),
        (_, None) => Figure::Text("—".into()), // the first tick has nothing to compare with
        (_, Some(percent)) => Figure::Gauge {
            ratio: f64::from(percent / 100.0).clamp(0.0, 1.0),
            figures: String::new(),
        },
    }
}

fn colour(level: Level) -> Color {
    match level {
        Level::Normal => Color::Green,
        Level::High => Color::Yellow,
        Level::Critical => Color::Red,
    }
}

fn draw_row(frame: &mut Frame, area: Rect, label: &str, row: Figure, lang: doctor::render::Lang) {
    let [label_area, gauge_area, figures_area] = Layout::horizontal([
        Constraint::Length(LABEL),
        Constraint::Min(10),
        Constraint::Length(FIGURES),
    ])
    .spacing(1)
    .areas(area);
    frame.render_widget(Line::from(label.to_owned()), label_area);
    match row {
        Figure::Gauge { ratio, figures } => {
            let gauge = Gauge::default()
                .ratio(ratio)
                .label(format!("{}%", live::percent(ratio)))
                .gauge_style(Style::default().fg(colour(live::level(ratio))));
            frame.render_widget(gauge, gauge_area);
            frame.render_widget(Line::from(figures), figures_area);
        }
        Figure::Text(text) => frame.render_widget(Line::from(text), gauge_area),
        Figure::Unavailable(reason) => {
            let [rest] = Layout::horizontal([Constraint::Min(0)]).areas(Rect {
                width: gauge_area.width + figures_area.width + 1,
                ..gauge_area
            });
            frame.render_widget(
                Line::from(format!(
                    "{}: {}",
                    text::unavailable(lang),
                    escape_control(&reason)
                )),
                rest,
            );
        }
    }
}

/// One graph row: label, the history as a sparkline on a fixed 0–100% scale
/// (newest at the right; a short history leaves the left blank), then the
/// current and highest values. `—` when there is no history yet.
fn draw_graph(
    frame: &mut Frame,
    area: Rect,
    label: &str,
    values: &[u8],
    lang: doctor::render::Lang,
) {
    let [label_area, graph_area, figures_area] = Layout::horizontal([
        Constraint::Length(LABEL),
        Constraint::Min(10),
        Constraint::Length(FIGURES),
    ])
    .spacing(1)
    .areas(area);
    frame.render_widget(Line::from(label.to_owned()), label_area);
    let (Some(&now), Some(&peak)) = (values.last(), values.iter().max()) else {
        frame.render_widget(Line::from("—"), graph_area);
        return;
    };
    // Newest first, drawn right to left: the newest value is at the right edge.
    let newest_first: Vec<u64> = values.iter().rev().map(|&v| u64::from(v)).collect();
    let graph = Sparkline::default()
        .data(&newest_first)
        .max(100)
        .direction(RenderDirection::RightToLeft)
        // On one row a low value (an idle CPU) would round to an empty cell
        // and look like no data; recorded values show at least `▁`, cells
        // with no value at all stay blank.
        .bar_set(ratatui::symbols::bar::Set {
            empty: ratatui::symbols::bar::ONE_EIGHTH,
            ..ratatui::symbols::bar::NINE_LEVELS
        })
        // Coloured by the newest value on the gauges' scale (the CPU gauge
        // uses the same one).
        .style(Style::default().fg(colour(live::level(f64::from(now) / 100.0))));
    frame.render_widget(graph, graph_area);
    frame.render_widget(
        Line::from(text::now_and_peak(lang, now, peak)),
        figures_area,
    );
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / f64::from(1u32 << 20))
}

/// The heading, then a table of the processes (as many rows as fit).
fn draw_processes(frame: &mut Frame, data: &LiveData, lang: doctor::render::Lang, area: Rect) {
    let [heading, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    frame.render_widget(Line::from(text::top_processes(lang)), heading);
    match &data.snapshot.top_processes {
        Probed::Ok(procs) => {
            let rows = procs.iter().map(|p| {
                Row::new([
                    Cell::from(Text::from(p.pid.to_string()).right_aligned()),
                    Cell::from(escape_control(&p.name).into_owned()),
                    Cell::from(Text::from(mib(p.rss)).right_aligned()),
                ])
            });
            let header = Row::new([
                Cell::from(Text::from("PID").right_aligned()),
                Cell::from(text::name(lang)),
                Cell::from(Text::from("RSS").right_aligned()),
            ]);
            let widths = [
                Constraint::Length(8),
                Constraint::Length(16),
                Constraint::Length(12),
            ];
            frame.render_widget(Table::new(rows, widths).header(header), rest);
        }
        Probed::Unavailable { reason } => frame.render_widget(
            Line::from(format!(
                "{}: {}",
                text::unavailable(lang),
                escape_control(reason)
            )),
            rest,
        ),
    }
}

#[cfg(test)]
mod tests {
    use doctor::render::Lang;
    use probe::{CpuSample, ProcInfo};

    use super::*;
    use crate::live::tests_support::{GIB, sample};
    use crate::view::testing::render;

    /// The Live tab after one tick of `data` (as `update` records it).
    fn app_with(lang: Lang, data: LiveData) -> App {
        let mut app = App::new(lang);
        app.history.push(&data);
        app.live = Some(data);
        app
    }

    /// The Live tab after `ticks` seconds: memory climbing 20%→79% in steps
    /// of 1, CPU idle with a spike every 10 ticks.
    fn app_after(lang: Lang, ticks: u64, cpu: bool) -> App {
        let mut app = App::new(lang);
        let mut data = sample();
        for t in 0..ticks {
            mem(&mut data).available = 16 * GIB - (16 * GIB * (20 + t % 60) / 100);
            data.snapshot.cpu_usage = cpu.then_some(if t % 10 == 9 { 90.0 } else { 5.0 });
            app.history.push(&data);
        }
        app.live = Some(data);
        app
    }

    /// Spec live-graphs B: the last minute under the gauges, newest at the
    /// right; a short history leaves the left blank; none shows `—`.
    #[test]
    fn graphs_of_the_last_minute() {
        let mut shown = String::new();
        for lang in Lang::ALL {
            for (ticks, cpu) in [(60, true), (5, true), (5, false)] {
                let screen = render(&app_after(lang, ticks, cpu), 80, 24);
                let text = screen.backend().to_string();
                for line in text
                    .lines()
                    .filter(|l| l.contains(text::graph_label_marker(lang)))
                {
                    shown.push_str(line);
                    shown.push('\n');
                }
            }
        }
        insta::assert_snapshot!(shown);
    }

    /// A low value still draws (`▁`) so an idle CPU is not mistaken for no
    /// data; cells without a value stay blank.
    #[test]
    fn a_low_value_still_shows_and_missing_history_stays_blank() {
        let text = render(&app_after(Lang::En, 3, true), 80, 24)
            .backend()
            .to_string();
        let cpu = text.lines().find(|l| l.contains("CPU 1 min")).unwrap();
        // Between the label and the figures: blanks, then the three values.
        let graph = cpu
            .split("CPU 1 min")
            .nth(1)
            .unwrap()
            .split("now")
            .next()
            .unwrap();

        assert_eq!(graph.trim(), "▁▁▁", "{cpu}");
        assert!(
            graph.trim_end().ends_with("▁▁▁") && graph.starts_with("   "),
            "{cpu}"
        );
    }

    /// `peak` is the highest value in the history, even one older than the
    /// graph is wide; `now` is the newest.
    #[test]
    fn peak_is_the_highest_value_kept_and_now_the_newest() {
        let cpu_line = |values: &[f32], width| {
            let mut app = App::new(Lang::En);
            let mut data = sample();
            for &v in values {
                data.snapshot.cpu_usage = Some(v);
                app.history.push(&data);
            }
            app.live = Some(data);
            let text = render(&app, width, 24).backend().to_string();
            text.lines()
                .find(|l| l.contains("CPU 1 min"))
                .unwrap()
                .to_owned()
        };

        let line = cpu_line(&[10.0, 90.0, 30.0], 80);
        assert!(
            line.contains("now 30%") && line.contains("peak 90%"),
            "{line}"
        );

        let mut values = vec![5.0; 60];
        values[0] = 70.0; // oldest kept, off the left of a 60-column graph
        let line = cpu_line(&values, 60);
        assert!(
            line.contains("now 5%") && line.contains("peak 70%"),
            "{line}"
        );
    }

    /// The graphs need room for three processes below them; otherwise (the
    /// smallest screens) the tab is as before.
    #[test]
    fn graphs_show_only_with_room_for_three_processes() {
        let has_graphs = |height| {
            let text = render(&app_after(Lang::En, 10, true), 80, height)
                .backend()
                .to_string();
            text.contains("1 min")
        };

        assert!(!has_graphs(16), "the smallest screen");
        assert!(!has_graphs(17));
        assert!(has_graphs(18));
    }

    fn mem(data: &mut LiveData) -> &mut MemInfo {
        match &mut data.snapshot.memory {
            Probed::Ok(m) => m,
            Probed::Unavailable { .. } => unreachable!("sample has memory"),
        }
    }

    #[test]
    fn the_live_tab_in_english() {
        insta::assert_snapshot!(render(&app_with(Lang::En, sample()), 80, 24).backend());
    }

    #[test]
    fn the_live_tab_in_korean() {
        insta::assert_snapshot!(render(&app_with(Lang::Ko, sample()), 80, 24).backend());
    }

    #[test]
    fn unavailable_items_show_their_reason_and_the_rest_still_shows() {
        let mut data = sample();
        data.snapshot.memory = Probed::Unavailable {
            reason: "cannot read /proc/meminfo".into(),
        };
        data.snapshot.top_processes = Probed::Unavailable {
            reason: "permission denied".into(),
        };

        insta::assert_snapshot!(render(&app_with(Lang::En, data), 80, 24).backend());
    }

    #[test]
    fn the_first_tick_has_no_cpu_figure_and_no_swap_is_said() {
        let mut data = sample();
        data.snapshot.cpu_usage = None;
        mem(&mut data).swap_total = 0;
        mem(&mut data).swap_free = 0;

        let shown = render(&app_with(Lang::En, data), 80, 24)
            .backend()
            .to_string();

        let line = |label: &str| {
            shown
                .lines()
                .find(|l| l.contains(label))
                .unwrap_or_default()
                .to_owned()
        };
        assert!(line("CPU").contains('—'), "{shown}");
        assert!(!line("CPU").contains('%'), "{shown}");
        assert!(line("Swap").contains("no swap"), "{shown}");
    }

    #[test]
    fn the_large_cache_mark_starts_at_30_percent() {
        let shown = |cache: u64| {
            let mut data = sample();
            let m = mem(&mut data);
            (m.total, m.cached, m.buffers, m.sreclaimable) = (1000, cache, 0, 0);
            let screen = render(&app_with(Lang::En, data), 80, 24)
                .backend()
                .to_string();
            screen
                .lines()
                .find(|l| l.contains("Cache"))
                .unwrap_or_default()
                .contains("≥30%")
        };
        assert!(!shown(299));
        assert!(shown(300));
        assert!(shown(301));
    }

    #[test]
    fn control_characters_in_process_names_are_escaped() {
        let mut data = sample();
        data.snapshot.top_processes = Probed::Ok(vec![ProcInfo {
            pid: 9,
            name: "evil\x1b[2J\nx".into(),
            rss: GIB,
        }]);

        let shown = render(&app_with(Lang::En, data), 80, 24)
            .backend()
            .to_string();

        assert!(!shown.contains('\x1b'), "{shown:?}");
        assert!(shown.contains(r"evil\x1b[2J\nx"), "{shown}");
    }

    #[test]
    fn control_characters_in_unavailable_reasons_are_escaped() {
        let mut data = sample();
        data.snapshot.memory = Probed::Unavailable {
            reason: "mem\x1b[2J\n".into(),
        };
        data.snapshot.top_processes = Probed::Unavailable {
            reason: "procs\x07".into(),
        };

        let shown = render(&app_with(Lang::En, data), 80, 24)
            .backend()
            .to_string();

        assert!(!shown.contains(['\x1b', '\x07']), "{shown:?}");
        assert!(shown.contains(r"mem\x1b[2J\n"), "{shown}");
        assert!(shown.contains(r"procs\x07"), "{shown}");
    }

    #[test]
    fn a_short_terminal_shows_as_many_processes_as_fit() {
        let mut data = sample();
        data.snapshot.top_processes = Probed::Ok(
            (1..=10)
                .map(|pid| ProcInfo {
                    pid,
                    name: format!("p{pid}"),
                    rss: GIB,
                })
                .collect(),
        );

        let shown = render(&app_with(Lang::En, data), 60, 16)
            .backend()
            .to_string();

        assert!(shown.contains(" p1 "), "{shown}");
        assert!(!shown.contains(" p10 "), "cut off at the bottom: {shown}");
        assert!(
            shown.lines().last().unwrap_or_default().contains("quit"),
            "key hints stay: {shown}"
        );
    }

    #[test]
    fn before_the_first_collection_it_says_so() {
        let shown = render(&App::new(Lang::En), 80, 24).backend().to_string();

        assert!(shown.contains("collecting"), "{shown}");
    }

    #[test]
    fn cpu_usage_drives_the_cpu_gauge() {
        let mut data = sample();
        data.snapshot.cpu = Probed::Ok(CpuSample { idle: 1, total: 2 });
        data.snapshot.cpu_usage = Some(95.0);

        let Figure::Gauge { ratio, figures } = cpu_row(&data) else {
            panic!("{:?}", cpu_row(&data));
        };
        assert!((ratio - 0.95).abs() < 1e-6, "{ratio}");
        assert_eq!(figures, "");
    }
}
