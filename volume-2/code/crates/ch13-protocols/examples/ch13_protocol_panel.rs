// harness: window frame=840
//! Chapter 6's signal panel, with the source switchable between the local
//! simulation and a machine on the network, reached over MQTT, OPC UA or
//! Modbus.
//!
//! The machine (the same cell, on a thread of its own, warmed up for a
//! minute of simulated time) serves its signals with `twin2-protocols`; the
//! panel holds one read-only device link per protocol, always connected,
//! and the source buttons point every signal at one of them. A tour
//! switches the source every four seconds and, at 3 s, silences the
//! machine's temperature transmitter: watch how each protocol reports it.
//!
//! Controls: the source buttons (they end the tour), the checkbox for the
//! machine's transmitter; drag and scroll in a plot to pan and zoom.
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_protocol_panel`

use std::net::SocketAddr;

use bevy::ecs::system::SystemParam;
use bevy::log::{Level, LogPlugin};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch06_signals::cell::{CellPlugin, CellSignals};
use ch13_protocols::broker::start_broker;
use ch13_protocols::machine::{MQTT_NODE, Machine, MachineConfig, STACK_LIGHT};
use ch13_protocols::monitor::{cell_tag_map, quick_link};
use egui_plot::{HLine, Line, LineStyle, Plot, PlotPoints, PlotUi, Span};
use twin2_io::prelude::*;
use twin2_protocols::mqtt::MqttOptions;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);
const UNCERTAIN: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);

/// The tour: which source, from when; and when the machine's transmitter
/// goes silent.
const TOUR: [(f64, Source); 4] = [
    (0.0, Source::Simulation),
    (4.0, Source::Mqtt),
    (8.0, Source::OpcUa),
    (12.0, Source::Modbus),
];
const SILENT_AT_S: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Simulation,
    Mqtt,
    OpcUa,
    Modbus,
}

/// The machine and the panel's three links to it.
#[derive(Resource)]
struct Network {
    machine: Machine,
    broker: SocketAddr,
    links: Vec<(Source, Entity)>,
    source: Source,
    tour: bool,
    silent: bool,
}

fn main() {
    let broker = start_broker().expect("start the broker");
    // The standard ports if they are free, any port otherwise.
    let machine = Machine::start(MachineConfig {
        mqtt: Some(broker),
        opcua: Some(free_or_any(4840)),
        modbus: Some(free_or_any(5020)),
        warm_up_s: Some(60.0),
        ..Default::default()
    });
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Protocol panel".into(),
                        resolution: (1280, 760).into(),
                        ..default()
                    }),
                    ..default()
                })
                // The protocol stacks log every connection at `info`.
                .set(LogPlugin {
                    level: Level::WARN,
                    ..default()
                }),
        )
        .add_plugins((EguiPlugin::default(), TagMapPlugin, TwinIoPlugin::default()))
        .add_plugins((
            SignalsPlugin::default(),
            SimulationSourcePlugin,
            DeviceSourcePlugin::default(),
            CellPlugin,
        ))
        .insert_resource(Network {
            machine,
            broker,
            links: Vec::new(),
            source: Source::Simulation,
            tour: true,
            silent: false,
        })
        .add_systems(Startup, setup)
        .add_systems(FixedPreUpdate, tour.run_if(resource_exists::<CellSignals>))
        .add_systems(
            EguiPrimaryContextPass,
            panel.run_if(resource_exists::<CellSignals>),
        )
        .run();
}

fn free_or_any(port: u16) -> SocketAddr {
    let standard = SocketAddr::from(([127, 0, 0, 1], port));
    match std::net::TcpListener::bind(standard) {
        Ok(_) => standard,
        Err(_) => SocketAddr::from(([127, 0, 0, 1], 0)),
    }
}

// ANCHOR: links
/// One read-only device link per protocol, all connected all the time.
/// Signals fed by another source ignore their values.
fn setup(mut commands: Commands, mut network: ResMut<Network>) -> Result {
    commands.spawn(Camera2d);
    let signals = cell_tag_map().signals;
    let (host, port) = (network.broker.ip().to_string(), network.broker.port());
    let mqtt = MqttSource::new(
        MqttOptions::new("panel", host, port),
        Topics::default(),
        MQTT_NODE,
        &signals,
    );
    let url = network
        .machine
        .opcua_url
        .clone()
        .ok_or("no OPC UA server")?;
    let opcua = OpcUaSource::new(url, &signals);
    let modbus_addr = network.machine.modbus.ok_or("no Modbus server")?;
    let modbus = ModbusSource::new(modbus_addr, &signals)?;
    let read_only = DeviceSource::read_only;
    network.links = vec![
        (
            Source::Mqtt,
            commands
                .spawn_link("mqtt", mqtt, quick_link())
                .insert(read_only())
                .id(),
        ),
        (
            Source::OpcUa,
            commands
                .spawn_link("opcua", opcua, quick_link())
                .insert(read_only())
                .id(),
        ),
        (
            Source::Modbus,
            commands
                .spawn_link("modbus", modbus, quick_link())
                .insert(read_only())
                .id(),
        ),
    ];
    Ok(())
}
// ANCHOR_END: links

// ANCHOR: switch_source
/// Points every signal of the cell at the source, and gives the new source
/// the current commands, as after a reconnect.
fn switch(
    commands: &mut Commands,
    network: &mut Network,
    signals: &CellSignals,
    index: &SignalIndex,
    actuators: &mut Query<&mut ActuatorCommand>,
    to: Source,
) {
    let entity = match to {
        Source::Simulation => Some(signals.simulation),
        _ => network
            .links
            .iter()
            .find(|(s, _)| *s == to)
            .map(|(_, e)| *e),
    };
    let Some(source) = entity else { return };
    for signal in all_signals(signals, index) {
        commands.entity(signal).insert(FedBy(source));
        if let Ok(mut command) = actuators.get_mut(signal) {
            command.resend();
        }
    }
    network.source = to;
}
// ANCHOR_END: switch_source

/// The cell's six signals and the stack light.
fn all_signals(signals: &CellSignals, index: &SignalIndex) -> Vec<Entity> {
    let mut all = signals.all().to_vec();
    all.extend(index.tag(STACK_LIGHT));
    all
}

fn tour(
    time: Res<Time>,
    signals: Res<CellSignals>,
    index: Res<SignalIndex>,
    mut network: ResMut<Network>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut commands: Commands,
) {
    if !network.tour {
        return;
    }
    let now = time.elapsed_secs_f64() % 16.0;
    let due = TOUR
        .iter()
        .rev()
        .find(|(from, _)| now >= *from)
        .map(|(_, s)| *s);
    if let Some(source) = due
        && source != network.source
    {
        switch(
            &mut commands,
            &mut network,
            &signals,
            &index,
            &mut actuators,
            source,
        );
    }
    if time.elapsed_secs_f64() >= SILENT_AT_S && !network.silent {
        network.silent = true;
        network.machine.set_transmitter_silent(true);
    }
}

/// What the panel shows: the clock, the signals and their rows, the links.
#[derive(SystemParam)]
struct PanelView<'w, 's> {
    time: Res<'w, Time<Virtual>>,
    signals: Res<'w, CellSignals>,
    index: Res<'w, SignalIndex>,
    rows: Query<
        'w,
        's,
        (
            &'static Signal,
            &'static Reading,
            &'static History,
            &'static FedBy,
        ),
    >,
    links: Query<'w, 's, (&'static Name, &'static LinkStatus)>,
    names: Query<'w, 's, &'static Name>,
}

fn panel(
    mut contexts: EguiContexts,
    view: PanelView,
    mut network: ResMut<Network>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut commands: Commands,
) -> Result {
    let PanelView {
        time,
        signals,
        index,
        rows,
        links,
        names,
    } = view;
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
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
            ui.label(format!("t = {now:5.1} s"));
            ui.separator();
            ui.label("source:");
            for (source, label) in [
                (Source::Simulation, "simulation"),
                (Source::Mqtt, "MQTT"),
                (Source::OpcUa, "OPC UA"),
                (Source::Modbus, "Modbus"),
            ] {
                if ui
                    .selectable_label(network.source == source, label)
                    .clicked()
                {
                    network.tour = false;
                    switch(
                        &mut commands,
                        &mut network,
                        &signals,
                        &index,
                        &mut actuators,
                        source,
                    );
                }
            }
            ui.checkbox(&mut network.tour, "tour");
            ui.separator();
            let mut silent = network.silent;
            if ui
                .checkbox(&mut silent, "machine: transmitter silent")
                .changed()
            {
                network.silent = silent;
                network.machine.set_transmitter_silent(silent);
            }
        });
        ui.horizontal(|ui| {
            for (name, status) in &links {
                let color = match status.state {
                    LinkState::Connected => GOOD,
                    LinkState::Lost => BAD,
                    _ => UNCERTAIN,
                };
                ui.colored_label(color, format!("{name}: {}", status.state));
                ui.label(format!("({} values)", status.received));
                ui.separator();
            }
            let url = network.machine.opcua_url.clone().unwrap_or_default();
            let modbus = network.machine.modbus.map_or_default(|a| a.to_string());
            ui.weak(format!(
                "machine: {url}  modbus {modbus}  mqtt {}",
                network.broker
            ));
        });
    });

    egui::Panel::left("table")
        .default_size(640.0)
        .show(&mut root, |ui| {
            ui.heading("Signals");
            let all = all_signals(&signals, &index);
            signal_table(ui, &all, &rows, &actuators, &names, now);
        });

    egui::CentralPanel::default().show(&mut root, |ui| {
        let height = ((ui.available_height() - 2.0 * 26.0) / 2.0).max(80.0);
        let numbers = [
            (signals.oven_temp, "oven, degC"),
            (signals.belt_drive, "belt speed feedback, m/s"),
        ];
        for (entity, title) in numbers {
            let Ok((signal, _, history, ..)) = rows.get(entity) else {
                continue;
            };
            ui.label(title);
            Plot::new(title)
                .height(height)
                .link_axis("time", [true, false])
                .show(ui, |plot| {
                    source_spans(plot, now);
                    plot_history(plot, signal, history, GOOD, now);
                    if let Some(high) = signal.high {
                        plot.hline(
                            HLine::new("high limit", high)
                                .color(BAD)
                                .style(LineStyle::dashed_loose()),
                        );
                    }
                });
        }
    });
    Ok(())
}

/// Faint bands that show which source fed the signals when, during the
/// first pass of the tour.
fn source_spans(plot: &mut PlotUi, now: f64) {
    let shades = [
        (
            0.0_f64,
            4.0_f64,
            "simulation",
            egui::Color32::from_gray(120),
        ),
        (4.0, 8.0, "MQTT", egui::Color32::from_rgb(90, 130, 220)),
        (8.0, 12.0, "OPC UA", egui::Color32::from_rgb(170, 110, 220)),
        (12.0, 16.0, "Modbus", egui::Color32::from_rgb(90, 180, 180)),
    ];
    for (from, to, name, color) in shades {
        if from < now {
            plot.span(
                Span::new(name, from..=to.min(now)).fill(color.gamma_multiply(0.12)),
            );
        }
    }
}

/// One row per signal, as in Chapter 6's panel.
fn signal_table(
    ui: &mut egui::Ui,
    signals: &[Entity],
    rows: &Query<(&Signal, &Reading, &History, &FedBy)>,
    commands: &Query<&mut ActuatorCommand>,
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
            for &entity in signals {
                let Ok((signal, reading, _, fed_by)) = rows.get(entity) else {
                    continue;
                };
                let command = commands.get(entity).ok();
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

/// A signal's history: good stretches solid, uncertain ones dashed, bad
/// ones shaded (Chapter 6's `plot_history`).
fn plot_history(
    plot: &mut PlotUi,
    signal: &Signal,
    history: &History,
    color: egui::Color32,
    now: f64,
) {
    let points: Vec<&HistoryPoint> = history.points.iter().collect();
    let mut start = 0;
    while start < points.len() {
        let level = points[start].quality.level();
        let mut end = start;
        while end + 1 < points.len() && points[end + 1].quality.level() == level {
            end += 1;
        }
        let until = points.get(end + 1).map_or(now, |p| p.at_s);
        if let Quality::Bad(_) = points[start].quality {
            let range = points[start].at_s..=until;
            plot.span(Span::new("", range).fill(BAD.gamma_multiply(0.25)));
        } else {
            let mut xy: Vec<[f64; 2]> = points[start..=end]
                .iter()
                .map(|p| [p.at_s, p.value])
                .collect();
            xy.push([until, points[end].value]);
            let line = Line::new(signal.tag.as_str(), PlotPoints::from(xy));
            plot.line(match points[start].quality {
                Quality::Good => line.color(color),
                _ => line.color(UNCERTAIN).style(LineStyle::dashed_loose()),
            });
        }
        start = end + 1;
    }
}
