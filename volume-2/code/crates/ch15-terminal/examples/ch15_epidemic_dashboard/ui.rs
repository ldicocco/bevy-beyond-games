//! The dashboard: what it shows (a view of the World) and where it is drawn
//! (the terminal, or a buffer in memory).

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::log::{LogPlugin, tracing_subscriber};
use bevy::prelude::*;
use bevy_ratatui::RatatuiContext;
use ch15_terminal::buffer_to_text;
use ch15_terminal::epidemic::{DailyCounts, SimParams, TimeSeries, one_day};
use ratatui::backend::{CrosstermBackend, TestBackend};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph, Sparkline};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};

use crate::events::{LogLines, capture_layer, collect_log_lines, log_milestones};
use crate::pace::Pace;

const SUSCEPTIBLE: Color = Color::Blue;
const INFECTED: Color = Color::Red;
const RECOVERED: Color = Color::Green;

// ANCHOR: view
/// Everything the dashboard shows, borrowed from the World. A `SystemParam`
/// bundles the resources, so every draw system takes one parameter.
#[derive(SystemParam)]
pub struct DashboardView<'w> {
    params: Res<'w, SimParams>,
    series: Res<'w, TimeSeries>,
    pace: Res<'w, Pace>,
    events: Res<'w, LogLines>,
}
// ANCHOR_END: view

// ANCHOR: draw
/// Draws the dashboard into the terminal that bevy_ratatui set up.
pub fn draw(mut context: RatatuiContext, view: DashboardView) -> Result {
    context.draw(|frame| view.render(frame))?;
    Ok(())
}
// ANCHOR_END: draw

impl DashboardView<'_> {
    // ANCHOR: render
    /// Describes the whole screen; ratatui works out what changed.
    pub fn render(&self, frame: &mut Frame) {
        let [header, body, events, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(6),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [chart, side] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(32)])
                .areas(body);

        self.render_header(frame, header);
        self.render_chart(frame, chart);
        self.render_side_panel(frame, side);
        frame.render_widget(self.events_pane(), events);
        frame.render_widget(
            Line::from(" Space pause · N next day · + - speed · Q quit").dark_gray(),
            footer,
        );
    }
    // ANCHOR_END: render

    fn render_header(&self, frame: &mut Frame, area: Rect) {
        let p = &self.params;
        let today = self.series.today();
        let state = if self.series.is_over(p.max_days) {
            "finished".to_string()
        } else if self.pace.paused {
            "PAUSED".to_string()
        } else {
            format!("{} days/s", self.pace.days_per_second)
        };
        let model = format!(
            " SIR · {} agents · {:?} · p {} · seed {}",
            p.population, p.mobility, p.infection_probability, p.seed
        );
        frame.render_widget(Line::from(model), area);
        // Drawn second, so on a narrow terminal it covers the description.
        let status = format!(" day {} · {state} ", today.day);
        frame.render_widget(Line::from(status).bold().right_aligned(), area);
    }

    // ANCHOR: chart
    fn render_chart(&self, frame: &mut Frame, area: Rect) {
        // The chart borrows its points, so they live in this function.
        let points = |count: fn(&DailyCounts) -> u32| {
            let series = self.series.0.iter();
            series
                .map(|day| (f64::from(day.day), f64::from(count(day))))
                .collect::<Vec<_>>()
        };
        let (s, i, r) = (
            points(|d| d.susceptible),
            points(|d| d.infected),
            points(|d| d.recovered),
        );
        // The x axis grows in steps of 60 days as the run goes on.
        let days = (self.series.today().day.max(60)).div_ceil(60) * 60;
        let population = f64::from(self.params.population);
        let dataset = |name, data, color| {
            Dataset::default()
                .name(name)
                .data(data)
                .marker(Marker::Quadrant)
                .graph_type(GraphType::Line)
                .style(Style::new().fg(color))
        };
        let chart = Chart::new(vec![
            dataset("susceptible", &s, SUSCEPTIBLE),
            dataset("infected", &i, INFECTED),
            dataset("recovered", &r, RECOVERED),
        ])
        .block(Block::bordered().title(" Agents per compartment "))
        .x_axis(Axis::default().bounds([0.0, f64::from(days)]).labels([
            "0".to_string(),
            format!("{}", days / 2),
            format!("{days} days"),
        ]))
        .y_axis(Axis::default().bounds([0.0, population]).labels([
            "0".to_string(),
            format!("{}", population / 2.0),
            format!("{population}"),
        ]));
        frame.render_widget(chart, area);
    }
    // ANCHOR_END: chart

    fn render_side_panel(&self, frame: &mut Frame, area: Rect) {
        let [numbers, sparkline] =
            Layout::vertical([Constraint::Length(9), Constraint::Fill(1)]).areas(area);
        let today = self.series.today();
        let summary = self.series.summary();
        let population = f64::from(self.params.population);
        let row = |label: &'static str, count: u32, color| {
            Line::from(vec![
                Span::raw(format!(" {label:<12}")).fg(color),
                Span::raw(format!(
                    "{count:>6} {:>6.1} %",
                    100.0 * f64::from(count) / population
                )),
            ])
        };
        let lines = vec![
            row("susceptible", today.susceptible, SUSCEPTIBLE),
            row("infected", today.infected, INFECTED),
            row("recovered", today.recovered, RECOVERED),
            Line::default(),
            Line::from(format!(
                " peak {:>6} on day {}",
                summary.peak_infected, summary.peak_day
            )),
            Line::from(format!(
                " attack rate {:>6.1} %",
                100.0 * summary.attack_rate
            )),
        ];
        frame.render_widget(
            Paragraph::new(lines)
                .block(Block::bordered().title(format!(" Day {} ", today.day))),
            numbers,
        );

        // ANCHOR: sparkline
        // New infections per day: yesterday's susceptible minus today's.
        let new_cases: Vec<u64> = self
            .series
            .0
            .windows(2)
            .map(|pair| u64::from(pair[0].susceptible - pair[1].susceptible))
            .collect();
        // One bar per column; the scale is the busiest day so far, so that
        // quiet days look quiet.
        let width = usize::from(sparkline.width.saturating_sub(2));
        let recent = &new_cases[new_cases.len().saturating_sub(width)..];
        let busiest = new_cases.iter().copied().max().unwrap_or(1);
        frame.render_widget(
            Sparkline::default()
                .block(
                    Block::bordered()
                        .title(format!(" New infections, last {width} days ")),
                )
                .data(recent)
                .max(busiest)
                .style(Style::new().fg(INFECTED)),
            sparkline,
        );
        // ANCHOR_END: sparkline
    }

    fn events_pane(&self) -> Paragraph<'_> {
        let shown = 4;
        let lines = self
            .events
            .0
            .iter()
            .skip(self.events.0.len().saturating_sub(shown));
        let lines: Vec<Line> = lines
            .map(|(level, message)| {
                let level_style = match *level {
                    bevy::log::Level::ERROR => Style::new().red(),
                    bevy::log::Level::WARN => Style::new().yellow(),
                    _ => Style::new().dark_gray(),
                };
                Line::from(vec![
                    Span::styled(format!(" {level:<5} "), level_style),
                    Span::raw(message.as_str()),
                ])
            })
            .collect();
        Paragraph::new(lines).block(Block::bordered().title(" Events "))
    }
}

// ANCHOR: print_frames
/// A terminal that draws into a buffer in memory instead of a real terminal.
#[derive(Resource)]
struct MemoryTerminal(Terminal<TestBackend>);

/// The days whose frames `--frames` prints.
#[derive(Resource)]
struct FrameDays(Vec<u32>);

/// Prints the dashboard as it looks at the end of each of `days`.
pub fn print_frames(mut app: App, days: &[u32], (cols, rows): (u16, u16)) -> AppExit {
    // The test backend cannot fail: its error type is `Infallible`.
    let Ok(terminal) = Terminal::new(TestBackend::new(cols, rows));
    app.add_plugins(LogPlugin {
        // The events pane still shows log messages; nothing goes to stderr.
        fmt_layer: |_| {
            let discard =
                tracing_subscriber::fmt::Layer::default().with_writer(std::io::sink);
            Some(Box::new(discard))
        },
        custom_layer: capture_layer,
        ..default()
    })
    .insert_resource(Pace::new(crate::DEFAULT_SPEED))
    .insert_resource(MemoryTerminal(terminal))
    .insert_resource(FrameDays(days.to_vec()))
    .add_systems(
        Update,
        (one_day, log_milestones, exit_after_last_frame).chain(),
    )
    .add_systems(PostUpdate, print_frame.after(collect_log_lines));
    crate::run_until_exit(&mut app, Duration::ZERO)
}

fn print_frame(
    mut screen: ResMut<MemoryTerminal>,
    days: Res<FrameDays>,
    view: DashboardView,
) {
    let today = view.series.today().day;
    if !days.0.contains(&today) {
        return;
    }
    let Ok(frame) = screen.0.draw(|frame| view.render(frame));
    println!("Day {today}:");
    print!("{}", buffer_to_text(frame.buffer));
}

fn exit_after_last_frame(
    days: Res<FrameDays>,
    series: Res<TimeSeries>,
    mut exit: MessageWriter<AppExit>,
) {
    let last = days.0.iter().copied().max().unwrap_or(0);
    if series.today().day >= last {
        exit.write(AppExit::Success);
    }
}
// ANCHOR_END: print_frames

// ANCHOR: measure
/// Counts the bytes a backend writes, and throws them away.
#[derive(Clone, Default)]
struct ByteCounter(Arc<AtomicUsize>);

impl Write for ByteCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.fetch_add(bytes.len(), Ordering::Relaxed);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A crossterm backend, writing the same escape sequences it would send to a
/// terminal, into a counter. A fixed viewport needs no terminal to ask for
/// its size.
#[derive(Resource)]
struct CountingTerminal {
    terminal: Terminal<CrosstermBackend<ByteCounter>>,
    bytes: ByteCounter,
    /// Time and bytes of every frame drawn.
    frames: Vec<(Duration, usize)>,
}

fn draw_counted(mut screen: ResMut<CountingTerminal>, view: DashboardView) -> Result {
    let bytes_before = screen.bytes.0.load(Ordering::Relaxed);
    let started = Instant::now();
    screen.terminal.draw(|frame| view.render(frame))?;
    let elapsed = started.elapsed();
    let bytes = screen.bytes.0.load(Ordering::Relaxed) - bytes_before;
    screen.frames.push((elapsed, bytes));
    Ok(())
}
// ANCHOR_END: measure

/// Runs the epidemic twice, flat out: once without drawing, once drawing
/// the dashboard after every simulated day, and reports what drawing costs.
pub fn measure(params: SimParams, (cols, rows): (u16, u16)) -> AppExit {
    // Without drawing.
    let mut app = crate::build_app(params.clone());
    app.add_systems(Update, one_day);
    let started = Instant::now();
    crate::run_until_exit(&mut app, Duration::ZERO);
    let simulation = started.elapsed();
    let days = app.world().resource::<TimeSeries>().today().day;

    // Drawing after every day.
    let bytes = ByteCounter::default();
    let options = TerminalOptions {
        viewport: Viewport::Fixed(Rect::new(0, 0, cols, rows)),
    };
    let terminal =
        Terminal::with_options(CrosstermBackend::new(bytes.clone()), options)
            .expect("a fixed viewport needs no terminal");
    let mut app = crate::build_app(params);
    app.insert_resource(Pace::new(crate::DEFAULT_SPEED))
        .init_resource::<LogLines>()
        .insert_resource(CountingTerminal {
            terminal,
            bytes,
            frames: Vec::new(),
        })
        .add_systems(Update, (one_day, draw_counted).chain());
    crate::run_until_exit(&mut app, Duration::ZERO);
    let frames = &app.world().resource::<CountingTerminal>().frames;

    let per_day = simulation.as_secs_f64() / f64::from(days);
    let draw_time: Duration = frames.iter().map(|(time, _)| *time).sum();
    let per_frame = draw_time.as_secs_f64() / frames.len() as f64;
    let first_bytes = frames[0].1;
    let later: Vec<usize> = frames[1..].iter().map(|(_, bytes)| *bytes).collect();
    let mean_bytes = later.iter().sum::<usize>() as f64 / later.len() as f64;
    let max_bytes = later.iter().copied().max().unwrap_or(0);
    println!(
        "Simulated {days} days without drawing in {:.3} s ({:.2} ms per day).",
        simulation.as_secs_f64(),
        1000.0 * per_day
    );
    println!(
        "Drew the {cols}x{rows} dashboard after each day: {} frames, {:.2} ms per frame.",
        frames.len(),
        1000.0 * per_frame
    );
    println!(
        "Escape sequences: {first_bytes} bytes for the first frame, \
         {mean_bytes:.0} per frame after it (at most {max_bytes})."
    );
    println!("Redrawing at a fixed rate costs, per second of wall-clock time:");
    println!("   rate   drawing time   share of one core   output");
    for rate in [1.0, 10.0, 30.0, 60.0] {
        println!(
            "  {rate:>3} Hz   {:>8.2} ms   {:>13.2} %   {:>6.1} kB/s",
            1000.0 * rate * per_frame,
            100.0 * rate * per_frame,
            rate * mean_bytes / 1000.0
        );
    }
    AppExit::Success
}

// ANCHOR: test
#[cfg(test)]
mod tests {
    use bevy::ecs::system::SystemState;
    use ch15_terminal::epidemic::{Mobility, volume_1_params};

    use super::*;

    /// The dashboard is a function of the World, so a test can draw it into
    /// memory and read the text, without a terminal.
    #[test]
    fn the_dashboard_shows_the_peak() {
        let mut app = crate::build_app(volume_1_params(Mobility::RandomWalk, 0.25, 42));
        app.insert_resource(Pace::new(20.0))
            .init_resource::<LogLines>()
            .add_systems(Update, one_day);
        app.finish();
        app.cleanup();
        loop {
            app.update();
            if app.world().resource::<TimeSeries>().today().day == 84 {
                break;
            }
        }

        let Ok(mut terminal) = Terminal::new(TestBackend::new(88, 26));
        let mut view = SystemState::<DashboardView>::new(app.world_mut());
        let view = view.get(app.world()).expect("the resources exist");
        let Ok(frame) = terminal.draw(|frame| view.render(frame));
        let text = buffer_to_text(frame.buffer);
        assert!(text.contains("day 84 · 20 days/s"));
        assert!(text.contains("peak    457 on day 84"));
    }
}
// ANCHOR_END: test
