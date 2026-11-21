// A headless "line monitor" service: 2,000 simulated sensors are sampled
// at 10 Hz for one simulated minute, out-of-range readings become messages,
// and a small state machine takes the service through its life cycle.
//
// The module uses only the parts of Bevy that `slim-headless` enables:
// App, ECS, time, states, logging, task pools. It contains no `//!` docs
// so that the course can also compile it, unchanged, against the full
// feature set (see `code/examples/examples/ch28_slim_full.rs`).

use std::time::{Duration, Instant};

use bevy::app::{ScheduleRunnerPlugin, TerminalCtrlCHandlerPlugin};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

const SENSORS: u32 = 2_000;
const RUN_FOR: Duration = Duration::from_secs(60);

// ANCHOR: run
pub fn run() -> AppExit {
    App::new()
        .add_plugins((
            // TaskPool, FrameCount, Time and a loop that never sleeps.
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)),
            LogPlugin::default(),
            StatesPlugin,
            // A service should shut down cleanly on Ctrl+C.
            TerminalCtrlCHandlerPlugin,
        ))
        // Each update advances the clocks by 100 ms: simulated time runs as
        // fast as the CPU allows instead of waiting for the wall clock.
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_state::<Phase>()
        .add_message::<OutOfRange>()
        .init_resource::<Stats>()
        .insert_resource(Lcg(0x2545_F491_4F6C_DD1D))
        .insert_resource(StartedAt(Instant::now()))
        .add_systems(Startup, spawn_sensors)
        .add_systems(Update, start_monitoring.run_if(in_state(Phase::Starting)))
        .add_systems(
            Update,
            (sample_sensors, count_alarms, stop_after_run)
                .chain()
                .run_if(in_state(Phase::Monitoring)),
        )
        .add_systems(OnEnter(Phase::Draining), summarize_and_exit)
        .run()
}
// ANCHOR_END: run

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Phase {
    #[default]
    Starting,
    Monitoring,
    Draining,
}

#[derive(Component)]
struct Sensor {
    id: u32,
    value: f32,
}

#[derive(Message)]
struct OutOfRange {
    sensor: u32,
    value: f32,
}

#[derive(Resource, Default)]
struct Stats {
    readings: u64,
    alarms: u64,
    worst: Option<(u32, f32)>,
}

/// Wall-clock start, to report how long the run really took.
#[derive(Resource)]
struct StartedAt(Instant);

/// A tiny deterministic random generator (no extra dependency needed).
#[derive(Resource)]
struct Lcg(u64);

impl Lcg {
    /// Uniform value in [-1, 1).
    fn next_signed(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

fn spawn_sensors(mut commands: Commands) {
    commands.spawn_batch((0..SENSORS).map(|id| Sensor { id, value: 50.0 }));
    info!("spawned {SENSORS} sensors");
}

fn start_monitoring(time: Res<Time>, mut next: ResMut<NextState<Phase>>) {
    if time.elapsed_secs() >= 1.0 {
        info!("warm-up done, monitoring");
        next.set(Phase::Monitoring);
    }
}

fn sample_sensors(
    mut rng: ResMut<Lcg>,
    mut sensors: Query<&mut Sensor>,
    mut alarms: MessageWriter<OutOfRange>,
    mut stats: ResMut<Stats>,
) {
    for mut sensor in &mut sensors {
        // A random walk that is gently pulled back toward 50.
        sensor.value += rng.next_signed() * 2.0 - (sensor.value - 50.0) * 0.01;
        stats.readings += 1;
        if !(20.0..=80.0).contains(&sensor.value) {
            alarms.write(OutOfRange {
                sensor: sensor.id,
                value: sensor.value,
            });
        }
    }
}

fn count_alarms(mut alarms: MessageReader<OutOfRange>, mut stats: ResMut<Stats>) {
    for alarm in alarms.read() {
        stats.alarms += 1;
        let deviation = (alarm.value - 50.0).abs();
        if stats
            .worst
            .is_none_or(|(_, worst)| deviation > (worst - 50.0).abs())
        {
            stats.worst = Some((alarm.sensor, alarm.value));
        }
    }
}

fn stop_after_run(time: Res<Time>, mut next: ResMut<NextState<Phase>>) {
    if time.elapsed() >= RUN_FOR {
        next.set(Phase::Draining);
    }
}

fn summarize_and_exit(
    stats: Res<Stats>,
    started: Res<StartedAt>,
    mut exit: MessageWriter<AppExit>,
) {
    info!("draining, writing summary");
    println!("readings processed : {}", stats.readings);
    println!("out-of-range       : {}", stats.alarms);
    if let Some((sensor, value)) = stats.worst {
        println!("worst reading      : sensor {sensor} at {value:.1}");
    }
    println!(
        "wall time          : {:.2} s",
        started.0.elapsed().as_secs_f64()
    );
    exit.write(AppExit::Success);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn the_generator_is_deterministic_and_stays_in_range() {
        let (mut a, mut b) = (Lcg(7), Lcg(7));
        let values: Vec<f32> = (0..10_000).map(|_| a.next_signed()).collect();
        let again: Vec<f32> = (0..10_000).map(|_| b.next_signed()).collect();
        assert_eq!(values, again);
        assert!(values.iter().all(|v| (-1.0..1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        assert!(mean.abs() < 0.05, "mean was {mean}");
    }

    #[test]
    fn out_of_range_readings_become_alarms() {
        let mut app = App::new();
        app.add_message::<OutOfRange>()
            .init_resource::<Stats>()
            .insert_resource(Lcg(1));
        app.world_mut().spawn_batch([
            Sensor { id: 0, value: 50.0 },
            Sensor { id: 1, value: 95.0 },
        ]);
        let world = app.world_mut();
        world.run_system_once(sample_sensors).unwrap();
        world.run_system_once(count_alarms).unwrap();
        let stats = world.resource::<Stats>();
        // One step moves a reading by at most 2 plus the pull toward 50.
        assert_eq!((stats.readings, stats.alarms), (2, 1));
        assert_eq!(stats.worst.map(|(sensor, _)| sensor), Some(1));
    }

    #[test]
    fn the_worst_reading_is_the_largest_deviation_either_way() {
        let mut app = App::new();
        app.add_message::<OutOfRange>().init_resource::<Stats>();
        for (sensor, value) in [(3, 15.0), (4, 88.0), (5, 12.5), (6, 81.0)] {
            app.world_mut().write_message(OutOfRange { sensor, value });
        }
        app.world_mut().run_system_once(count_alarms).unwrap();
        let stats = app.world().resource::<Stats>();
        assert_eq!(stats.alarms, 4);
        assert_eq!(stats.worst, Some((4, 88.0)));
    }
}
