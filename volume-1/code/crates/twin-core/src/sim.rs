//! The simulation step: the systems that run once per `FixedUpdate` tick.
//!
//! This is a *time-stepped* simulation: every tick advances the model by
//! the fixed timestep `dt` (0.5 s of simulated time by default). Each
//! system does one well-defined job, and the systems are chained in
//! `SimSystems` order, so a tick reads like a recipe:
//! account time -> failures/repairs -> processing -> transfers -> KPIs.

use std::f32::consts::TAU;
use std::time::Duration;

use bevy::app::FixedMain;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::{Rng, RngExt};

use crate::events::*;
use crate::model::*;

/// Hands out serial numbers and counts every part ever released.
#[derive(Resource, Reflect, Debug, Default, Clone)]
#[reflect(Resource)]
pub struct PartSerials {
    pub released: u64,
}

impl PartSerials {
    /// Returns the components of a new part released at `now`.
    #[must_use = "the part is counted as released; spawn the returned components"]
    pub fn new_part(&mut self, now: f64) -> (Name, Part) {
        self.released += 1;
        let serial = self.released;
        (
            Name::new(format!("Part {serial}")),
            Part {
                serial,
                released_at: now,
            },
        )
    }
}

// ANCHOR: sampling
/// Exponentially distributed duration with the given mean (memoryless:
/// the classic model for time between failures).
pub fn sample_exponential(rng: &mut impl Rng, mean: f32) -> f32 {
    -mean * (1.0 - rng.random::<f32>()).ln()
}

/// Log-normally distributed duration with the given mean and coefficient
/// of variation: always positive and right-skewed, like real cycle times.
pub fn sample_lognormal(rng: &mut impl Rng, mean: f32, cv: f32) -> f32 {
    if cv <= 0.0 {
        return mean;
    }
    let sigma2 = (1.0 + cv * cv).ln();
    let mu = mean.ln() - 0.5 * sigma2;
    // Box-Muller transform: two uniforms -> one standard normal value.
    let u1 = rng.random::<f32>().max(f32::MIN_POSITIVE);
    let u2 = rng.random::<f32>();
    let z = (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos();
    (mu + sigma2.sqrt() * z).exp()
}
// ANCHOR_END: sampling

/// Accumulates the time each station spends in its current status. Runs
/// first: the status at the start of a tick is the status during the tick.
pub(crate) fn account_time(
    time: Res<Time>,
    mut stations: Query<(&StationStatus, &mut StationStats)>,
) {
    let dt = time.delta_secs_f64();
    for (status, mut stats) in &mut stations {
        match status {
            StationStatus::Starved => stats.starved_s += dt,
            StationStatus::Working => stats.working_s += dt,
            StationStatus::Blocked => stats.blocked_s += dt,
            StationStatus::Down => stats.down_s += dt,
        }
    }
}

// ANCHOR: fail_and_repair
/// Breakdowns and repairs. Failures are announced with entity events, so
/// any number of observers (alarm log, visualization, ...) can react.
pub(crate) fn fail_and_repair(
    time: Res<Time>,
    mut commands: Commands,
    mut stations: Query<(
        Entity,
        &StationParams,
        &mut StationStatus,
        &mut Reliability,
        &mut StationStats,
        &mut StationRng,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, params, mut status, mut reliability, mut stats, mut rng) in
        &mut stations
    {
        match *status {
            StationStatus::Down => {
                reliability.repair_left_s -= dt;
                if reliability.repair_left_s <= 0.0 {
                    reliability.until_failure_s =
                        sample_exponential(&mut rng.0, params.mtbf_s);
                    // Failures only happen while working, so resume work.
                    *status = StationStatus::Working;
                    commands.trigger(StationRepaired { entity });
                }
            }
            StationStatus::Working => {
                reliability.until_failure_s -= dt;
                if reliability.until_failure_s <= 0.0 {
                    let repair_s = sample_exponential(&mut rng.0, params.mttr_s);
                    reliability.repair_left_s = repair_s;
                    *status = StationStatus::Down;
                    stats.failures += 1;
                    commands.trigger(StationFailed { entity, repair_s });
                }
            }
            StationStatus::Starved | StationStatus::Blocked => {}
        }
    }
}
// ANCHOR_END: fail_and_repair

// ANCHOR: advance_work
/// Processing. A finished part is either scrapped by the quality check or
/// held (status `Blocked`) until the transfer step moves it on.
pub(crate) fn advance_work(
    time: Res<Time>,
    mut commands: Commands,
    mut scrapped: MessageWriter<PartScrapped>,
    parts: Query<&Part>,
    mut stations: Query<(
        Entity,
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationStats,
        &mut StationRng,
    )>,
) {
    let (dt, now) = (time.delta_secs(), time.elapsed_secs_f64());
    for (entity, params, mut slot, mut status, mut stats, mut rng) in &mut stations {
        if *status != StationStatus::Working {
            continue;
        }
        slot.remaining_s -= dt;
        if slot.remaining_s > 0.0 {
            continue;
        }
        let Some(part) = slot.part else { continue };
        if rng.0.random::<f32>() < params.scrap_rate {
            let released_at = parts.get(part).map_or(now, |p| p.released_at);
            scrapped.write(PartScrapped {
                part,
                station: entity,
                time_in_line_s: now - released_at,
            });
            commands.entity(part).despawn();
            slot.part = None;
            stats.scrapped += 1;
            *status = StationStatus::Starved;
        } else {
            stats.good += 1;
            *status = StationStatus::Blocked;
        }
    }
}
// ANCHOR_END: advance_work

/// The part bookkeeping of `transfer_parts`: each part's record, the serial
/// counter for new parts and the messages for finished ones.
#[derive(SystemParam)]
pub(crate) struct PartRecords<'w, 's> {
    parts: Query<'w, 's, &'static Part>,
    serials: ResMut<'w, PartSerials>,
    completed: MessageWriter<'w, PartCompleted>,
}

// ANCHOR: transfer_parts
/// Moves parts between stations and conveyors. Stations are visited
/// downstream first (in reverse line order) so that a station that takes a
/// part off a conveyor frees room for its upstream neighbor in the same tick.
pub(crate) fn transfer_parts(
    time: Res<Time>,
    mut commands: Commands,
    lines: Query<&LineStations>,
    mut stations: Query<(
        Option<&Infeed>,
        Option<&Outfeed>,
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationRng,
    )>,
    mut conveyors: Query<&mut Conveyor>,
    records: PartRecords,
) -> Result {
    let PartRecords {
        parts,
        mut serials,
        mut completed,
    } = records;
    let now = time.elapsed_secs_f64();
    for line_stations in &lines {
        for station in line_stations.iter().rev() {
            let (infeed, outfeed, params, mut slot, mut status, mut rng) =
                stations.get_mut(station)?;

            // 1. Hand off a finished part.
            if *status == StationStatus::Blocked
                && let Some(part) = slot.part
            {
                if let Some(outfeed) = outfeed {
                    let mut conveyor = conveyors.get_mut(outfeed.conveyor())?;
                    if conveyor.has_room() {
                        conveyor.load.push_back(Carried {
                            part,
                            entered_at: now,
                        });
                        slot.part = None;
                    }
                } else {
                    // End of the line: the part is finished.
                    let part_data = parts.get(part)?;
                    completed.write(PartCompleted {
                        part,
                        serial: part_data.serial,
                        lead_time_s: now - part_data.released_at,
                    });
                    commands.entity(part).despawn();
                    slot.part = None;
                }
                if slot.part.is_none() {
                    *status = StationStatus::Starved;
                }
            }

            // 2. Pick up the next part.
            if *status == StationStatus::Starved {
                let next = match infeed {
                    // Head of the line: raw material is always available.
                    None => Some(commands.spawn(serials.new_part(now)).id()),
                    Some(infeed) => {
                        conveyors.get_mut(infeed.conveyor())?.pop_arrived(now)
                    }
                };
                if let Some(part) = next {
                    slot.part = Some(part);
                    slot.remaining_s = sample_lognormal(
                        &mut rng.0,
                        params.mean_cycle_s,
                        params.cycle_cv,
                    );
                    *status = StationStatus::Working;
                }
            }
        }
    }
    Ok(())
}
// ANCHOR_END: transfer_parts

// ANCHOR: fast_forward
/// Runs the fixed-step simulation for `duration` of simulated time *right
/// now*, independent of the frame clock. This is what `run_fixed_main_schedule`
/// does every frame, minus the accumulator: advance `Time<Fixed>`, expose it
/// as the generic `Time`, run `FixedMain`. Used for warm-up periods.
pub fn fast_forward(world: &mut World, duration: Duration) {
    let step = world.resource::<Time<Fixed>>().timestep();
    let steps = (duration.as_secs_f64() / step.as_secs_f64()).round() as u64;
    for _ in 0..steps {
        world.resource_mut::<Time<Fixed>>().advance_by(step);
        let fixed = world.resource::<Time<Fixed>>().as_generic();
        *world.resource_mut::<Time>() = fixed;
        world.run_schedule(FixedMain);
    }
    // Outside of `FixedMain`, the generic clock is the virtual clock again.
    let virtual_time = world.resource::<Time<Virtual>>().as_generic();
    *world.resource_mut::<Time>() = virtual_time;
}
// ANCHOR_END: fast_forward

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use chacha20::ChaCha8Rng;
    use rand::SeedableRng;

    #[test]
    fn lognormal_has_requested_mean_and_cv() {
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        let samples: Vec<f64> = (0..200_000)
            .map(|_| f64::from(sample_lognormal(&mut rng, 40.0, 0.25)))
            .collect();
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        let var = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>()
            / samples.len() as f64;
        assert!((mean - 40.0).abs() < 0.2, "mean was {mean}");
        assert!((var.sqrt() / mean - 0.25).abs() < 0.01);
        assert!(samples.iter().all(|&x| x > 0.0));
    }

    #[test]
    fn exponential_has_requested_mean() {
        let mut rng = ChaCha8Rng::seed_from_u64(2);
        let n = 200_000;
        let mean = (0..n)
            .map(|_| f64::from(sample_exponential(&mut rng, 600.0)))
            .sum::<f64>()
            / f64::from(n);
        assert!((mean - 600.0).abs() < 6.0, "mean was {mean}");
    }

    #[test]
    fn conveyor_releases_parts_in_order_after_transit() {
        let mut world = World::new();
        let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
        let mut conveyor = Conveyor {
            capacity: 2,
            transit_s: 10.0,
            load: Default::default(),
        };
        conveyor.load.push_back(Carried {
            part: a,
            entered_at: 0.0,
        });
        conveyor.load.push_back(Carried {
            part: b,
            entered_at: 4.0,
        });
        assert!(!conveyor.has_room());
        assert_eq!(conveyor.pop_arrived(9.5), None);
        assert_eq!(conveyor.pop_arrived(10.0), Some(a));
        assert_eq!(conveyor.pop_arrived(10.0), None);
        assert_eq!(conveyor.pop_arrived(14.0), Some(b));
    }

    #[test]
    fn a_working_station_breaks_down_and_resumes_after_the_repair() {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_millis(500));
        world.insert_resource(time);
        let station = world
            .spawn((
                StationParams {
                    mean_cycle_s: 40.0,
                    cycle_cv: 0.0,
                    ideal_cycle_s: 36.0,
                    mtbf_s: 3600.0,
                    mttr_s: 60.0,
                    scrap_rate: 0.0,
                },
                StationStatus::Working,
                Reliability {
                    until_failure_s: 0.3,
                    repair_left_s: 0.0,
                },
                StationStats::default(),
                StationRng(ChaCha8Rng::seed_from_u64(3)),
            ))
            .id();
        let status = |world: &World| *world.get::<StationStatus>(station).unwrap();

        // The failure clock runs out during the first 0.5 s step.
        world.run_system_once(fail_and_repair).unwrap();
        assert_eq!(status(&world), StationStatus::Down);
        assert_eq!(world.get::<StationStats>(station).unwrap().failures, 1);
        let repair_s = world.get::<Reliability>(station).unwrap().repair_left_s;
        assert!(repair_s > 0.0);

        // It stays down for exactly as many steps as the sampled repair needs.
        let mut steps = 0;
        while status(&world) == StationStatus::Down {
            world.run_system_once(fail_and_repair).unwrap();
            steps += 1;
        }
        assert_eq!(steps, (repair_s / 0.5).ceil() as u32);
        assert_eq!(status(&world), StationStatus::Working);
        assert!(world.get::<Reliability>(station).unwrap().until_failure_s > 0.0);
    }

    #[test]
    fn serials_count_every_released_part() {
        let mut serials = PartSerials::default();
        let (_, first) = serials.new_part(0.0);
        let (name, second) = serials.new_part(12.5);
        assert_eq!((first.serial, second.serial), (1, 2));
        assert_eq!(second.released_at, 12.5);
        assert_eq!(name.as_str(), "Part 2");
        assert_eq!(serials.released, 2);
    }
}
