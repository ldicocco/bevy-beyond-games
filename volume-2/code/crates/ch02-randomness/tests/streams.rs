//! The properties the chapter claims for the line's random streams.
//!
//! `ScheduleBuildSettings::shuffle_seed` exists only with Bevy's `debug`
//! feature, which the workspace enables through `dev`.

use bevy::prelude::*;
use bevy_rand::prelude::*;
use ch02_randomness::line::*;
use ch02_randomness::seeds::stream_rng;
use rand::{Rng, RngExt, SeedableRng};
use rand_distr::{Distribution, LogNormal};

fn setup(run_seed: u64, seeding: Seeding) -> LineSetup {
    LineSetup {
        run_seed,
        seeding,
        stations: demo_line(),
    }
}

fn short_run(shuffle_seed: Option<u64>) -> RunOptions {
    RunOptions {
        warmup_hours: 0,
        hours: 2,
        multithreaded: false,
        shuffle_seed,
    }
}

// ANCHOR: determinism
#[test]
fn same_seed_same_result_in_every_schedule() {
    for seeding in [Seeding::KeyedOnNames, Seeding::ForkInLineOrder] {
        let reference = run_line(setup(3, seeding), &short_run(None));
        for shuffle_seed in 0..16 {
            let shuffled = run_line(setup(3, seeding), &short_run(Some(shuffle_seed)));
            assert_eq!(
                shuffled, reference,
                "{seeding:?}, shuffle seed {shuffle_seed}"
            );
        }
        let other_seed = run_line(setup(4, seeding), &short_run(None));
        assert_ne!(other_seed, reference);
    }
}
// ANCHOR_END: determinism

/// Two extra systems in the same set as `inspect` and `wear`, unordered, that
/// share the global generator: their results depend on the system order.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
struct SharedDraws {
    first: u64,
    second: u64,
}

fn draw_first(
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
    mut draws: ResMut<SharedDraws>,
) {
    draws.first = draws.first.wrapping_add(global.next_u64());
}

fn draw_second(
    mut global: Single<&mut ChaCha8Rng, With<GlobalRng>>,
    mut draws: ResMut<SharedDraws>,
) {
    draws.second = draws.second.wrapping_add(global.next_u64() % 1000);
}

#[test]
fn a_shared_generator_makes_results_depend_on_the_schedule() {
    let outcomes: Vec<SharedDraws> = (0..16)
        .map(|shuffle_seed| {
            let mut app = build_app(
                setup(3, Seeding::KeyedOnNames),
                &short_run(Some(shuffle_seed)),
            );
            app.init_resource::<SharedDraws>().add_systems(
                FixedUpdate,
                (draw_first, draw_second).in_set(LineSystems::Outcome),
            );
            app.finish();
            app.cleanup();
            run_until(&mut app, 1);
            *app.world().resource::<SharedDraws>()
        })
        .collect();
    let mut distinct = outcomes.clone();
    distinct.dedup();
    distinct.sort_by_key(|d| (d.first, d.second));
    distinct.dedup();
    assert!(
        distinct.len() > 1,
        "expected the shuffle to reorder the systems"
    );
}

// ANCHOR: insertion
/// The first number of each station's cycle-time stream.
fn first_draws(seeding: Seeding, stations: Vec<StationSpec>) -> Vec<(String, u64)> {
    let mut app = build_app(
        LineSetup {
            run_seed: 9,
            seeding,
            stations,
        },
        &short_run(None),
    );
    app.world_mut().run_schedule(Startup);
    let world = app.world_mut();
    let mut query = world.query::<(&Name, &CycleTimeRng)>();
    query
        .iter(world)
        .map(|(name, rng)| (name.to_string(), rng.0.clone().next_u64()))
        .collect()
}

#[test]
fn keyed_streams_survive_the_insertion_of_a_station() {
    let mut longer = demo_line();
    longer.insert(1, deburr_station());
    for (seeding, others_keep_their_streams) in [
        (Seeding::KeyedOnNames, true),
        (Seeding::ForkInLineOrder, false),
    ] {
        let before = first_draws(seeding, demo_line());
        let after = first_draws(seeding, longer.clone());
        let kept = before.iter().all(|old| after.contains(old));
        assert_eq!(kept, others_keep_their_streams, "{seeding:?}");
    }
}
// ANCHOR_END: insertion

// ANCHOR: continuity
#[test]
fn bevy_prng_draws_the_numbers_of_volume_1() {
    // Volume 1 seeded `chacha20::ChaCha8Rng` with `seed_from_u64`; bevy_prng's
    // component wraps the same generator, so the same seed gives the same
    // numbers.
    let mut volume_1 = chacha20::ChaCha8Rng::seed_from_u64(42);
    let mut volume_2 = ChaCha8Rng::seed_from_u64(42);
    for _ in 0..1000 {
        assert_eq!(volume_1.next_u64(), volume_2.next_u64());
    }
    // Volume 1's `set_stream` works on the inner generator before wrapping it.
    let with_stream = || {
        let mut inner = chacha20::ChaCha8Rng::seed_from_u64(42);
        inner.set_stream(17);
        inner
    };
    let mut wrapped = ChaCha8Rng::from(with_stream());
    assert_eq!(with_stream().next_u64(), wrapped.next_u64());
}
// ANCHOR_END: continuity

#[test]
fn lognormal_cycle_times_have_the_requested_mean_and_cv() {
    let mut rng = stream_rng(1, "test", "cycle_time");
    let distribution = LogNormal::from_mean_cv(45.0, 0.2).unwrap();
    let samples: Vec<f64> = (0..200_000)
        .map(|_| distribution.sample(&mut rng))
        .collect();
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let variance =
        samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / samples.len() as f64;
    assert!((mean - 45.0).abs() < 0.1, "mean was {mean}");
    assert!((variance.sqrt() / mean - 0.2).abs() < 0.005);
    assert!(samples.iter().all(|&x| x > 0.0));
    // And the stream is reproducible.
    let mut again = stream_rng(1, "test", "cycle_time");
    assert_eq!(distribution.sample(&mut again), samples[0]);
    let _: f64 = again.random();
}

#[test]
fn threads_change_nothing_but_the_speed() {
    let multithreaded = RunOptions {
        multithreaded: true,
        ..short_run(None)
    };
    for seeding in [Seeding::KeyedOnNames, Seeding::ForkInLineOrder] {
        assert_eq!(
            run_line(setup(5, seeding), &multithreaded),
            run_line(setup(5, seeding), &short_run(None)),
            "{seeding:?}"
        );
    }
}

#[test]
fn replications_come_back_in_the_order_of_their_setups() {
    let setups: Vec<LineSetup> = (1..=6)
        .map(|run_seed| setup(run_seed, Seeding::KeyedOnNames))
        .collect();
    let one_by_one: Vec<RunResult> = setups
        .iter()
        .map(|setup| run_line(setup.clone(), &short_run(None)))
        .collect();
    assert_eq!(run_replications(&setups, &short_run(None)), one_by_one);
}

#[test]
fn the_warm_up_is_left_out_of_the_result() {
    let run = |warmup_hours, hours| {
        let options = RunOptions {
            warmup_hours,
            hours,
            ..short_run(None)
        };
        run_line(setup(3, Seeding::KeyedOnNames), &options)
    };
    let (first_hour, two_hours, second_hour) = (run(0, 1), run(0, 2), run(1, 1));
    assert_eq!(second_hour.hours, 1.0);
    assert_eq!(
        second_hour.completed,
        two_hours.completed - first_hour.completed
    );
    for ((first, both), second) in first_hour
        .stations
        .iter()
        .zip(&two_hours.stations)
        .zip(&second_hour.stations)
    {
        assert_eq!(second.name, both.name);
        assert_eq!(second.cycles, both.cycles - first.cycles);
        assert_eq!(second.failures, both.failures - first.failures);
    }
}
