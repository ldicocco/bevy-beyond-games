//! The edge twin's terminal dashboard (Chapter 15): the measured and the
//! predicted temperature, the bench's points, and recent events. The view is
//! a function of the World, drawn into the terminal or into memory.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_ratatui::RatatuiContext;
use ch14_node_logic::Interlock;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::Line;
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph};
use ratatui::{Frame, Terminal};

use crate::{Epoch, Noted, Shadow};

const MEASURED: Color = Color::Yellow;
const MODEL: Color = Color::Cyan;

/// The latest events, for the events pane.
#[derive(Resource, Default)]
pub struct EventLog(VecDeque<Noted>);

pub fn collect(mut noted: MessageReader<Noted>, mut log: ResMut<EventLog>) {
    for event in noted.read().filter(|e| !e.measurement) {
        log.0.push_back(event.clone());
        if log.0.len() > 5 {
            log.0.pop_front();
        }
    }
}

/// A run condition: true at most once per `period` of wall-clock time.
pub fn every(period: Duration) -> impl FnMut() -> bool + Clone {
    let mut next: Option<Instant> = None;
    move || {
        let now = Instant::now();
        let due = next.is_none_or(|n| now >= n);
        if due {
            next = Some(now + period);
        }
        due
    }
}

pub fn draw(
    mut context: ResMut<RatatuiContext>,
    shadow: Res<Shadow>,
    log: Option<Res<EventLog>>,
    epoch: Res<Epoch>,
) -> Result {
    let events = log.as_deref().map(|l| &l.0);
    context.draw(|frame| render(frame, &shadow, events, epoch.now_s()))?;
    Ok(())
}

// ANCHOR: render
/// Describes the whole screen.
pub fn render(
    frame: &mut Frame,
    shadow: &Shadow,
    events: Option<&VecDeque<Noted>>,
    now_s: f64,
) {
    let [header, body, log, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(7),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let node = if shadow.node_online {
        "online"
    } else {
        "offline"
    };
    let broker = if shadow.broker_up {
        "connected"
    } else {
        "lost"
    };
    let title = format!(
        " Edge twin - {} {node} - broker {broker} - {now_s:.1} s",
        shadow.node
    );
    frame.render_widget(Line::from(title).bold(), header);
    let [chart, side] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(30)]).areas(body);
    render_chart(frame, chart, shadow, now_s);
    render_points(frame, side, shadow);
    let lines: Vec<Line> = events
        .into_iter()
        .flatten()
        .map(|e| Line::from(format!(" {:6.2}  {}", e.at_s, e.text)))
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" Events ")),
        log,
    );
    frame.render_widget(Line::from(" Q quit"), footer);
}
// ANCHOR_END: render

fn render_chart(frame: &mut Frame, area: Rect, shadow: &Shadow, now_s: f64) {
    let measured: Vec<(f64, f64)> =
        shadow.history.iter().map(|&(t, m, _)| (t, m)).collect();
    let model: Vec<(f64, f64)> =
        shadow.history.iter().map(|&(t, _, p)| (t, p)).collect();
    let dataset = |name, data, color| {
        Dataset::default()
            .name(name)
            .data(data)
            .marker(Marker::Quadrant)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(color))
    };
    // The last 20 s, moving in steps of 5 s.
    let end = (now_s / 5.0).ceil().max(4.0) * 5.0;
    let start = end - 20.0;
    let chart = Chart::new(vec![
        dataset("measured", &measured, MEASURED),
        dataset("model", &model, MODEL),
    ])
    .block(Block::bordered().title(" Plate temperature, degC "))
    .x_axis(
        Axis::default()
            .bounds([start, end])
            .labels([format!("{start:.0}"), format!("{end:.0} s")]),
    )
    .y_axis(
        Axis::default()
            .bounds([20.0, 70.0])
            .labels(["20", "45", "70"]),
    );
    frame.render_widget(chart, area);
}

fn render_points(frame: &mut Frame, area: Rect, shadow: &Shadow) {
    let number = |v: Option<f64>, digits: usize, unit: &str| {
        v.map_or("-".to_string(), |v| format!("{v:.digits$} {unit}"))
    };
    let predicted = shadow.model.predicted();
    let relay = shadow.relay.map_or("-", |on| if on { "on" } else { "off" });
    let interlock = shadow
        .interlock
        .and_then(|code| Interlock::from_code(code as i32));
    let interlock = interlock.map_or("-", Interlock::describe);
    let drift = match (shadow.drift.raised, shadow.drift_raised_at_s) {
        (true, Some(t)) => format!("RAISED at {t:.1} s"),
        (false, Some(t)) => format!("cleared (raised {t:.1} s)"),
        _ => "none".into(),
    };
    let row = |label: &str, value: String| Line::from(format!(" {label:<10} {value}"));
    let lines = vec![
        row("measured", number(shadow.measured_c, 2, "degC")).fg(MEASURED),
        row("model", number(predicted, 2, "degC")).fg(MODEL),
        row(
            "residual",
            shadow
                .residual_k
                .map_or("-".into(), |r| format!("{r:+.2} K")),
        ),
        row("relay", relay.into()),
        row("interlock", interlock.into()),
        row("parts", number(shadow.parts, 0, "")),
        Line::default(),
        row("drift", drift).bold(),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" Bench ")),
        area,
    );
}

// ANCHOR: print_frames
/// Runs the app, and prints the dashboard as text at each of `times`
/// (seconds since the start), as it would look in an 88x24 terminal.
pub fn print_frames(mut app: App, times: &[f64]) -> AppExit {
    app.init_resource::<EventLog>()
        .add_systems(Update, collect.after(crate::script));
    let mut terminal = Terminal::new(TestBackend::new(88, 24)).expect("in memory");
    let mut pending: VecDeque<f64> = times.iter().copied().collect();
    let exit = crate::run_until_exit(&mut app, Duration::from_millis(20), |world| {
        let now_s = world.resource::<Epoch>().now_s();
        while pending.front().is_some_and(|&t| now_s >= t) {
            pending.pop_front();
            let (shadow, log) =
                (world.resource::<Shadow>(), world.resource::<EventLog>());
            let drawn =
                terminal.draw(|frame| render(frame, shadow, Some(&log.0), now_s));
            println!("{}", buffer_to_text(&drawn.expect("in memory").buffer));
        }
        pending.is_empty()
    });
    crate::print_summary(app.world().resource::<Shadow>());
    exit
}
// ANCHOR_END: print_frames

/// The characters of a buffer, one line per row, without trailing spaces
/// (Chapter 15's `buffer_to_text`, for one-cell characters only).
fn buffer_to_text(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    let rows = buffer.content.chunks(width);
    let lines: Vec<String> = rows
        .map(|row| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            line.trim_end().to_string()
        })
        .collect();
    lines.join("\n")
}
