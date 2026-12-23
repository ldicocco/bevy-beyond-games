// harness: headless
//! Volume 1's SIR epidemic (Volume 1, Chapter 11) with a live terminal
//! dashboard: a chart of the three compartments, the current day, an events
//! pane, and keys to pause, step and change the speed.
//!
//! Demonstrates: `bevy_ratatui` on `MinimalPlugins`, an app driven by its own
//! update loop, simulated days paced independently of redraws, keys as
//! `KeyMessage`s, log lines kept out of the terminal, a plain report when
//! standard output is not a terminal, frames rendered into ratatui's
//! `TestBackend`, and a measurement of what drawing costs.
//!
//! Run with: `cargo run -p ch15-terminal --example ch15_epidemic_dashboard`
//!
//! Keys: Space pauses and resumes, N simulates the next day while paused,
//! + and - change the speed, Q or Esc quits.
//!
//! Options: `--well-mixed`, `--seed N`, `--speed DAYS_PER_SECOND`,
//! `--report` (the plain report even in a terminal), `--frames DAY,DAY,...`
//! (print the dashboard at those days as text), `--size COLSxROWS` (for
//! `--frames` and `--measure`), `--measure` (time the drawing).

#[path = "ch15_epidemic_dashboard/events.rs"]
mod events;
#[path = "ch15_epidemic_dashboard/pace.rs"]
mod pace;
#[path = "ch15_epidemic_dashboard/ui.rs"]
mod ui;

use std::io::IsTerminal;
use std::time::{Duration, Instant};

use bevy::app::TerminalCtrlCHandlerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy_ratatui::{TerminalKeysPlugin, TerminalPlugins};
use ch15_terminal::epidemic::{
    EpidemicPlugin, Mobility, SimParams, TimeSeries, one_day, volume_1_params,
};
use ch15_terminal::wall_clock_interval;

use pace::Pace;

/// Simulated days per second when the dashboard starts.
const DEFAULT_SPEED: f64 = 20.0;

// ANCHOR: mode
/// What this run of the program does with its output.
enum Mode {
    /// A live dashboard in the terminal.
    Terminal,
    /// Progress lines and a final report, for pipes, files and CI logs.
    Report,
    /// The dashboard at the given days, rendered into memory and printed.
    Frames(Vec<u32>),
    /// Time the drawing of the dashboard.
    Measure,
}

fn choose_mode(args: &Args) -> Mode {
    if let Some(days) = &args.frames {
        Mode::Frames(days.clone())
    } else if args.measure {
        Mode::Measure
    } else if args.report || !std::io::stdout().is_terminal() {
        Mode::Report
    } else {
        Mode::Terminal
    }
}
// ANCHOR_END: mode

// ANCHOR: main
fn main() -> AppExit {
    let args = Args::from_env();
    let params = args.params();
    match choose_mode(&args) {
        Mode::Terminal => run_in_terminal(params, args.speed),
        Mode::Report => run_report(params),
        Mode::Frames(days) => ui::print_frames(build_app(params), &days, args.size),
        Mode::Measure => ui::measure(params, args.size),
    }
}

/// The model, and a graceful exit on SIGINT, SIGTERM and SIGHUP (with the
/// `termination` feature of `ctrlc`, see Cargo.toml). Each mode adds its own
/// driver and front end.
fn build_app(params: SimParams) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TerminalCtrlCHandlerPlugin,
        EpidemicPlugin { params },
    ));
    app
}
// ANCHOR_END: main

// ANCHOR: run_until_exit
/// Updates the app until a system asks it to exit, like the schedule runner
/// of `MinimalPlugins` would, but keeps the app afterwards, so that the
/// caller can still read the World. Each update lasts at least `frame`.
fn run_until_exit(app: &mut App, frame: Duration) -> AppExit {
    // What a runner does before the first update (Volume 1, Chapter 4).
    app.finish();
    app.cleanup();
    loop {
        let started = Instant::now();
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        std::thread::sleep(frame.saturating_sub(started.elapsed()));
    }
}
// ANCHOR_END: run_until_exit

// ANCHOR: run_in_terminal
fn run_in_terminal(params: SimParams, speed: f64) -> AppExit {
    let mut app = build_app(params);
    app.add_plugins((
        // Log lines go to a file and to the events pane, never to the screen.
        LogPlugin {
            fmt_layer: events::log_file_layer,
            custom_layer: events::capture_layer,
            ..default()
        },
        // The terminal backend. The keys are read as `KeyMessage`s, so the
        // forwarding to Bevy's input types stays off.
        TerminalPlugins.build().disable::<TerminalKeysPlugin>(),
    ))
    .insert_resource(Pace::new(speed))
    .add_systems(
        Update,
        (
            pace::handle_keys,
            pace::advance_days,
            events::log_milestones,
        )
            .chain(),
    )
    // Redraw ten times per second of wall-clock time, however many days the
    // update simulated, after this update's log lines have been collected.
    .add_systems(
        PostUpdate,
        ui::draw
            .after(events::collect_log_lines)
            .run_if(wall_clock_interval(Duration::from_millis(100))),
    );
    // Fifty updates per second keep the keys responsive.
    let exit = run_until_exit(&mut app, Duration::from_millis(20));
    // bevy_ratatui ended its terminal session in the last update (on
    // `AppExit`, in `Last`), which restored the terminal: print normally.
    print_report(app.world());
    exit
}
// ANCHOR_END: run_in_terminal

// ANCHOR: run_report
fn run_report(params: SimParams) -> AppExit {
    println!(
        "SIR on a {}x{} grid: {} agents ({:?}), p = {}, seed {}",
        params.grid_width,
        params.grid_height,
        params.population,
        params.mobility,
        params.infection_probability,
        params.seed
    );
    let mut app = build_app(params);
    // One simulated day per update, as fast as possible; log lines go to
    // standard error, as in any batch program.
    app.add_plugins(LogPlugin::default()).add_systems(
        Update,
        (one_day, events::log_milestones, print_progress).chain(),
    );
    let exit = run_until_exit(&mut app, Duration::ZERO);
    print_report(app.world());
    exit
}

/// One line every 30 simulated days: what a log file or a CI job shows.
fn print_progress(series: Res<TimeSeries>) {
    let today = series.today();
    if today.day.is_multiple_of(30) {
        println!(
            "day {:>3}: {:>5} susceptible, {:>4} infected, {:>5} recovered",
            today.day, today.susceptible, today.infected, today.recovered
        );
    }
}
// ANCHOR_END: run_report

// ANCHOR: print_report
/// The final report, the same in every mode (Volume 1's summary lines).
fn print_report(world: &World) {
    let series = world.resource::<TimeSeries>();
    let params = world.resource::<SimParams>();
    let summary = series.summary();
    let reason = if series.today().infected == 0 {
        "no infected agents left"
    } else if summary.days >= params.max_days {
        "day limit reached"
    } else {
        "stopped before the end"
    };
    println!("Finished after {} days ({reason}).", summary.days);
    println!(
        "  peak: {} infected agents ({:.1} %) on day {}",
        summary.peak_infected,
        100.0 * f64::from(summary.peak_infected) / f64::from(params.population),
        summary.peak_day
    );
    println!(
        "  attack rate: {:.1} % of the population was infected",
        100.0 * summary.attack_rate
    );
}
// ANCHOR_END: print_report

/// Command-line options (`--name value` pairs; no parser crate needed).
struct Args {
    mobility: Mobility,
    seed: u64,
    speed: f64,
    report: bool,
    frames: Option<Vec<u32>>,
    size: (u16, u16),
    measure: bool,
}

impl Args {
    fn from_env() -> Self {
        let mut args = Self {
            mobility: Mobility::RandomWalk,
            seed: 42,
            speed: DEFAULT_SPEED,
            report: false,
            frames: None,
            // Fits the 88 columns of a printed page.
            size: (88, 26),
            measure: false,
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            let mut value =
                || it.next().unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--well-mixed" => args.mobility = Mobility::WellMixed,
                "--report" => args.report = true,
                "--measure" => args.measure = true,
                "--seed" => args.seed = value().parse().expect("--seed: a number"),
                "--speed" => args.speed = value().parse().expect("--speed: a number"),
                "--frames" => {
                    let days = value()
                        .split(',')
                        .map(|day| day.trim().parse().expect("--frames: day numbers"))
                        .collect();
                    args.frames = Some(days);
                }
                "--size" => {
                    let size = value();
                    let (cols, rows) = size.split_once('x').expect("--size: COLSxROWS");
                    args.size = (
                        cols.parse().expect("--size: columns"),
                        rows.parse().expect("--size: rows"),
                    );
                }
                _ => panic!("unknown option {flag}"),
            }
        }
        args
    }

    fn params(&self) -> SimParams {
        volume_1_params(self.mobility, 0.25, self.seed)
    }
}
