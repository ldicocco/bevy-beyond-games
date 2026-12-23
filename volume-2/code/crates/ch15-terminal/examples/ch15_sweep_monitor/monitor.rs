//! The monitor: a Bevy app on the main thread that shows the sweep's
//! progress. It simulates nothing; it only reads the workers' messages.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevy::app::{ScheduleRunnerPlugin, TerminalCtrlCHandlerPlugin};
use bevy::prelude::*;
use bevy_ratatui::event::KeyMessage;
use bevy_ratatui::{RatatuiContext, TerminalKeysPlugin, TerminalPlugins};
use ch15_terminal::buffer_to_text;
use ch15_terminal::epidemic::{Mobility, SimParams, Summary};
use crossbeam_channel::Receiver;
use crossterm::event::{KeyCode, KeyEventKind};
use ratatui::backend::TestBackend;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::symbols;
use ratatui::text::Line;
use ratatui::widgets::{Block, Gauge, Paragraph, Row, Table};
use ratatui::{Frame, Terminal};

use crate::sweep::{Progress, summary_text};

/// Width of the "infected over time" column, in characters.
const SPARK_WIDTH: usize = 24;

// ANCHOR: sweep_state
/// Where one run stands, as far as the monitor knows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Status {
    Queued,
    Running { worker: usize, day: u32 },
    Done,
}

struct RunRow {
    status: Status,
    /// Infected agents per day, as reported.
    infected: Vec<u32>,
    summary: Option<Summary>,
}

/// The whole sweep as the monitor sees it.
#[derive(Resource)]
struct Sweep {
    jobs: Vec<SimParams>,
    runs: Vec<RunRow>,
    workers: usize,
    started: Instant,
    /// Wall-clock time the whole sweep took, once it is done.
    took: Option<Duration>,
    inbox: Receiver<Progress>,
    /// Shared with the workers: set to stop them.
    cancel: Arc<AtomicBool>,
}

// ANCHOR_END: sweep_state

impl Sweep {
    fn finished(&self) -> usize {
        self.runs
            .iter()
            .filter(|run| run.status == Status::Done)
            .count()
    }
}

// ANCHOR: receive
/// Moves every message that has arrived since the last update into the rows.
fn receive_progress(mut sweep: ResMut<Sweep>) {
    let sweep = &mut *sweep;
    for message in sweep.inbox.try_iter() {
        match message {
            Progress::Started { job, worker } => {
                sweep.runs[job].status = Status::Running { worker, day: 0 };
            }
            Progress::Day { job, day, infected } => {
                let run = &mut sweep.runs[job];
                if let Status::Running { worker, .. } = run.status {
                    run.status = Status::Running { worker, day };
                }
                run.infected.push(infected);
            }
            Progress::Finished { job, summary } => {
                sweep.runs[job].status = Status::Done;
                sweep.runs[job].summary = Some(summary);
                if sweep.finished() == sweep.runs.len() {
                    sweep.took = Some(sweep.started.elapsed());
                }
            }
        }
    }
}
// ANCHOR_END: receive

// ANCHOR: plugin
/// Everything the monitor needs, except where it draws.
pub struct MonitorPlugin {
    pub jobs: Vec<SimParams>,
    pub workers: usize,
    pub inbox: Receiver<Progress>,
    pub cancel: Arc<AtomicBool>,
}

impl Plugin for MonitorPlugin {
    fn build(&self, app: &mut App) {
        let runs = self
            .jobs
            .iter()
            .map(|_| RunRow {
                status: Status::Queued,
                infected: Vec::new(),
                summary: None,
            })
            .collect();
        app.insert_resource(Sweep {
            jobs: self.jobs.clone(),
            runs,
            workers: self.workers,
            started: Instant::now(),
            took: None,
            inbox: self.inbox.clone(),
            cancel: self.cancel.clone(),
        })
        .add_systems(PreUpdate, receive_progress);
    }
}
// ANCHOR_END: plugin

// ANCHOR: monitor_run
/// The dashboard in the terminal: 30 updates per second, redrawn every one
/// (the monitor does no other work).
pub fn run_in_terminal(monitor: MonitorPlugin) -> AppExit {
    let cancel = monitor.cancel.clone();
    let exit = App::new()
        .add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
                Duration::from_secs_f64(1.0 / 30.0),
            )),
            TerminalCtrlCHandlerPlugin,
            TerminalPlugins.build().disable::<TerminalKeysPlugin>(),
            monitor,
        ))
        .add_systems(Update, handle_keys)
        .add_systems(PostUpdate, draw)
        .run();
    // However the monitor ended (Q, Ctrl+C, a signal), stop the workers.
    cancel.store(true, Ordering::Relaxed);
    exit
}
// ANCHOR_END: monitor_run

// ANCHOR: keys
fn handle_keys(
    mut keys: MessageReader<KeyMessage>,
    sweep: Res<Sweep>,
    mut exit: MessageWriter<AppExit>,
) {
    for key in keys.read() {
        if key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
        {
            sweep.cancel.store(true, Ordering::Relaxed);
            exit.write(AppExit::Success);
        }
    }
}
// ANCHOR_END: keys

fn draw(mut context: RatatuiContext, sweep: Res<Sweep>) -> Result {
    context.draw(|frame| render(frame, &sweep))?;
    Ok(())
}

// ANCHOR: render
fn render(frame: &mut Frame, sweep: &Sweep) {
    let total = sweep.runs.len();
    let finished = sweep.finished();
    // When every run is done, the summary takes the lines it needs.
    let summary = (finished == total).then(|| {
        let results: Vec<Summary> =
            sweep.runs.iter().filter_map(|run| run.summary).collect();
        summary_text(&sweep.jobs, &results)
    });
    let summary_height = summary
        .as_ref()
        .map_or(0, |text| text.lines().count() as u16 + 2);
    let [header, gauge, runs, summary_area, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(summary_height),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Line::from(format!(
            " Parameter sweep · {total} runs · {} workers · {:.1} s",
            sweep.workers,
            sweep.took.unwrap_or(sweep.started.elapsed()).as_secs_f64()
        ))
        .bold(),
        header,
    );
    frame.render_widget(
        Gauge::default()
            .ratio(finished as f64 / total as f64)
            .label(format!("{finished} of {total} runs finished"))
            .gauge_style(Style::new().green().on_dark_gray()),
        gauge,
    );
    render_runs(frame, runs, sweep);
    if let Some(text) = summary {
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title(" Summary ")),
            summary_area,
        );
    }
    frame.render_widget(Line::from(" Q stop and quit").dark_gray(), footer);
}
// ANCHOR_END: render

// ANCHOR: runs_table
fn render_runs(frame: &mut Frame, area: Rect, sweep: &Sweep) {
    // Show the rows around the first run that is not finished yet.
    let visible = usize::from(area.height.saturating_sub(3));
    let first_open = sweep
        .runs
        .iter()
        .position(|run| run.status != Status::Done)
        .unwrap_or(0);
    let offset = first_open
        .saturating_sub(2)
        .min(sweep.runs.len().saturating_sub(visible));
    // One character of the sparkline covers this many days, for every row.
    let longest = sweep
        .runs
        .iter()
        .map(|run| run.infected.len())
        .max()
        .unwrap_or(1);
    let days_per_char = longest.div_ceil(SPARK_WIDTH).max(1);

    let rows = sweep
        .runs
        .iter()
        .zip(&sweep.jobs)
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(index, (run, params))| {
            let mobility = match params.mobility {
                Mobility::RandomWalk => "random walk",
                Mobility::WellMixed => "well mixed",
            };
            let status = match run.status {
                Status::Queued => "queued".to_string(),
                Status::Running { worker, day } => format!("w{worker:<2} day {day}"),
                Status::Done => format!("done {} d", run.infected.len()),
            };
            let (peak, attack) = match run.summary {
                Some(s) => (
                    s.peak_infected.to_string(),
                    format!("{:.1} %", 100.0 * s.attack_rate),
                ),
                None => (String::new(), String::new()),
            };
            let row = Row::new([
                format!("{:>2}", index + 1),
                mobility.to_string(),
                format!("{:.2}", params.infection_probability),
                params.seed.to_string(),
                status,
                sparkline(&run.infected, days_per_char),
                format!("{peak:>6}"),
                format!("{attack:>6}"),
            ]);
            match run.status {
                Status::Running { .. } => row.yellow(),
                _ => row,
            }
        });
    let widths = [
        Constraint::Length(2),
        Constraint::Length(11),
        Constraint::Length(4),
        Constraint::Length(4),
        Constraint::Length(12),
        Constraint::Length(SPARK_WIDTH as u16),
        Constraint::Length(6),
        Constraint::Length(6),
    ];
    let table = Table::new(rows, widths)
        .header(
            Row::new([
                "#",
                "mobility",
                "p",
                "seed",
                "status",
                "infected over time",
                "  peak",
                "attack",
            ])
            .bold(),
        )
        .block(Block::bordered().title(" Runs "));
    frame.render_widget(table, area);
}

// ANCHOR: row_sparkline
/// A row-sized sparkline made of the eight bar characters, scaled to the
/// run's own peak. Each character covers `days_per_char` days.
fn sparkline(infected: &[u32], days_per_char: usize) -> String {
    let peak = infected.iter().copied().max().unwrap_or(0).max(1);
    let bars = symbols::bar::NINE_LEVELS;
    let levels = [
        bars.empty,
        bars.one_eighth,
        bars.one_quarter,
        bars.three_eighths,
        bars.half,
        bars.five_eighths,
        bars.three_quarters,
        bars.seven_eighths,
        bars.full,
    ];
    infected
        .chunks(days_per_char)
        .map(|chunk| {
            let value = chunk.iter().copied().max().unwrap_or(0);
            levels[(8 * value).div_ceil(peak) as usize]
        })
        .collect()
}
// ANCHOR_END: row_sparkline
// ANCHOR_END: runs_table

// ANCHOR: print_frames
/// Draws the monitor into memory when `at` runs have finished, and prints it.
#[derive(Resource)]
struct FrameAt {
    terminal: Terminal<TestBackend>,
    finished: VecDeque<usize>,
}

pub fn print_frames(
    monitor: MonitorPlugin,
    at: Vec<usize>,
    (cols, rows): (u16, u16),
) -> AppExit {
    let Ok(terminal) = Terminal::new(TestBackend::new(cols, rows));
    App::new()
        .add_plugins((
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(5))),
            monitor,
        ))
        .insert_resource(FrameAt {
            terminal,
            finished: at.into(),
        })
        .add_systems(PostUpdate, print_frame)
        .run()
}

fn print_frame(
    mut frames: ResMut<FrameAt>,
    sweep: Res<Sweep>,
    mut exit: MessageWriter<AppExit>,
) {
    let finished = sweep.finished();
    let Some(&next) = frames.finished.front() else {
        exit.write(AppExit::Success);
        return;
    };
    // A count beyond the number of runs stands for the end of the sweep.
    if finished >= next.min(sweep.runs.len()) {
        frames.finished.pop_front();
        let Ok(frame) = frames.terminal.draw(|frame| render(frame, &sweep));
        println!("After {finished} finished runs:");
        print!("{}", buffer_to_text(frame.buffer));
    }
}
// ANCHOR_END: print_frames

#[cfg(test)]
mod tests {
    use ch15_terminal::epidemic::volume_1_params;

    use super::*;

    fn summary(days: u32) -> Summary {
        Summary {
            days,
            peak_infected: 400,
            peak_day: 80,
            attack_rate: 0.5,
        }
    }

    #[test]
    fn progress_messages_move_the_rows() {
        let (sender, inbox) = crossbeam_channel::unbounded();
        let params = volume_1_params(Mobility::RandomWalk, 0.25, 1);
        let mut app = App::new();
        app.add_plugins(MonitorPlugin {
            jobs: vec![params; 2],
            workers: 1,
            inbox,
            cancel: Arc::default(),
        });
        for message in [
            Progress::Started { job: 0, worker: 3 },
            Progress::Day {
                job: 0,
                day: 1,
                infected: 25,
            },
            Progress::Day {
                job: 0,
                day: 2,
                infected: 30,
            },
        ] {
            sender.send(message).unwrap();
        }
        app.update();
        let sweep = app.world().resource::<Sweep>();
        assert_eq!(sweep.runs[0].status, Status::Running { worker: 3, day: 2 });
        assert_eq!(sweep.runs[0].infected, [25, 30]);
        assert_eq!(sweep.runs[1].status, Status::Queued);
        assert_eq!((sweep.finished(), sweep.took), (0, None));

        for message in [
            Progress::Finished {
                job: 0,
                summary: summary(2),
            },
            Progress::Started { job: 1, worker: 0 },
            Progress::Finished {
                job: 1,
                summary: summary(0),
            },
        ] {
            sender.send(message).unwrap();
        }
        app.update();
        let sweep = app.world().resource::<Sweep>();
        assert_eq!(sweep.finished(), 2);
        assert_eq!(sweep.runs[0].summary, Some(summary(2)));
        assert!(sweep.took.is_some(), "the time of the whole sweep");
    }

    #[test]
    fn a_sparkline_scales_to_its_own_peak() {
        let bars = symbols::bar::NINE_LEVELS;
        let expected = [bars.empty, bars.one_quarter, bars.half, bars.full].concat();
        assert_eq!(sparkline(&[0, 2, 4, 8], 1), expected);
        // Two days per character: the larger of the two.
        assert_eq!(
            sparkline(&[0, 2, 4, 8], 2),
            [bars.one_quarter, bars.full].concat()
        );
        assert_eq!(sparkline(&[], 1), "");
    }
}
