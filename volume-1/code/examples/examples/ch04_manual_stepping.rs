// harness: headless
//! Drive an `App` from your own loop, one `app.update()` at a time, and run a
//! custom `Report` schedule on demand. The loop exchanges data with an external
//! plant model that knows nothing about Bevy: the co-simulation pattern.
//!
//! Demonstrates: `App::update`, `app.finish()`/`app.cleanup()`, disabling one plugin
//! of a group (`ScheduleRunnerPlugin`), the `MainScheduleOrder` resource, a custom
//! `ScheduleLabel`, `World::run_schedule`, reading and writing the World between
//! updates, `AppExit` and `App::should_exit`.
//!
//! Run with: `cargo run --example ch04_manual_stepping`

use bevy::app::{MainScheduleOrder, ScheduleRunnerPlugin};
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;

// ANCHOR: external_model
/// A plant model that lives outside Bevy: an accumulation conveyor between a
/// press (upstream) and an assembly station (downstream). In a real project this
/// could be a PLC, an FMU from a co-simulation, or a physics engine.
struct ConveyorModel {
    parts_on_belt: f32,
    /// Parts per step that the press puts on the belt; set by the controller.
    infeed_rate: f32,
    /// Parts per step taken by assembly: it slows down during a tool change.
    outfeed_rate: f32,
    step: u32,
}

impl ConveyorModel {
    /// Advances the model by one step and returns the parts delivered downstream.
    fn step(&mut self) -> f32 {
        self.step += 1;
        let tool_change = (6..=11).contains(&self.step);
        self.outfeed_rate = if tool_change { 0.3 } else { 1.0 };
        let available = self.parts_on_belt + self.infeed_rate;
        let delivered = available.min(self.outfeed_rate);
        self.parts_on_belt = available - delivered;
        delivered
    }
}
// ANCHOR_END: external_model

// ANCHOR: ecs_side
/// Measurement written into the World by the loop before each update.
#[derive(Component)]
struct BufferSensor {
    level: f32,
}

/// Command computed by Bevy and read back by the loop after each update.
#[derive(Component)]
struct InfeedCommand {
    rate: f32,
}

/// Running statistics, summarized by the `Report` schedule.
#[derive(Component, Default)]
struct BufferStats {
    max_level: f32,
    rate_sum: f32,
    samples: u32,
}

/// Parts completed downstream, and how many the batch needs.
#[derive(Component)]
struct Batch {
    delivered: f32,
    target: f32,
}

/// A schedule of our own. It is not part of `Main`: we run it when we want.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Report;
// ANCHOR_END: ecs_side

// ANCHOR: systems
const TARGET_LEVEL: f32 = 3.0;

fn announce() {
    println!("(Startup) supervisory controller online");
}

/// Proportional controller: feed more when the belt is short of parts.
fn control_infeed(
    sensor: Single<&BufferSensor>,
    mut command: Single<&mut InfeedCommand>,
) {
    let error = TARGET_LEVEL - sensor.level;
    command.rate = (1.0 + 0.4 * error).clamp(0.0, 1.5);
}

fn record_stats(
    sensor: Single<&BufferSensor>,
    command: Single<&InfeedCommand>,
    mut stats: Single<&mut BufferStats>,
) {
    stats.max_level = stats.max_level.max(sensor.level);
    stats.rate_sum += command.rate;
    stats.samples += 1;
}

/// Requests the end of the run once the batch is complete.
fn finish_batch(batch: Single<&Batch>, mut exit: MessageWriter<AppExit>) {
    if batch.delivered >= batch.target {
        exit.write(AppExit::Success);
    }
}

/// Runs only when the loop calls `world.run_schedule(Report)`.
fn print_report(mut stats: Single<&mut BufferStats>, batch: Single<&Batch>) {
    let mean_rate = stats.rate_sum / stats.samples as f32;
    println!(
        "  [Report] {} updates: max belt level {:.1}, mean infeed {mean_rate:.2}; \
         delivered {:.1}/{}",
        stats.samples, stats.max_level, batch.delivered, batch.target
    );
    **stats = BufferStats::default();
}
// ANCHOR_END: systems

fn main() {
    // ANCHOR: build_app
    let mut app = App::new();
    app.add_plugins(
        // We drive the loop ourselves, so the runner plugin is not needed.
        MinimalPlugins.build().disable::<ScheduleRunnerPlugin>(),
    )
    .add_systems(Startup, announce)
    .add_systems(Update, (control_infeed, record_stats, finish_batch).chain())
    .init_schedule(Report)
    .add_systems(Report, print_report);

    // The runner would normally do this: let plugins complete their setup.
    app.finish();
    app.cleanup();
    // ANCHOR_END: build_app

    // ANCHOR: schedule_order
    let order = app.world().resource::<MainScheduleOrder>();
    println!("Startup schedules: {:?}", order.startup_labels);
    println!("Main schedules:    {:?}", order.labels);
    // ANCHOR_END: schedule_order

    // ANCHOR: spawn
    // Outside of systems we can use the World API of Chapter 2 directly.
    let buffer = app
        .world_mut()
        .spawn((
            Name::new("Belt B1"),
            BufferSensor { level: 0.0 },
            InfeedCommand { rate: 1.0 },
            BufferStats::default(),
            Batch {
                delivered: 0.0,
                target: 15.0,
            },
        ))
        .id();
    let mut model = ConveyorModel {
        parts_on_belt: 0.0,
        infeed_rate: 1.0,
        outfeed_rate: 1.0,
        step: 0,
    };
    // ANCHOR_END: spawn

    // ANCHOR: loop
    for step in 1..=40 {
        // 1. Advance the external model and push its outputs into the World.
        let delivered = model.step();
        let mut entity = app.world_mut().entity_mut(buffer);
        entity.get_mut::<BufferSensor>().unwrap().level = model.parts_on_belt;
        entity.get_mut::<Batch>().unwrap().delivered += delivered;

        // 2. Run Bevy's main schedule exactly once.
        app.update();

        // 3. Pull the controller's decision out and feed it back to the model.
        model.infeed_rate = app.world().get::<InfeedCommand>(buffer).unwrap().rate;
        println!(
            "step {step:>2}: belt {:.1} parts, outfeed {:.1} -> infeed command {:.2}",
            model.parts_on_belt, model.outfeed_rate, model.infeed_rate
        );

        // 4. Run our custom schedule on demand: every 5 steps and at the end.
        let exit = app.should_exit();
        if step % 5 == 0 || exit.is_some() {
            app.world_mut().run_schedule(Report);
        }

        // 5. Stop when a system wrote `AppExit`.
        if let Some(exit) = exit {
            println!("App requested exit after step {step}: {exit:?}");
            break;
        }
    }
    // ANCHOR_END: loop
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn model() -> ConveyorModel {
        ConveyorModel {
            parts_on_belt: 0.0,
            infeed_rate: 1.0,
            outfeed_rate: 1.0,
            step: 0,
        }
    }

    #[test]
    fn conveyor_conserves_parts() {
        let mut model = model();
        let (mut fed, mut delivered) = (0.0, 0.0);
        for step in 1..=20 {
            model.infeed_rate = if step % 3 == 0 { 0.5 } else { 1.2 };
            fed += model.infeed_rate;
            delivered += model.step();
            assert!((fed - delivered - model.parts_on_belt).abs() < 1e-4);
        }
    }

    #[test]
    fn conveyor_slows_down_during_the_tool_change() {
        let mut model = model();
        let delivered: Vec<f32> = (1..=13).map(|_| model.step()).collect();
        // Steps 6 to 11 deliver 0.3 parts, the others what arrives.
        assert!(delivered[..5].iter().all(|&d| d == 1.0));
        assert!(delivered[5..11].iter().all(|&d| d == 0.3));
        assert!(model.parts_on_belt > 4.0);
        assert_eq!(delivered[11], 1.0);
    }

    #[test]
    fn controller_output_stays_within_limits() {
        let command_for = |level: f32| {
            let mut world = World::new();
            world.spawn((BufferSensor { level }, InfeedCommand { rate: 0.0 }));
            world.run_system_once(control_infeed).unwrap();
            let mut commands = world.query::<&InfeedCommand>();
            commands.single(&world).unwrap().rate
        };
        assert_eq!(command_for(TARGET_LEVEL), 1.0);
        assert_eq!(command_for(0.0), 1.5); // short of parts: full infeed
        assert_eq!(command_for(10.0), 0.0); // belt full: stop the press
    }
}
