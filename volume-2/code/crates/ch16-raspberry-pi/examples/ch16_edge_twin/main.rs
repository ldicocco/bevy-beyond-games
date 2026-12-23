// harness: headless
//! A headless twin of Chapter 14's drying bench, in shadow mode, as it would
//! run on the Raspberry Pi next to the line: a slim Bevy app that follows
//! the node through the broker, feeds the relay's measured state to a model
//! of the heated plate, compares the predicted temperature with the
//! measured one, and raises a drift alarm when they part. It publishes its
//! prediction, the residual and the alarm as Chapter 13's JSON values.
//!
//! Without options the whole bench runs in this process: a broker, the
//! simulated node (Chapter 14's logic), and a stand-in for its operator
//! panel, which switches the heater on at 1.5 s. At 8 s the heater's
//! thermostat fails.
//!
//! In a terminal the twin shows a dashboard (Chapter 15); with a pipe, a
//! file, a service or `--report` it prints a report. `--frames S,S` prints
//! the dashboard at those seconds as text. On the Pi: `--broker HOST:PORT`
//! (also `--node NAME`) follows a real node until Ctrl+C or SIGTERM.
//!
//! Run with: `cargo run -p ch16-raspberry-pi --example ch16_edge_twin`

mod dashboard;
mod link;

use std::collections::VecDeque;
use std::io::IsTerminal;
use std::time::{Duration, Instant};

use bevy::app::TerminalCtrlCHandlerPlugin;
use bevy::prelude::*;
use bevy_ratatui::event::KeyMessage;
use bevy_ratatui::{TerminalKeysPlugin, TerminalPlugins};
use ch14_node_logic::Interlock;
use ch16_raspberry_pi::json::{Json, ValueMessage, value_topic};
use ch16_raspberry_pi::shadow::{Drift, PlateModel};
use ch16_raspberry_pi::sim::{Operator, SimNode, SimNodeConfig, start_broker};
use ch16_raspberry_pi::tags::TagMap;
use ch16_raspberry_pi::{BENCH_TAGS, unix_now_s};
use ratatui::crossterm::event::{KeyCode, KeyEventKind};

use link::{Link, LinkEvent};

/// The twin's MQTT client id, and its status topic's last level.
const TWIN: &str = "edge-twin";
/// The demo's script.
const RELAY_ON_S: f64 = 1.5;
const RUNAWAY_S: f64 = 8.0;
const END_S: f64 = 16.0;

// ANCHOR: shadow
/// The twin's view of the bench: the model, what was measured, and how the
/// two compare. One station, so one resource.
#[derive(Resource)]
pub struct Shadow {
    pub node: String,
    pub model: PlateModel,
    pub drift: Drift,
    pub measured_c: Option<f64>,
    pub residual_k: Option<f64>,
    pub relay: Option<bool>,
    pub parts: Option<f64>,
    pub interlock: Option<f64>,
    pub node_online: bool,
    pub broker_up: bool,
    /// (time, measured, predicted) for the dashboard's chart.
    pub history: VecDeque<(f64, f64, f64)>,
    pub largest_residual_k: f64,
    pub drift_raised_at_s: Option<f64>,
    last_temp_at_s: f64,
    tags: TagMap,
    /// Unix time at the app's time zero, to date published values.
    unix_at_zero_s: f64,
}
// ANCHOR_END: shadow

/// Something worth a line in the report or, unless it is a measurement, in
/// the dashboard's event pane.
#[derive(Message, Clone)]
pub struct Noted {
    pub at_s: f64,
    pub text: String,
    pub measurement: bool,
}

/// The time on the app's timeline, in seconds since the program started.
#[derive(Resource)]
pub struct Epoch(pub Instant);

impl Epoch {
    pub fn now_s(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

// ANCHOR: receive
/// Drains the link's channel once per update, in the order the node sent
/// its messages, and publishes the twin's outputs for each comparison.
fn receive(
    link: Res<Link>,
    epoch: Res<Epoch>,
    mut shadow: ResMut<Shadow>,
    mut noted: MessageWriter<Noted>,
) {
    for event in link.events.try_iter() {
        let mut notes = Notes::new(epoch.now_s());
        match event {
            LinkEvent::Broker(up) if up != shadow.broker_up => {
                shadow.broker_up = up;
                let state = if up { "connected" } else { "lost" };
                notes.event(format!("link: broker {state}"));
            }
            LinkEvent::Node(online) if online != shadow.node_online => {
                shadow.node_online = online;
                let state = if online {
                    "online"
                } else {
                    "offline (its last will)"
                };
                notes.event(format!("{}: {state}", shadow.node));
            }
            LinkEvent::Reading {
                point,
                value,
                at_s,
                good,
            } => {
                let compared = shadow.apply(&point, value, at_s, good, &mut notes);
                if let Some((predicted, residual)) = compared {
                    publish(&link, &shadow, at_s, predicted, residual);
                }
            }
            _ => {}
        }
        noted.write_batch(notes.lines);
    }
}
// ANCHOR_END: receive

/// The lines one event produces.
struct Notes {
    lines: Vec<Noted>,
    /// When the event was received: the time of the lines that are not
    /// measurements.
    now_s: f64,
}

impl Notes {
    fn new(now_s: f64) -> Self {
        Self {
            lines: Vec::new(),
            now_s,
        }
    }

    fn event(&mut self, text: String) {
        self.lines.push(Noted {
            at_s: self.now_s,
            text,
            measurement: false,
        });
    }

    fn measurement(&mut self, at_s: f64, text: String) {
        self.lines.push(Noted {
            at_s,
            text,
            measurement: true,
        });
    }
}

impl Shadow {
    // ANCHOR: apply
    /// One reading of the node: the relay drives the model, the temperature
    /// is compared with it. Returns the prediction and the residual after a
    /// comparison.
    fn apply(
        &mut self,
        point: &str,
        raw: f64,
        at_s: f64,
        good: bool,
        notes: &mut Notes,
    ) -> Option<(f64, f64)> {
        let address = format!("{}/{point}", self.node);
        let value = self.tags.by_address(&address)?.engineering(raw);
        match point {
            // An input of the model: the relay's measured state.
            "relay" => {
                let on = value > 0.5;
                if self.relay.is_some_and(|was| was != on) {
                    let state = if on { "on" } else { "off" };
                    notes.event(format!("model: relay {state} (measured)"));
                }
                self.model.relay(on, at_s);
                self.relay = Some(on);
                None
            }
            // The output the model predicts and the node measures. The node
            // measures once a second, and its refresh repeats the latest
            // measurement: compare each one once.
            "temp" if good && at_s - self.last_temp_at_s > 0.5 => {
                self.last_temp_at_s = at_s;
                self.measured_c = Some(value);
                let Some(residual) = self.model.measured(value, at_s) else {
                    notes.event(format!("model: starts at {value:.2} degC"));
                    return None;
                };
                let predicted = value - residual;
                self.residual_k = Some(residual);
                self.largest_residual_k = self.largest_residual_k.max(residual.abs());
                self.history.push_back((at_s, value, predicted));
                if self.history.len() > 120 {
                    self.history.pop_front();
                }
                notes.measurement(
                    at_s,
                    format!(
                        "temp {value:6.2} degC, model {predicted:6.2}, \
                         residual {residual:+6.2} K"
                    ),
                );
                match self.drift.update(residual) {
                    Some(true) => {
                        self.drift_raised_at_s.get_or_insert(at_s);
                        let text = format!(
                            "twin: DRIFT, the plate is {residual:+.1} K off its model"
                        );
                        notes.event(text);
                    }
                    Some(false) => notes.event("twin: drift cleared".into()),
                    None => {}
                }
                Some((predicted, residual))
            }
            "parts" => {
                self.parts = Some(value);
                None
            }
            "interlock" => {
                if self.interlock.is_some_and(|i| i != value) {
                    let why = Interlock::from_code(value as i32);
                    let why = why.map_or("unknown", Interlock::describe);
                    notes.event(format!("{}: interlock {why}", self.node));
                }
                self.interlock = Some(value);
                None
            }
            _ => None,
        }
    }
    // ANCHOR_END: apply
}

// ANCHOR: publish
/// The twin's outputs, as Chapter 13's JSON values, dated when the
/// measurement they compare with was true.
fn publish(link: &Link, shadow: &Shadow, at_s: f64, predicted: f64, residual: f64) {
    let time = ((shadow.unix_at_zero_s + at_s) * 1000.0).round() as i64;
    let outputs = [
        ("bench.temp_model", Json::Number(predicted)),
        ("bench.temp_residual", Json::Number(residual)),
        ("bench.drift", Json::Bool(shadow.drift.raised)),
    ];
    for (tag, value) in outputs {
        let quality = "good".to_string();
        let message = ValueMessage {
            value,
            time,
            quality,
        };
        let payload = serde_json::to_vec(&message).expect("JSON");
        link.publish(value_topic("plant", tag), payload);
    }
}
// ANCHOR_END: publish

/// The demo's bench: node, operator panel and broker live as long as the app.
#[derive(Resource)]
struct Demo {
    node: SimNode,
    operator: Operator,
    done: [bool; 2],
}

fn script(
    demo: Option<ResMut<Demo>>,
    epoch: Res<Epoch>,
    mut noted: MessageWriter<Noted>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut demo) = demo else { return };
    let now_s = epoch.now_s();
    if now_s >= RELAY_ON_S && !demo.done[0] {
        demo.done[0] = true;
        demo.operator.switch_relay(true);
        let text = "operator: switches the heater on".into();
        noted.write(Noted {
            at_s: now_s,
            text,
            measurement: false,
        });
    }
    if now_s >= RUNAWAY_S && !demo.done[1] {
        demo.done[1] = true;
        demo.node.set_runaway(true);
        let text = "bench: the heater's thermostat fails".into();
        noted.write(Noted {
            at_s: now_s,
            text,
            measurement: false,
        });
    }
    if now_s >= END_S {
        exit.write(AppExit::Success);
    }
}

/// The report: every noted moment and every measurement, in order.
fn report(mut noted: MessageReader<Noted>) {
    for Noted { at_s, text, .. } in noted.read() {
        println!("{at_s:5.2}  {text}");
    }
}

fn print_summary(shadow: &Shadow) {
    let drift = shadow
        .drift_raised_at_s
        .map_or("drift never raised".into(), |t| {
            format!("drift raised at {t:.2} s")
        });
    println!(
        "largest residual {:.2} K, {drift}",
        shadow.largest_residual_k
    );
}

/// Q or Esc ends the dashboard.
fn keys(mut keys: MessageReader<KeyMessage>, mut exit: MessageWriter<AppExit>) {
    for key in keys.read() {
        let quit = matches!(key.code, KeyCode::Char('q') | KeyCode::Esc);
        if key.kind == KeyEventKind::Press && quit {
            exit.write(AppExit::Success);
        }
    }
}

// ANCHOR: build_app
fn build_app(broker: &str, node: &str, epoch: Instant) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        // Ctrl+C, SIGTERM and SIGHUP end the app cleanly.
        TerminalCtrlCHandlerPlugin,
    ))
    .add_message::<Noted>()
    .insert_resource(Epoch(epoch))
    .insert_resource(link::start(broker, node, TWIN, epoch))
    .insert_resource(Shadow {
        node: node.into(),
        model: PlateModel::nominal(),
        drift: Drift::default(),
        measured_c: None,
        residual_k: None,
        relay: None,
        parts: None,
        interlock: None,
        node_online: false,
        broker_up: false,
        history: VecDeque::new(),
        largest_residual_k: 0.0,
        drift_raised_at_s: None,
        last_temp_at_s: f64::NEG_INFINITY,
        tags: TagMap::parse(BENCH_TAGS).expect("the bench's tag map"),
        unix_at_zero_s: unix_now_s() - epoch.elapsed().as_secs_f64(),
    })
    .add_systems(PreUpdate, receive)
    .add_systems(Update, script);
    app
}
// ANCHOR_END: build_app

/// Updates the app every `frame` until a system asks it to exit or `after`
/// returns true, and keeps the app afterwards, so that its World can still
/// be read (Chapter 15's loop).
fn run_until_exit(
    app: &mut App,
    frame: Duration,
    mut after: impl FnMut(&mut World) -> bool,
) -> AppExit {
    app.finish();
    app.cleanup();
    loop {
        let started = Instant::now();
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        if after(app.world_mut()) {
            return AppExit::Success;
        }
        std::thread::sleep(frame.saturating_sub(started.elapsed()));
    }
}

enum Mode {
    Terminal,
    Report,
    Frames(Vec<f64>),
}

fn main() -> AppExit {
    let (mut broker, mut node, mut frames, mut report_mode) =
        (None, "bench-1".to_string(), None, false);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{flag}: a value"));
        match flag.as_str() {
            "--broker" => broker = Some(value()),
            "--node" => node = value(),
            "--report" => report_mode = true,
            "--frames" => {
                let times = value()
                    .split(',')
                    .map(|t| t.parse().expect("--frames: seconds"))
                    .collect();
                frames = Some(times);
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    let mode = match frames {
        Some(times) => Mode::Frames(times),
        None if report_mode || !std::io::stdout().is_terminal() => Mode::Report,
        None => Mode::Terminal,
    };
    // ANCHOR: demo
    let epoch = Instant::now();
    let demo = broker.is_none();
    let broker = broker.unwrap_or_else(|| start_broker().expect("broker").to_string());
    let mut app = build_app(&broker, &node, epoch);
    if demo {
        let simulated = SimNode::start(SimNodeConfig {
            name: node.clone(),
            seed: 16,
            broker: broker.clone(),
            app: "bench-panel".into(),
            // The node's own lines would land on the dashboard.
            verbose: matches!(mode, Mode::Report),
            epoch,
        });
        app.insert_resource(Demo {
            node: simulated,
            operator: Operator::start(&broker, "bench-panel", &node),
            done: [false; 2],
        });
    }
    // ANCHOR_END: demo
    let frame = Duration::from_millis(20);
    match mode {
        Mode::Report => {
            println!("edge twin: following {node} through {broker}");
            app.add_systems(Update, report.after(script));
            let exit = run_until_exit(&mut app, frame, |_| false);
            print_summary(app.world().resource::<Shadow>());
            exit
        }
        Mode::Terminal => {
            // Keys are read as `KeyMessage`s: no forwarding to Bevy's input.
            app.add_plugins(TerminalPlugins.build().disable::<TerminalKeysPlugin>())
                .init_resource::<dashboard::EventLog>()
                .add_systems(PreUpdate, keys)
                .add_systems(Update, dashboard::collect.after(script))
                .add_systems(
                    PostUpdate,
                    dashboard::draw
                        .run_if(dashboard::every(Duration::from_millis(100))),
                );
            let exit = run_until_exit(&mut app, frame, |_| false);
            // bevy_ratatui ended its session, restoring the terminal, in the
            // last update.
            print_summary(app.world().resource::<Shadow>());
            exit
        }
        Mode::Frames(times) => dashboard::print_frames(app, &times),
    }
}
