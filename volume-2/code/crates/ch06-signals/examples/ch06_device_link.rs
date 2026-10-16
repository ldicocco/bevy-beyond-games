// harness: headless
//! A device as a source: the oven's temperature controller, on TCP, feeds
//! two signals through a `twin2-io` link and the device source of
//! `twin2-signals`.
//!
//! The driver only translates the device's JSON lines into addresses and
//! raw values (`DeviceUpdate`) and back (`DeviceCommand`); the device source
//! scales them, maps the device's clock onto the application's, judges
//! quality from the link's state, follows the heater command through its
//! acknowledgment to the feedback, and sends heartbeats. The device loses
//! power once, and the application stops its heartbeats for a second.
//!
//! Files: this one (the application and the driver) and
//! `ch06_device_link/device.rs` (the simulated device).
//!
//! Run with: `cargo run -p ch06-signals --example ch06_device_link`

use std::net::SocketAddr;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep_until};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

#[path = "ch06_device_link/device.rs"]
mod device;
use device::{FromDevice, Raw, ToDevice};

const OVEN_TAGS: &str = include_str!("../assets/oven.tags.csv");
const HEATER_ON_AT_S: f64 = 0.2;
const HEARTBEATS_PAUSED_S: std::ops::Range<f64> = 3.5..4.5;
const END_S: f64 = 5.5;

// ANCHOR: driver
/// The oven controller's driver: JSON lines in, `DeviceUpdate`s out, and
/// `DeviceCommand`s back as JSON lines. It knows the protocol, nothing else.
struct OvenDriver {
    addr: SocketAddr,
}

impl Driver for OvenDriver {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = TcpStream;

    async fn connect(&mut self) -> Result<TcpStream, DriverError> {
        let stream = TcpStream::connect(self.addr).await;
        stream.map_err(|error| format!("connect: {}", error.kind()).into())
    }

    async fn run(
        &mut self,
        stream: TcpStream,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let silence = Duration::from_millis(300);
        let mut deadline = Instant::now() + silence;
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                line = lines.next_line() => {
                    let line = line?.ok_or("end of stream")?;
                    let update = match serde_json::from_str(&line)? {
                        FromDevice::Value { address, raw, uptime_ms } => DeviceUpdate::Value {
                            address,
                            raw: match raw {
                                Raw::Bit(b) => Value::Bool(b),
                                Raw::Register(x) => Value::Number(x),
                            },
                            device_time_s: Some(uptime_ms as f64 / 1000.0),
                            quality: Quality::Good,
                        },
                        FromDevice::Ack { seq, ok } => DeviceUpdate::Ack { seq, ok },
                    };
                    session.send(update).await?;
                    // After the send, which can wait for the app (Chapter 5).
                    deadline = Instant::now() + silence;
                }
                Some(command) = session.next_command() => {
                    let message = match command {
                        DeviceCommand::Write { seq, address, raw } => {
                            let raw = match raw {
                                Value::Bool(b) => Raw::Bit(b),
                                Value::Number(x) => Raw::Register(x.round()),
                            };
                            ToDevice::Write { seq, address, raw }
                        }
                        DeviceCommand::Heartbeat { seq } => ToDevice::Heartbeat { seq },
                    };
                    let mut text = serde_json::to_string(&message)?;
                    text.push('\n');
                    writer.write_all(text.as_bytes()).await?;
                }
                _ = sleep_until(deadline) => return Err("device silent".into()),
                _ = &mut stopping => return Ok(()),
            }
        }
    }
}
// ANCHOR_END: driver

#[derive(Resource)]
struct DeviceAddress(SocketAddr);

#[derive(Resource)]
struct Oven {
    link: Entity,
    temp: Entity,
    heater: Entity,
}

// ANCHOR: setup
/// Spawns the link with a writable device source, and the two signals of
/// the oven's tag map, fed by that link.
fn setup(mut commands: Commands, device: Res<DeviceAddress>) -> Result {
    let config = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(300),
        ..default()
    };
    let driver = OvenDriver { addr: device.0 };
    let link = commands
        .spawn_link("oven-io", driver, config)
        // Writing is explicit; heartbeats every 100 ms, at most one write
        // per actuator every 200 ms.
        .insert(DeviceSource::writable(0.1, 0.2))
        .id();
    let oven = commands.spawn(Name::new("Oven")).id();
    let map = TagMap::new(&parse_tag_rows(OVEN_TAGS)?)?;
    let signals = spawn_signals(&mut commands, &map, |_| Some(oven), link)?;
    commands.insert_resource(Oven {
        link,
        temp: signals[0],
        heater: signals[1],
    });
    Ok(())
}
// ANCHOR_END: setup

/// The operator: heater on, then a pause in the heartbeats, then the end.
fn operator(
    time: Res<Time>,
    oven: Res<Oven>,
    mut heaters: Query<&mut ActuatorCommand>,
    mut links: Query<&mut DeviceSource>,
    mut exit: MessageWriter<AppExit>,
    mut paused: Local<bool>,
) -> Result {
    let now = time.elapsed_secs_f64();
    if now >= HEATER_ON_AT_S {
        heaters.get_mut(oven.heater)?.set(Value::Bool(true));
    }
    let pause = HEARTBEATS_PAUSED_S.contains(&now);
    if pause != *paused {
        *paused = pause;
        links.get_mut(oven.link)?.heartbeat_s = (!pause).then_some(0.1);
        let what = if pause { "paused" } else { "resumed" };
        println!("app: heartbeats {what}");
    }
    if now >= END_S {
        exit.write(AppExit::Success);
    }
    Ok(())
}

// ANCHOR: observers
fn on_link_state(changed: On<LinkStateChanged>) {
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    let reason = reason.unwrap_or_default();
    println!("link oven-io: {} -> {}{reason}", changed.from, changed.to);
}

fn on_command(changed: On<CommandStateChanged>, signals: Query<&Signal>) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "  {tag} command {}: {} -> {}",
        changed.seq, changed.from, changed.to
    );
}

fn on_quality(changed: On<QualityChanged>, signals: Query<&Signal>) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!("  {tag}: {} -> {}", changed.from, changed.to);
}

/// The heater's feedback changing while its command stays the same: the
/// device acted on its own.
fn on_edge(edge: On<Edge>, commands: Query<(&Signal, &ActuatorCommand)>) {
    let Ok((signal, command)) = commands.get(edge.entity) else {
        return;
    };
    let wanted = command.value.and_then(|v| v.as_bool());
    if wanted != Some(edge.rising) {
        println!(
            "  {} feedback is now {}, but the command says {}",
            signal.tag,
            edge.rising,
            wanted.map_or("nothing".into(), |w| w.to_string())
        );
    }
}
// ANCHOR_END: observers

/// Checks that the device's clock, mapped onto the application's timeline,
/// keeps the temperature's samples in order across the device's restart.
#[derive(Resource, Default)]
struct Timeline {
    last_at_s: f64,
    samples: u32,
    out_of_order: u32,
}

fn follow_timeline(
    mut samples: MessageReader<Sample>,
    oven: Res<Oven>,
    mut timeline: ResMut<Timeline>,
) {
    for sample in samples.read().filter(|s| s.signal == oven.temp) {
        if sample.at_s < timeline.last_at_s {
            timeline.out_of_order += 1;
        }
        timeline.last_at_s = sample.at_s;
        timeline.samples += 1;
    }
}

fn report(timeline: Res<Timeline>) {
    println!(
        "oven.temp: samples from both boots in order on the application's timeline: {}",
        timeline.samples > 0 && timeline.out_of_order == 0
    );
}

// ANCHOR: main
fn main() {
    let device = device::start();
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        .add_plugins(TwinIoPlugin::default())
        // An application that only follows devices: the signal sets run
        // once per frame, in `Update`, instead of in fixed steps.
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .insert_resource(DeviceAddress(device.addr))
        .init_resource::<Timeline>()
        .add_systems(Startup, setup)
        .add_systems(Update, operator.in_set(SignalSystems::Control))
        .add_systems(Update, follow_timeline.in_set(SignalSystems::Publish))
        .add_systems(Last, report.run_if(on_message::<AppExit>))
        .add_observer(on_link_state)
        .add_observer(on_command)
        .add_observer(on_quality)
        .add_observer(on_edge)
        .run();
    let boots = device.join();
    println!("device: the application disconnected during boot {boots}");
}
// ANCHOR_END: main
