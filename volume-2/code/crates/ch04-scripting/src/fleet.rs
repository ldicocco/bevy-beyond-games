//! A fleet of identical machines whose failure rate grows with operating
//! hours, for maintenance rules.
//!
//! A machine's life, the operating hours until it breaks, is drawn from a
//! Weibull distribution with a shape above 1: the older the machine, the
//! likelier a failure in the next hour. A repair and a preventive service
//! both renew the machine, which then starts a new life. A vibration sensor
//! reads higher as the machine approaches the end of its life, with noise.
//! Once per operating hour the machine asks whether it should stop for
//! service.

use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use ch02_randomness::line::{FailureRng, RepairRng};
use ch02_randomness::seeds::stream_rng;
use rand::RngExt;
use rand_distr::{Distribution, LogNormal, Normal, Weibull};

use crate::batch::{batch_app, now_s, run_until};
use crate::control::{Controller, Service, ServiceDecision, ask, run_to_failure};
use crate::host::{Rule, RuleLog, register_rule, wait_for_rules};

// ANCHOR: params
/// Weibull life: shape 3 (wear-out) and scale 200 operating hours, a mean
/// life of 179 hours.
const LIFE_SHAPE: f64 = 3.0;
const LIFE_SCALE_H: f64 = 200.0;
/// A repair after a failure: 8 hours on average, including the wait for
/// spare parts. A planned service: 90 minutes.
const REPAIR_H: (f64, f64) = (8.0, 0.5);
const SERVICE_H: f64 = 1.5;
/// Vibration: 2 mm/s when new, rising steeply towards 6 mm/s at the end of
/// the life, read with a noise of 0.3 mm/s.
const VIBRATION_MM_S: (f64, f64, f64) = (2.0, 4.0, 0.3);
/// Only four failures in five announce themselves in the vibration (a worn
/// bearing does, a failed drive electronics does not).
const SHOWS_WEAR: f64 = 0.8;
// ANCHOR_END: params

/// What a machine is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activity {
    Running,
    Repair { left_s: f64 },
    Service { left_s: f64 },
}

/// A machine of the fleet, with its counters.
#[derive(Component, Debug)]
pub struct Machine {
    pub activity: Activity,
    /// Operating hours since the last renewal.
    pub age_h: f64,
    /// The age at which this life ends in a failure.
    pub life_h: f64,
    /// Whether this life's failure shows in the vibration.
    pub shows_wear: bool,
    pub since_check_s: f64,
    pub up_s: f64,
    pub repair_s: f64,
    pub service_s: f64,
    pub failures: u32,
    pub services: u32,
}

/// The vibration sensor's noise: a stream of its own (Chapter 2).
#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct NoiseRng(pub ChaCha8Rng);

/// The controller that answers the machines' service questions.
#[derive(Resource)]
pub struct FleetController(pub Controller<Service>);

/// How many service questions the machines asked.
#[derive(Resource, Debug, Default)]
pub struct ServiceQuestions(pub u64);

pub struct FleetPlugin;

impl Plugin for FleetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ServiceQuestions>()
            .add_systems(FixedUpdate, (operate, check).chain());
    }
}

/// A new life: its length, and whether its end shows in the vibration.
fn new_life(rng: &mut ChaCha8Rng) -> (f64, bool) {
    let life_h = Weibull::new(LIFE_SCALE_H, LIFE_SHAPE)
        .expect("valid parameters")
        .sample(rng);
    (life_h, rng.random_bool(SHOWS_WEAR))
}

/// Ageing, failures, repairs and services.
fn operate(
    time: Res<Time>,
    mut machines: Query<(&mut Machine, &mut FailureRng, &mut RepairRng)>,
) {
    let dt = time.delta_secs_f64();
    for (mut machine, mut failure_rng, mut repair_rng) in &mut machines {
        match machine.activity {
            Activity::Running => {
                machine.age_h += dt / 3600.0;
                machine.up_s += dt;
                machine.since_check_s += dt;
                if machine.age_h >= machine.life_h {
                    let repair_h = LogNormal::from_mean_cv(REPAIR_H.0, REPAIR_H.1)
                        .expect("valid parameters")
                        .sample(&mut repair_rng.0);
                    machine.activity = Activity::Repair {
                        left_s: 3600.0 * repair_h,
                    };
                    machine.failures += 1;
                }
                continue;
            }
            Activity::Repair { left_s } => {
                machine.repair_s += dt;
                machine.activity = Activity::Repair {
                    left_s: left_s - dt,
                };
            }
            Activity::Service { left_s } => {
                machine.service_s += dt;
                machine.activity = Activity::Service {
                    left_s: left_s - dt,
                };
            }
        }
        if let Activity::Repair { left_s } | Activity::Service { left_s } =
            machine.activity
            && left_s <= 0.0
        {
            // Repaired or serviced, the machine is as good as new.
            machine.activity = Activity::Running;
            machine.age_h = 0.0;
            machine.since_check_s = 0.0;
            (machine.life_h, machine.shows_wear) = new_life(&mut failure_rng.0);
        }
    }
}

// ANCHOR: check
/// The decision point: after every operating hour, a machine reads its
/// vibration sensor and asks whether to stop for service.
fn check(world: &mut World) {
    let controller = world.resource::<FleetController>().0;
    let now_s = now_s(world);
    let mut machines = world.query::<(Entity, &Name, &mut Machine, &mut NoiseRng)>();
    let mut questions = Vec::new();
    for (entity, name, mut machine, mut noise) in machines.iter_mut(world) {
        if machine.activity != Activity::Running || machine.since_check_s < 3600.0 {
            continue;
        }
        machine.since_check_s -= 3600.0;
        let (base, rise, noise_sd) = VIBRATION_MM_S;
        let wear = if machine.shows_wear {
            (machine.age_h / machine.life_h).powi(3)
        } else {
            0.0
        };
        let reading = base
            + rise * wear
            + Normal::new(0.0, noise_sd)
                .expect("valid")
                .sample(&mut noise.0);
        questions.push((
            entity,
            Service {
                machine: name.to_string(),
                now_s,
                hours_since_service: machine.age_h,
                vibration_mm_s: reading,
            },
        ));
    }
    // Ask in name order, whatever the order of the query.
    questions.sort_by(|a, b| a.1.machine.cmp(&b.1.machine));
    world.resource_mut::<ServiceQuestions>().0 += questions.len() as u64;
    for (entity, question) in questions {
        if ask(world, controller, question) == ServiceDecision::Service {
            let mut machine = world.get_mut::<Machine>(entity).expect("a machine");
            machine.activity = Activity::Service {
                left_s: 3600.0 * SERVICE_H,
            };
            machine.services += 1;
        }
    }
}
// ANCHOR_END: check

/// One run of the fleet.
#[derive(Clone)]
pub struct FleetSetup {
    pub run_seed: u64,
    pub machines: usize,
    pub rule: Rule<Service>,
    pub days: u32,
}

/// The fleet's totals over the run.
#[derive(Clone, Debug, PartialEq)]
pub struct FleetResult {
    pub failures: u32,
    pub services: u32,
    pub repair_h: f64,
    pub service_h: f64,
    /// Share of the time the machines were running.
    pub availability: f64,
    pub questions: u64,
    pub rule_failures: u64,
    pub first_failure: Option<String>,
}

/// Builds the fleet: each machine's streams are keyed on its name.
pub fn build_fleet(setup: &FleetSetup) -> App {
    // One-minute steps, a day per update.
    let mut app = batch_app(60.0, 24 * 60);
    app.add_plugins(FleetPlugin);
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let controller = register_rule(world, &setup.rule, run_to_failure);
    world.insert_resource(FleetController(controller));
    for number in 1..=setup.machines {
        let name = format!("CNC {number:02}");
        let mut failure_rng = FailureRng(stream_rng(setup.run_seed, &name, "failure"));
        let (life_h, shows_wear) = new_life(&mut failure_rng.0);
        world.spawn((
            Machine {
                activity: Activity::Running,
                age_h: 0.0,
                life_h,
                shows_wear,
                since_check_s: 0.0,
                up_s: 0.0,
                repair_s: 0.0,
                service_s: 0.0,
                failures: 0,
                services: 0,
            },
            failure_rng,
            RepairRng(stream_rng(setup.run_seed, &name, "repair")),
            NoiseRng(stream_rng(setup.run_seed, &name, "noise")),
            Name::new(name),
        ));
    }
    wait_for_rules(&mut app);
    app
}

pub fn run_fleet(setup: &FleetSetup) -> FleetResult {
    let mut app = build_fleet(setup);
    run_until(&mut app, 86_400.0 * f64::from(setup.days));
    let world = app.world_mut();
    let mut machines = world.query::<&Machine>();
    let mut result = FleetResult {
        failures: 0,
        services: 0,
        repair_h: 0.0,
        service_h: 0.0,
        availability: 0.0,
        questions: 0,
        rule_failures: 0,
        first_failure: None,
    };
    let mut up_s = 0.0;
    for machine in machines.iter(world) {
        result.failures += machine.failures;
        result.services += machine.services;
        result.repair_h += machine.repair_s / 3600.0;
        result.service_h += machine.service_s / 3600.0;
        up_s += machine.up_s;
    }
    let total_s = now_s(world) * setup.machines as f64;
    result.availability = up_s / total_s;
    result.questions = world.resource::<ServiceQuestions>().0;
    let log = world.resource::<RuleLog>();
    if let Some(rule) = log.rules.first() {
        result.rule_failures = rule.failures;
        result.first_failure = rule.first_failure.clone();
    }
    result
}
