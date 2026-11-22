//! A small production cell to look at: four stations in a row, each with a
//! temperature and a vibration sensor that sample once per second of device
//! time. At start, every sensor already has a day of history.

use std::f64::consts::TAU;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;
use rand_distr::{Distribution, StandardNormal};

use crate::trend::Trend;

/// One day, in seconds.
pub const DAY_S: f64 = 86_400.0;
/// Device time when the application starts: 06:00 on the second day. The
/// history covers the 24 hours before.
pub const START_S: f64 = DAY_S + 6.0 * 3600.0;
/// The sensors' sample period.
pub const SAMPLE_S: f64 = 1.0;

/// The clock of the devices. Readings and trends use it, never the frame
/// time (Volume 2, Chapter 6).
#[derive(Resource)]
pub struct DeviceClock {
    pub now_s: f64,
    next_sample_s: f64,
}

/// A station of the cell, numbered from the left by `index`.
#[derive(Component)]
pub struct Station {
    pub code: &'static str,
    pub name: &'static str,
    pub index: usize,
}

/// What a station is doing, as the cell's script decides.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StationState {
    Running,
    Starved,
    Blocked,
    Down,
}

/// A sensor is mounted on a station (Volume 1, Chapter 8).
#[derive(Component)]
#[relationship(relationship_target = Sensors)]
pub struct MountedOn(pub Entity);

/// The sensors mounted on a station.
#[derive(Component)]
#[relationship_target(relationship = MountedOn)]
pub struct Sensors(Vec<Entity>);

impl Sensors {
    /// The sensor entities, in the order they were mounted.
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }
}

/// What a sensor measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    Temperature,
    Vibration,
}

/// A sensor's identity and its alarm limit, which it trips above
/// `high_limit` and clears below `high_limit - hysteresis`.
#[derive(Component)]
pub struct Sensor {
    pub tag: String,
    pub quantity: Quantity,
    pub unit: &'static str,
    pub high_limit: f64,
    pub hysteresis: f64,
}

/// The latest reading, stamped with device time.
#[derive(Component, Default)]
pub struct Reading {
    pub value: f64,
    pub at_s: f64,
}

/// Every sample of a sensor since a day before the start.
#[derive(Component)]
pub struct History(pub Trend);

/// How a simulated sensor's value comes about, and its random stream.
#[derive(Component)]
struct Signal {
    base: f64,
    daily_swing: f64,
    noise: f64,
    /// Live seconds after which the value starts rising, and by how much per
    /// second: a bearing wearing out.
    ramp: Option<(f64, f64)>,
    /// Vibration stops with the machine; temperature does not.
    stops_with_machine: bool,
    rng: Box<ChaCha8Rng>,
    over_limit: bool,
}

impl Signal {
    fn value_at(&mut self, t: f64, machine_on: bool) -> f64 {
        let n: f64 = StandardNormal.sample(self.rng.as_mut());
        if self.stops_with_machine && !machine_on {
            return self.base * 0.1 + 0.02 * n.abs();
        }
        let daily = self.daily_swing * (TAU * (t / DAY_S - 0.375)).sin();
        let ramp = self.ramp.map_or(0.0, |(from_s, per_s)| {
            (t - START_S - from_s).max(0.0) * per_s
        });
        self.base + daily + ramp + self.noise * n
    }
}

/// The station whose details the views show. Shared by all views: selecting
/// a row in the table selects the station in the scene and in the trends.
#[derive(Resource, Default)]
pub struct Selected(pub Option<Entity>);

/// Why an alarm was raised.
#[derive(Clone, Debug)]
pub enum AlarmKind {
    High { value: f64, limit: f64 },
    Down,
}

/// An alarm keeps its facts, not a sentence, so that the alarm list can show
/// it in whatever language the user picks later.
#[derive(Clone, Debug)]
pub struct Alarm {
    pub at_s: f64,
    pub source: String,
    pub unit: &'static str,
    pub kind: AlarmKind,
    pub active: bool,
}

/// Every alarm raised since the start, oldest first.
#[derive(Resource, Default)]
pub struct Alarms(pub Vec<Alarm>);

/// An argument of a log message, as plain data.
#[derive(Clone, Debug)]
pub enum Arg {
    Text(String),
    Number(f64),
}

/// The workbench's own activity: a message id and its arguments.
#[derive(Clone, Debug)]
pub struct Entry {
    pub at_s: f64,
    pub id: &'static str,
    pub args: Vec<(&'static str, Arg)>,
}

/// The workbench's activity, oldest first.
#[derive(Resource, Default)]
pub struct ActivityLog(pub Vec<Entry>);

impl ActivityLog {
    /// Adds an entry at device time `at_s`.
    pub fn add(&mut self, at_s: f64, id: &'static str, args: Vec<(&'static str, Arg)>) {
        self.0.push(Entry { at_s, id, args });
    }
}

/// The cell, its device clock, its script and its sensors.
pub struct CellPlugin;

impl Plugin for CellPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DeviceClock {
            now_s: START_S,
            next_sample_s: START_S + SAMPLE_S,
        })
        .init_resource::<Selected>()
        .init_resource::<Alarms>()
        .init_resource::<ActivityLog>()
        .add_systems(Startup, spawn_cell)
        .add_systems(
            FixedUpdate,
            (advance_clock, run_schedule, sample_sensors).chain(),
        );
    }
}

struct StationSpec {
    code: &'static str,
    name: &'static str,
    /// Temperature: base, daily swing, noise, high limit (deg C).
    temperature: [f64; 4],
    /// Vibration: base, noise, high limit (mm/s).
    vibration: [f64; 3],
}

const STATIONS: [StationSpec; 4] = [
    StationSpec {
        code: "ST10",
        name: "Press",
        temperature: [41.0, 3.0, 0.4, 50.0],
        vibration: [2.1, 0.25, 6.0],
    },
    StationSpec {
        code: "ST20",
        name: "Weld",
        temperature: [63.0, 5.0, 0.8, 75.0],
        vibration: [1.4, 0.2, 5.0],
    },
    StationSpec {
        code: "ST30",
        name: "Coat",
        temperature: [35.0, 2.5, 0.3, 45.0],
        vibration: [1.8, 0.2, 4.5],
    },
    StationSpec {
        code: "ST40",
        name: "Pack",
        temperature: [24.0, 1.5, 0.2, 35.0],
        vibration: [0.9, 0.12, 4.0],
    },
];

fn spawn_cell(mut commands: Commands, mut selected: ResMut<Selected>) {
    for (index, spec) in STATIONS.iter().enumerate() {
        let station = commands
            .spawn((
                Station {
                    code: spec.code,
                    name: spec.name,
                    index,
                },
                StationState::Running,
            ))
            .id();
        if spec.code == "ST30" {
            selected.0 = Some(station);
        }
        let number = 10 * (index + 1);
        let [base, swing, noise, limit] = spec.temperature;
        let temperature = Signal {
            base,
            daily_swing: swing,
            noise,
            ramp: None,
            stops_with_machine: false,
            rng: Box::new(ChaCha8Rng::seed_from_u64(1000 + number as u64)),
            over_limit: false,
        };
        spawn_sensor(
            &mut commands,
            station,
            Sensor {
                tag: format!("TT-{}", 100 + number),
                quantity: Quantity::Temperature,
                unit: "°C",
                high_limit: limit,
                hysteresis: 1.0,
            },
            temperature,
        );
        let [base, noise, limit] = spec.vibration;
        // The coating station's vibration rises from the start on, by
        // 2 mm/s per second, until the station is stopped.
        let ramp = (spec.code == "ST30").then_some((0.0, 2.0));
        let vibration = Signal {
            base,
            daily_swing: 0.0,
            noise,
            ramp,
            stops_with_machine: true,
            rng: Box::new(ChaCha8Rng::seed_from_u64(2000 + number as u64)),
            over_limit: false,
        };
        spawn_sensor(
            &mut commands,
            station,
            Sensor {
                tag: format!("VT-{}", 100 + number),
                quantity: Quantity::Vibration,
                unit: "mm/s",
                high_limit: limit,
                hysteresis: 0.3,
            },
            vibration,
        );
    }
}

/// Spawns a sensor with a day of history, sampled once per second.
fn spawn_sensor(
    commands: &mut Commands,
    station: Entity,
    sensor: Sensor,
    mut signal: Signal,
) {
    let samples = (DAY_S / SAMPLE_S) as usize;
    // Room for the day before and a day of running.
    let mut trend = Trend::with_capacity(2 * samples);
    let mut last = Reading::default();
    for i in 0..samples {
        let t = START_S - DAY_S + (i + 1) as f64 * SAMPLE_S;
        let value = signal.value_at(t, true);
        trend.push(t, value);
        last = Reading { value, at_s: t };
    }
    commands.spawn((sensor, MountedOn(station), last, History(trend), signal));
}

fn advance_clock(time: Res<Time<Fixed>>, mut clock: ResMut<DeviceClock>) {
    clock.now_s += time.delta_secs_f64();
}

/// A fixed script, so that every run shows the same story: the coating
/// station's vibration rises, it is stopped at 3 s, and the stations next to
/// it run out of parts or room.
fn run_schedule(
    clock: Res<DeviceClock>,
    mut stations: Query<(&Station, &mut StationState)>,
    mut alarms: ResMut<Alarms>,
) {
    let live_s = clock.now_s - START_S;
    for (station, mut state) in &mut stations {
        let wanted = if live_s < 3.0 {
            StationState::Running
        } else {
            match station.code {
                "ST20" => StationState::Blocked,
                "ST30" => StationState::Down,
                "ST40" => StationState::Starved,
                _ => StationState::Running,
            }
        };
        if *state != wanted {
            if wanted == StationState::Down {
                alarms.0.push(Alarm {
                    at_s: clock.now_s,
                    source: station.code.to_owned(),
                    unit: "",
                    kind: AlarmKind::Down,
                    active: true,
                });
            }
            *state = wanted;
        }
    }
}

/// Once per sample period: a new reading for every sensor, appended to its
/// history and checked against its limit.
fn sample_sensors(
    mut clock: ResMut<DeviceClock>,
    stations: Query<&StationState>,
    mut sensors: Query<(&Sensor, &MountedOn, &mut Signal, &mut Reading, &mut History)>,
    mut alarms: ResMut<Alarms>,
) {
    while clock.now_s >= clock.next_sample_s {
        let t = clock.next_sample_s;
        clock.next_sample_s += SAMPLE_S;
        for (sensor, mounted, mut signal, mut reading, mut history) in &mut sensors {
            let state = stations
                .get(mounted.0)
                .copied()
                .unwrap_or(StationState::Running);
            let machine_on = state != StationState::Down;
            let value = signal.value_at(t, machine_on);
            *reading = Reading { value, at_s: t };
            history.0.push(t, value);

            if !signal.over_limit && value > sensor.high_limit {
                signal.over_limit = true;
                alarms.0.push(Alarm {
                    at_s: t,
                    source: sensor.tag.clone(),
                    unit: sensor.unit,
                    kind: AlarmKind::High {
                        value,
                        limit: sensor.high_limit,
                    },
                    active: true,
                });
            } else if signal.over_limit && value < sensor.high_limit - sensor.hysteresis
            {
                signal.over_limit = false;
                if let Some(alarm) = alarms
                    .0
                    .iter_mut()
                    .rev()
                    .find(|a| a.source == sensor.tag && a.active)
                {
                    alarm.active = false;
                }
            }
        }
    }
}
