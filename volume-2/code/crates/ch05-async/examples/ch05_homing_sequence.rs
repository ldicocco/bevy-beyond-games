// harness: headless
//! Homing a linear axis: a procedure that spans many frames, written twice.
//!
//! Four simulated linear axes must find their reference position: drive
//! toward the end switch, wait until it closes (or ten seconds pass), back off
//! slowly until it opens again, and zero the encoder at that edge. Axes X1
//! and Y1 run the procedure as one async function on `bevy_defer`'s executor;
//! X2 and Y2 run the same procedure as a state machine in an ordinary system.
//! The Y axes have a broken end switch, so their homing times out.
//!
//! Time is simulated: every update advances the clock by exactly 50 ms
//! (`TimeUpdateStrategy::ManualDuration`), so the run is deterministic and
//! takes a fraction of a second.
//!
//! Demonstrates: `AsyncPlugin`, `spawn_task` on entity commands, `AsyncWorld`
//! (`entity`, `component`, `get_mut`, `watch`, `sleep`, `now`,
//! `write_message`), the `fetch!` and `defer!` macros, racing two futures
//! for a timeout, and the equivalent state-machine system.
//!
//! Run with: `cargo run -p ch05-async --example ch05_homing_sequence`

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::tasks::futures_lite::future;
use bevy::time::TimeUpdateStrategy;
use bevy_defer::{
    AccessResult, AsyncEntityCommandsExtension, AsyncPlugin, AsyncSet, AsyncWorld,
    defer, fetch,
};

/// Every update advances simulated time by this much.
const STEP: Duration = Duration::from_millis(50);
/// Fast approach to the switch.
const SEEK_SPEED_MM_S: f32 = 20.0;
/// Slow back-off: the edge is found to within one step of this speed.
const CREEP_SPEED_MM_S: f32 = 1.0;
/// Give up if the switch has not closed after this long.
const TIMEOUT: Duration = Duration::from_secs(10);
const COUNTS_PER_MM: f32 = 100.0;
/// The mechanical end stop, just past the switch.
const HARD_STOP_MM: f32 = -2.0;

// ANCHOR: plant
/// The carriage of a linear axis. Its true position (in mm from the end
/// switch) is known to the simulation only, never to the controller.
#[derive(Component)]
struct Carriage {
    true_position_mm: f32,
}

/// The motor: a commanded speed, negative toward the end switch.
#[derive(Component, Default)]
struct Drive {
    speed_mm_s: f32,
}

/// An incremental encoder: it counts steps, but knows no absolute position
/// until homing sets its zero.
#[derive(Component, Default)]
struct Encoder {
    counts: i64,
    zero: i64,
}

impl Encoder {
    fn position_mm(&self) -> f32 {
        (self.counts - self.zero) as f32 / COUNTS_PER_MM
    }
}

#[derive(Component, Default)]
struct EndSwitch {
    closed: bool,
    broken: bool,
}

/// Moves every carriage, updates its encoder and its end switch.
fn simulate_axes(
    time: Res<Time>,
    mut axes: Query<(&mut Carriage, &Drive, &mut Encoder, &mut EndSwitch)>,
) {
    for (mut carriage, drive, mut encoder, mut switch) in &mut axes {
        let target = carriage.true_position_mm + drive.speed_mm_s * time.delta_secs();
        let moved = target.max(HARD_STOP_MM) - carriage.true_position_mm;
        carriage.true_position_mm += moved;
        encoder.counts += (moved * COUNTS_PER_MM).round() as i64;
        switch.closed = !switch.broken && carriage.true_position_mm <= 0.0;
    }
}
// ANCHOR_END: plant

/// How a homing procedure ended.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// Homed: when the switch closed and when its edge was found, measured
    /// from the start of the procedure.
    Homed {
        switch_at: Duration,
        edge_at: Duration,
    },
    /// The switch never closed.
    TimedOut,
}

#[derive(Message)]
struct HomingFinished {
    axis: Entity,
    outcome: Outcome,
}

// ANCHOR: home_async
/// Homing as one async function. It reads from top to bottom, with an
/// `await` wherever the procedure waits for the world.
async fn home(axis: Entity) -> AccessResult<Outcome> {
    let started = AsyncWorld.now();
    let drive = AsyncWorld.entity(axis).component::<Drive>();
    let switch = fetch!(axis, EndSwitch); // the same, shorter

    // If this future is dropped half way (its task cancelled, the entity
    // despawned), stop the motor on the way out.
    let _stop_on_drop = defer! {
        AsyncWorld.entity(axis).component::<Drive>().get_mut(|d| d.speed_mm_s = 0.0)?;
    };

    // 1. Seek: drive toward the end switch, fast.
    drive.get_mut(|d| d.speed_mm_s = -SEEK_SPEED_MM_S)?;

    // 2. Wait until the switch closes, or until the timeout: whichever
    //    future completes first wins, and the other one is dropped.
    let closed = switch.watch(|s| s.closed.then_some(true));
    let timeout = async {
        AsyncWorld.sleep(TIMEOUT).await;
        Ok(false)
    };
    if !future::or(closed, timeout).await? {
        drive.get_mut(|d| d.speed_mm_s = 0.0)?;
        return Ok(Outcome::TimedOut);
    }
    let switch_at = AsyncWorld.now() - started;

    // 3. Back off slowly until the switch opens: that edge is the reference.
    drive.get_mut(|d| d.speed_mm_s = CREEP_SPEED_MM_S)?;
    switch.watch(|s| (!s.closed).then_some(())).await?;
    drive.get_mut(|d| d.speed_mm_s = 0.0)?;

    // 4. Zero the encoder at the edge.
    fetch!(axis, Encoder).get_mut(|e| e.zero = e.counts)?;
    let edge_at = AsyncWorld.now() - started;
    Ok(Outcome::Homed { switch_at, edge_at })
}
// ANCHOR_END: home_async

// ANCHOR: state_machine
/// The same procedure as data: the current step lives in a component, and
/// one system moves each axis on when the step's condition holds.
#[derive(Component)]
enum HomingStep {
    Start,
    Seek {
        started: Duration,
    },
    BackOff {
        started: Duration,
        switch_at: Duration,
    },
    Finished,
}

fn advance_homing(
    time: Res<Time>,
    mut axes: Query<(
        Entity,
        &mut HomingStep,
        &mut Drive,
        &EndSwitch,
        &mut Encoder,
    )>,
    mut finished: MessageWriter<HomingFinished>,
) {
    let now = time.elapsed();
    for (axis, mut step, mut drive, switch, mut encoder) in &mut axes {
        match *step {
            HomingStep::Start => {
                drive.speed_mm_s = -SEEK_SPEED_MM_S;
                *step = HomingStep::Seek { started: now };
            }
            HomingStep::Seek { started } => {
                if switch.closed {
                    drive.speed_mm_s = CREEP_SPEED_MM_S;
                    let switch_at = now - started;
                    *step = HomingStep::BackOff { started, switch_at };
                } else if now - started >= TIMEOUT {
                    drive.speed_mm_s = 0.0;
                    let outcome = Outcome::TimedOut;
                    finished.write(HomingFinished { axis, outcome });
                    *step = HomingStep::Finished;
                }
            }
            HomingStep::BackOff { started, switch_at } => {
                if !switch.closed {
                    drive.speed_mm_s = 0.0;
                    encoder.zero = encoder.counts;
                    let edge_at = now - started;
                    let outcome = Outcome::Homed { switch_at, edge_at };
                    finished.write(HomingFinished { axis, outcome });
                    *step = HomingStep::Finished;
                }
            }
            HomingStep::Finished => {}
        }
    }
}
// ANCHOR_END: state_machine

// ANCHOR: spawn_axes
fn spawn_axes(mut commands: Commands) {
    // Name, starting position (unknown to the controller), broken switch?
    let axes = [("X1", 123.43, false), ("Y1", 80.0, true)];
    for (name, position, broken) in axes {
        commands.spawn(axis(name, position, broken)).spawn_task(
            move |axis| async move {
                let outcome = home(axis).await?;
                AsyncWorld.write_message(HomingFinished { axis, outcome })?;
                Ok(())
            },
        );
    }
    let axes = [("X2", 123.43, false), ("Y2", 80.0, true)];
    for (name, position, broken) in axes {
        commands.spawn((axis(name, position, broken), HomingStep::Start));
    }
}

fn axis(name: &'static str, position: f32, broken: bool) -> impl Bundle {
    (
        Name::new(name),
        Carriage {
            true_position_mm: position,
        },
        Drive::default(),
        Encoder::default(),
        EndSwitch {
            broken,
            ..default()
        },
    )
}
// ANCHOR_END: spawn_axes

/// Prints each result and exits when every axis has finished.
fn report(
    mut finished: MessageReader<HomingFinished>,
    axes: Query<(&Name, &Carriage, &Encoder, Has<HomingStep>)>,
    time: Res<Time>,
    mut count: Local<usize>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    for HomingFinished { axis, outcome } in finished.read() {
        let (name, carriage, encoder, state_machine) = axes.get(*axis)?;
        let method = if state_machine {
            "state machine"
        } else {
            "async"
        };
        let result = match outcome {
            Outcome::Homed { switch_at, edge_at } => format!(
                "switch after {:5.2} s, edge after {:5.2} s, zero {:.2} mm off",
                switch_at.as_secs_f32(),
                edge_at.as_secs_f32(),
                carriage.true_position_mm - encoder.position_mm(),
            ),
            Outcome::TimedOut => format!(
                "no switch within {} s: stopped at the hard stop ({:.1} mm)",
                TIMEOUT.as_secs(),
                carriage.true_position_mm,
            ),
        };
        println!("{name}  {method:<13}  {result}");
        *count += 1;
    }
    if *count == 4 {
        let elapsed = time.elapsed().as_secs_f32();
        println!("all axes done after {elapsed:.2} s of simulated time");
        exit.write(AppExit::Success);
    }
    Ok(())
}

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        // Runs bevy_defer's executor once per frame, in `Update`.
        .add_plugins(AsyncPlugin::default_settings())
        .add_message::<HomingFinished>()
        .add_systems(Startup, spawn_axes)
        .add_systems(
            Update,
            (
                simulate_axes.before(AsyncSet),
                advance_homing.after(simulate_axes).after(AsyncSet),
                report.after(advance_homing),
            ),
        )
        .run();
}
// ANCHOR_END: main
