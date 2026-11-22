//! The line's simulation: on the authority only.
//!
//! A deliberately small discrete model in `FixedUpdate`: the first station
//! makes parts, every station works for its cycle time with some scatter,
//! conveyors carry parts for a transit time, and a station faults now and
//! then and raises an alarm that only an operator's reset clears. Clients
//! never add this plugin: their copy of the line changes only through
//! replication.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

use crate::model::*;

/// The chance that a station faults at the end of a cycle.
const FAULT_CHANCE: f64 = 0.03;

#[derive(Resource)]
struct LineRng(ChaCha8Rng);

#[derive(Resource, Default)]
struct NextSerial(u32);

// ANCHOR: plugin
pub struct LineSimPlugin {
    pub seed: u64,
}

impl Plugin for LineSimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LineRng(ChaCha8Rng::seed_from_u64(self.seed)))
            .init_resource::<NextSerial>()
            .add_systems(FixedUpdate, (advance_clock, run_stations).chain())
            .add_systems(PreUpdate, follow_sim_speed);
    }
}

/// The line's speed is model state on the line entity; virtual time
/// follows it, so the fixed step runs that much more often.
fn follow_sim_speed(
    line: Single<&SimSpeed, Changed<SimSpeed>>,
    mut time: ResMut<Time<Virtual>>,
) {
    time.set_relative_speed(line.0);
}
// ANCHOR_END: plugin

fn advance_clock(time: Res<Time>, line: Single<(&RunState, &mut SimClock)>) {
    let (run, mut clock) = line.into_inner();
    if *run == RunState::Running {
        clock.seconds += time.delta_secs_f64();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_stations(
    mut commands: Commands,
    mut rng: ResMut<LineRng>,
    mut serial: ResMut<NextSerial>,
    line: Single<(&RunState, &SimClock, &Stations, &mut LineKpis)>,
    mut stations: Query<(
        Entity,
        &Station,
        &mut StationStatus,
        &mut WorkSlot,
        &mut StationStats,
    )>,
    mut conveyors: Query<(&Conveyor, &mut Load)>,
) {
    let (run, clock, line_stations, mut kpis) = line.into_inner();
    if *run == RunState::Paused {
        return;
    }
    let now = clock.seconds;
    // From the last station back, so that a part moves at most one step
    // per tick and downstream space frees up first.
    for &entity in line_stations.entities().iter().rev() {
        let Ok((entity, station, mut status, mut slot, mut stats)) =
            stations.get_mut(entity)
        else {
            continue;
        };
        if let StationStatus::Working { until_s } = *status
            && now >= until_s
        {
            stats.completed += 1;
            if rng.0.random_bool(FAULT_CHANCE) {
                *status = StationStatus::Faulted;
                commands.spawn(Alarm {
                    station: entity,
                    text: format!("{} faulted", station.name),
                    raised_s: now,
                });
                continue;
            }
            *status = StationStatus::Blocked;
        }
        if *status == StationStatus::Blocked {
            let part = slot.part.expect("a blocked station holds a part");
            let outgoing = conveyors
                .iter_mut()
                .find(|(conveyor, _)| conveyor.from == entity);
            match outgoing {
                // The last station: the part leaves the line.
                None => {
                    commands.entity(part).despawn();
                    kpis.produced += 1;
                    slot.part = None;
                    *status = StationStatus::Starved;
                }
                Some((conveyor, mut load)) => {
                    if load.parts.len() < usize::from(conveyor.capacity) {
                        load.parts.push_back(Carried {
                            part,
                            entered_s: now,
                        });
                        slot.part = None;
                        *status = StationStatus::Starved;
                    }
                }
            }
        }
        if *status == StationStatus::Starved {
            let incoming = conveyors
                .iter_mut()
                .find(|(conveyor, _)| conveyor.to == entity);
            let part = match incoming {
                // The first station makes a new part.
                None => {
                    serial.0 += 1;
                    Some(commands.spawn(Part { serial: serial.0 }).id())
                }
                Some((conveyor, mut load)) => {
                    let arrived = load
                        .parts
                        .front()
                        .is_some_and(|front| progress(front, conveyor, now) >= 1.0);
                    if arrived {
                        load.parts.pop_front().map(|carried| carried.part)
                    } else {
                        None
                    }
                }
            };
            if let Some(part) = part {
                let scatter = rng.0.random_range(0.9..1.2);
                slot.part = Some(part);
                *status = StationStatus::Working {
                    until_s: now + (station.cycle_s * scatter) as f64,
                };
            }
        }
    }
}
