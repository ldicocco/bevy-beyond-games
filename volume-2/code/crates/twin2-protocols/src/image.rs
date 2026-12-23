//! The process image: what the servers serve, and how client writes come
//! back into the world.
//!
//! In [`SignalSystems::Publish`], when every reading and command of the
//! step is final, [`publish_image`] copies the signal layer into a
//! [`Snapshot`] and hands it to the servers through a `tokio::sync::watch`
//! channel, which keeps only the latest one. The servers answer every
//! request from the latest snapshot and never touch the `World`, so a client
//! never sees half a step. Writes travel the other way, as [`ClientRequest`]s
//! through each server link's inbox, and become `ActuatorCommand::set` in
//! [`SignalSystems::Control`] of a later step.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bevy::prelude::*;
use tokio::sync::watch;
use twin2_io::Inbox;
use twin2_signals::prelude::*;

// ANCHOR: snapshot
/// One served signal: what the tag map says about it, and where it is
/// mounted.
#[derive(Clone, Debug, PartialEq)]
pub struct ServedSignal {
    pub tag: String,
    /// The `Name` of the equipment it is mounted on ("" if none).
    pub equipment: String,
    pub kind: SignalKind,
    pub value: ValueKind,
    pub unit: String,
    pub address: String,
    pub scale: f64,
    pub offset: f64,
}

/// The signals of a snapshot, in a fixed order (by tag). A new layout
/// means signals were added, removed or redescribed.
#[derive(Debug, PartialEq)]
pub struct Layout {
    pub version: u64,
    pub signals: Vec<ServedSignal>,
}

/// One signal at the instant of the snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// The reading: a sensor's value, an actuator's feedback.
    pub value: Value,
    /// When the value was true, on the application's timeline.
    pub at_s: f64,
    pub quality: Quality,
    /// For an actuator: the commanded value, if any.
    pub command: Option<Value>,
}

/// The process image: every served signal at the end of one step.
#[derive(Debug)]
pub struct Snapshot {
    pub layout: Arc<Layout>,
    /// One point per signal of the layout, in the same order.
    pub points: Vec<Point>,
    /// The signal clock at the end of the step.
    pub now_s: f64,
    /// Counts the snapshots published.
    pub step: u64,
    /// Wall-clock time at signal time 0: source timestamps are
    /// `epoch + at_s`.
    pub epoch: SystemTime,
}
// ANCHOR_END: snapshot

impl Snapshot {
    /// The wall-clock time of a point on the application's timeline.
    pub fn wall_clock(&self, at_s: f64) -> SystemTime {
        if at_s.is_finite() && at_s >= 0.0 {
            self.epoch + Duration::from_secs_f64(at_s)
        } else {
            self.epoch
        }
    }

    /// The point and description of a signal, by tag.
    pub fn get(&self, tag: &str) -> Option<(&ServedSignal, &Point)> {
        self.layout
            .signals
            .iter()
            .zip(&self.points)
            .find(|(signal, _)| signal.tag == tag)
    }
}

// ANCHOR: process_image
/// The latest snapshot, shared with the server tasks.
#[derive(Resource)]
pub struct ProcessImage {
    sender: watch::Sender<Arc<Snapshot>>,
    epoch: Option<SystemTime>,
    entities: Vec<Entity>,
    /// Every value is served for at least this long (Chapter 19).
    hold_s: f64,
    /// Each point as last served, and since when it has had that value.
    served: Vec<(Point, f64)>,
}

impl Default for ProcessImage {
    fn default() -> Self {
        let empty = Snapshot {
            layout: Arc::new(Layout {
                version: 0,
                signals: Vec::new(),
            }),
            points: Vec::new(),
            now_s: 0.0,
            step: 0,
            epoch: SystemTime::UNIX_EPOCH,
        };
        Self {
            sender: watch::Sender::new(Arc::new(empty)),
            epoch: None,
            entities: Vec::new(),
            hold_s: 0.0,
            served: Vec::new(),
        }
    }
}

impl ProcessImage {
    /// A receiver for a server task: `borrow()` reads the latest snapshot,
    /// `changed().await` waits for the next one.
    pub fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.sender.subscribe()
    }

    /// The latest snapshot.
    pub fn latest(&self) -> Arc<Snapshot> {
        self.sender.borrow().clone()
    }

    /// Fixes the wall-clock time of signal time 0. By default it is taken
    /// from the system clock when the first snapshot is published, so that
    /// source timestamps are wall-clock times while the application runs
    /// at real-time pace.
    pub fn set_epoch(&mut self, epoch: SystemTime) {
        self.epoch = Some(epoch);
    }
}
// ANCHOR_END: process_image

// ANCHOR: hold
impl ProcessImage {
    /// Serves every value for at least `seconds`, as the input hold (or
    /// pulse stretch) of a remote I/O module does: a value that lasts one
    /// step still reaches a client that polls twice in `seconds` (Chapter
    /// 19). A new value is served at once, unless the one before is still
    /// in its hold: then it waits for the hold's end, and a value that is
    /// over by then is not served at all. The hold promises that every
    /// value served lasts, not that every value is served.
    pub fn hold(&mut self, seconds: f64) {
        self.hold_s = seconds.max(0.0);
    }

    /// Replaces the points whose value changed too recently with the value
    /// served before, until it has been served for the hold time.
    fn hold_points(&mut self, points: &mut [Point], now_s: f64, new_layout: bool) {
        if self.hold_s == 0.0 {
            return;
        }
        if new_layout || self.served.len() != points.len() {
            self.served = points.iter().map(|point| (*point, now_s)).collect();
            return;
        }
        for (point, (served, since_s)) in points.iter_mut().zip(&mut self.served) {
            if point.value == served.value {
                *served = *point;
            } else if now_s - *since_s < self.hold_s {
                *point = *served;
            } else {
                (*served, *since_s) = (*point, now_s);
            }
        }
    }
}
// ANCHOR_END: hold

/// What the process image reads of each signal.
type SignalRow<'a> = (
    Entity,
    &'a Signal,
    &'a Reading,
    Option<&'a ActuatorCommand>,
    Option<&'a MountedOn>,
);

// ANCHOR: publish_image
/// `Publish`: copies the signal layer into a new snapshot, once per step,
/// while any server listens.
pub(crate) fn publish_image(
    clock: Res<SignalClock>,
    mut image: ResMut<ProcessImage>,
    signals: Query<SignalRow>,
    changed: Query<(), Changed<Signal>>,
    names: Query<&Name>,
) {
    if image.sender.receiver_count() == 0 {
        return;
    }
    let now = clock.now_s;
    let epoch = *image.epoch.get_or_insert_with(|| {
        SystemTime::now() - Duration::from_secs_f64(now.max(0.0))
    });
    let mut rows: Vec<_> = signals.iter().collect();
    rows.sort_by(|a, b| a.1.tag.cmp(&b.1.tag));
    let previous = image.latest();
    let entities: Vec<Entity> = rows.iter().map(|row| row.0).collect();
    let layout = if entities == image.entities && changed.is_empty() {
        previous.layout.clone()
    } else {
        let signals = rows
            .iter()
            .map(|(_, signal, _, _, mounted)| ServedSignal {
                tag: signal.tag.clone(),
                equipment: mounted
                    .and_then(|m| names.get(m.0).ok())
                    .map_or(String::new(), ToString::to_string),
                kind: signal.kind,
                value: signal.value,
                unit: signal.unit.clone(),
                address: signal.address.clone(),
                scale: signal.scale,
                offset: signal.offset,
            })
            .collect();
        image.entities = entities;
        Arc::new(Layout {
            version: previous.layout.version + 1,
            signals,
        })
    };
    let mut points: Vec<Point> = rows
        .iter()
        .map(|(_, _, reading, command, _)| Point {
            value: reading.value,
            at_s: reading.at_s,
            quality: reading.quality,
            command: command.and_then(|c| c.value),
        })
        .collect();
    let new_layout = !Arc::ptr_eq(&layout, &previous.layout);
    image.hold_points(&mut points, now, new_layout);
    image.sender.send_replace(Arc::new(Snapshot {
        layout,
        points,
        now_s: now,
        step: previous.step + 1,
        epoch,
    }));
}
// ANCHOR_END: publish_image

// ANCHOR: client_request
/// What a server task hands to the world.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientRequest {
    /// A client wrote `value` (engineering units) to the actuator `tag`.
    Write {
        tag: String,
        value: Value,
        /// Who wrote it, for the log: an address or a client id.
        client: String,
    },
    /// A writing client showed a sign of life without writing (a
    /// heartbeat register, a heartbeat topic).
    Alive,
}

/// Which actuators clients may write. A server is read-only unless told
/// otherwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Writes {
    #[default]
    None,
    /// Only these tags.
    Tags(HashSet<String>),
    /// Every actuator: the client controls everything the server serves.
    AllActuators,
}
// ANCHOR_END: client_request

impl Writes {
    /// Only the given tags.
    pub fn tags<S: Into<String>>(tags: impl IntoIterator<Item = S>) -> Self {
        Writes::Tags(tags.into_iter().map(Into::into).collect())
    }

    /// Whether a client may write this signal.
    pub fn allows(&self, tag: &str, kind: SignalKind) -> bool {
        kind == SignalKind::Actuator
            && match self {
                Writes::None => false,
                Writes::Tags(tags) => tags.contains(tag),
                Writes::AllActuators => true,
            }
    }
}

// ANCHOR: server_writes
/// On a server's link entity: what its clients may write, and its
/// watchdog.
#[derive(Component, Debug)]
pub struct ServerWrites {
    pub writes: Writes,
    /// When no writing client has shown a sign of life for this long,
    /// every actuator written through this server goes to its defined
    /// state (off, zero), as a remote I/O module does when its controller
    /// stops talking. `None`: no watchdog.
    pub watchdog_s: Option<f64>,
    /// The actuators whose defined state is their last command: a valve
    /// that must keep holding, an axis that must stop where it is
    /// (Chapter 19).
    pub holding: HashSet<String>,
    last_alive_s: Option<f64>,
    written: HashSet<Entity>,
    tripped: bool,
}

impl ServerWrites {
    pub fn new(writes: Writes, watchdog_s: Option<f64>) -> Self {
        Self {
            writes,
            watchdog_s,
            holding: HashSet::new(),
            last_alive_s: None,
            written: HashSet::new(),
            tripped: false,
        }
    }

    /// The actuators that keep their last command when the watchdog trips.
    pub fn holding(mut self, tags: HashSet<String>) -> Self {
        self.holding = tags;
        self
    }
}

/// Triggered on an actuator when a client's write became its command.
#[derive(EntityEvent, Clone, Debug)]
pub struct ClientWrote {
    pub entity: Entity,
    pub server: Entity,
    pub value: Value,
    pub client: String,
}

/// Triggered on a server's link entity when its watchdog put the written
/// actuators into their defined state.
#[derive(EntityEvent, Clone, Debug)]
pub struct WatchdogTripped {
    pub entity: Entity,
    pub silent_s: f64,
    pub actuators: usize,
}
// ANCHOR_END: server_writes

// ANCHOR: apply_client_writes
/// `Control`: turns the writes the servers received into commands, as if
/// the client were a controller of this application, and runs the
/// servers' watchdogs.
pub(crate) fn apply_client_writes(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut servers: Query<(Entity, &mut Inbox<ClientRequest>, &mut ServerWrites)>,
    mut actuators: Query<(&Signal, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (server, mut inbox, mut state) in &mut servers {
        for request in inbox.drain(1024) {
            state.last_alive_s = Some(now);
            state.tripped = false;
            let ClientRequest::Write { tag, value, client } = request else {
                continue;
            };
            let found = index
                .tag(&tag)
                .and_then(|e| Some((e, actuators.get_mut(e).ok()?)));
            let Some((entity, (signal, mut command))) = found else {
                continue;
            };
            // The server checked both; a layout that changed meanwhile
            // must not let a write through.
            if !state.writes.allows(&signal.tag, signal.kind)
                || value.kind() != signal.value
            {
                continue;
            }
            command.set(value);
            state.written.insert(entity);
            commands.trigger(ClientWrote {
                entity,
                server,
                value,
                client,
            });
        }
        let silent_s = state.last_alive_s.map_or(0.0, |t| now - t);
        if let Some(limit) = state.watchdog_s
            && silent_s > limit
            && !state.tripped
        {
            state.tripped = true;
            let mut set = 0;
            for &entity in &state.written {
                if let Ok((signal, mut command)) = actuators.get_mut(entity)
                    && !state.holding.contains(&signal.tag)
                {
                    command.set(signal.value.zero());
                    set += 1;
                }
            }
            commands.trigger(WatchdogTripped {
                entity: server,
                silent_s,
                actuators: set,
            });
        }
    }
}
// ANCHOR_END: apply_client_writes

#[cfg(test)]
mod tests {
    use super::*;

    fn point(on: bool) -> Point {
        Point {
            value: Value::Bool(on),
            at_s: 0.0,
            quality: Quality::Good,
            command: None,
        }
    }

    /// What the image serves of one signal whose true values are `truth`,
    /// one per step of 1/64 s, with a hold of 0.1 s.
    fn served(truth: &[bool]) -> Vec<bool> {
        let mut image = ProcessImage::default();
        image.hold(0.1);
        let step = |(i, on): (usize, &bool)| {
            let mut points = [point(*on)];
            image.hold_points(&mut points, i as f64 / 64.0, i == 0);
            points[0].value == Value::Bool(true)
        };
        truth.iter().enumerate().map(step).collect()
    }

    #[test]
    fn clients_write_only_the_actuators_they_are_allowed() {
        use SignalKind::*;
        let some = Writes::tags(["cell.heater"]);
        assert!(some.allows("cell.heater", Actuator));
        assert!(!some.allows("cell.fan", Actuator));
        assert!(!Writes::AllActuators.allows("cell.oven_temp", Sensor));
        assert!(!Writes::default().allows("cell.heater", Actuator));
    }

    #[test]
    fn a_snapshot_dates_its_points_from_its_epoch() {
        let epoch = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let layout = Arc::new(Layout {
            version: 1,
            signals: Vec::new(),
        });
        let snapshot = Snapshot {
            layout,
            points: Vec::new(),
            now_s: 0.0,
            step: 1,
            epoch,
        };
        assert_eq!(
            snapshot.wall_clock(2.5),
            epoch + Duration::from_millis(2_500)
        );
        // A signal without a value yet (at -infinity) is dated at the epoch.
        assert_eq!(snapshot.wall_clock(f64::NEG_INFINITY), epoch);
    }

    #[test]
    fn a_value_of_one_step_is_served_at_once_and_for_the_hold() {
        // Off for half a second, on for one step, off again.
        let mut truth = vec![false; 32];
        truth.push(true);
        truth.extend([false; 9]);
        let served = served(&truth);
        // From step 32, seven steps: 0.094 s, and at 0.109 s it ends.
        let on: Vec<usize> = served
            .iter()
            .enumerate()
            .filter_map(|(i, &on)| on.then_some(i))
            .collect();
        assert_eq!(on, (32..39).collect::<Vec<_>>());
    }

    #[test]
    fn a_value_that_ends_within_the_previous_hold_is_not_served() {
        // On for one step, off for one, on for one: the off comes while the
        // first on is held and is over before its end, so it is never
        // served, and a client sees one pulse where there were two.
        let mut truth = vec![false; 32];
        truth.extend([true, false, true]);
        truth.extend([false; 12]);
        let pulses = served(&truth).windows(2).filter(|w| !w[0] && w[1]).count();
        assert_eq!(pulses, 1);
    }
}
