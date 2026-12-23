//! Tests of the device source with a scripted device on the tokio runtime
//! (no network): scaling, clock mapping, acknowledgments and refusals,
//! unknown addresses, link quality, resending after a reconnect, the rate
//! limit, and read-only links.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const TAGS: &str =
    "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
oven.temp,Oven,sensor,degC,ir:1,0.1,,,,,,
oven.heater,Oven,actuator,bool,coil:0,,,,1,,,
";

/// A device that reports a temperature register, a heater coil and a
/// register that no signal maps, answers writes, and drops its connection
/// when told to. While `refuse` is set, it refuses connections; while
/// `refuse_writes` is set, it refuses writes. Its clock starts at 100 s on
/// every connection.
struct ScriptedDevice {
    drop_now: Arc<AtomicBool>,
    refuse: Arc<AtomicBool>,
    refuse_writes: Arc<AtomicBool>,
    heartbeats: Arc<AtomicU32>,
}

impl Driver for ScriptedDevice {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = ();

    async fn connect(&mut self) -> Result<(), DriverError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err("refused".into());
        }
        Ok(())
    }

    async fn run(
        &mut self,
        _: (),
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let started = tokio::time::Instant::now();
        let clock = move || 100.0 + started.elapsed().as_secs_f64();
        let mut heater = false;
        let value = |address: &str, raw, t| DeviceUpdate::Value {
            address: address.into(),
            raw,
            device_time_s: Some(t),
            quality: Quality::Good,
        };
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    if self.drop_now.swap(false, Ordering::SeqCst) {
                        return Err("dropped".into());
                    }
                    session.send(value("ir:1", Value::Number(1234.0), clock())).await?;
                    session.send(value("coil:0", Value::Bool(heater), clock())).await?;
                    session.send(value("ir:99", Value::Number(0.0), clock())).await?;
                }
                Some(command) = session.next_command() => match command {
                    DeviceCommand::Write { seq, address, raw } => {
                        let ok = !self.refuse_writes.load(Ordering::SeqCst);
                        if ok {
                            heater = raw == Value::Bool(true) && address == "coil:0";
                        }
                        session.send(DeviceUpdate::Ack { seq, ok }).await?;
                    }
                    DeviceCommand::Heartbeat { .. } => {
                        self.heartbeats.fetch_add(1, Ordering::SeqCst);
                    }
                },
            }
        }
    }
}

struct Rig {
    app: App,
    link: Entity,
    temp: Entity,
    heater: Entity,
    drop_now: Arc<AtomicBool>,
    refuse: Arc<AtomicBool>,
    refuse_writes: Arc<AtomicBool>,
    heartbeats: Arc<AtomicU32>,
}

#[derive(Resource, Default)]
struct States(Vec<CommandState>);

fn rig(source: DeviceSource) -> Rig {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()))
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .init_resource::<States>()
        .add_observer(|e: On<CommandStateChanged>, mut states: ResMut<States>| {
            states.0.push(e.to);
        });
    let drop_now = Arc::new(AtomicBool::new(false));
    let refuse = Arc::new(AtomicBool::new(false));
    let refuse_writes = Arc::new(AtomicBool::new(false));
    let heartbeats = Arc::new(AtomicU32::new(0));
    let driver = ScriptedDevice {
        drop_now: drop_now.clone(),
        refuse: refuse.clone(),
        refuse_writes: refuse_writes.clone(),
        heartbeats: heartbeats.clone(),
    };
    let config = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(20),
            max: Duration::from_millis(50),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(150),
        ..default()
    };
    let world = app.world_mut();
    let link = world
        .commands()
        .spawn_link("device", driver, config)
        .insert(source)
        .id();
    let oven = world.spawn_empty().id();
    let map = TagMap::new(&parse_tag_rows(TAGS).unwrap()).unwrap();
    let signals =
        spawn_signals(&mut world.commands(), &map, |_| Some(oven), link).unwrap();
    world.flush();
    Rig {
        app,
        link,
        temp: signals[0],
        heater: signals[1],
        drop_now,
        refuse,
        refuse_writes,
        heartbeats,
    }
}

impl Rig {
    /// Updates the app until `done` holds, for at most two seconds.
    fn until(&mut self, what: &str, done: impl Fn(&World) -> bool) {
        let start = Instant::now();
        while !done(self.app.world()) {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "timed out waiting for {what}"
            );
            self.app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn reading(&self, entity: Entity) -> Reading {
        *self.app.world().get::<Reading>(entity).unwrap()
    }

    fn command(&self) -> ActuatorCommand {
        *self
            .app
            .world()
            .get::<ActuatorCommand>(self.heater)
            .unwrap()
    }

    fn set_heater(&mut self, on: bool) {
        let world = self.app.world_mut();
        world
            .get_mut::<ActuatorCommand>(self.heater)
            .unwrap()
            .set(Value::Bool(on));
    }
}

#[test]
fn a_device_feeds_scaled_values_and_confirms_commands() {
    let mut rig = rig(DeviceSource::writable(0.05, 0.0));
    let temp = rig.temp;
    rig.until("a temperature", |w| {
        w.get::<Reading>(temp).unwrap().has_value()
    });
    let reading = rig.reading(temp);
    assert!((reading.value.as_number().unwrap() - 123.4).abs() < 1e-9);
    // Device time 100 s and more, mapped onto the application's timeline:
    // never later than the arrival.
    assert!(
        reading.at_s <= reading.arrived_s && reading.at_s > reading.arrived_s - 0.5
    );

    rig.set_heater(true);
    let heater = rig.heater;
    rig.until("a confirmation", |w| {
        w.get::<ActuatorCommand>(heater).unwrap().state == CommandState::Confirmed
    });
    use CommandState::*;
    assert_eq!(
        rig.app.world().resource::<States>().0,
        vec![Sent, Acknowledged, Confirmed]
    );
    let heartbeats = rig.heartbeats.clone();
    rig.until("a heartbeat", move |_| {
        heartbeats.load(Ordering::SeqCst) > 0
    });
}

#[test]
fn a_refused_write_fails_and_an_unknown_address_is_counted() {
    let mut rig = rig(DeviceSource::writable(0.05, 0.0));
    rig.refuse_writes.store(true, Ordering::SeqCst);
    rig.set_heater(true);
    let heater = rig.heater;
    rig.until("a refusal", |w| {
        w.get::<ActuatorCommand>(heater).unwrap().state
            == CommandState::Failed(Failure::Rejected)
    });
    let failed = CommandState::Failed(Failure::Rejected);
    assert_eq!(
        rig.app.world().resource::<States>().0,
        vec![CommandState::Sent, failed]
    );
    // Every tick of the device also reports `ir:99`, which no signal has.
    let device = rig.app.world().get::<DeviceSource>(rig.link).unwrap();
    assert!(device.unknown > 0);
}

#[test]
fn writes_to_an_actuator_keep_the_minimum_interval() {
    let mut rig = rig(DeviceSource::writable(0.05, 0.3));
    let heater = rig.heater;
    let written = move |seq| {
        move |w: &World| {
            let command = w.get::<ActuatorCommand>(heater).unwrap();
            command.seq == seq && command.state != CommandState::Pending
        }
    };
    rig.set_heater(true);
    rig.until("the first write", written(1));
    let first_s = rig.command().sent_s;
    // Asked for at once, but sent only when the interval is over.
    rig.set_heater(false);
    rig.until("the second write", written(2));
    assert!(rig.command().sent_s - first_s >= 0.3);
}

#[test]
fn a_lost_link_lowers_quality_and_a_reconnect_resends_commands() {
    let mut rig = rig(DeviceSource::writable(0.05, 0.0));
    let (temp, heater) = (rig.temp, rig.heater);
    rig.set_heater(true);
    rig.until("a confirmation", |w| {
        w.get::<ActuatorCommand>(heater).unwrap().state == CommandState::Confirmed
    });
    let first_seq = rig.command().seq;

    // The device drops the connection and refuses to reconnect for a while.
    rig.refuse.store(true, Ordering::SeqCst);
    rig.drop_now.store(true, Ordering::SeqCst);
    rig.until("uncertain", |w| {
        w.get::<Reading>(temp).unwrap().quality == Quality::Uncertain(Cause::LinkDown)
    });
    rig.until("bad", |w| {
        w.get::<Reading>(temp).unwrap().quality == Quality::Bad(Cause::LinkLost)
    });

    // Back: the reading is good again, and the heater command went out again.
    rig.refuse.store(false, Ordering::SeqCst);
    rig.until("good", |w| {
        w.get::<Reading>(temp).unwrap().quality.is_good()
    });
    rig.until("a second confirmation", |w| {
        let command = w.get::<ActuatorCommand>(heater).unwrap();
        command.seq > first_seq && command.state == CommandState::Confirmed
    });
}

#[test]
fn a_read_only_link_refuses_commands() {
    let mut rig = rig(DeviceSource::read_only());
    let heater = rig.heater;
    rig.until("a feedback value", |w| {
        w.get::<Reading>(heater).unwrap().has_value()
    });
    rig.set_heater(true);
    rig.until("a failure", |w| {
        w.get::<ActuatorCommand>(heater).unwrap().state
            == CommandState::Failed(Failure::ReadOnly)
    });
    assert_eq!(rig.heartbeats.load(Ordering::SeqCst), 0);
}
