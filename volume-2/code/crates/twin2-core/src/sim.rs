//! The simulation step: the systems that run once per `FixedUpdate` tick.
//!
//! This is a *time-stepped* simulation: every tick advances the model by
//! the fixed timestep `dt` (0.5 s of simulated time by default). Each
//! system does one well-defined job, and the systems are chained in
//! `SimSystems` order, so a tick reads like a recipe:
//! account time -> failures/repairs -> processing -> transport -> transfers
//! -> KPIs. The transport (which parts have crossed their conveyors) is in
//! `transport.rs` since Volume 2, Chapter 8.

use std::time::Duration;

use bevy::app::FixedMain;
use bevy::prelude::*;
use rand::{Rng, RngExt};
use rand_distr::{Distribution, Exp, LogNormal, Uniform, Weibull};

use crate::config::{LineConfig, line_clock};
use crate::control::SimClock;
use crate::decisions::*;
use crate::events::*;
use crate::model::*;
use crate::random::{CycleTimeRng, FailureRng, OrdersRng, QualityRng, RepairRng};

/// On the line entity: hands out serial numbers and counts every part the
/// line released.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct PartSerials {
    pub released: u64,
}

impl PartSerials {
    /// Returns the components of a new part released at `now`.
    pub fn new_part(&mut self, now: f64) -> (Name, Part) {
        self.released += 1;
        let serial = self.released;
        (
            Name::new(format!("Part {serial}")),
            Part {
                serial,
                released_at: now,
                due_at: None,
            },
        )
    }
}

// ANCHOR: sampling
/// Exponentially distributed duration with the given mean (memoryless:
/// the classic model for time between failures).
pub fn sample_exponential(rng: &mut impl Rng, mean: f32) -> f32 {
    Exp::new(1.0 / mean).expect("a positive mean").sample(rng)
}

/// Log-normally distributed duration with the given mean and coefficient
/// of variation: always positive and right-skewed, like real cycle times.
pub fn sample_lognormal(rng: &mut impl Rng, mean: f32, cv: f32) -> f32 {
    if cv <= 0.0 {
        return mean;
    }
    LogNormal::from_mean_cv(mean, cv)
        .expect("a positive mean")
        .sample(rng)
}
// ANCHOR_END: sampling

// ANCHOR: sample_life
/// The operating time until a station's next failure. With a wear shape of
/// 1, Volume 1's exponential failures, drawn exactly as before. Above 1, a
/// Weibull life with the same mean: failures crowd toward an age, so an old
/// station is likelier to fail than a new one (Volume 2, Chapter 4).
pub fn sample_life(rng: &mut impl Rng, params: &StationParams) -> f32 {
    if params.wear_shape == 1.0 {
        return sample_exponential(rng, params.mtbf_s);
    }
    let shape = f64::from(params.wear_shape);
    // The mean of a Weibull life is scale * Gamma(1 + 1 / shape).
    let scale = f64::from(params.mtbf_s) / gamma(1.0 + 1.0 / shape);
    Weibull::new(scale, shape)
        .expect("a positive MTBF and wear shape")
        .sample(rng) as f32
}
// ANCHOR_END: sample_life

// ANCHOR: sample_remaining_life
/// The operating time until the next failure of a station that has already
/// run `age_s` since it was last as good as new: what a branch of a saved
/// scenario draws again (Volume 2, Chapter 3). With a wear shape of 1, the
/// exponential life has no memory, and this is `sample_life` exactly. Above
/// 1, the Weibull life given that it has lasted `age_s`: an old station's
/// remaining life is shorter than a new one's.
pub fn sample_remaining_life(
    rng: &mut impl Rng,
    params: &StationParams,
    age_s: f64,
) -> f32 {
    if params.wear_shape == 1.0 {
        return sample_exponential(rng, params.mtbf_s);
    }
    let shape = f64::from(params.wear_shape);
    let scale = f64::from(params.mtbf_s) / gamma(1.0 + 1.0 / shape);
    // P(T > a + r | T > a) = exp((a / scale)^k - ((a + r) / scale)^k),
    // inverted with an exponential draw of mean 1.
    let e = f64::from(sample_exponential(rng, 1.0));
    let aged = (age_s / scale).powf(shape);
    (scale * (aged + e).powf(1.0 / shape) - age_s) as f32
}
// ANCHOR_END: sample_remaining_life

/// The gamma function, by Lanczos' approximation (g = 7, nine terms), good
/// to about 15 digits for the arguments used here (1 to 2).
fn gamma(x: f64) -> f64 {
    const G: f64 = 7.0;
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        return std::f64::consts::PI
            / ((std::f64::consts::PI * x).sin() * gamma(1.0 - x));
    }
    let x = x - 1.0;
    let mut sum = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        sum += c / (x + i as f64);
    }
    let t = x + G + 0.5;
    (2.0 * std::f64::consts::PI).sqrt() * t.powf(x + 0.5) * (-t).exp() * sum
}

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
            StationStatus::Maintenance => stats.maintenance_s += dt,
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
        &mut FailureRng,
        &mut RepairRng,
    )>,
) {
    let dt = time.delta_secs();
    for (
        entity,
        params,
        mut status,
        mut reliability,
        mut stats,
        mut failure,
        mut repair,
    ) in &mut stations
    {
        match *status {
            StationStatus::Down | StationStatus::Maintenance => {
                reliability.repair_left_s -= dt;
                if reliability.repair_left_s <= 0.0 {
                    // Repaired or serviced: as good as new, with a new life.
                    reliability.until_failure_s = sample_life(&mut failure.0, params);
                    reliability.operating_s = 0.0;
                    if *status == StationStatus::Down {
                        commands.trigger(StationRepaired { entity });
                    }
                    // Failures and services only start while working.
                    *status = StationStatus::Working;
                }
            }
            StationStatus::Working => {
                reliability.until_failure_s -= dt;
                reliability.operating_s += f64::from(dt);
                reliability.since_service_question_s += f64::from(dt);
                if reliability.until_failure_s <= 0.0 {
                    let repair_s = sample_exponential(&mut repair.0, params.mttr_s);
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

// ANCHOR: ask_service
/// The second decision point: once per operating hour, a working station
/// asks whether to stop for preventive maintenance. Only when a service
/// controller is registered; without one, nothing is asked and nothing
/// changes (Volume 1's stations ran until they broke).
pub(crate) fn ask_service(world: &mut World) {
    let Some(controller) = world.resource::<Controllers>().service else {
        return;
    };
    let now_s = line_clock(world).unwrap_or_default();
    let mut stations = world.query::<(
        Entity,
        &Station,
        &Name,
        &StationStatus,
        &StationParams,
        &mut Reliability,
    )>();
    let mut questions = Vec::new();
    for (entity, station, name, status, params, mut reliability) in
        stations.iter_mut(world)
    {
        if *status != StationStatus::Working
            || reliability.since_service_question_s < 3600.0
        {
            continue;
        }
        reliability.since_service_question_s %= 3600.0;
        questions.push((
            station.index,
            Service {
                station: entity,
                station_name: name.to_string(),
                now_s,
                hours_since_service: reliability.operating_s / 3600.0,
                service_min: f64::from(params.service_s) / 60.0,
            },
        ));
    }
    // In line order, whatever the order of the query.
    questions.sort_by_key(|(index, _)| *index);
    for (_, question) in questions {
        let entity = question.station;
        if ask(world, controller, question) != ServiceDecision::Service {
            continue;
        }
        let mut station = world.entity_mut(entity);
        let service_s = station.get::<StationParams>().map_or(0.0, |p| p.service_s);
        if let Some(mut status) = station.get_mut::<StationStatus>() {
            *status = StationStatus::Maintenance;
        }
        if let Some(mut reliability) = station.get_mut::<Reliability>() {
            reliability.repair_left_s = service_s;
        }
        if let Some(mut stats) = station.get_mut::<StationStats>() {
            stats.services += 1;
        }
        world.trigger(StationServiced { entity, service_s });
    }
}
// ANCHOR_END: ask_service

// ANCHOR: advance_work
/// Processing. A finished part is either scrapped by the quality check or
/// held (status `Blocked`) until the transfer step moves it on.
pub(crate) fn advance_work(
    time: Res<Time>,
    clock: Single<&SimClock>,
    mut commands: Commands,
    mut scrapped: MessageWriter<PartScrapped>,
    parts: Query<&Part>,
    mut stations: Query<(
        Entity,
        &StationParams,
        &mut WorkSlot,
        &mut StationStatus,
        &mut StationStats,
        &mut QualityRng,
    )>,
) {
    let (dt, now) = (time.delta_secs(), clock.now_s);
    for (entity, params, mut slot, mut status, mut stats, mut quality) in &mut stations
    {
        if *status != StationStatus::Working {
            continue;
        }
        slot.remaining_s -= dt;
        if slot.remaining_s > 0.0 {
            continue;
        }
        let Some(part) = slot.part else { continue };
        if quality.random::<f32>() < params.scrap_rate {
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

// ANCHOR: transfer_parts
/// Moves parts between stations and conveyors. Stations are visited
/// downstream first (in reverse line order) so that a station that takes a
/// part off a conveyor frees room for its upstream neighbor in the same tick.
/// Which parts are at a conveyor's arrival end, and whether its entry is
/// clear, the conveyor's transport has decided (Volume 2, Chapter 8).
///
/// An exclusive system since Volume 2, Chapter 4: when a free station has
/// parts waiting, it asks the dispatch controller, at that moment and in
/// that order, which part to take.
pub(crate) fn transfer_parts(world: &mut World) -> Result {
    let controller = world.resource::<Controllers>().dispatch;
    let mut lines = world.query::<(&LineStations, &SimClock)>();
    let lines: Vec<(Vec<Entity>, f64)> = lines
        .iter(world)
        .map(|(stations, clock)| (stations.iter().collect(), clock.now_s))
        .collect();
    for (stations, now) in lines {
        for station in stations.into_iter().rev() {
            hand_off(world, station, now)?;
            pick_up(world, station, now, controller)?;
        }
    }
    Ok(())
}

/// 1. Hands off a finished part: onto the next conveyor if it has room, or
///    out of the line at the last station.
fn hand_off(world: &mut World, station: Entity, now: f64) -> Result {
    let entity = world.get_entity(station)?;
    let (Some(StationStatus::Blocked), Some(part)) = (
        entity.get::<StationStatus>(),
        entity.get::<WorkSlot>().and_then(|slot| slot.part),
    ) else {
        return Ok(());
    };
    let handed_off = match entity.get::<Outfeed>().map(Outfeed::conveyor) {
        Some(conveyor) => {
            let mut conveyor = world
                .get_mut::<Conveyor>(conveyor)
                .ok_or("an outfeed is a conveyor")?;
            let room = conveyor.has_room();
            if room {
                conveyor.put_on(part, now);
            }
            room
        }
        // End of the line, but what follows it refuses parts for now: the
        // station keeps its finished part (Volume 2, Chapter 9).
        None if entity.get::<LineExit>().is_some_and(|exit| exit.blocked) => false,
        None => {
            // End of the line: the part is finished.
            let data = world.get::<Part>(part).ok_or("a part")?.clone();
            world.write_message(PartCompleted {
                part,
                serial: data.serial,
                lead_time_s: now - data.released_at,
                late_s: data.due_at.map_or(0.0, |due| (now - due).max(0.0)),
            });
            world.despawn(part);
            true
        }
    };
    if handed_off {
        let mut entity = world.get_entity_mut(station)?;
        entity.get_mut::<WorkSlot>().ok_or("a work slot")?.part = None;
        *entity.get_mut::<StationStatus>().ok_or("a status")? = StationStatus::Starved;
    }
    Ok(())
}

/// 2. A starved station picks up its next part: the head of the line
///    releases a new one, any other station takes one from its infeed.
fn pick_up(
    world: &mut World,
    station: Entity,
    now: f64,
    controller: Option<Controller<Dispatch>>,
) -> Result {
    let entity = world.get_entity(station)?;
    if entity.get::<StationStatus>() != Some(&StationStatus::Starved) {
        return Ok(());
    }
    let next = match entity.get::<Infeed>().map(Infeed::conveyor) {
        // Head of the line: raw material is always available.
        None => Some(release_part(world, station, now)),
        Some(conveyor) => choose_part(world, station, conveyor, now, controller)?,
    };
    let Some(part) = next else {
        return Ok(());
    };
    let mut entity = world.get_entity_mut(station)?;
    let params = entity.get::<StationParams>().ok_or("parameters")?.clone();
    let mut cycle_time = entity.get_mut::<CycleTimeRng>().ok_or("a stream")?;
    let remaining_s =
        sample_lognormal(&mut cycle_time.0, params.mean_cycle_s, params.cycle_cv);
    let mut slot = entity.get_mut::<WorkSlot>().ok_or("a work slot")?;
    slot.part = Some(part);
    slot.remaining_s = remaining_s;
    *entity.get_mut::<StationStatus>().ok_or("a status")? = StationStatus::Working;
    Ok(())
}

/// A new part at the head of the line, with a due date if the line gives
/// its parts due dates.
fn release_part(world: &mut World, station: Entity, now: f64) -> Entity {
    let mut serials = world.query_filtered::<&mut PartSerials, With<ProductionLine>>();
    let (name, mut part) = serials
        .single_mut(world)
        .expect("parts are released on a line")
        .new_part(now);
    let window = world
        .get_resource::<LineConfig>()
        .and_then(|config| config.due_window_min);
    if let Some([early, late]) = window
        && let Some(mut orders) = world.get_mut::<OrdersRng>(station)
    {
        let minutes = Uniform::new_inclusive(early, late)
            .expect("a checked due window")
            .sample(&mut orders.0);
        part.due_at = Some(now + 60.0 * f64::from(minutes));
    }
    world.spawn((name, part)).id()
}

// ANCHOR: choose_part
/// The first decision point. Without a dispatch controller, the part that
/// arrived first, as in Volume 1. With one, the station asks which of the
/// arrived parts to take, or whether to wait.
fn choose_part(
    world: &mut World,
    station: Entity,
    conveyor: Entity,
    now: f64,
    controller: Option<Controller<Dispatch>>,
) -> Result<Option<Entity>> {
    let Some(controller) = controller else {
        let mut belt = world.get_mut::<Conveyor>(conveyor).ok_or("a conveyor")?;
        return Ok(belt.pop_arrived());
    };
    let belt = world.get::<Conveyor>(conveyor).ok_or("a conveyor")?;
    let arrived: Vec<Carried> = belt.arrived().copied().collect();
    if arrived.is_empty() {
        return Ok(None);
    }
    let work_s = world
        .get::<StationParams>(station)
        .map_or(0.0, |params| f64::from(params.mean_cycle_s));
    let waiting = arrived
        .iter()
        .filter_map(|carried| {
            let part = world.get::<Part>(carried.part)?;
            Some(WaitingPart {
                serial: part.serial,
                released_s: part.released_at,
                arrived_s: carried.arrived_at.unwrap_or(now),
                due_s: part.due_at.unwrap_or(f64::INFINITY),
                work_s,
            })
        })
        .collect();
    let station_name = world
        .get::<Name>(station)
        .map_or_else(String::new, ToString::to_string);
    let question = Dispatch {
        station,
        station_name,
        now_s: now,
        waiting,
    };
    let DispatchDecision::Take(serial) = ask(world, controller, question) else {
        return Ok(None);
    };
    let chosen = arrived.iter().map(|carried| carried.part).find(|&part| {
        world
            .get::<Part>(part)
            .is_some_and(|part| part.serial == serial)
    });
    let Some(part) = chosen else {
        // A controller's answer that names no waiting part takes nothing.
        warn!("dispatch: part {serial} is not waiting; the station waits");
        return Ok(None);
    };
    world
        .get_mut::<Conveyor>(conveyor)
        .ok_or("a conveyor")?
        .take(part);
    Ok(Some(part))
}
// ANCHOR_END: choose_part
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
    use crate::random::stream_rng;

    #[test]
    fn lognormal_has_requested_mean_and_cv() {
        let mut rng = stream_rng(1, "test", "cycle_time");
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
    fn remaining_life_is_memoryless_without_wear_and_shorter_with_it() {
        let mut params = StationParams {
            mean_cycle_s: 40.0,
            cycle_cv: 0.2,
            ideal_cycle_s: 36.0,
            mtbf_s: 3600.0,
            mttr_s: 600.0,
            scrap_rate: 0.0,
            wear_shape: 1.0,
            service_s: 1800.0,
        };
        // Without wear, the draw is the exponential life, whatever the age.
        let (mut a, mut b) = (
            stream_rng(3, "test", "failure"),
            stream_rng(3, "test", "failure"),
        );
        for _ in 0..100 {
            assert_eq!(
                sample_remaining_life(&mut a, &params, 5000.0),
                sample_exponential(&mut b, params.mtbf_s)
            );
        }
        // With wear, a new station's mean life is the MTBF, an old one's less.
        params.wear_shape = 3.0;
        let mean = |age_s: f64| {
            let mut rng = stream_rng(4, "test", "failure");
            let n = 100_000;
            (0..n)
                .map(|_| f64::from(sample_remaining_life(&mut rng, &params, age_s)))
                .sum::<f64>()
                / f64::from(n)
        };
        let (new, old) = (mean(0.0), mean(3600.0));
        assert!((new - 3600.0).abs() < 36.0, "new: {new}");
        assert!(old < 0.5 * new, "old: {old}, new: {new}");
    }

    #[test]
    fn exponential_has_requested_mean() {
        let mut rng = stream_rng(2, "test", "failure");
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
            entry_blocked: false,
        };
        conveyor.put_on(a, 0.0);
        conveyor.put_on(b, 4.0);
        assert!(!conveyor.has_room());
        conveyor.arrive_after_transit(9.5);
        assert_eq!(conveyor.pop_arrived(), None);
        conveyor.arrive_after_transit(10.0);
        assert_eq!(conveyor.load[0].arrived_at, Some(10.0));
        assert_eq!(conveyor.pop_arrived(), Some(a));
        assert_eq!(conveyor.pop_arrived(), None);
        conveyor.arrive_after_transit(14.5);
        assert_eq!(conveyor.load[0].arrived_at, Some(14.0));
        assert_eq!(conveyor.pop_arrived(), Some(b));
    }

    #[test]
    fn a_blocked_entry_has_no_room() {
        let mut conveyor = Conveyor {
            capacity: 4,
            transit_s: 10.0,
            load: Default::default(),
            entry_blocked: true,
        };
        assert!(!conveyor.has_room());
        conveyor.entry_blocked = false;
        assert!(conveyor.has_room());
    }

    #[test]
    fn gamma_matches_known_values() {
        // Gamma(1) = Gamma(2) = 1, Gamma(1.5) = sqrt(pi) / 2, and below 0.5
        // the reflection formula: Gamma(0.5) = sqrt(pi).
        let sqrt_pi = std::f64::consts::PI.sqrt();
        for (x, expected) in [
            (1.0, 1.0),
            (2.0, 1.0),
            (1.5, sqrt_pi / 2.0),
            (0.25, 3.625_609_908_221_908),
        ] {
            assert!(
                (gamma(x) - expected).abs() < 1e-12,
                "gamma({x}) = {}",
                gamma(x)
            );
        }
        assert!((gamma(0.5) - sqrt_pi).abs() < 1e-12);
    }

    #[test]
    fn no_variation_gives_the_mean_and_draws_nothing() {
        let (mut a, b) = (
            stream_rng(5, "test", "cycle_time"),
            stream_rng(5, "test", "cycle_time"),
        );
        assert_eq!(sample_lognormal(&mut a, 40.0, 0.0), 40.0);
        assert_eq!(a, b, "the stream did not move");
    }

    #[test]
    fn a_station_takes_any_part_that_has_arrived() {
        let mut world = World::new();
        let [a, b, c] = [(); 3].map(|_| world.spawn_empty().id());
        let mut conveyor = Conveyor {
            capacity: 3,
            transit_s: 10.0,
            load: Default::default(),
            entry_blocked: false,
        };
        conveyor.put_on(a, 0.0);
        conveyor.put_on(b, 1.0);
        conveyor.put_on(c, 2.0);
        conveyor.arrive_after_transit(11.0);
        assert!(conveyor.take(b), "the second part, ahead of the first");
        assert!(!conveyor.take(b), "only once");
        let left: Vec<Entity> =
            conveyor.load.iter().map(|carried| carried.part).collect();
        assert_eq!(left, [a, c]);
        assert_eq!(conveyor.pop_arrived(), Some(a));
        assert_eq!(conveyor.pop_arrived(), None, "c is still on its way");
    }

    #[test]
    fn serial_numbers_count_up_from_one() {
        let mut serials = PartSerials::default();
        let (name, part) = serials.new_part(12.5);
        assert_eq!(
            (name.as_str(), part.serial, part.released_at),
            ("Part 1", 1, 12.5)
        );
        assert_eq!(part.due_at, None);
        assert_eq!(serials.new_part(13.0).1.serial, 2);
        assert_eq!(serials.released, 2);
    }
}
