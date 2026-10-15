// harness: window frame=840
//! A panel for the node: Chapter 6's signal panel with the simulated node,
//! on its pseudo-terminal, as the source. Pull the cable and watch the
//! readings turn uncertain, then bad, and come back; stop the heartbeats and
//! watch the node drop its relay, on its own.
//!
//! The signals run on the wall clock (the node is a real program on its own
//! thread, not a model in the app's virtual time); the scripted story runs
//! on the app's time: the relay on at 1.5 s, the cable out from 4 s to
//! 6.5 s, the heartbeats paused from 9 s to 12 s.
//!
//! Controls: the checkboxes and buttons in the top bar.
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_node_panel`

use std::collections::VecDeque;
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch14_esp32::BENCH_TAGS;
use ch14_esp32::serial::SerialNode;
use ch14_esp32::sim::{PTY_BAUD, SimConfig, SimNode};
use ch14_node_logic::Interlock;
use egui_plot::{HLine, Legend, Line, LineStyle, Plot, PlotPoints, PlotUi, Span};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const HEARTBEAT_S: f64 = 0.25;
const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);
const UNCERTAIN: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);

/// The story: (app time, what happens).
const SCRIPT: [(f64, Step); 5] = [
    (1.5, Step::RelayOn),
    (4.0, Step::Cable(false)),
    (6.5, Step::Cable(true)),
    (9.0, Step::Heartbeats(false)),
    (12.0, Step::Heartbeats(true)),
];

#[derive(Clone, Copy)]
enum Step {
    RelayOn,
    Cable(bool),
    Heartbeats(bool),
}

#[derive(Resource)]
struct Bench {
    node: SimNode,
    link: Entity,
    signals: Vec<Entity>,
    started: Instant,
    cable: bool,
    heartbeats: bool,
    sensor: bool,
    runaway: bool,
}

impl Bench {
    fn temp(&self) -> Entity {
        self.signals[2]
    }
    fn relay(&self) -> Entity {
        self.signals[4]
    }
}

/// The latest events, newest first.
#[derive(Resource, Default)]
struct EventLog(VecDeque<(f64, String, Quality)>);

impl EventLog {
    fn push(&mut self, at_s: f64, text: String, tone: Quality) {
        self.0.push_front((at_s, text, tone));
        self.0.truncate(12);
    }
}

fn main() {
    let node = SimNode::start(SimConfig {
        verbose: false,
        ..default()
    });
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bench node".into(),
                resolution: (1280, 760).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .insert_resource(PendingNode(Some(node)))
        .init_resource::<EventLog>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                wall_clock.before(SignalSystems::Acquire),
                script.in_set(SignalSystems::Control),
            ),
        )
        .add_systems(EguiPrimaryContextPass, panel)
        .add_observer(log_link)
        .add_observer(log_quality)
        .add_observer(log_commands)
        .add_observer(log_limits)
        .add_observer(log_relay)
        .run();
}

/// The node, until `setup` moves it into the `Bench`.
#[derive(Resource)]
struct PendingNode(Option<SimNode>);

// ANCHOR: setup
fn setup(
    mut commands: Commands,
    mut pending: ResMut<PendingNode>,
    mut clock: ResMut<SignalClock>,
) -> Result {
    commands.spawn(Camera2d);
    let node = pending.0.take().ok_or("no node")?;
    let driver = SerialNode::new(node.find_port(), PTY_BAUD);
    let link = commands
        .spawn_link("bench-1", driver, LinkConfig::default())
        .insert(DeviceSource::writable(HEARTBEAT_S, 0.5))
        .id();
    let station = commands.spawn(Name::new("Bench")).id();
    let map = TagMap::new(&parse_tag_rows(BENCH_TAGS)?)?;
    let signals = spawn_signals(&mut commands, &map, |_| Some(station), link)?;
    // A device's readings live on the wall clock, not the app's virtual time.
    clock.follow_time = false;
    commands.insert_resource(Bench {
        node,
        link,
        signals,
        started: Instant::now(),
        cable: true,
        heartbeats: true,
        sensor: true,
        runaway: false,
    });
    Ok(())
}
// ANCHOR_END: setup

// ANCHOR: wall_clock
/// Before `Acquire`: the signal layer's time is the wall clock's (`setup`
/// cleared `SignalClock::follow_time`), because the node's readings live on
/// it, not on the app's virtual time.
fn wall_clock(bench: Option<Res<Bench>>, mut clock: ResMut<SignalClock>) {
    if let Some(bench) = bench {
        clock.now_s = bench.started.elapsed().as_secs_f64();
    }
}
// ANCHOR_END: wall_clock

// ANCHOR: script
/// The scripted story, on the app's time, through the same controls as the
/// top bar.
fn script(
    time: Res<Time>,
    clock: Res<SignalClock>,
    bench: Option<ResMut<Bench>>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut sources: Query<&mut DeviceSource>,
    mut log: ResMut<EventLog>,
) {
    let Some(mut bench) = bench else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let previous = now - time.delta_secs_f64();
    for (at, step) in SCRIPT {
        if now < at || previous >= at {
            continue;
        }
        let text = match step {
            Step::RelayOn => {
                if let Ok(mut command) = actuators.get_mut(bench.relay()) {
                    command.set(Value::Bool(true));
                }
                "app: relay on"
            }
            Step::Cable(plugged) => {
                bench.cable = plugged;
                bench.node.set_cable(plugged);
                if plugged {
                    "bench: cable back"
                } else {
                    "bench: cable pulled"
                }
            }
            Step::Heartbeats(on) => {
                bench.heartbeats = on;
                if let Ok(mut source) = sources.get_mut(bench.link) {
                    source.heartbeat_s = on.then_some(HEARTBEAT_S);
                }
                if on {
                    "app: heartbeats resumed"
                } else {
                    "app: heartbeats paused"
                }
            }
        };
        log.push(clock.now_s, text.into(), Quality::Good);
    }
}
// ANCHOR_END: script

fn tag_of(signals: &Query<&Signal>, entity: Entity) -> String {
    signals.get(entity).map_or("?".into(), |s| s.tag.clone())
}

fn log_link(
    changed: On<LinkStateChanged>,
    clock: Res<SignalClock>,
    mut log: ResMut<EventLog>,
) {
    let tone = match changed.to {
        LinkState::Connected => Quality::Good,
        LinkState::Lost => Quality::Bad(Cause::LinkLost),
        _ => Quality::Uncertain(Cause::LinkDown),
    };
    let text = format!("link: {}", changed.to);
    log.push(clock.now_s, text, tone);
}

fn log_quality(
    changed: On<QualityChanged>,
    signals: Query<&Signal>,
    mut log: ResMut<EventLog>,
) {
    let tag = tag_of(&signals, changed.entity);
    if changed.from == Quality::Bad(Cause::NoValue) || tag != "bench.temp" {
        return; // one signal stands for all six
    }
    log.push(changed.at_s, format!("{tag}: {}", changed.to), changed.to);
}

fn log_commands(
    changed: On<CommandStateChanged>,
    signals: Query<&Signal>,
    mut log: ResMut<EventLog>,
) {
    let tone = match changed.to {
        CommandState::Confirmed => Quality::Good,
        CommandState::TimedOut | CommandState::Failed(_) => Quality::Bad(Cause::Device),
        _ => return,
    };
    let text = format!(
        "{} command {}: {}",
        tag_of(&signals, changed.entity),
        changed.seq,
        changed.to
    );
    log.push(changed.at_s, text, tone);
}

/// The relay's feedback changing while its command stays: the node acted.
fn log_relay(
    edge: On<Edge>,
    commands: Query<(&Signal, &ActuatorCommand)>,
    mut log: ResMut<EventLog>,
) {
    let Ok((signal, command)) = commands.get(edge.entity) else {
        return;
    };
    let wanted = command.value.and_then(|v| v.as_bool());
    if wanted.is_some_and(|w| w != edge.rising) {
        let text = format!(
            "{} is {}, the command says {}",
            signal.tag, edge.rising, !edge.rising
        );
        log.push(edge.at_s, text, Quality::Bad(Cause::Device));
    }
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
    log.push(crossed.at_s, text, Quality::Uncertain(Cause::Device));
}

/// The whole panel, rebuilt every frame from the signals.
#[allow(clippy::too_many_arguments)]
fn panel(
    mut contexts: EguiContexts,
    clock: Res<SignalClock>,
    bench: Option<ResMut<Bench>>,
    log: Res<EventLog>,
    mut rows: Query<(&Signal, &Reading, &History, Option<&mut ActuatorCommand>)>,
    links: Query<&LinkStatus>,
    mut sources: Query<&mut DeviceSource>,
) -> Result {
    let Some(mut bench) = bench else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let now = clock.now_s;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let link = links
        .get(bench.link)
        .map(|s| s.state)
        .unwrap_or(LinkState::Connecting);

    // ANCHOR: toolbar
    egui::Panel::top("toolbar").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.strong("bench-1 (simulated, serial)");
            ui.label(format!("t = {now:5.1} s"));
            let color = match link {
                LinkState::Connected => GOOD,
                LinkState::Lost => BAD,
                _ => UNCERTAIN,
            };
            ui.colored_label(color, format!("link: {link}"));
            ui.separator();
            let mut cable = bench.cable;
            if ui.checkbox(&mut cable, "cable").changed() {
                bench.cable = cable;
                bench.node.set_cable(cable);
            }
            let mut heartbeats = bench.heartbeats;
            if ui.checkbox(&mut heartbeats, "heartbeats").changed() {
                bench.heartbeats = heartbeats;
                if let Ok(mut source) = sources.get_mut(bench.link) {
                    source.heartbeat_s = heartbeats.then_some(HEARTBEAT_S);
                }
            }
            let mut sensor = bench.sensor;
            if ui.checkbox(&mut sensor, "sensor wired").changed() {
                bench.sensor = sensor;
                bench.node.set_sensor(sensor);
            }
            let mut runaway = bench.runaway;
            if ui.checkbox(&mut runaway, "heater runs away").changed() {
                bench.runaway = runaway;
                bench.node.set_runaway(runaway);
            }
            ui.separator();
            if let Ok((.., Some(mut relay))) = rows.get_mut(bench.relay()) {
                if ui.button("relay on").clicked() {
                    relay.set(Value::Bool(true));
                }
                if ui.button("relay off").clicked() {
                    relay.set(Value::Bool(false));
                }
                if ui.button("resend").clicked() {
                    relay.resend();
                }
            }
            if ui.button("reset node").clicked() {
                bench.node.restart();
            }
        });
    });
    // ANCHOR_END: toolbar

    egui::Panel::left("table")
        .default_size(560.0)
        .show(&mut root, |ui| {
            ui.heading("Signals");
            signal_table(ui, &bench.signals, &rows, now);
            ui.add_space(12.0);
            let interlock = bench.node.interlock().unwrap_or(Interlock::None);
            ui.label(format!(
                "on the bench: relay contact {}, interlock: {}",
                if bench.node.relay() { "closed" } else { "open" },
                interlock.describe()
            ));
            ui.add_space(12.0);
            ui.heading("Events");
            for (at_s, text, tone) in &log.0 {
                ui.colored_label(quality_color(*tone), format!("{at_s:6.2}  {text}"));
            }
        });

    egui::CentralPanel::default().show(&mut root, |ui| {
        let height = ((ui.available_height() - 2.0 * 26.0) / 2.0).max(80.0);
        ui.label("plate temperature, degC (dashed: the application's alarm at 55)");
        Plot::new("temperature")
            .height(height)
            .link_axis("time", [true, false])
            .legend(Legend::default())
            .show(ui, |plot| {
                if let Ok((signal, _, history, _)) = rows.get(bench.temp()) {
                    plot_history(plot, signal, history, GOOD, now, 0.0);
                    if let Some(high) = signal.high {
                        let line = HLine::new("alarm", high).color(BAD);
                        plot.hline(line.style(LineStyle::dashed_loose()));
                    }
                }
            });
        ui.label("switches (stacked: barrier, relay feedback, interlock > 0)");
        Plot::new("switches")
            .height(height)
            .link_axis("time", [true, false])
            .legend(Legend::default())
            .show(ui, |plot| {
                let switches = [
                    (
                        bench.signals[0],
                        egui::Color32::from_rgb(120, 160, 230),
                        0.0,
                    ),
                    (bench.relay(), egui::Color32::from_rgb(240, 150, 90), 1.5),
                    (
                        bench.signals[5],
                        egui::Color32::from_rgb(190, 130, 230),
                        3.0,
                    ),
                ];
                for (entity, color, lift) in switches {
                    if let Ok((signal, _, history, _)) = rows.get(entity) {
                        plot_history(plot, signal, history, color, now, lift);
                    }
                }
            });
    });
    Ok(())
}

/// One row per signal, as in Chapter 6: a value that is not good is dimmed
/// and struck through.
fn signal_table(
    ui: &mut egui::Ui,
    signals: &[Entity],
    rows: &Query<(&Signal, &Reading, &History, Option<&mut ActuatorCommand>)>,
    now: f64,
) {
    egui::Grid::new("signals")
        .striped(true)
        .num_columns(5)
        .show(ui, |ui| {
            for header in ["signal", "value", "at (s)", "quality", "command"] {
                ui.strong(header);
            }
            ui.end_row();
            for &entity in signals {
                let Ok((signal, reading, _, command)) = rows.get(entity) else {
                    continue;
                };
                ui.label(&signal.tag);
                let color = quality_color(reading.quality);
                let mut text =
                    egui::RichText::new(show(reading.value, &signal.unit)).monospace();
                if !reading.quality.is_good() {
                    text = text.color(color.gamma_multiply(0.7)).strikethrough();
                }
                ui.label(text);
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

fn show(value: Value, unit: &str) -> String {
    match (value, unit) {
        (Value::Bool(b), _) => b.to_string(),
        (Value::Number(x), "code") => Interlock::from_code(x as i32)
            .map_or(format!("{x}"), |i| i.describe().to_string()),
        (Value::Number(x), "count") => format!("{x:.0}"),
        (Value::Number(x), _) => format!("{x:.2} {unit}"),
    }
}

fn quality_color(quality: Quality) -> egui::Color32 {
    match quality {
        Quality::Good => GOOD,
        Quality::Uncertain(_) => UNCERTAIN,
        Quality::Bad(_) => BAD,
    }
}

/// As in Chapter 6: good stretches solid, uncertain dashed, bad shaded.
fn plot_history(
    plot: &mut PlotUi,
    signal: &Signal,
    history: &History,
    color: egui::Color32,
    now: f64,
    lift: f64,
) {
    let points: Vec<&HistoryPoint> = history.points.iter().collect();
    let steps = signal.value == ValueKind::Bool || signal.unit == "code";
    let mut start = 0;
    while start < points.len() {
        let level = points[start].quality.level();
        let mut end = start;
        while end + 1 < points.len() && points[end + 1].quality.level() == level {
            end += 1;
        }
        let until = points.get(end + 1).map_or(now, |p| p.at_s);
        let value = |p: &HistoryPoint| {
            let y = if signal.unit == "code" {
                f64::from(u8::from(p.value > 0.0))
            } else {
                p.value
            };
            y + lift
        };
        if let Quality::Bad(_) = points[start].quality {
            let range = points[start].at_s..=until;
            plot.span(Span::new("bad", range).fill(BAD.gamma_multiply(0.25)));
        } else {
            let mut xy: Vec<[f64; 2]> = Vec::new();
            for point in &points[start..=end] {
                if steps && let Some(&[_, y]) = xy.last() {
                    xy.push([point.at_s, y]);
                }
                xy.push([point.at_s, value(point)]);
            }
            xy.push([until, value(points[end])]);
            let line = Line::new(signal.tag.as_str(), PlotPoints::from(xy));
            plot.line(match points[start].quality {
                Quality::Good => line.color(color),
                _ => line.color(UNCERTAIN).style(LineStyle::dashed_loose()),
            });
        }
        start = end + 1;
    }
}
