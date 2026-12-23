//! The device source: signals fed by a device through a `twin2-io` link.
//!
//! A driver (Chapter 5's [`Driver`](twin2_io::Driver)) whose `In` is
//! [`DeviceUpdate`] and whose `Out` is [`DeviceCommand`] can feed signals
//! directly: spawn its link with `spawn_link`, insert a [`DeviceSource`] on
//! the link entity, and point signals at it with [`FedBy`]. The driver only
//! translates its protocol into addresses and raw values; scaling, clocks,
//! quality, acknowledgments and heartbeats happen here, the same for every
//! protocol.

use std::collections::HashMap;

use bevy::ecs::intern::Interned;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use twin2_io::{
    Inbox, IoRuntime, IoSystems, LinkState, LinkStateChanged, LinkStatus, Outbox,
    TrySendError,
};

use crate::SignalSystems;
use crate::layer::{Sample, SignalClock};
use crate::model::*;

// ANCHOR: contract
/// What a driver hands to the signal layer.
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceUpdate {
    /// A value of the point at `address`, raw (before scaling), with the
    /// device's own timestamp if it has a clock, and the device's quality.
    Value {
        address: String,
        raw: Value,
        device_time_s: Option<f64>,
        quality: Quality,
    },
    /// The device accepted (`ok`) or refused the write with this `seq`.
    Ack { seq: u64, ok: bool },
    /// The device restarted: its clock starts again.
    Restarted,
}

/// What the signal layer hands to a driver.
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceCommand {
    /// Write a raw value to the point at `address`.
    Write {
        seq: u64,
        address: String,
        raw: Value,
    },
    /// "The application is alive." A device that misses several puts its
    /// outputs into their defined state.
    Heartbeat { seq: u64 },
}
// ANCHOR_END: contract

// ANCHOR: clock
/// Maps a device's clock to the application's timeline. The offset is
/// learned from the samples themselves: arrival time minus device time,
/// minimized over all samples, since the fastest delivery has the least
/// delay. A device time earlier than the last one is not a restart: samples
/// arrive out of order, and points of one device carry their own times. A
/// restart is reported (`DeviceUpdate::Restarted`) or ends the connection,
/// and both reset the clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct DeviceClock {
    offset_s: Option<f64>,
}

impl DeviceClock {
    pub fn map(&mut self, device_s: f64, arrived_s: f64) -> f64 {
        let candidate = arrived_s - device_s;
        let offset = self.offset_s.map_or(candidate, |o| o.min(candidate));
        self.offset_s = Some(offset);
        // Never later than its arrival, not even by a rounding error.
        (device_s + offset).min(arrived_s)
    }

    /// Forgets the offset: the next sample starts learning it again.
    pub fn reset(&mut self) {
        *self = DeviceClock::default();
    }

    /// Application time minus device time, once learned.
    pub fn offset_s(&self) -> Option<f64> {
        self.offset_s
    }
}
// ANCHOR_END: clock

// ANCHOR: device_source
/// On a link entity: makes the link a source of signals.
#[derive(Component, Debug)]
pub struct DeviceSource {
    /// Commands are sent only if writing was enabled explicitly.
    pub writable: bool,
    /// Send a heartbeat this often while connected.
    pub heartbeat_s: Option<f64>,
    /// At most one write per actuator in this interval (rate limit).
    pub min_write_interval_s: f64,
    pub clock: DeviceClock,
    /// Values for addresses that no signal fed by this link has, and values
    /// of a kind the signal cannot take (a binary value for a number).
    pub unknown: u64,
    pending: Vec<DeviceUpdate>,
    next_seq: u64,
    awaiting_ack: HashMap<u64, (Entity, u64)>,
    last_write_s: HashMap<Entity, f64>,
    next_heartbeat_s: f64,
}

impl DeviceSource {
    /// A source that only reads. Commands to its actuators fail with
    /// `Failure::ReadOnly`.
    pub fn read_only() -> Self {
        Self {
            writable: false,
            heartbeat_s: None,
            min_write_interval_s: 0.0,
            clock: DeviceClock::default(),
            unknown: 0,
            pending: Vec::new(),
            next_seq: 0,
            awaiting_ack: HashMap::new(),
            last_write_s: HashMap::new(),
            next_heartbeat_s: 0.0,
        }
    }

    /// A source that may write, with the heartbeat the device watches and
    /// a rate limit per actuator.
    pub fn writable(heartbeat_s: f64, min_write_interval_s: f64) -> Self {
        Self {
            writable: true,
            heartbeat_s: Some(heartbeat_s),
            min_write_interval_s,
            ..Self::read_only()
        }
    }
}
// ANCHOR_END: device_source

/// Raw device value to engineering value.
fn engineering(signal: &Signal, raw: Value) -> Option<Value> {
    match (signal.value, raw) {
        (ValueKind::Bool, Value::Bool(b)) => Some(Value::Bool(b)),
        // A bit read as a register: anything but 0 is true.
        (ValueKind::Bool, Value::Number(x)) => Some(Value::Bool(x != 0.0)),
        (ValueKind::Number, Value::Number(x)) => {
            Some(Value::Number(x * signal.scale + signal.offset))
        }
        (ValueKind::Number, Value::Bool(_)) => None,
    }
}

/// Engineering value to raw device value.
fn raw(signal: &Signal, value: Value) -> Value {
    match value {
        Value::Number(x) => Value::Number((x - signal.offset) / signal.scale),
        Value::Bool(b) => Value::Bool(b),
    }
}

/// The most updates taken from one link's inbox per frame.
const DRAIN_BUDGET: usize = 1024;

/// `IoSystems::Receive`: takes what the drivers received, before
/// `twin2-io` applies link states, as Chapter 5 prescribes.
fn drain_devices(mut links: Query<(&mut Inbox<DeviceUpdate>, &mut DeviceSource)>) {
    for (mut inbox, mut device) in &mut links {
        device.pending.extend(inbox.drain(DRAIN_BUDGET));
    }
}

// ANCHOR: acquire_devices
/// `Acquire`: turns the drained updates into samples: address to signal,
/// raw to engineering value, device clock to application time.
fn acquire_devices(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut links: Query<(Entity, &mut DeviceSource)>,
    signals: Query<(&Signal, &FedBy)>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut samples: MessageWriter<Sample>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (link, mut device) in &mut links {
        for update in std::mem::take(&mut device.pending) {
            match update {
                DeviceUpdate::Value {
                    address,
                    raw,
                    device_time_s,
                    quality,
                } => {
                    let found = index.address(&address).and_then(|e| {
                        let (signal, fed_by) = signals.get(e).ok()?;
                        (fed_by.0 == link).then_some((e, signal))
                    });
                    let Some((entity, signal)) = found else {
                        device.unknown += 1;
                        continue;
                    };
                    let Some(value) = engineering(signal, raw) else {
                        device.unknown += 1;
                        continue;
                    };
                    // A device without a clock: the value was true on arrival.
                    let at_s = match device_time_s {
                        Some(t) => device.clock.map(t, now),
                        None => now,
                    };
                    samples.write(Sample {
                        signal: entity,
                        value,
                        at_s,
                        arrived_s: now,
                        quality,
                    });
                }
                DeviceUpdate::Ack { seq, ok } => {
                    let Some((entity, command_seq)) = device.awaiting_ack.remove(&seq)
                    else {
                        continue;
                    };
                    let Ok(mut command) = actuators.get_mut(entity) else {
                        continue;
                    };
                    if command.seq != command_seq || command.state != CommandState::Sent
                    {
                        continue; // an answer to an older command
                    }
                    let to = if ok {
                        CommandState::Acknowledged
                    } else {
                        CommandState::Failed(Failure::Rejected)
                    };
                    command.transition(entity, to, now, &mut commands);
                }
                DeviceUpdate::Restarted => device.clock.reset(),
            }
        }
    }
}
// ANCHOR_END: acquire_devices

// ANCHOR: dispatch_devices
/// `Dispatch`: sends pending commands and heartbeats, only while the link is
/// connected: a write queued into a link that is down would reach the device
/// late, after the situation it was meant for.
fn dispatch_devices(
    clock: Res<SignalClock>,
    mut links: Query<(
        &Feeds,
        &mut DeviceSource,
        &Outbox<DeviceCommand>,
        &LinkStatus,
    )>,
    mut actuators: Query<(&Signal, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (feeds, mut device, outbox, status) in &mut links {
        if status.state != LinkState::Connected {
            continue;
        }
        for entity in feeds.iter() {
            let Ok((signal, mut command)) = actuators.get_mut(entity) else {
                continue;
            };
            let (CommandState::Pending, Some(value)) = (command.state, command.value)
            else {
                continue;
            };
            if !device.writable {
                let failed = CommandState::Failed(Failure::ReadOnly);
                command.transition(entity, failed, now, &mut commands);
                continue;
            }
            let last = device.last_write_s.get(&entity).copied();
            if last.is_some_and(|t| now - t < device.min_write_interval_s) {
                continue; // rate limit: stays pending until the interval is over
            }
            device.next_seq += 1;
            let seq = device.next_seq;
            let write = DeviceCommand::Write {
                seq,
                address: signal.address.clone(),
                raw: raw(signal, value),
            };
            match outbox.try_send(write) {
                Ok(()) => {
                    // Only the newest write can still be acknowledged. Forget
                    // older ones, which a device that never answers would pile up.
                    device.awaiting_ack.retain(|_, &mut (e, _)| e != entity);
                    device.awaiting_ack.insert(seq, (entity, command.seq));
                    device.last_write_s.insert(entity, now);
                    command.transition(entity, CommandState::Sent, now, &mut commands);
                }
                Err(TrySendError::Full(_)) => {} // try again next step
                Err(TrySendError::Closed(_)) => {
                    let failed = CommandState::Failed(Failure::Disconnected);
                    command.transition(entity, failed, now, &mut commands);
                }
            }
        }
        if let Some(period) = device.heartbeat_s
            && now >= device.next_heartbeat_s
        {
            device.next_seq += 1;
            let beat = DeviceCommand::Heartbeat {
                seq: device.next_seq,
            };
            if outbox.try_send(beat).is_ok() {
                device.next_heartbeat_s = now + period;
            }
        }
    }
}
// ANCHOR_END: dispatch_devices

// ANCHOR: reconnect
/// After a (re)connect, the device may have restarted or been changed by
/// someone else: learn its clock again, and send every command again.
fn resend_after_reconnect(
    changed: On<LinkStateChanged>,
    mut links: Query<(&Feeds, &mut DeviceSource)>,
    mut actuators: Query<&mut ActuatorCommand>,
) {
    if changed.to != LinkState::Connected {
        return;
    }
    let Ok((feeds, mut device)) = links.get_mut(changed.entity) else {
        return;
    };
    device.clock.reset();
    device.awaiting_ack.clear();
    device.next_heartbeat_s = 0.0;
    for entity in feeds.iter() {
        if let Ok(mut command) = actuators.get_mut(entity)
            && matches!(
                command.state,
                CommandState::Sent
                    | CommandState::Acknowledged
                    | CommandState::Confirmed
                    | CommandState::TimedOut
                    | CommandState::Failed(Failure::Disconnected)
            )
        {
            command.resend();
        }
    }
}
// ANCHOR_END: reconnect

/// Device links as sources. Needs `twin2_io::TwinIoPlugin`, added first;
/// `receive_schedule` must be the same as that plugin's.
pub struct DeviceSourcePlugin {
    pub receive_schedule: Interned<dyn ScheduleLabel>,
}

impl Default for DeviceSourcePlugin {
    fn default() -> Self {
        Self {
            receive_schedule: PreUpdate.intern(),
        }
    }
}

impl Plugin for DeviceSourcePlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world().contains_resource::<IoRuntime>(),
            "add twin2_io::TwinIoPlugin before DeviceSourcePlugin"
        );
        let schedule = crate::signal_schedule(app, "DeviceSourcePlugin");
        app.add_systems(
            self.receive_schedule,
            drain_devices.in_set(IoSystems::Receive),
        )
        .add_systems(
            schedule,
            (
                acquire_devices.in_set(SignalSystems::Acquire),
                dispatch_devices.in_set(SignalSystems::Dispatch),
            ),
        )
        .add_observer(resend_after_reconnect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_learns_the_fastest_delivery_and_starts_again_after_a_reset() {
        let mut clock = DeviceClock::default();
        // Device time 10 s arrives at 100.3 s, then 11 s at 101.1 s.
        assert_eq!(clock.map(10.0, 100.3), 100.3);
        assert!((clock.map(11.0, 101.1) - 101.1).abs() < 1e-9);
        // A slow delivery does not move the offset.
        assert!((clock.map(12.0, 102.6) - 102.1).abs() < 1e-9);
        // The device restarts and the source resets the clock: its time
        // starts again from 0.
        clock.reset();
        assert_eq!(clock.map(0.5, 110.0), 110.0);
    }

    #[test]
    fn raw_values_scale_both_ways() {
        let signal = |value, scale, offset| Signal {
            tag: "cell.oven_temp".into(),
            kind: SignalKind::Sensor,
            value,
            unit: String::new(),
            address: String::new(),
            scale,
            offset,
            period_s: None,
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        // Tenths of a degree, from -50 degC.
        let oven = signal(ValueKind::Number, 0.1, -50.0);
        let celsius = engineering(&oven, Value::Number(2300.0));
        assert_eq!(celsius, Some(Value::Number(2300.0 * 0.1 - 50.0)));
        assert_eq!(raw(&oven, Value::Number(180.0)), Value::Number(2300.0));
        assert_eq!(engineering(&oven, Value::Bool(true)), None);
        // A bit read as a register.
        let barrier = signal(ValueKind::Bool, 1.0, 0.0);
        assert_eq!(
            engineering(&barrier, Value::Number(4.0)),
            Some(Value::Bool(true))
        );
        assert_eq!(
            engineering(&barrier, Value::Number(0.0)),
            Some(Value::Bool(false))
        );
        assert_eq!(raw(&barrier, Value::Bool(true)), Value::Bool(true));
    }

    /// A device that takes every write and acknowledges none, as the MQTT
    /// source of Chapter 13 does.
    struct Mute;

    impl twin2_io::Driver for Mute {
        type In = DeviceUpdate;
        type Out = DeviceCommand;
        type Connection = ();

        async fn connect(&mut self) -> Result<(), twin2_io::DriverError> {
            Ok(())
        }

        async fn run(
            &mut self,
            _: (),
            session: &mut twin2_io::Session<DeviceUpdate, DeviceCommand>,
        ) -> Result<(), twin2_io::DriverError> {
            while session.next_command().await.is_some() {}
            Ok(())
        }
    }

    #[test]
    fn writes_that_are_never_acknowledged_do_not_pile_up() {
        use std::time::{Duration, Instant};
        use twin2_io::{LinkConfig, SpawnLinkExt, TwinIoPlugin};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TwinIoPlugin::default()))
            .add_plugins((
                crate::SignalsPlugin::in_schedule(Update),
                DeviceSourcePlugin::default(),
            ));
        let world = app.world_mut();
        let link = world
            .commands()
            .spawn_link("mute", Mute, LinkConfig::default())
            .insert(DeviceSource::writable(1000.0, 0.0))
            .id();
        let heater = Signal {
            tag: "oven.heater".into(),
            kind: SignalKind::Actuator,
            value: ValueKind::Bool,
            unit: "bool".into(),
            address: "coil:0".into(),
            scale: 1.0,
            offset: 0.0,
            period_s: None,
            timeout_s: Some(1.0),
            deadband: 0.0,
            low: None,
            high: None,
        };
        let oven = world.spawn_empty().id();
        let heater =
            crate::tags::spawn_signal(&mut world.commands(), &heater, oven, link);
        world.flush();

        // Twenty writes, each to the opposite of the one before.
        let start = Instant::now();
        loop {
            app.update();
            let mut command =
                app.world_mut().get_mut::<ActuatorCommand>(heater).unwrap();
            if command.seq == 20 && command.state == CommandState::Sent {
                break;
            }
            if command.state != CommandState::Pending {
                let on = command.value != Some(Value::Bool(true));
                command.set(Value::Bool(on));
            }
            assert!(start.elapsed() < Duration::from_secs(2), "timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        let device = app.world().get::<DeviceSource>(link).unwrap();
        assert_eq!(device.awaiting_ack.len(), 1);
    }

    #[test]
    fn an_earlier_device_time_keeps_the_offset() {
        let mut clock = DeviceClock::default();
        assert_eq!(clock.map(10.0, 100.1), 100.1);
        // A point measured half a second before the last one, arriving now,
        // or a sample overtaken on the network: dated by the same offset.
        assert!((clock.map(9.5, 100.2) - 99.6).abs() < 1e-9);
        assert!((clock.map(10.1, 100.2) - 100.2).abs() < 1e-9);
    }
}
