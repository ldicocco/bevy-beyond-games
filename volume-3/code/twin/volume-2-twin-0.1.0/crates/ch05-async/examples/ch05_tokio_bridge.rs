// harness: headless
//! A device on tokio: a one-off query with `bevy_tokio_tasks`, then a link
//! with `twin2-io`.
//!
//! A simulated temperature probe (`device.rs`) runs on its own thread and
//! streams JSON lines over TCP on localhost. The app first asks it who it is,
//! in a background task that reaches the world through `run_on_main_thread`
//! (a rare event). It then starts a `twin2-io` link: a driver task that owns
//! the connection, a bounded channel for readings, a bounded channel for
//! setpoints, and a link state. Halfway through, the device loses power for a
//! second: the output shows the link reconnecting, then lost, the last value
//! losing its quality, the device coming back with a new boot counter, and
//! the app sending its setpoint again. At exit the plugin stops the driver.
//!
//! Files: this one (the app and the driver) and `ch05_tokio_bridge/device.rs`
//! (the simulated device).
//!
//! Demonstrates: `TokioTasksPlugin`, `spawn_background_task`,
//! `run_on_main_thread`, the `twin2-io` driver shape (`Driver`, `Session`,
//! `Inbox`, `Outbox`, `LinkStatus`, `LinkStateChanged`), reconnects with
//! backoff, resending commanded state after a reconnect, clean shutdown.
//!
//! Run with: `cargo run -p ch05-async --example ch05_tokio_bridge`

use std::net::SocketAddr;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy_tokio_tasks::TokioTasksRuntime;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep_until, timeout};
use twin2_io::prelude::*;

#[path = "ch05_tokio_bridge/device.rs"]
mod device;
use device::{FromDevice, Hello, Reading, SetSetpoint};

/// The setpoint the application wants the oven to hold.
const COMMANDED_SETPOINT_C: f32 = 185.0;
/// The ECS takes at most this many values per frame from the inbox.
const VALUES_PER_FRAME: usize = 32;
/// The app exits after this many readings in the second session.
const READINGS_AFTER_RESTART: u32 = 20;

#[derive(Resource)]
struct DeviceAddress(SocketAddr);

// ANCHOR: driver
/// The probe's driver: TCP, JSON lines, a hello and then readings.
struct ProbeDriver {
    addr: SocketAddr,
    /// A device that sends nothing for this long is treated as gone.
    silence: Duration,
}

impl Driver for ProbeDriver {
    type In = FromDevice;
    type Out = SetSetpoint;
    type Connection = TcpStream;

    async fn connect(&mut self) -> Result<TcpStream, DriverError> {
        let stream = TcpStream::connect(self.addr).await;
        stream.map_err(|error| format!("connect: {}", error.kind()).into())
    }

    async fn run(
        &mut self,
        stream: TcpStream,
        session: &mut Session<FromDevice, SetSetpoint>,
    ) -> Result<(), DriverError> {
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut deadline = Instant::now() + self.silence;
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            // Four things can happen: a line from the device, a command from
            // the app, silence, or the app stopping. All are cancel safe.
            tokio::select! {
                line = lines.next_line() => {
                    let Some(line) = line? else {
                        return Err("end of stream".into());
                    };
                    // The send can wait while the app falls behind: start
                    // the silence after it, or the wait would count as silence.
                    session.send(serde_json::from_str(&line)?).await?;
                    deadline = Instant::now() + self.silence;
                }
                Some(command) = session.next_command() => {
                    let mut text = serde_json::to_string(&command)?;
                    text.push('\n');
                    writer.write_all(text.as_bytes()).await?;
                }
                _ = sleep_until(deadline) => return Err("device silent".into()),
                // A real protocol would say goodbye here; this one just closes.
                _ = &mut stopping => return Ok(()),
            }
        }
    }
}
// ANCHOR_END: driver

// ANCHOR: link_config
fn link_config() -> LinkConfig {
    LinkConfig {
        // Readings are lossless: if the app falls behind, the driver waits.
        when_full: WhenFull::Wait,
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(500),
        ..default()
    }
}
// ANCHOR_END: link_config

// ANCHOR: probe_component
/// The application's view of the oven, on the link entity.
#[derive(Component)]
struct OvenProbe {
    /// The setpoint the application wants.
    commanded_c: f32,
    /// The commanded setpoint must be sent (again).
    send_setpoint: bool,
    /// The device has reported the commanded setpoint back.
    confirmed: bool,
    /// The boot counter from the device's last hello.
    boot: Option<u32>,
    last: Option<Reading>,
    readings_this_session: u32,
}
// ANCHOR_END: probe_component

impl OvenProbe {
    fn new(commanded_c: f32) -> Self {
        Self {
            commanded_c,
            send_setpoint: false,
            confirmed: false,
            boot: None,
            last: None,
            readings_this_session: 0,
        }
    }
}

// ANCHOR: identify
/// A one-off query: ask the device who it is, then start a link whose
/// settings fit the answer. Both halves are rare events.
fn identify_device(runtime: Res<TokioTasksRuntime>, device: Res<DeviceAddress>) {
    let addr = device.0;
    runtime.spawn_background_task(move |mut ctx| async move {
        let hello = match read_hello(addr).await {
            Ok(hello) => hello,
            Err(error) => {
                eprintln!("identify: {error}");
                return;
            }
        };
        // The closure runs on the main thread, with the whole World, at the
        // next update. Its return value travels back to this task.
        let update = ctx
            .run_on_main_thread(move |main| {
                let silence = Duration::from_millis(3 * hello.period_ms);
                let driver = ProbeDriver { addr, silence };
                main.world
                    .commands()
                    .spawn_link("oven-probe", driver, link_config())
                    .insert(OvenProbe::new(COMMANDED_SETPOINT_C));
                main.world.flush();
                main.current_tick
            })
            .await;
        println!(
            "identify: {} serial {}, one reading every {} ms; \
             link started in update {update}",
            hello.model, hello.serial, hello.period_ms
        );
    });
}

/// Opens a connection, reads the hello, and closes it again.
async fn read_hello(addr: SocketAddr) -> Result<Hello, DriverError> {
    let stream = TcpStream::connect(addr).await?;
    let mut lines = BufReader::new(stream).lines();
    let line = timeout(Duration::from_secs(1), lines.next_line()).await??;
    match serde_json::from_str(&line.ok_or("no hello")?)? {
        FromDevice::Hello(hello) => Ok(hello),
        FromDevice::Reading(_) => Err("expected a hello".into()),
    }
}
// ANCHOR_END: identify

// ANCHOR: receive
/// The inbound boundary: turns what the driver received into ECS data.
fn receive_from_probe(mut probes: Query<(&mut Inbox<FromDevice>, &mut OvenProbe)>) {
    for (mut inbox, mut probe) in &mut probes {
        for message in inbox.drain(VALUES_PER_FRAME) {
            match message {
                FromDevice::Hello(hello) => {
                    if let Some(boot) = probe.boot.filter(|&boot| boot != hello.boot) {
                        println!("device restarted (boot {boot} -> {})", hello.boot);
                    }
                    // Every new session gets the commanded state again: the
                    // device may have restarted, or someone else may have
                    // changed it while we were away.
                    probe.boot = Some(hello.boot);
                    probe.send_setpoint = true;
                    probe.confirmed = false;
                    probe.readings_this_session = 0;
                }
                FromDevice::Reading(reading) => {
                    probe.readings_this_session += 1;
                    let commanded = probe.commanded_c;
                    if !probe.confirmed && reading.setpoint_c == commanded {
                        probe.confirmed = true;
                        println!(
                            "  setpoint {commanded:.1} C confirmed by reading {}",
                            reading.seq
                        );
                    }
                    if reading.seq % 10 == 0 {
                        println!(
                            "  reading {:>2}: {:6.1} C at uptime {:.2} s",
                            reading.seq,
                            reading.temp_c,
                            reading.uptime_ms as f64 / 1000.0
                        );
                    }
                    probe.last = Some(reading);
                }
            }
        }
    }
}
// ANCHOR_END: receive

// ANCHOR: send
/// The outbound boundary: sends the setpoint when it must be (re)sent.
fn send_setpoint(mut probes: Query<(&Outbox<SetSetpoint>, &mut OvenProbe)>) {
    for (outbox, mut probe) in &mut probes {
        if !probe.send_setpoint {
            continue;
        }
        let command = SetSetpoint {
            setpoint_c: probe.commanded_c,
        };
        // A full channel is not an error: keep the flag and retry next frame.
        if outbox.try_send(command).is_ok() {
            probe.send_setpoint = false;
            println!("  sent setpoint {:.1} C", probe.commanded_c);
        }
    }
}
// ANCHOR_END: send

// ANCHOR: on_link_state
/// Link states are rare events: an observer prints them and judges the
/// last value. Chapter 6 turns this into a quality on every signal.
fn on_link_state(changed: On<LinkStateChanged>, probes: Query<(&Name, &OvenProbe)>) {
    let Ok((name, probe)) = probes.get(changed.entity) else {
        return;
    };
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    println!(
        "link {name}: {} -> {} (attempt {}{})",
        changed.from,
        changed.to,
        changed.attempt,
        reason.unwrap_or_default()
    );
    let quality = match changed.to {
        LinkState::Connected => return,
        LinkState::Connecting | LinkState::Reconnecting => "uncertain",
        LinkState::Lost => "bad",
    };
    if let Some(last) = &probe.last {
        println!("  last value {:.1} C is now {quality}", last.temp_c);
    }
}
// ANCHOR_END: on_link_state

/// Ends the run once the second session has delivered enough readings.
fn exit_when_done(
    probes: Query<&OvenProbe>,
    mut exit: MessageWriter<AppExit>,
    mut done: Local<bool>,
) {
    for probe in &probes {
        let restarted = probe.boot.is_some_and(|boot| boot > 1);
        if !*done && restarted && probe.readings_this_session >= READINGS_AFTER_RESTART
        {
            *done = true;
            println!(
                "app: {READINGS_AFTER_RESTART} readings since the restart, exiting"
            );
            exit.write(AppExit::Success);
        }
    }
}

// ANCHOR: report
/// Runs after the plugin has stopped the drivers.
fn report_links(links: Query<(&Name, &LinkStatus)>) {
    for (name, status) in &links {
        let stopped = if status.running {
            "still running"
        } else {
            "stopped"
        };
        println!(
            "link {name}: driver {stopped}; {} sessions, {} values received, \
             {} dropped",
            status.sessions, status.received, status.dropped
        );
    }
}
// ANCHOR_END: report

// ANCHOR: main
fn main() {
    let device = device::start();
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        // Adds `TokioTasksPlugin` (the runtime) if it is not there yet.
        .add_plugins(TwinIoPlugin::default())
        .insert_resource(DeviceAddress(device.addr))
        .add_systems(Startup, identify_device)
        .add_systems(PreUpdate, receive_from_probe.in_set(IoSystems::Receive))
        .add_systems(Update, exit_when_done)
        .add_systems(PostUpdate, send_setpoint.in_set(IoSystems::Send))
        .add_systems(
            Last,
            report_links
                .after(IoSystems::Shutdown)
                .run_if(on_message::<AppExit>),
        )
        .add_observer(on_link_state)
        .run();
    // The app has closed its connection; the device notices and stops.
    let readings = device.join();
    println!("device: the app disconnected after {readings} readings of boot 2");
}
// ANCHOR_END: main
