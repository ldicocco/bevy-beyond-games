//! A shop where dispatching matters: three mills feed one shared measuring
//! machine (a CMM) through a buffer. Parts come in two kinds with different
//! measuring programs, and each part has a due date.
//!
//! Every random number belongs to a part: its kind, due date and measuring
//! time are drawn at the mill when the part is made. Whatever order a rule
//! chooses, the same parts arrive at the same times with the same
//! properties, so two rules run on the same seeds see exactly the same work
//! (common random numbers, Chapter 2).

use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use ch02_randomness::line::CycleTimeRng;
use ch02_randomness::seeds::stream_rng;
use rand::RngExt;
use rand_distr::{Distribution, LogNormal, Uniform};

use crate::batch::{batch_app, now_s, run_until};
use crate::control::{
    Controller, Dispatch, DispatchDecision, WaitingPart, ask, first_in_first_out,
};
use crate::host::{Rule, RuleLog, register_rule, wait_for_rules};

// ANCHOR: params
/// The measuring programs: the planned time on the CMM per kind of part.
pub const KINDS: [(&str, f64); 2] = [("cover", 180.0), ("housing", 600.0)];
/// Mean and coefficient of variation of a mill's cycle, in seconds. Three
/// mills deliver a part every 410 s on average; measuring takes 390 s on
/// average, so the CMM is busy about 95 % of the time.
const MILL_CYCLE_S: (f64, f64) = (1230.0, 0.6);
/// Actual measuring times scatter around the plan.
const MEASURE_CV: f64 = 0.1;
/// Due dates: between half an hour and three hours after milling.
const DUE_AFTER_MIN: (f64, f64) = (20.0, 120.0);
// ANCHOR_END: params

pub const MILLS: [&str; 3] = ["Mill 1", "Mill 2", "Mill 3"];

/// A mill: makes parts and puts them into the CMM's buffer.
#[derive(Component, Debug)]
pub struct Mill {
    pub number: u64,
    pub remaining_s: f64,
    pub made: u64,
}

/// The stream a mill draws the properties of its parts from.
#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct OrderRng(pub ChaCha8Rng);

/// A part between the mill and the end of measuring.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub serial: u64,
    pub kind: &'static str,
    pub arrived_s: f64,
    pub due_s: f64,
    /// Planned measuring time, which rules may see.
    pub planned_s: f64,
    /// Actual measuring time, which they may not.
    pub actual_s: f64,
}

/// The shared station: its buffer and the part it is measuring.
#[derive(Component, Debug, Default)]
pub struct Cmm {
    pub buffer: Vec<Job>,
    pub measuring: Option<(Job, f64)>,
}

/// A finished part.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub job: Job,
    pub finished_s: f64,
}

/// Everything the CMM finished, in order.
#[derive(Resource, Debug, Default)]
pub struct Finished(pub Vec<Done>);

/// How many times the CMM asked its controller.
#[derive(Resource, Debug, Default)]
pub struct Questions(pub u64);

/// The controller that answers the CMM's dispatching questions.
#[derive(Resource)]
pub struct CmmController(pub Controller<Dispatch>);

/// The shop's systems, in the order of one step.
pub struct ShopPlugin;

impl Plugin for ShopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Finished>()
            .init_resource::<Questions>()
            .add_systems(FixedUpdate, (make_parts, measure_parts, dispatch).chain());
    }
}

/// Mills finish parts; each new part draws its properties.
fn make_parts(
    time: Res<Time>,
    mut mills: Query<(&mut Mill, &mut CycleTimeRng, &mut OrderRng)>,
    mut cmm: Single<&mut Cmm>,
) {
    let (dt, now) = (time.delta_secs_f64(), time.elapsed_secs_f64());
    // Mills in a fixed order, so parts finished in the same step queue up in
    // the same order in every run.
    let mut mills: Vec<_> = mills.iter_mut().collect();
    mills.sort_by_key(|(mill, ..)| mill.number);
    for (mut mill, mut cycle_rng, mut order_rng) in mills {
        mill.remaining_s -= dt;
        if mill.remaining_s > 0.0 {
            continue;
        }
        mill.made += 1;
        let job = new_job(mill.number * 1000 + mill.made, now, &mut order_rng);
        cmm.buffer.push(job);
        mill.remaining_s += sample(&mut cycle_rng, MILL_CYCLE_S);
    }
}

// ANCHOR: new_job
/// A new part: kind, due date and actual measuring time, three draws from the
/// mill's order stream for every part, whatever the rule.
fn new_job(serial: u64, now: f64, rng: &mut ChaCha8Rng) -> Job {
    let (kind, planned_s) = KINDS[usize::from(rng.random_bool(0.5))];
    let due_after_min = Uniform::new(DUE_AFTER_MIN.0, DUE_AFTER_MIN.1)
        .expect("a valid range")
        .sample(rng);
    Job {
        serial,
        kind,
        arrived_s: now,
        due_s: now + 60.0 * due_after_min,
        planned_s,
        actual_s: sample(rng, (planned_s, MEASURE_CV)),
    }
}
// ANCHOR_END: new_job

fn sample(rng: &mut ChaCha8Rng, (mean, cv): (f64, f64)) -> f64 {
    LogNormal::from_mean_cv(mean, cv)
        .expect("valid parameters")
        .sample(rng)
}

/// The CMM measures; a finished part leaves the shop.
fn measure_parts(
    time: Res<Time>,
    mut cmm: Single<&mut Cmm>,
    mut finished: ResMut<Finished>,
) {
    let Some((_, remaining_s)) = &mut cmm.measuring else {
        return;
    };
    *remaining_s -= time.delta_secs_f64();
    if *remaining_s <= 0.0 {
        let (job, _) = cmm.measuring.take().expect("measuring");
        finished.0.push(Done {
            job,
            finished_s: time.elapsed_secs_f64(),
        });
    }
}

// ANCHOR: dispatch
/// The decision point: a free CMM with parts in its buffer asks its
/// controller which part to measure next, and does what it is told.
fn dispatch(world: &mut World) {
    let mut cmm = world.query::<&Cmm>();
    let cmm = cmm.single(world).expect("one CMM");
    if cmm.measuring.is_some() || cmm.buffer.is_empty() {
        return;
    }
    let question = Dispatch {
        station: "CMM".to_string(),
        now_s: now_s(world),
        waiting: cmm
            .buffer
            .iter()
            .map(|job| WaitingPart {
                serial: job.serial,
                kind: job.kind,
                arrived_s: job.arrived_s,
                due_s: job.due_s,
                work_s: job.planned_s,
            })
            .collect(),
    };
    let controller = world.resource::<CmmController>().0;
    world.resource_mut::<Questions>().0 += 1;
    let DispatchDecision::Take(serial) = ask(world, controller, question) else {
        return;
    };
    let mut cmm = world.query::<&mut Cmm>();
    let mut cmm = cmm.single_mut(world).expect("one CMM");
    let index = cmm
        .buffer
        .iter()
        .position(|job| job.serial == serial)
        .expect("controllers only take waiting parts");
    let job = cmm.buffer.remove(index);
    let actual_s = job.actual_s;
    cmm.measuring = Some((job, actual_s));
}
// ANCHOR_END: dispatch

/// One run of the shop.
#[derive(Clone)]
pub struct ShopSetup {
    pub run_seed: u64,
    pub rule: Rule<Dispatch>,
    pub warmup_h: f64,
    pub shift_h: f64,
}

/// What a run produced, over the parts that arrived during the shift.
#[derive(Clone, Debug, PartialEq)]
pub struct ShopResult {
    /// Parts finished during the shift, per hour.
    pub throughput_per_h: f64,
    /// Lead times (arrival in the buffer to the end of measuring), in minutes.
    pub lead_min: Vec<f64>,
    /// Lateness past the due date, in minutes, zero for parts on time.
    pub tardiness_min: Vec<f64>,
    /// Questions the CMM asked during the whole run.
    pub questions: u64,
    /// Calls in which the rule failed and the fallback answered.
    pub rule_failures: u64,
}

impl ShopResult {
    pub fn mean_lead_min(&self) -> f64 {
        mean(&self.lead_min)
    }

    pub fn mean_tardiness_min(&self) -> f64 {
        mean(&self.tardiness_min)
    }

    pub fn late_share(&self) -> f64 {
        let late = self.tardiness_min.iter().filter(|&&t| t > 0.0).count();
        late as f64 / self.tardiness_min.len() as f64
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

// ANCHOR: build_shop
/// Builds the shop with the rule, its fallback (first in, first out), and
/// the mills' streams keyed on their names. Returns once the rule is loaded.
pub fn build_shop(setup: &ShopSetup) -> App {
    let mut app = batch_app(1.0, 3600);
    app.add_plugins(ShopPlugin);
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let controller = register_rule(world, &setup.rule, first_in_first_out);
    world.insert_resource(CmmController(controller));
    world.spawn((Name::new("CMM"), Cmm::default()));
    for (index, name) in MILLS.iter().enumerate() {
        let mut cycle = CycleTimeRng(stream_rng(setup.run_seed, name, "cycle_time"));
        let first = sample(&mut cycle, MILL_CYCLE_S);
        world.spawn((
            Name::new(*name),
            Mill {
                number: index as u64 + 1,
                remaining_s: first,
                made: 0,
            },
            cycle,
            OrderRng(stream_rng(setup.run_seed, name, "orders")),
        ));
    }
    wait_for_rules(&mut app);
    app
}
// ANCHOR_END: build_shop

/// Runs the warm-up and the shift, then lets the shop finish the parts that
/// arrived during the shift (so that no rule looks better by leaving its
/// slowest parts unfinished), and measures them.
pub fn run_shop(setup: &ShopSetup) -> ShopResult {
    let mut app = build_shop(setup);
    let start = 3600.0 * setup.warmup_h;
    let end = start + 3600.0 * setup.shift_h;
    run_until(&mut app, end);
    let in_shift = |job: &Job| (start..end).contains(&job.arrived_s);
    let mut horizon = end;
    while unfinished(app.world_mut(), in_shift) > 0 {
        horizon += 3600.0;
        assert!(horizon < end + 48.0 * 3600.0, "the shop never caught up");
        run_until(&mut app, horizon);
    }
    let finished = &app.world().resource::<Finished>().0;

    let finished_in_shift = finished
        .iter()
        .filter(|done| (start..end).contains(&done.finished_s))
        .count();
    let measured: Vec<&Done> = finished.iter().filter(|d| in_shift(&d.job)).collect();
    let world = app.world();
    ShopResult {
        questions: world.resource::<Questions>().0,
        rule_failures: world
            .resource::<RuleLog>()
            .rules
            .iter()
            .map(|r| r.failures)
            .sum(),
        throughput_per_h: finished_in_shift as f64 / setup.shift_h,
        lead_min: measured
            .iter()
            .map(|done| (done.finished_s - done.job.arrived_s) / 60.0)
            .collect(),
        tardiness_min: measured
            .iter()
            .map(|done| ((done.finished_s - done.job.due_s) / 60.0).max(0.0))
            .collect(),
    }
}

/// Parts selected by `filter` that are still in the buffer or being measured.
fn unfinished(world: &mut World, filter: impl Fn(&Job) -> bool) -> usize {
    let mut cmm = world.query::<&Cmm>();
    let cmm = cmm.single(world).expect("one CMM");
    cmm.buffer
        .iter()
        .chain(cmm.measuring.as_ref().map(|(job, _)| job))
        .filter(|job| filter(job))
        .count()
}
