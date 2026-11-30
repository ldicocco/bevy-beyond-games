//! The signal panel (Volume 2, Chapter 6): the selected station's sensors
//! and actuators, with value, device time, quality, source and command, and
//! their recent history, in an egui window beside the Feathers panels of
//! Volume 1's twin. Without a selection, one line per station.
//!
//! `G` hides and shows the panel. A separate plugin, so that applications
//! that use `TwinVizPlugin` without signals on screen do not get it.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use egui_plot::{Line, LineStyle, Plot, PlotPoints, PlotUi, Span};
use twin2_core::prelude::*;
use twin2_signals::prelude::*;

use crate::SelectedStation;

const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);
const UNCERTAIN: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);
/// How much history the plots show, in simulated seconds.
const PLOT_S: f64 = 900.0;
/// One color per plotted signal, so that its runs of quality look alike.
const PALETTE: [egui::Color32; 4] = [
    egui::Color32::from_rgb(120, 160, 230),
    egui::Color32::from_rgb(190, 130, 230),
    egui::Color32::from_rgb(230, 110, 110),
    egui::Color32::from_rgb(240, 150, 90),
];

// ANCHOR: plugin
/// The signal panel, in an egui window at the top right.
pub struct TwinSignalPanelPlugin;

/// Whether the panel is shown (`G` toggles it).
#[derive(Resource)]
pub struct SignalPanelShown(pub bool);

impl Plugin for TwinSignalPanelPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<EguiPlugin>() {
            app.add_plugins(EguiPlugin::default());
        }
        app.insert_resource(SignalPanelShown(true))
            .add_systems(Update, toggle_panel)
            .add_systems(
                EguiPrimaryContextPass,
                signal_panel.run_if(in_state(AppState::Ready)),
            );
    }
}
// ANCHOR_END: plugin

fn toggle_panel(keys: Res<ButtonInput<KeyCode>>, mut shown: ResMut<SignalPanelShown>) {
    if keys.just_pressed(KeyCode::KeyG) {
        shown.0 = !shown.0;
    }
}

/// Everything the panel shows about one signal.
type Row<'a> = (
    &'a Signal,
    &'a Reading,
    &'a History,
    &'a FedBy,
    Option<&'a ActuatorCommand>,
);

// ANCHOR: panel
/// The stations and signals the panel shows.
#[derive(SystemParam)]
struct PanelData<'w, 's> {
    clock: Res<'w, SignalClock>,
    stations: Query<
        'w,
        's,
        (
            &'static Name,
            &'static Station,
            &'static StationSignals,
            Option<&'static Infeed>,
        ),
    >,
    infeeds: Query<'w, 's, &'static InfeedSignals>,
    rows: Query<'w, 's, Row<'static>>,
    names: Query<'w, 's, &'static Name>,
}

fn signal_panel(
    mut contexts: EguiContexts,
    shown: Res<SignalPanelShown>,
    selected: Res<SelectedStation>,
    data: PanelData,
) -> Result {
    let PanelData {
        clock,
        stations,
        infeeds,
        rows,
        names,
    } = data;
    if !shown.0 {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let window = egui::Window::new("Signals")
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 104.0))
        .default_width(560.0)
        .resizable(false);
    let station = selected.0.and_then(|entity| stations.get(entity).ok());
    let Some((name, _, signals, infeed)) = station else {
        window.show(ctx, |ui| overview(ui, &stations, &rows));
        return Ok(());
    };
    // The station's signals, then its infeed's, then the others.
    let mut entities = vec![
        signals.busy,
        signals.blocked,
        signals.fault,
        signals.maintenance,
        signals.part_present,
        signals.good_count,
        signals.load,
        signals.service,
    ];
    let infeed = infeed.and_then(|i| infeeds.get(i.conveyor()).ok());
    if let Some(infeed) = infeed {
        entities.extend([infeed.arrived, infeed.full, infeed.count]);
    }
    entities.extend(signals.others.iter().copied());
    window.show(ctx, |ui| {
        ui.label(format!("{name}: {} signals (G hides)", entities.len()));
        table(ui, &entities, &rows, &names, clock.now_s);
        ui.separator();
        let switches: Vec<Entity> = [signals.busy, signals.blocked, signals.fault]
            .into_iter()
            .chain(infeed.map(|i| i.arrived))
            .collect();
        plot(ui, "states", &switches, &rows, clock.now_s, 80.0);
        let numbers: Vec<Entity> = signals
            .others
            .iter()
            .copied()
            .filter(|&e| rows.get(e).is_ok_and(|r| r.0.value == ValueKind::Number))
            .collect();
        for entity in numbers {
            plot(ui, "process", &[entity], &rows, clock.now_s, 55.0);
        }
    });
    Ok(())
}
// ANCHOR_END: panel

/// Without a selection: one line per station, with its key signals.
fn overview(
    ui: &mut egui::Ui,
    stations: &Query<(&Name, &Station, &StationSignals, Option<&Infeed>)>,
    rows: &Query<Row>,
) {
    ui.label("Click a station to see all its signals (G hides).");
    let mut all: Vec<_> = stations.iter().collect();
    all.sort_by_key(|(_, station, ..)| station.index);
    egui::Grid::new("overview").striped(true).show(ui, |ui| {
        for header in ["station", "busy", "blocked", "fault", "good"] {
            ui.strong(header);
        }
        ui.end_row();
        for (name, _, signals, _) in all {
            ui.label(name.as_str());
            for entity in [
                signals.busy,
                signals.blocked,
                signals.fault,
                signals.good_count,
            ] {
                match rows.get(entity) {
                    Ok((_, reading, ..)) => value_label(ui, reading, ""),
                    Err(_) => {
                        ui.label("-");
                    }
                }
            }
            ui.end_row();
        }
    });
}

// ANCHOR: table
/// One row per signal: value (struck through unless good), the device time
/// and its age, quality, source and, for an actuator, its command.
fn table(
    ui: &mut egui::Ui,
    entities: &[Entity],
    rows: &Query<Row>,
    names: &Query<&Name>,
    now: f64,
) {
    egui::Grid::new("signals").striped(true).show(ui, |ui| {
        for header in ["signal", "value", "at (s)", "quality", "fed by", "command"] {
            ui.strong(header);
        }
        ui.end_row();
        for &entity in entities {
            let Ok((signal, reading, _, fed_by, command)) = rows.get(entity) else {
                continue;
            };
            ui.label(signal.tag.as_str());
            value_label(ui, reading, &signal.unit);
            if reading.has_value() {
                ui.label(format!("{:.1} ({:+.1})", reading.at_s, reading.at_s - now));
            } else {
                ui.label("-");
            }
            ui.colored_label(
                quality_color(reading.quality),
                reading.quality.to_string(),
            );
            ui.label(names.get(fed_by.0).map_or("?", |n| n.as_str()));
            match command {
                Some(command) => {
                    let wanted = command.value.map_or("-".into(), |v| v.to_string());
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
// ANCHOR_END: table

fn value_label(ui: &mut egui::Ui, reading: &Reading, unit: &str) {
    if !reading.has_value() {
        ui.label("-");
        return;
    }
    let text = match reading.value {
        Value::Bool(b) => b.to_string(),
        Value::Number(x) if unit == "count" => format!("{x:.0}"),
        Value::Number(x) => format!("{x:.1} {unit}"),
    };
    let mut text = egui::RichText::new(text).monospace();
    if !reading.quality.is_good() {
        let dim = quality_color(reading.quality).gamma_multiply(0.7);
        text = text.color(dim).strikethrough();
    }
    ui.label(text);
}

fn quality_color(quality: Quality) -> egui::Color32 {
    match quality {
        Quality::Good => GOOD,
        Quality::Uncertain(_) => UNCERTAIN,
        Quality::Bad(_) => BAD,
    }
}

/// The history of some signals over the last `PLOT_S` seconds of device
/// time; binary signals stacked as steps.
fn plot(
    ui: &mut egui::Ui,
    id: &str,
    entities: &[Entity],
    rows: &Query<Row>,
    now: f64,
    height: f32,
) {
    // The names, in their colors, instead of a legend over the lines.
    ui.horizontal(|ui| {
        for (i, &entity) in entities.iter().enumerate() {
            if let Ok((signal, ..)) = rows.get(entity) {
                ui.colored_label(PALETTE[i % PALETTE.len()], signal.tag.as_str());
            }
        }
        ui.label(format!("(last {:.0} min)", PLOT_S / 60.0));
    });
    let plot_id = format!("{id}-{entities:?}");
    Plot::new(plot_id)
        .height(height)
        .include_x(now - PLOT_S)
        .include_x(now)
        .show(ui, |plot| {
            for (i, &entity) in entities.iter().enumerate() {
                if let Ok((signal, _, history, ..)) = rows.get(entity) {
                    let lift = if signal.value == ValueKind::Bool {
                        1.5 * i as f64
                    } else {
                        0.0
                    };
                    let color = PALETTE[i % PALETTE.len()];
                    plot_history(plot, signal, history, now, lift, color);
                }
            }
        });
}

/// Good stretches as solid lines, uncertain ones dashed, bad ones shaded
/// (Chapter 6's signal panel); binary signals as steps.
fn plot_history(
    plot: &mut PlotUi,
    signal: &Signal,
    history: &History,
    now: f64,
    lift: f64,
    color: egui::Color32,
) {
    // From the last point before the window on: a signal that reports only
    // when it changes may not have changed for a long time.
    let from = now - PLOT_S;
    let first = history.points.iter().rposition(|p| p.at_s <= from);
    let mut points: Vec<HistoryPoint> = history
        .points
        .iter()
        .skip(first.unwrap_or(0))
        .copied()
        .collect();
    if let Some(point) = points.first_mut() {
        point.at_s = point.at_s.max(from);
    }
    let steps = signal.value == ValueKind::Bool;
    // Runs of points of the same quality level.
    let mut runs = points
        .chunk_by(|a, b| a.quality.level() == b.quality.level())
        .peekable();
    while let Some(run) = runs.next() {
        let (first, last) = (run[0], run[run.len() - 1]);
        let until = runs.peek().map_or(now, |next| next[0].at_s);
        if let Quality::Bad(_) = first.quality {
            let range = first.at_s..=until;
            plot.span(Span::new("bad", range).fill(BAD.gamma_multiply(0.25)));
        } else {
            let mut xy: Vec<[f64; 2]> = Vec::new();
            for point in run {
                if steps && let Some(&[_, y]) = xy.last() {
                    xy.push([point.at_s, y]);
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
