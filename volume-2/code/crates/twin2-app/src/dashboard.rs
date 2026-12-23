//! A terminal dashboard for the headless twin (Volume 2, Chapter 15).
//!
//! The dashboard is one more view of the twin's World: it reads the KPIs, the
//! stations, the hourly history and the alarm log, and draws them with
//! Ratatui through `bevy_ratatui`. Keys become `DashboardAction` messages, and
//! the only model data the actions write is the line's `RunState`, as a
//! button in the window would (decision 31 of the plan of this series).
//!
//! For batch runs, which update the app themselves with
//! `TimeUpdateStrategy::FixedTimesteps`, the plugin also paces the clock:
//! a chunk of fixed steps per update.

use std::time::{Duration, Instant};

use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_ratatui::event::KeyMessage;
use bevy_ratatui::{
    CrosstermContext, RatatuiContext, TerminalKeysPlugin, TerminalPlugins,
};
use crossterm::event::{KeyCode, KeyEventKind};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Gauge, Paragraph, Row, Sparkline, Table};
use ratatui::{Frame, Terminal};
use twin2_core::prelude::*;

// ANCHOR: twin_dashboard_plugin
/// The twin's terminal dashboard. Add it to a headless app (`MinimalPlugins`,
/// `StatesPlugin`, `TwinCorePlugin`), before the app is finished.
pub struct TwinDashboardPlugin {
    /// How long the run lasts, in simulated seconds: drawn as a progress
    /// gauge, and the line pauses when it gets there. `None`: open-ended.
    pub target_s: Option<f64>,
    /// `Some(seconds)`: the program updates the app itself with
    /// `TimeUpdateStrategy::FixedTimesteps`, and the plugin sets the steps of
    /// every update to this much simulated time (batch runs). `None`: the
    /// clock runs by itself (a live twin), and the key for the next hour does
    /// nothing.
    pub chunk_s: Option<f64>,
    /// Take the terminal with `bevy_ratatui`, read keys and draw ten times
    /// per second. `false` keeps only the state and the pacing, for tests
    /// and for frames rendered into memory (`render_frame`).
    pub terminal: bool,
}

impl Plugin for TwinDashboardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DashboardRun {
            target_s: self.target_s,
            chunk_s: self.chunk_s,
            started: Instant::now(),
            reached_at: None,
            step_until_s: None,
        })
        .init_resource::<Pane>()
        .add_message::<DashboardAction>()
        .add_systems(
            Update,
            (apply_actions, end_step, pause_at_target)
                .chain()
                .in_set(DashboardSystems),
        );
        if self.chunk_s.is_some() {
            app.add_systems(Last, pace_clock);
        }
        if self.terminal {
            // Keys are read as `KeyMessage`s: no forwarding to Bevy's input.
            app.add_plugins(TerminalPlugins.build().disable::<TerminalKeysPlugin>())
                .add_systems(Update, read_keys.before(DashboardSystems))
                .add_systems(
                    PostUpdate,
                    draw.run_if(wall_clock_interval(Duration::from_millis(100))),
                );
        }
    }
}

/// The dashboard's systems in `Update`: actions, then the end of a step,
/// then the end of the run.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DashboardSystems;
// ANCHOR_END: twin_dashboard_plugin

/// The run as the dashboard sees it.
#[derive(Resource, Debug)]
pub struct DashboardRun {
    pub target_s: Option<f64>,
    pub chunk_s: Option<f64>,
    /// Wall-clock start of the run; reset it when the simulation starts.
    pub started: Instant,
    /// Wall-clock time at which the run reached `target_s`.
    pub reached_at: Option<Duration>,
    /// While stepping: the simulated time at which to pause again.
    step_until_s: Option<f64>,
}

impl DashboardRun {
    /// Wall-clock time the run has taken, up to the target if reached.
    pub fn wall(&self) -> Duration {
        self.reached_at.unwrap_or_else(|| self.started.elapsed())
    }
}

/// Which pane the lower right part of the dashboard shows.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Throughput,
    Failures,
}

// ANCHOR: dashboard_actions
/// What the user can ask the dashboard for. Keys write these messages; a
/// test, or another front end, can write them too.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardAction {
    /// Pause or resume the line.
    TogglePause,
    /// While paused: run to the next full simulated hour, then pause.
    NextHour,
    /// Switch the lower right pane between throughput and failures.
    TogglePane,
    /// End the program; it prints its report.
    Stop,
}

fn read_keys(
    mut keys: MessageReader<KeyMessage>,
    mut actions: MessageWriter<DashboardAction>,
) {
    for key in keys.read() {
        if key.kind != KeyEventKind::Press {
            continue;
        }
        actions.write(match key.code {
            KeyCode::Char(' ') => DashboardAction::TogglePause,
            KeyCode::Char('n') => DashboardAction::NextHour,
            KeyCode::Tab => DashboardAction::TogglePane,
            KeyCode::Char('q') | KeyCode::Esc => DashboardAction::Stop,
            _ => continue,
        });
    }
}
// ANCHOR_END: dashboard_actions

// ANCHOR: apply_actions
/// Applies the actions. The model data they change is the line's `RunState`.
fn apply_actions(
    mut actions: MessageReader<DashboardAction>,
    mut lines: Query<(&mut RunState, &LineKpis), With<ProductionLine>>,
    mut run: ResMut<DashboardRun>,
    mut pane: ResMut<Pane>,
    mut exit: MessageWriter<AppExit>,
) {
    for action in actions.read() {
        let finished = run.reached_at.is_some();
        match action {
            DashboardAction::Stop => {
                exit.write(AppExit::Success);
            }
            DashboardAction::TogglePane => {
                *pane = match *pane {
                    Pane::Throughput => Pane::Failures,
                    Pane::Failures => Pane::Throughput,
                };
            }
            DashboardAction::TogglePause if !finished => {
                if let Ok((mut state, _)) = lines.single_mut() {
                    *state = match *state {
                        RunState::Running => RunState::Paused,
                        RunState::Paused => RunState::Running,
                    };
                    run.step_until_s = None;
                }
            }
            DashboardAction::NextHour if !finished && run.chunk_s.is_some() => {
                if let Ok((mut state, kpis)) = lines.single_mut()
                    && *state == RunState::Paused
                {
                    let next_hour = (kpis.sim_seconds / 3600.0).floor() + 1.0;
                    run.step_until_s = Some(next_hour * 3600.0);
                    *state = RunState::Running;
                }
            }
            _ => {}
        }
    }
}
// ANCHOR_END: apply_actions

/// Pauses the line again once a step has reached its hour.
fn end_step(
    mut run: ResMut<DashboardRun>,
    line: Single<(&mut RunState, &LineKpis), With<ProductionLine>>,
) {
    let (mut state, kpis) = line.into_inner();
    if let Some(until) = run.step_until_s
        && kpis.sim_seconds >= until
    {
        run.step_until_s = None;
        *state = RunState::Paused;
    }
}

/// Pauses the line when the run reaches its target, and notes the time.
fn pause_at_target(
    mut run: ResMut<DashboardRun>,
    line: Single<(&mut RunState, &LineKpis), With<ProductionLine>>,
) {
    let (mut state, kpis) = line.into_inner();
    if run.reached_at.is_none() && run.target_s.is_some_and(|t| kpis.sim_seconds >= t) {
        run.reached_at = Some(run.started.elapsed());
        *state = RunState::Paused;
    }
}

// ANCHOR: pace_clock
/// For apps that update themselves with `FixedTimesteps`: sets in `Last` how
/// many fixed steps the next update gets, a chunk of simulated time short
/// enough for keys and redraws to stay responsive. Pausing needs nothing
/// here: a paused line's ticks do not run, and its clock (`SimClock`, Volume
/// 2, Chapter 3) stands still, however many steps an update gets.
fn pace_clock(
    run: Res<DashboardRun>,
    fixed: Res<Time<Fixed>>,
    mut strategy: ResMut<TimeUpdateStrategy>,
) {
    let Some(chunk_s) = run.chunk_s else { return };
    let steps = (chunk_s / fixed.timestep().as_secs_f64()).round() as u32;
    if !matches!(*strategy, TimeUpdateStrategy::FixedTimesteps(current) if current == steps)
    {
        *strategy = TimeUpdateStrategy::FixedTimesteps(steps);
    }
}
// ANCHOR_END: pace_clock

/// Whether the line exists and is paused (or the run has finished).
pub fn line_paused(world: &mut World) -> bool {
    let mut lines = world.query_filtered::<&RunState, With<ProductionLine>>();
    matches!(lines.single(world), Ok(RunState::Paused))
}

/// Gives the terminal back before the program prints, if the dashboard
/// still has it: suspends `bevy_ratatui`'s session, which restores the
/// terminal (`bevy_ratatui` does this itself after an `AppExit`, in `Last`).
pub fn release_terminal(world: &mut World) {
    if let Some(mut context) = world.get_resource_mut::<CrosstermContext>()
        && let Err(error) = context.suspend()
    {
        eprintln!("could not restore the terminal: {error}");
    }
}

// ANCHOR: twin_dashboard_view
/// Everything the dashboard shows, borrowed from the World. The KPIs, their
/// history and the alarm log are the line entity's: without a line, there
/// is nothing to draw, and the drawing system is skipped.
#[derive(SystemParam)]
pub struct TwinDashboardView<'w, 's> {
    run: Res<'w, DashboardRun>,
    pane: Res<'w, Pane>,
    kpis: Single<'w, 's, &'static LineKpis>,
    history: Single<'w, 's, &'static KpiHistory>,
    alarms: Single<'w, 's, &'static AlarmLog>,
    config: Option<Res<'w, LineConfig>>,
    lines: Query<'w, 's, &'static RunState, With<ProductionLine>>,
    stations: Query<
        'w,
        's,
        (
            &'static Station,
            &'static Name,
            &'static StationParams,
            &'static StationStats,
            &'static StationStatus,
        ),
    >,
}
// ANCHOR_END: twin_dashboard_view

fn draw(mut context: RatatuiContext, view: TwinDashboardView) -> Result {
    context.draw(|frame| view.render(frame))?;
    Ok(())
}

impl TwinDashboardView<'_, '_> {
    // ANCHOR: twin_dashboard_render
    /// The whole screen: header, progress, stations, line KPIs and a pane.
    pub fn render(&self, frame: &mut Frame) {
        let station_rows = self.stations.iter().len() as u16;
        let [header, gauge, stations, lower, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(station_rows + 3),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [line, pane] =
            Layout::horizontal([Constraint::Length(34), Constraint::Fill(1)])
                .areas(lower);

        self.render_header(frame, header);
        self.render_progress(frame, gauge);
        frame.render_widget(self.station_table(), stations);
        frame.render_widget(self.line_kpis(), line);
        match *self.pane {
            Pane::Throughput => self.render_throughput(frame, pane),
            Pane::Failures => frame.render_widget(self.failures(), pane),
        }
        let other = match *self.pane {
            Pane::Throughput => "failures",
            Pane::Failures => "throughput",
        };
        let keys =
            format!(" Space pause · N next hour · Tab {other} · Q stop and report");
        frame.render_widget(Line::from(keys).dark_gray(), footer);
    }
    // ANCHOR_END: twin_dashboard_render

    fn render_header(&self, frame: &mut Frame, area: Rect) {
        let (name, seed) = match &self.config {
            Some(config) => (config.name.as_str(), config.seed.to_string()),
            None => ("(loading)", "-".to_string()),
        };
        frame.render_widget(Line::from(format!(" {name} · seed {seed}")), area);
        let sim_s = self.kpis.sim_seconds;
        let factor = sim_s / self.run.wall().as_secs_f64().max(1e-3);
        let state = if self.run.reached_at.is_some() {
            "finished".to_string()
        } else {
            match self.lines.single() {
                Ok(RunState::Paused) => "PAUSED".to_string(),
                Ok(RunState::Running) => format!("{factor:.0}x real time"),
                Err(_) => "loading".to_string(),
            }
        };
        let status = format!(" {:.1} h · {state} ", sim_s / 3600.0);
        frame.render_widget(Line::from(status).bold().right_aligned(), area);
    }

    fn render_progress(&self, frame: &mut Frame, area: Rect) {
        let hours = self.kpis.sim_seconds / 3600.0;
        match self.run.target_s {
            Some(target_s) => frame.render_widget(
                Gauge::default()
                    .ratio((self.kpis.sim_seconds / target_s).clamp(0.0, 1.0))
                    .label(format!("{hours:.1} of {} h", target_s / 3600.0))
                    .gauge_style(Style::new().green().on_dark_gray()),
                area,
            ),
            None => frame
                .render_widget(Line::from(format!(" {hours:.1} h simulated")), area),
        }
    }

    // ANCHOR: station_table
    /// Volume 1's station report as a table, with the bottleneck (the station
    /// with the highest utilization) marked.
    fn station_table(&self) -> Table<'_> {
        let mut stations: Vec<_> = self.stations.iter().collect();
        stations.sort_by_key(|(station, ..)| station.index);
        let bottleneck = stations
            .iter()
            .max_by(|a, b| a.3.utilization().total_cmp(&b.3.utilization()))
            .map(|(station, ..)| station.index);
        let rows =
            stations
                .into_iter()
                .map(|(station, name, params, stats, status)| {
                    let oee = stats.oee(params.ideal_cycle_s);
                    let pct = |share: f64| format!("{:>5.1}%", 100.0 * share);
                    let of_planned = |s: f64| pct(s / stats.planned_s().max(1e-9));
                    let is_bottleneck = Some(station.index) == bottleneck;
                    let row = Row::new([
                        Cell::from(name.as_str().to_string()),
                        Cell::from(pct(oee.availability)),
                        Cell::from(pct(oee.performance)),
                        Cell::from(pct(oee.quality)),
                        Cell::from(pct(oee.overall())),
                        Cell::from(pct(stats.utilization())),
                        Cell::from(of_planned(stats.starved_s)),
                        Cell::from(of_planned(stats.blocked_s)),
                        Cell::from(format!("{:>5}", stats.failures)),
                        status_cell(*status),
                        Cell::from(if is_bottleneck { "bottleneck" } else { "" }),
                    ]);
                    if is_bottleneck {
                        row.bold().yellow()
                    } else {
                        row
                    }
                });
        let header = Row::new([
            "station", " avail", "  perf", "  qual", "   OEE", "  util", "starved",
            "blocked", "fails", "status", "",
        ])
        .bold();
        let widths = [7, 6, 6, 6, 6, 6, 7, 7, 5, 7, 10].map(Constraint::Length);
        Table::new(rows, widths)
            .header(header)
            .block(Block::bordered().title(" Stations "))
    }
    // ANCHOR_END: station_table

    fn line_kpis(&self) -> Paragraph<'_> {
        let k = &self.kpis;
        let lines = vec![
            Line::from(format!(
                " output     {} good, {} scrap",
                k.completed, k.scrapped
            )),
            Line::from(format!(" failures   {}", self.alarms.failures)),
            Line::from(format!(" throughput {:.1} parts/h", k.throughput_per_hour)),
            Line::from(format!(" lead time  {:.1} min", k.avg_lead_time_min)),
            Line::from(format!(" WIP        {} now, {:.2} avg", k.wip, k.avg_wip)),
            Line::from(format!(" line OEE   {:.1} %", 100.0 * k.line_oee)),
        ];
        Paragraph::new(lines).block(Block::bordered().title(" Line "))
    }

    fn render_throughput(&self, frame: &mut Frame, area: Rect) {
        let width = usize::from(area.width.saturating_sub(2));
        let good: Vec<u64> =
            self.history.hours.iter().map(|h| h.good_in_hour).collect();
        let recent = &good[good.len().saturating_sub(width)..];
        let busiest = good.iter().copied().max().unwrap_or(1);
        let title = format!(" Good parts per hour, last {} h ", recent.len());
        frame.render_widget(
            Sparkline::default()
                .block(Block::bordered().title(title))
                .data(recent)
                .max(busiest)
                .style(Style::new().green()),
            area,
        );
    }

    fn failures(&self) -> Paragraph<'_> {
        let lines: Vec<Line> = self
            .alarms
            .recent
            .iter()
            .map(|alarm| {
                Line::from(vec![
                    Span::raw(format!(" {:>6.2} h  ", alarm.at_s / 3600.0)),
                    Span::raw(format!("{:<8}", alarm.station)).bold(),
                    Span::raw(alarm.text.clone()),
                ])
            })
            .collect();
        Paragraph::new(lines)
            .block(Block::bordered().title(" Recent failures and repairs "))
    }
}

fn status_cell(status: StationStatus) -> Cell<'static> {
    let text = format!("{status:?}");
    match status {
        StationStatus::Down => Cell::from(text).red(),
        StationStatus::Maintenance => Cell::from(text).cyan(),
        StationStatus::Blocked | StationStatus::Starved => Cell::from(text).dark_gray(),
        StationStatus::Working => Cell::from(text),
    }
}

// ANCHOR: render_frame
/// The dashboard as text, drawn into memory: for `--frames`, for tests and
/// for documents. Needs the resources of `TwinDashboardPlugin`.
pub fn render_frame(world: &mut World, cols: u16, rows: u16) -> String {
    let Ok(mut terminal) = Terminal::new(TestBackend::new(cols, rows));
    let mut view = SystemState::<TwinDashboardView>::new(world);
    let view = view.get(world).expect("TwinDashboardPlugin is added");
    let Ok(frame) = terminal.draw(|frame| view.render(frame));
    buffer_to_text(frame.buffer)
}
// ANCHOR_END: render_frame

/// The characters of a buffer as text, one line per row, without trailing
/// spaces (the dashboard draws only single-width characters).
fn buffer_to_text(buffer: &Buffer) -> String {
    buffer
        .content
        .chunks(usize::from(buffer.area.width))
        .map(|row| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            format!("{}\n", line.trim_end())
        })
        .collect()
}

/// A run condition that is true at most once per `period` of wall-clock
/// time. `on_real_timer` would not do: under `FixedTimesteps`, `Time<Real>`
/// advances by the simulated time of each update.
fn wall_clock_interval(period: Duration) -> impl FnMut() -> bool + Clone {
    let mut next_due: Option<Instant> = None;
    move || {
        let now = Instant::now();
        match next_due {
            Some(due) if now < due => false,
            _ => {
                next_due = Some(now + period);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_becomes_lines_without_trailing_spaces() {
        let buffer = Buffer::with_lines([" Line 1  ", "         ", "  x · y  "]);
        assert_eq!(buffer_to_text(&buffer), " Line 1\n\n  x · y\n");
    }
}
