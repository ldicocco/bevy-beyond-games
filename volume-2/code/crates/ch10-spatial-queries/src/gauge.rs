//! A gauge: a belt through a measuring gate with three sensors made of
//! rays, and a program that tells the parts apart.
//!
//! A feeder sets parts of three kinds onto a belt, now and then a housing
//! lying on its side, whenever a shape query says the entry spot is free.
//! At the gate, a measuring light curtain across the belt, a laser distance
//! sensor looking down at its middle, and a profile scanner, a fan of beams
//! across the belt, measure every part as it passes. As in Chapter 6, the
//! plant writes what perfect sensors would report, the signal layer adds
//! their imperfections, and the gauge's program reads readings only: the
//! part's height from the highest blocked beam, its length from how long
//! the curtain was blocked, its top from the laser, its width from the
//! profile. Then it names the part.

use std::collections::VecDeque;
use std::fmt;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand::RngExt;
use rand_distr::{Distribution, Exp};
use twin2_physics::flow::FlowLayer;
use twin2_physics::sensing::{
    DistanceSensor, LightCurtain, Scanner, distance_sensor, spot_is_free,
};
use twin2_signals::prelude::*;
use twin2_signals::seeds::stream_rng;

use crate::{BELT_TOP, PartKind, part, straight_belt};

/// Every stream of the gauge is keyed on this run seed (Chapter 2).
pub const RUN_SEED: u64 = 10;

pub const BELT_START: f32 = -1.6;
pub const BELT_END: f32 = 1.4;
pub const BELT_WIDTH: f32 = 0.16;
pub const BELT_SPEED: f32 = 0.25;
/// Where the feeder sets parts down, and where they are taken off.
const ENTRY_X: f32 = -1.48;
const TAKE_OFF_X: f32 = 1.25;
/// The gate: all three sensors measure across this line.
pub const GATE_X: f32 = -0.2;
// ANCHOR: gate
/// A measuring curtain of 18 beams, 10 mm apart, the lowest 5 mm above the
/// belt; its posts stand 13 cm to either side of the belt's middle.
pub const BEAMS: u32 = 18;
pub const PITCH_M: f32 = 0.010;
const FIRST_BEAM_M: f32 = 0.005;
const POST_Z: f32 = 0.13;
/// The laser looks straight down from 40 cm above the belt.
pub const LASER_MOUNT_M: f32 = 0.40;
/// The profile scanner, 35 cm above the belt: 41 beams over 60 degrees
/// across the belt, a whole profile in every step.
pub const PROFILER_MOUNT_M: f32 = 0.35;
const PROFILER_HALF_ANGLE: f32 = 0.52;
const PROFILER_BEAMS: u32 = 41;
/// The part of the profile that is the belt between its guides: the region
/// of interest. The guides are in the profile too.
const PROFILE_ROI_Z: f32 = 0.075;
// ANCHOR_END: gate

/// The feeder's mean time between parts, and the shortest.
const MEAN_RELEASE_S: f64 = 2.0;
const FEEDER_CYCLE_S: f64 = 0.8;

/// On the gate's sensors, which one is which.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateSensor {
    Curtain,
    Laser,
    Profiler,
}

/// What the gauge's signals are.
#[derive(Resource, Clone, Copy, Debug)]
pub struct GaugeSignals {
    /// The highest blocked beam, counted from 1; 0 while the curtain is
    /// clear.
    pub curtain: Entity,
    /// The laser's distance to its target, in millimeters.
    pub distance: Entity,
    /// The width of what the profile shows above the belt, in millimeters.
    pub width: Entity,
}

impl GaugeSignals {
    /// The three signals, in the order of the fields.
    pub fn all(&self) -> [Entity; 3] {
        [self.curtain, self.distance, self.width]
    }
}

/// The truth about a part, for checking the gauge.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truth {
    Upright(PartKind),
    /// A housing lying on its side: 10 cm tall and 8 cm wide.
    OnItsSide,
}

/// What the gauge's program can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    Cover,
    Housing,
    HousingOnItsSide,
    PumpBody,
    Unknown,
}

impl Verdict {
    /// Whether the verdict names what the part really was.
    pub fn agrees_with(self, truth: Truth) -> bool {
        matches!(
            (self, truth),
            (Verdict::Cover, Truth::Upright(PartKind::Cover))
                | (Verdict::Housing, Truth::Upright(PartKind::Housing))
                | (Verdict::PumpBody, Truth::Upright(PartKind::PumpBody))
                | (Verdict::HousingOnItsSide, Truth::OnItsSide)
        )
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Verdict::Cover => "cover",
            Verdict::Housing => "housing",
            Verdict::HousingOnItsSide => "housing on its side",
            Verdict::PumpBody => "pump body",
            Verdict::Unknown => "unknown",
        })
    }
}

impl fmt::Display for Truth {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Truth::Upright(PartKind::Cover) => "cover",
            Truth::Upright(PartKind::Housing) => "housing",
            Truth::Upright(PartKind::PumpBody) => "pump body",
            Truth::Upright(PartKind::Oversized) => "oversized",
            Truth::OnItsSide => "housing on its side",
        })
    }
}

/// One part, as the gauge measured it.
#[derive(Clone, Debug)]
pub struct Measurement {
    pub serial: u32,
    /// The highest blocked beam, counted from 1.
    pub beam: u32,
    pub length_mm: f64,
    pub laser_mm: Option<f64>,
    pub width_mm: Option<f64>,
    pub verdict: Verdict,
    /// What the part really was, from the simulation: for checking only.
    pub truth: Truth,
}

/// The gauge program's state and what it measured.
#[derive(Resource, Default)]
pub struct Gauge {
    /// Since when the curtain is blocked, the highest beam so far, the
    /// laser's shortest distance and the widest profile.
    passing: Option<Passing>,
    pub measured: VecDeque<Measurement>,
    pub count: u32,
    pub right: u32,
}

#[derive(Clone, Copy, Debug)]
struct Passing {
    since_s: f64,
    beam: u32,
    laser_mm: Option<f64>,
    width_mm: Option<f64>,
    truth: Option<Truth>,
}

/// The feeder: what comes next, and when.
#[derive(Resource)]
pub struct Feeder {
    pub on: bool,
    next_s: f64,
    last_s: f64,
    released: u32,
    rng: ChaCha8Rng,
}

/// The gauge's systems. Requires `SensingPlugin`, `SignalsPlugin` and
/// `SimulationSourcePlugin`.
pub struct GaugePlugin;

impl Plugin for GaugePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gauge>()
            .insert_resource(Feeder {
                on: true,
                next_s: 0.5,
                last_s: f64::NEG_INFINITY,
                released: 0,
                rng: stream_rng(RUN_SEED, "feeder", "parts"),
            })
            .add_systems(Startup, spawn_gauge)
            .add_systems(
                FixedUpdate,
                (
                    (follow_physics_clock, measure_gate)
                        .chain()
                        .before(SignalSystems::Acquire),
                    gauge_program.in_set(SignalSystems::Control),
                    (feed, take_off).chain().after(SignalSystems::Publish),
                ),
            );
    }
}

fn spawn_gauge(mut commands: Commands) {
    straight_belt(
        &mut commands,
        "belt",
        (BELT_START, BELT_END),
        0.0,
        BELT_WIDTH,
        BELT_SPEED,
    );
    // ANCHOR: spawn_gate
    // Parts and the belt with its guides: what a laser or a scanner would
    // see. The curtain's beams run between the guides' tops and see parts
    // only.
    let solid = SpatialQueryFilter::from_mask([FlowLayer::Part, FlowLayer::Fixture]);
    commands.spawn((
        Name::new("curtain"),
        GateSensor::Curtain,
        LightCurtain::new(
            Vec3::new(GATE_X, BELT_TOP + FIRST_BEAM_M, -POST_Z),
            Dir3::Z,
            Dir3::Y,
            BEAMS,
            PITCH_M,
            2.0 * POST_Z,
            FlowLayer::sees_parts(),
        ),
    ));
    commands.spawn((
        Name::new("laser"),
        GateSensor::Laser,
        distance_sensor(
            Vec3::new(GATE_X, BELT_TOP + LASER_MOUNT_M, 0.0),
            Dir3::NEG_Y,
            0.6,
            solid.clone(),
        ),
    ));
    commands.spawn((
        Name::new("profiler"),
        GateSensor::Profiler,
        Scanner::new(
            Vec3::new(GATE_X, BELT_TOP + PROFILER_MOUNT_M, 0.0),
            Dir3::NEG_Y,
            Dir3::X,
            (-PROFILER_HALF_ANGLE, PROFILER_HALF_ANGLE),
            PROFILER_BEAMS,
            0.6,
            solid,
        ),
    ));
    // ANCHOR_END: spawn_gate
    let source = commands
        .spawn((Name::new("simulation"), SimulationSource))
        .id();
    let gate = commands.spawn(Name::new("gate")).id();
    let signals = spawn_signals(&mut commands, gate, source);
    commands.insert_resource(signals);
}

// ANCHOR: signals
fn spawn_signals(
    commands: &mut Commands,
    gate: Entity,
    source: Entity,
) -> GaugeSignals {
    let mut spawn = |name: &str, unit: &str, period_s, imperfections, initial| {
        let tag = format!("gauge.{name}");
        let signal = Signal {
            tag: tag.clone(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: unit.to_string(),
            address: String::new(),
            scale: 1.0,
            offset: 0.0,
            period_s,
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        let entity = spawn_signal(commands, &signal, gate, source);
        let sim = simulated(RUN_SEED, &tag, Value::Number(initial), imperfections);
        commands.entity(entity).insert(sim);
        entity
    };
    let ideal = Imperfections::IDEAL;
    // A laser triangulation sensor: 0.1 mm steps, 0.3 mm of noise, a value
    // in every step. The curtain reports its highest beam when it changes;
    // the profiler computes the width itself, to the millimeter.
    let laser = Imperfections {
        noise_sd: 0.3,
        resolution: 0.1,
        ..ideal
    };
    let profiler = Imperfections {
        resolution: 1.0,
        ..ideal
    };
    let step = Some(1.0 / 64.0);
    GaugeSignals {
        curtain: spawn("curtain", "beam", None, ideal, 0.0),
        distance: spawn("distance", "mm", step, laser, 400.0),
        width: spawn("width", "mm", step, profiler, 0.0),
    }
}
// ANCHOR_END: signals

/// Signal time is physics time (Chapter 8).
fn follow_physics_clock(physics: Res<Time<Physics>>, mut clock: ResMut<SignalClock>) {
    clock.now_s = physics.elapsed_secs_f64();
}

// ANCHOR: measure_gate
/// What perfect sensors would report, from the sensors' last reading after
/// the step: the curtain's highest blocked beam, the laser's distance, and
/// the width of the profile above the belt, inside the region of interest.
fn measure_gate(
    signals: Res<GaugeSignals>,
    curtain: Single<&LightCurtain>,
    laser: Single<&DistanceSensor>,
    profiler: Single<&Scanner>,
    mut truths: Query<&mut TrueValue>,
) -> Result {
    let beam = curtain.highest().map_or(0, |beam| beam + 1);
    truths.get_mut(signals.curtain)?.0 = Value::Number(f64::from(beam));
    if let Some(distance) = laser.distance_m {
        truths.get_mut(signals.distance)?.0 =
            Value::Number(f64::from(distance) * 1000.0);
    }
    truths.get_mut(signals.width)?.0 = Value::Number(profile_width(&profiler) * 1000.0);
    Ok(())
}

/// The profile's points that stand more than 5 mm above the belt, between
/// the guides: how far apart the outermost ones are.
fn profile_width(profiler: &Scanner) -> f64 {
    let across = (0..profiler.rays)
        .zip(&profiler.ranges)
        .filter_map(|(beam, range)| {
            range.map(|range| profiler.origin + profiler.direction(beam) * range)
        })
        .filter(|point| point.y > BELT_TOP + 0.005 && point.z.abs() < PROFILE_ROI_Z)
        .map(|point| point.z);
    let outermost = across.fold(None, |outermost: Option<(f32, f32)>, z| {
        Some(outermost.map_or((z, z), |(min, max)| (min.min(z), max.max(z))))
    });
    outermost.map_or(0.0, |(min, max)| f64::from(max - min))
}
// ANCHOR_END: measure_gate

// ANCHOR: gauge_program
/// The gauge's program: from readings only. A part starts when the curtain
/// is blocked and ends when it clears; in between, the highest beam, the
/// laser's shortest distance and the widest profile are kept. The device
/// times of the curtain's two changes give the part's length.
fn gauge_program(
    signals: Res<GaugeSignals>,
    readings: Query<&Reading>,
    mut gauge: ResMut<Gauge>,
    under_gate: Query<(&Position, &Truth)>,
) -> Result {
    let curtain = readings.get(signals.curtain)?;
    let distance = readings.get(signals.distance)?;
    let width = readings.get(signals.width)?;
    let good = |r: &Reading| r.quality.is_good().then(|| r.value.to_f64());
    let beam = good(curtain).unwrap_or(0.0) as u32;
    match (gauge.passing, beam > 0) {
        (None, true) => {
            gauge.passing = Some(Passing {
                since_s: curtain.at_s,
                beam,
                laser_mm: None,
                width_mm: None,
                truth: None,
            })
        }
        (Some(mut passing), true) => {
            passing.beam = passing.beam.max(beam);
            if let Some(d) = good(distance) {
                passing.laser_mm = Some(passing.laser_mm.map_or(d, |m: f64| m.min(d)));
            }
            if let Some(w) = good(width) {
                passing.width_mm = Some(passing.width_mm.map_or(w, |m: f64| m.max(w)));
            }
            // For checking only: the truth about the part at the gate.
            passing.truth = passing.truth.or_else(|| {
                under_gate
                    .iter()
                    .find(|(p, _)| (p.x - GATE_X).abs() < 0.08)
                    .map(|(_, truth)| *truth)
            });
            gauge.passing = Some(passing);
        }
        (Some(passing), false) => {
            gauge.passing = None;
            let length_mm =
                (curtain.at_s - passing.since_s) * f64::from(BELT_SPEED) * 1000.0;
            let laser_mm = passing
                .laser_mm
                .map(|d| f64::from(LASER_MOUNT_M) * 1000.0 - d);
            let verdict = classify(passing.beam, length_mm);
            let truth = passing.truth.unwrap_or(Truth::Upright(PartKind::Housing));
            gauge.count += 1;
            if verdict.agrees_with(truth) {
                gauge.right += 1;
            }
            let serial = gauge.count;
            gauge.measured.push_front(Measurement {
                serial,
                beam: passing.beam,
                length_mm,
                laser_mm,
                width_mm: passing.width_mm,
                verdict,
                truth,
            });
            gauge.measured.truncate(8);
        }
        (None, false) => {}
    }
    Ok(())
}

/// Heights from the curtain: beam `k` (from 1) is `5 + 10 (k - 1)` mm above
/// the belt, so a part of height `h` blocks beams up to the one just below
/// `h`. Lengths separate the two parts of similar height.
fn classify(beam: u32, length_mm: f64) -> Verdict {
    match beam {
        1..=4 if length_mm > 125.0 => Verdict::Cover,
        7..=8 => Verdict::Housing,
        10 if length_mm > 110.0 => Verdict::HousingOnItsSide,
        14 => Verdict::PumpBody,
        _ => Verdict::Unknown,
    }
}
// ANCHOR_END: gauge_program

// ANCHOR: feed
/// Sets the next part down when it is due and a shape query says the
/// entry spot is free: no part placed into another, without waiting for a
/// sensor to catch up (the feeder of Chapter 8 needed a cycle for that).
fn feed(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut feeder: ResMut<Feeder>,
) {
    let now = physics.elapsed_secs_f64();
    if !feeder.on || now < feeder.next_s || now - feeder.last_s < FEEDER_CYCLE_S {
        return;
    }
    let roll: f64 = feeder.rng.random();
    let (kind, truth, rotation) = match roll {
        r if r < 0.25 => (
            PartKind::Cover,
            Truth::Upright(PartKind::Cover),
            Quat::IDENTITY,
        ),
        r if r < 0.50 => (
            PartKind::PumpBody,
            Truth::Upright(PartKind::PumpBody),
            Quat::IDENTITY,
        ),
        r if r < 0.90 => (
            PartKind::Housing,
            Truth::Upright(PartKind::Housing),
            Quat::IDENTITY,
        ),
        _ => (
            PartKind::Housing,
            Truth::OnItsSide,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        ),
    };
    let extent = rotation * kind.size();
    let center = Vec3::new(ENTRY_X, BELT_TOP + extent.y.abs() / 2.0, 0.0);
    // The spot a part of any kind needs, a centimeter longer.
    let spot = Vec3::new(0.15, 0.06, 0.12);
    let free = spot_is_free(
        &spatial,
        spot,
        Vec3::new(ENTRY_X, BELT_TOP + 0.04, 0.0),
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    );
    if !free {
        return;
    }
    feeder.released += 1;
    let name = format!("part {}", feeder.released);
    commands.spawn((part(kind, name, center, rotation), truth));
    feeder.last_s = now;
    let wait = Exp::new(1.0 / MEAN_RELEASE_S)
        .unwrap()
        .sample(&mut feeder.rng);
    feeder.next_s = now + wait;
}
// ANCHOR_END: feed

/// Parts near the belt's end are taken off; parts that fell are cleared.
fn take_off(mut commands: Commands, parts: Query<(Entity, &Position), With<Truth>>) {
    for (entity, position) in &parts {
        if position.x > TAKE_OFF_X || position.y < BELT_TOP - 0.2 {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The highest beam a part of `height_m` blocks, counted from 1.
    fn highest_beam(height_m: f32) -> u32 {
        (1..=BEAMS)
            .filter(|&k| FIRST_BEAM_M + PITCH_M * ((k - 1) as f32) < height_m)
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn every_kind_is_named_from_its_nominal_height_and_length() {
        let upright = |kind: PartKind| {
            let size = kind.size();
            classify(highest_beam(size.y), f64::from(size.x) * 1000.0)
        };
        assert_eq!(upright(PartKind::Cover), Verdict::Cover);
        assert_eq!(upright(PartKind::Housing), Verdict::Housing);
        assert_eq!(upright(PartKind::PumpBody), Verdict::PumpBody);
        assert_eq!(upright(PartKind::Oversized), Verdict::Unknown);
        // On its side, a housing is as tall as it was wide; its length stays.
        let housing = PartKind::Housing.size();
        let on_its_side =
            classify(highest_beam(housing.z), f64::from(housing.x) * 1000.0);
        assert_eq!(on_its_side, Verdict::HousingOnItsSide);
    }

    #[test]
    fn short_parts_of_a_cover_or_a_side_height_are_unknown() {
        assert_eq!(classify(3, 100.0), Verdict::Unknown);
        assert_eq!(classify(10, 100.0), Verdict::Unknown);
        assert_eq!(classify(0, 300.0), Verdict::Unknown);
    }

    #[test]
    fn a_verdict_agrees_only_with_its_own_truth() {
        let truths = [
            Truth::Upright(PartKind::Cover),
            Truth::Upright(PartKind::Housing),
            Truth::Upright(PartKind::PumpBody),
            Truth::Upright(PartKind::Oversized),
            Truth::OnItsSide,
        ];
        for verdict in [
            Verdict::Cover,
            Verdict::Housing,
            Verdict::HousingOnItsSide,
            Verdict::PumpBody,
            Verdict::Unknown,
        ] {
            let agree: Vec<_> =
                truths.iter().filter(|t| verdict.agrees_with(**t)).collect();
            let expected = usize::from(verdict != Verdict::Unknown);
            assert_eq!(agree.len(), expected, "{verdict:?}: {agree:?}");
            // And it is shown with the same words as the truth it names.
            for truth in agree {
                assert_eq!(verdict.to_string(), truth.to_string());
            }
        }
    }

    /// The gate's profiler, mounted as `spawn_gauge` mounts it, with every
    /// beam's range to a box `width` wide and `height` tall in the middle
    /// of the belt, or to the belt beside it.
    fn profile_of(width: f32, height: f32) -> Scanner {
        let mut profiler = Scanner::new(
            Vec3::new(GATE_X, BELT_TOP + PROFILER_MOUNT_M, 0.0),
            Dir3::NEG_Y,
            Dir3::X,
            (-PROFILER_HALF_ANGLE, PROFILER_HALF_ANGLE),
            PROFILER_BEAMS,
            0.6,
            SpatialQueryFilter::default(),
        );
        profiler.ranges = (0..profiler.rays)
            .map(|beam| {
                let direction = profiler.direction(beam);
                let down_to = |y: f32| (profiler.origin.y - y) / -direction.y;
                let on_top = down_to(BELT_TOP + height);
                let z = profiler.origin.z + direction.z * on_top;
                let range = if z.abs() <= width / 2.0 {
                    on_top
                } else {
                    down_to(BELT_TOP)
                };
                Some(range)
            })
            .collect();
        profiler
    }

    #[test]
    fn the_profile_is_as_fine_as_its_beams_are_dense() {
        let mm = |profiler: &Scanner| (profile_width(profiler) * 1000.0).round();
        // The chapter's widths: a cover's top is farther from the profiler
        // than a housing's, and its beams are farther apart there.
        let [cover, housing, pump_body] =
            [PartKind::Cover, PartKind::Housing, PartKind::PumpBody].map(|kind| {
                let size = kind.size();
                mm(&profile_of(size.z, size.y))
            });
        assert_eq!((cover, housing, pump_body), (84.0, 99.0, 89.0));
    }

    #[test]
    fn an_empty_belt_has_no_width() {
        assert_eq!(profile_width(&profile_of(0.0, 0.0)), 0.0);
        let mut nothing = profile_of(0.0, 0.0);
        nothing.ranges.fill(None);
        assert_eq!(profile_width(&nothing), 0.0);
    }
}
