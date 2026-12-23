//! A small production cell: a press, a curing oven and a packer, joined by
//! two belts. Blanks are always available to the press; the packer ships
//! what it finishes.
//!
//! The model is discrete and runs in `FixedUpdate` on the virtual clock, so
//! pausing or speeding up `Time<Virtual>` pauses or speeds up the cell.
//! Every type a remote client may read is reflected under the stable type
//! path `cell::...` (Volume 1, Chapter 17).

use std::collections::VecDeque;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

// ANCHOR: model
/// A machine of the cell, with the belts it takes parts from and puts them
/// on. `None` means the outside world: blanks in, shipped parts out.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "cell"]
pub struct Station {
    pub name: String,
    /// Position in the cell, from the press (0) to the packer.
    pub index: usize,
    /// Nominal seconds per part; each cycle varies by up to 10 %.
    pub cycle_s: f32,
    pub input: Option<Entity>,
    pub output: Option<Entity>,
}

#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[type_path = "cell"]
pub enum Activity {
    /// Waiting for a part from upstream.
    #[default]
    Starved,
    Working,
    /// Done with a part, but the belt downstream is full.
    Blocked,
}

/// What a station is doing. A failed station keeps its activity and
/// resumes it when `down_until_s` has passed.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
#[type_path = "cell"]
pub struct StationStatus {
    pub activity: Activity,
    pub progress_s: f32,
    /// The length of the current cycle, drawn when it started.
    pub this_cycle_s: f32,
    /// Simulated time until which the station is out of service.
    pub down_until_s: Option<f64>,
    pub parts_done: u32,
    /// Simulated seconds spent working, for the utilization.
    pub busy_s: f64,
}

/// A belt: parts enter at one end and can be taken off the other end
/// `transit_s` seconds later, in order.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[type_path = "cell"]
pub struct Belt {
    pub name: String,
    pub capacity: usize,
    pub transit_s: f32,
    /// The simulated time at which each part on the belt entered it, oldest
    /// first.
    pub parts: VecDeque<f64>,
}
// ANCHOR_END: model

/// Simulated time since the cell started, advanced by the fixed step.
#[derive(Resource, Reflect, Debug, Default, Clone, Copy)]
#[reflect(Resource)]
#[type_path = "cell"]
pub struct CellClock {
    pub now_s: f64,
}

/// Key figures, updated after every step.
#[derive(Resource, Reflect, Debug, Default, Clone)]
#[reflect(Resource)]
#[type_path = "cell"]
pub struct Kpis {
    pub parts_out: u32,
    pub per_hour: f32,
    /// Parts in the cell: on the belts and in the machines.
    pub wip: u32,
}

/// The random stream of the cell, and the seed it started from.
#[derive(Resource)]
pub struct CellRng {
    pub seed: u64,
    rng: ChaCha8Rng,
}

impl CellRng {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            rng: ChaCha8Rng::seed_from_u64(seed),
        }
    }

    /// Restarts the random stream from `seed`; the cell keeps its state.
    pub fn reseed(&mut self, seed: u64) {
        *self = Self::new(seed);
    }
}

impl StationStatus {
    /// Whether the station is out of service at `now_s`.
    pub fn is_down(&self, now_s: f64) -> bool {
        self.down_until_s.is_some_and(|until| now_s < until)
    }

    /// What the station shows to the outside world at `now_s`.
    pub fn label(&self, now_s: f64) -> &'static str {
        if self.is_down(now_s) {
            return "Down";
        }
        match self.activity {
            Activity::Starved => "Starved",
            Activity::Working => "Working",
            Activity::Blocked => "Blocked",
        }
    }
}

/// The systems of the model, in `FixedUpdate`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CellSystems;

/// The default seed of the random stream.
pub const DEFAULT_SEED: u64 = 7;

pub struct CellPlugin;

impl Plugin for CellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CellClock>()
            .init_resource::<Kpis>()
            .insert_resource(CellRng::new(DEFAULT_SEED))
            .add_systems(Startup, spawn_cell)
            .add_systems(
                FixedUpdate,
                (advance_clock, step_stations, update_kpis)
                    .chain()
                    .in_set(CellSystems),
            );
    }
}

/// The cell: three stations, two belts.
pub fn spawn_cell(mut commands: Commands) {
    let belt = |name: &str| Belt {
        name: name.into(),
        capacity: 4,
        transit_s: 5.0,
        parts: VecDeque::new(),
    };
    let belt_1 = commands.spawn((Name::new("belt 1"), belt("belt 1"))).id();
    let belt_2 = commands.spawn((Name::new("belt 2"), belt("belt 2"))).id();
    let stations = [
        ("press", 4.0, None, Some(belt_1)),
        ("oven", 6.0, Some(belt_1), Some(belt_2)),
        ("packer", 3.0, Some(belt_2), None),
    ];
    for (index, (name, cycle_s, input, output)) in stations.into_iter().enumerate() {
        commands.spawn((
            Name::new(name),
            Station {
                name: name.into(),
                index,
                cycle_s,
                input,
                output,
            },
            StationStatus::default(),
        ));
    }
}

fn advance_clock(time: Res<Time>, mut clock: ResMut<CellClock>) {
    clock.now_s += time.delta_secs_f64();
}

// ANCHOR: step_stations
/// One fixed step of every station, from the packer upstream, so that a
/// part taken off a belt frees its place for the station before it.
fn step_stations(
    time: Res<Time>,
    clock: Res<CellClock>,
    mut rng: ResMut<CellRng>,
    mut stations: Query<(&Station, &mut StationStatus)>,
    mut belts: Query<&mut Belt>,
) {
    let dt = time.delta_secs();
    let now = clock.now_s;
    let mut order: Vec<_> = stations.iter_mut().collect();
    order.sort_by_key(|(station, _)| std::cmp::Reverse(station.index));
    for (station, mut status) in order {
        if status.is_down(now) {
            continue;
        }
        status.down_until_s = None;
        if status.activity == Activity::Working {
            status.progress_s += dt;
            status.busy_s += f64::from(dt);
            if status.progress_s >= status.this_cycle_s {
                status.activity = Activity::Blocked;
            }
        }
        if status.activity == Activity::Blocked {
            let placed = match station.output.and_then(|e| belts.get_mut(e).ok()) {
                None => true,
                Some(mut belt) if belt.parts.len() < belt.capacity => {
                    belt.parts.push_back(now);
                    true
                }
                Some(_) => false,
            };
            if placed {
                status.parts_done += 1;
                status.activity = Activity::Starved;
            }
        }
        if status.activity == Activity::Starved {
            let took = match station.input.and_then(|e| belts.get_mut(e).ok()) {
                None => true,
                Some(mut belt) => {
                    let ready = belt.parts.front().is_some_and(|&entered| {
                        now - entered >= f64::from(belt.transit_s)
                    });
                    if ready {
                        belt.parts.pop_front();
                    }
                    ready
                }
            };
            if took {
                status.activity = Activity::Working;
                status.progress_s = 0.0;
                status.this_cycle_s = station.cycle_s * rng.rng.random_range(0.9..1.1);
            }
        }
    }
}
// ANCHOR_END: step_stations

fn update_kpis(
    clock: Res<CellClock>,
    stations: Query<(&Station, &StationStatus)>,
    belts: Query<&Belt>,
    mut kpis: ResMut<Kpis>,
) {
    // What the last station, which ships, has finished.
    let parts_out = stations
        .iter()
        .find(|(station, _)| station.output.is_none())
        .map_or(0, |(_, status)| status.parts_done);
    let in_machines = stations
        .iter()
        .filter(|(_, status)| status.activity != Activity::Starved)
        .count();
    let on_belts: usize = belts.iter().map(|belt| belt.parts.len()).sum();
    kpis.parts_out = parts_out;
    kpis.wip = u32::try_from(in_machines + on_belts).unwrap_or(u32::MAX);
    kpis.per_hour = if clock.now_s > 0.0 {
        (f64::from(parts_out) * 3600.0 / clock.now_s) as f32
    } else {
        0.0
    };
}
