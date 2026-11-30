// harness: window frame=840
//! A signal panel for the chapter's cell, with egui and egui_plot: every
//! signal with its value, device time, quality, source and command, and a
//! history plot per signal in which uncertain stretches are dashed and bad
//! ones shaded.
//!
//! The cell runs four times faster than real time. As in `ch06_signals`, the
//! heater's contactor welds shut at 40 s and the temperature transmitter
//! goes silent at 50 s; the checkboxes undo or repeat the faults. After 30 s
//! the recorder has the first thirty seconds, and the source buttons switch
//! every signal between the simulation and a replay of them.
//!
//! Controls: the buttons, checkboxes and slider in the top bar; drag and
//! scroll in a plot to pan and zoom it (double-click resets it).
//!
//! Run with: `cargo run -p ch06-signals --example ch06_signal_panel`

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch06_signals::cell::{CellPlant, CellPlugin, CellSignals};
use egui_plot::{
    Corner, HLine, Legend, Line, LineStyle, Plot, PlotPoints, PlotUi, Span,
};
use twin2_signals::prelude::*;

const RECORD_UNTIL_S: f64 = 30.0;
const WELD_AT_S: f64 = 40.0;
const SILENCE_AT_S: f64 = 50.0;

const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);
const UNCERTAIN: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Signal panel".into(),
                resolution: (1280, 760).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((EguiPlugin::default(), TagMapPlugin))
        .add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            ReplaySourcePlugin,
            RecorderPlugin,
            CellPlugin,
        ))
        .init_resource::<Recorded>()
        .init_resource::<EventLog>()
        .add_observer(log_limits)
        .add_observer(log_quality)
        .add_observer(log_commands)
        .add_systems(Startup, setup)
        .add_systems(
            FixedPreUpdate,
            script.run_if(resource_exists::<CellSignals>),
        )
        .add_systems(
            EguiPrimaryContextPass,
            panel.run_if(resource_exists::<CellSignals>),
        )
        .run();
}

/// The first thirty seconds, kept for replays.
#[derive(Resource, Default)]
struct Recorded(Option<Recording>);

/// The latest events of the signal layer, newest first.
#[derive(Resource, Default)]
struct EventLog(std::collections::VecDeque<(f64, String, Quality)>);

impl EventLog {
    fn push(&mut self, at_s: f64, text: String, tone: Quality) {
        self.0.push_front((at_s, text, tone));
        self.0.truncate(14);
    }
}

fn tag_of(signals: &Query<&Signal>, entity: Entity) -> String {
    signals.get(entity).map_or("?".into(), |s| s.tag.clone())
}

fn log_limits(
    crossed: On<LimitCrossed>,
    signals: Query<&Signal>,
    mut log: ResMut<EventLog>,
) {
    let what = if crossed.beyond {
        "above"
    } else {
        "back below"
    };
    let text = format!("{} {what} its limit", tag_of(&signals, crossed.entity));
    let tone = if crossed.beyond {
        Quality::Bad(Cause::Device)
    } else {
        Quality::Good
    };
    log.push(crossed.at_s, text, tone);
}

fn log_quality(
    changed: On<QualityChanged>,
    signals: Query<&Signal>,
    mut log: ResMut<EventLog>,
) {
    if changed.from == Quality::Bad(Cause::NoValue) {
        return;
    }
    let text = format!("{}: {}", tag_of(&signals, changed.entity), changed.to);
    log.push(changed.at_s, text, changed.to);
}

fn log_commands(
    changed: On<CommandStateChanged>,
    signals: Query<&Signal>,
    mut log: ResMut<EventLog>,
) {
    let tone = match changed.to {
        CommandState::TimedOut | CommandState::Failed(_) => Quality::Bad(Cause::Device),
        _ => return, // the routine states would drown the rest
    };
    let text = format!(
        "{} command {}",
        tag_of(&signals, changed.entity),
        changed.to
    );
    log.push(changed.at_s, text, tone);
}

fn setup(
    mut commands: Commands,
    mut recorder: ResMut<Recorder>,
    mut time: ResMut<Time<Virtual>>,
) {
    commands.spawn(Camera2d);
    recorder.active = true;
    time.set_relative_speed(4.0);
}

/// The faults of `ch06_signals`, at the same moments, and the recorder.
fn script(
    time: Res<Time>,
    signals: Res<CellSignals>,
    mut recorder: ResMut<Recorder>,
    mut recorded: ResMut<Recorded>,
    mut plant: Single<&mut CellPlant>,
    mut sims: Query<&mut SimulatedSignal>,
) {
    let now = time.elapsed_secs_f64();
    let previous = now - time.delta_secs_f64();
    let reached = |t: f64| now + 1e-9 >= t && previous + 1e-9 < t;
    if reached(RECORD_UNTIL_S) {
        recorder.active = false;
        recorded.0 = Some(std::mem::take(&mut recorder.recording));
    }
    if reached(WELD_AT_S) {
        plant.welded = true;
    }
    if reached(SILENCE_AT_S)
        && let Ok(mut sim) = sims.get_mut(signals.oven_temp)
    {
        sim.imperfections.dropout = 1.0;
    }
}

// ANCHOR: switch_source
/// Points every signal of the cell at `source`: one insert per signal,
/// and the relationship guarantees that only one source feeds each.
fn feed_all(commands: &mut Commands, signals: &CellSignals, source: Entity) {
    for signal in signals.all() {
        commands.entity(signal).insert(FedBy(source));
    }
}
// ANCHOR_END: switch_source

/// What the panel shows: the clock, the signals and their rows, the events.
#[derive(SystemParam)]
struct PanelView<'w, 's> {
    time: Res<'w, Time<Virtual>>,
    signals: Res<'w, CellSignals>,
    log: Res<'w, EventLog>,
    rows: Query<
        'w,
        's,
        (
            &'static Signal,
            &'static Reading,
            &'static History,
            &'static FedBy,
            Option<&'static ActuatorCommand>,
        ),
    >,
    names: Query<'w, 's, &'static Name>,
}

/// The whole panel, rebuilt every frame from the signals.
fn panel(
    mut contexts: EguiContexts,
    view: PanelView,
    recorded: Res<Recorded>,
    mut plant: Single<&mut CellPlant>,
    mut sims: Query<&mut SimulatedSignal>,
    mut commands: Commands,
) -> Result {
    let PanelView {
        time,
        signals,
        log,
        rows,
        names,
    } = view;
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    // egui 0.36 shows panels inside a `Ui`; this one covers the window.
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    egui::Panel::top("toolbar").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.strong("Cell signals");
            ui.label(format!("t = {now:6.1} s (x{:.0})", time.relative_speed()));
            ui.separator();
            ui.label("source:");
            let replaying = rows
                .get(signals.oven_temp)
                .is_ok_and(|(.., fed_by, _)| fed_by.0 != signals.simulation);
            if ui.selectable_label(!replaying, "simulation").clicked() && replaying {
                feed_all(&mut commands, &signals, signals.simulation);
            }
            let replay = ui.add_enabled(
                recorded.0.is_some(),
                egui::Button::selectable(replaying, "replay of 0-30 s"),
            );
            if replay.clicked()
                && let Some(recording) = &recorded.0
            {
                let source = ReplaySource::new(recording.clone().reader(), 0.0, now);
                let source = commands.spawn((Name::new("replay"), source)).id();
                feed_all(&mut commands, &signals, source);
            }
            ui.separator();
            ui.checkbox(&mut plant.welded, "contactor welded");
            if let Ok(mut sim) = sims.get_mut(signals.oven_temp) {
                let mut silent = sim.imperfections.dropout >= 1.0;
                if ui.checkbox(&mut silent, "transmitter silent").changed() {
                    sim.imperfections.dropout = if silent { 1.0 } else { 0.02 };
                }
            }
        });
    });

    egui::Panel::left("table")
        .default_size(600.0)
        .show(&mut root, |ui| {
            ui.heading("Signals");
            signal_table(ui, &signals, &rows, &names, now);
            ui.add_space(16.0);
            ui.heading("Events");
            for (at_s, text, tone) in &log.0 {
                ui.colored_label(quality_color(*tone), format!("{at_s:6.2}  {text}"));
            }
        });

    egui::CentralPanel::default().show(&mut root, |ui| {
        // Three plots, each under a one-line title.
        let height = ((ui.available_height() - 3.0 * 26.0) / 3.0).max(80.0);
        // Each legend in the corner its curve leaves free.
        let numbers = [
            (signals.oven_temp, "oven, degC", Corner::LeftTop),
            (
                signals.belt_drive,
                "belt speed feedback, m/s",
                Corner::LeftBottom,
            ),
        ];
        for (entity, title, corner) in numbers {
            let Ok((signal, _, history, ..)) = rows.get(entity) else {
                continue;
            };
            ui.label(title);
            Plot::new(title)
                .height(height)
                .link_axis("time", [true, false])
                .legend(Legend::default().position(corner))
                .show(ui, |plot| {
                    plot_history(plot, signal, history, GOOD, now, 0.0);
                    if let Some(high) = signal.high {
                        plot.hline(
                            HLine::new("high limit", high)
                                .color(BAD)
                                .style(LineStyle::dashed_loose()),
                        );
                    }
                });
        }
        ui.label("switches (stacked: entry, exit, heater feedback)");
        Plot::new("switches")
            .height(height)
            .link_axis("time", [true, false])
            .legend(Legend::default())
            .show(ui, |plot| {
                let switches = [
                    (
                        signals.entry_barrier,
                        egui::Color32::from_rgb(120, 160, 230),
                    ),
                    (signals.exit_barrier, egui::Color32::from_rgb(190, 130, 230)),
                    (signals.heater, egui::Color32::from_rgb(240, 150, 90)),
                ];
                for (i, (entity, color)) in switches.into_iter().enumerate() {
                    if let Ok((signal, _, history, ..)) = rows.get(entity) {
                        plot_history(plot, signal, history, color, now, 1.5 * i as f64);
                    }
                }
            });
    });
    Ok(())
}

// ANCHOR: table
/// One row per signal: the value dimmed and struck through unless it is
/// good, the time it was true, its quality, its source, and for an
/// actuator the command and where it stands.
fn signal_table(
    ui: &mut egui::Ui,
    signals: &CellSignals,
    rows: &Query<(
        &Signal,
        &Reading,
        &History,
        &FedBy,
        Option<&ActuatorCommand>,
    )>,
    names: &Query<&Name>,
    now: f64,
) {
    egui::Grid::new("signals")
        .striped(true)
        .num_columns(6)
        .show(ui, |ui| {
            for header in ["signal", "value", "at (s)", "quality", "fed by", "command"]
            {
                ui.strong(header);
            }
            ui.end_row();
            for entity in signals.all() {
                let Ok((signal, reading, _, fed_by, command)) = rows.get(entity) else {
                    continue;
                };
                ui.label(&signal.tag);
                let color = quality_color(reading.quality);
                // ANCHOR: dim
                let value = show(reading.value, &signal.unit);
                let mut text = egui::RichText::new(value).monospace();
                if !reading.quality.is_good() {
                    text = text.color(color.gamma_multiply(0.7)).strikethrough();
                }
                ui.label(text);
                // ANCHOR_END: dim
                if reading.has_value() {
                    ui.label(format!(
                        "{:.2} ({:+.1})",
                        reading.at_s,
                        reading.at_s - now
                    ));
                } else {
                    ui.label("-");
                }
                ui.colored_label(color, reading.quality.to_string());
                ui.label(names.get(fed_by.0).map_or("?", |n| n.as_str()));
                match command {
                    Some(command) => {
                        let wanted =
                            command.value.map_or("-".into(), |v| show(v, &signal.unit));
                        let color = match command.state {
                            CommandState::Confirmed => GOOD,
                            CommandState::TimedOut | CommandState::Failed(_) => BAD,
                            _ => UNCERTAIN,
                        };
                        ui.colored_label(color, format!("{wanted}: {}", command.state));
                    }
                    None => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}

/// A value with its unit; numbers that round to zero lose their sign.
fn show(value: Value, unit: &str) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Number(x) if x.abs() < 0.005 => format!("0.00 {unit}"),
        Value::Number(x) => format!("{x:.2} {unit}"),
    }
}

fn quality_color(quality: Quality) -> egui::Color32 {
    match quality {
        Quality::Good => GOOD,
        Quality::Uncertain(_) => UNCERTAIN,
        Quality::Bad(_) => BAD,
    }
}
// ANCHOR_END: table

// ANCHOR: plot
/// Plots a signal's history against device time: good stretches as solid
/// lines, uncertain ones dashed, bad ones as shaded spans, so that a value
/// that cannot be trusted never looks like one that can. Binary signals
/// report only their changes, so they are drawn as steps.
fn plot_history(
    plot: &mut PlotUi,
    signal: &Signal,
    history: &History,
    color: egui::Color32,
    now: f64,
    lift: f64,
) {
    let points: Vec<&HistoryPoint> = history.points.iter().collect();
    let steps = signal.value == ValueKind::Bool;
    let mut runs = points
        .chunk_by(|a, b| a.quality.level() == b.quality.level())
        .peekable();
    while let Some(run) = runs.next() {
        let (first, last) = (run[0], run[run.len() - 1]);
        // A run lasts until the next point, or until now if it is the last.
        let until = runs.peek().map_or(now, |next| next[0].at_s);
        if let Quality::Bad(_) = first.quality {
            let range = first.at_s..=until;
            plot.span(Span::new("bad", range).fill(BAD.gamma_multiply(0.25)));
        } else {
            let mut xy: Vec<[f64; 2]> = Vec::new();
            for point in run {
                if steps && let Some(&[_, y]) = xy.last() {
                    xy.push([point.at_s, y]); // hold the last value until now
                }
                xy.push([point.at_s, point.value + lift]);
            }
            xy.push([until, last.value + lift]);
            let line = Line::new(signal.tag.as_str(), PlotPoints::from(xy));
            plot.line(match first.quality {
                Quality::Good => line.color(color),
                _ => line.color(UNCERTAIN).style(LineStyle::dashed_loose()),
            });
        }
    }
}
// ANCHOR_END: plot
