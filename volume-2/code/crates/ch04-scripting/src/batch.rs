//! Batch runs: one app per run, many runs on worker threads (Volume 1,
//! Chapter 11; Chapter 2 of this volume).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use crate::host::RuleHostPlugin;

/// An app for one batch run: no window, the rule host, a fixed step of
/// `step_s` simulated seconds, and `steps_per_update` steps per update. The
/// rule files load from the crate's `assets` folder, once: batch runs do not
/// watch the files.
pub fn batch_app(step_s: f64, steps_per_update: u32) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        RuleHostPlugin,
    ));
    app.insert_resource(Time::<Fixed>::from_seconds(step_s));
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * steps_per_update);
    // Thousands of tiny fixed steps per update: one thread is faster.
    for label in [
        FixedFirst.intern(),
        FixedPreUpdate.intern(),
        FixedUpdate.intern(),
        FixedPostUpdate.intern(),
        FixedLast.intern(),
    ] {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    app
}

/// Updates the app until the fixed clock has reached `seconds` of simulated
/// time.
pub fn run_until(app: &mut App, seconds: f64) {
    let target = Duration::from_secs_f64(seconds);
    while app.world().resource::<Time<Fixed>>().elapsed() < target {
        app.update();
    }
}

/// Simulated seconds since the start of the run.
pub fn now_s(world: &World) -> f64 {
    world.resource::<Time<Fixed>>().elapsed_secs_f64()
}

/// Runs `job` for every item on worker threads and returns the results in
/// the order of `items`.
pub fn parallel_map<T: Sync, R: Send>(
    items: &[T],
    job: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        done.push((index, job(item)));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            for (index, result) in handle.join().expect("a worker panicked") {
                results[index] = Some(result);
            }
        }
    });
    results.into_iter().map(Option::unwrap).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_results_come_back_in_the_order_of_the_items() {
        let items: Vec<u64> = (0..200).collect();
        let squares = parallel_map(&items, |&x| x * x);
        assert_eq!(squares, items.iter().map(|x| x * x).collect::<Vec<_>>());
        assert_eq!(parallel_map(&[] as &[u64], |&x| x), Vec::<u64>::new());
    }

    #[test]
    fn run_until_stops_at_the_first_step_past_the_target() {
        let mut app = batch_app(60.0, 10);
        app.finish();
        app.cleanup();
        run_until(&mut app, 1800.0);
        // Ten one-minute steps per update: 30 minutes are three updates.
        assert_eq!(now_s(app.world()), 1800.0);
        run_until(&mut app, 1801.0);
        assert_eq!(now_s(app.world()), 2400.0);
    }
}
