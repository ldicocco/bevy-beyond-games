// harness: headless
//! A three-station line with one random stream per purpose (`bevy_rand`).
//!
//! Part 1 runs the line with Bevy's multithreaded executor, again, and under
//! eight shuffled system orders: the results are identical. Part 2 inserts a
//! station in the middle of the line under two seeding schemes and shows
//! which stations end up with different streams.
//!
//! Run with: `cargo run -p ch02-randomness --example ch02_streams`

use bevy::prelude::*;
use bevy_rand::prelude::*;
use ch02_randomness::line::*;
use ch02_randomness::seeds::global_seed;

const RUN_SEED: u64 = 7;

fn main() {
    println!("== one stream per purpose, under different schedules ==");
    same_results_under_any_schedule();
    println!("\n== inserting Deburr between Saw and Mill ==");
    insert_a_station();
}

// ANCHOR: schedules
fn same_results_under_any_schedule() {
    let setup = LineSetup {
        run_seed: RUN_SEED,
        seeding: Seeding::KeyedOnNames,
        stations: demo_line(),
    };
    let multithreaded = RunOptions {
        multithreaded: true,
        ..default()
    };
    let reference = run_line(setup.clone(), &multithreaded);
    print_result(&reference);

    let again = run_line(setup.clone(), &multithreaded);
    println!(
        "multithreaded executor, second run: {}",
        same(&again, &reference)
    );

    let shuffled: Vec<RunResult> = (1..=8)
        .map(|shuffle_seed| {
            let options = RunOptions {
                shuffle_seed: Some(shuffle_seed),
                ..default()
            };
            run_line(setup.clone(), &options)
        })
        .collect();
    let identical = shuffled.iter().filter(|r| **r == reference).count();
    println!("one thread, shuffle seeds 1 to 8:    {identical} of 8 identical");
}
// ANCHOR_END: schedules

fn same(a: &RunResult, b: &RunResult) -> &'static str {
    if a == b { "identical" } else { "different" }
}

fn print_result(result: &RunResult) {
    println!(
        "run seed {RUN_SEED}, streams keyed on names, {} h after a 1 h warm-up",
        result.hours
    );
    println!("station  cycles  scrapped  failures  busy  down");
    for station in &result.stations {
        let percent = |seconds: f64| 100.0 * seconds / (result.hours * 3600.0);
        println!(
            "{:<7} {:>7} {:>9} {:>9} {:>4.0}% {:>4.0}%",
            station.name,
            station.cycles,
            station.scrapped,
            station.failures,
            percent(station.busy_s),
            percent(station.down_s),
        );
    }
    println!(
        "line: {} good parts, {:.1} per hour, {:.2} parts in progress on average",
        result.completed, result.throughput_per_hour, result.average_wip
    );
}

// ANCHOR: insert
fn insert_a_station() {
    let three = demo_line();
    let mut four = demo_line();
    four.insert(1, deburr_station());

    let schemes = [Seeding::ForkInLineOrder, Seeding::KeyedOnNames];
    let before: Vec<_> = schemes.map(|s| first_cycle_times(s, &three)).into();
    let after: Vec<_> = schemes.map(|s| first_cycle_times(s, &four)).into();

    println!("first cycle time drawn by each station, in seconds");
    println!("          forked in line order      keyed on names");
    println!("station   3 stations  4 stations    3 stations  4 stations");
    for spec in &four {
        let mut row = format!("{:<8}", spec.name);
        for (before, after) in before.iter().zip(&after) {
            let old = before.iter().find(|(name, _)| *name == spec.name);
            let new = after.iter().find(|(name, _)| *name == spec.name);
            let old_text = old.map_or("-".to_string(), |(_, s)| format!("{s:.2}"));
            let changed = matches!((old, new), (Some(o), Some(n)) if o.1 != n.1);
            let new_text =
                format!("{:.2}{}", new.unwrap().1, if changed { " *" } else { "" });
            row += &format!("{old_text:>12}{new_text:>12}  ");
        }
        println!("{}", row.trim_end());
    }
    println!("* a different stream than before the insertion");
}

/// Builds the line (without running it) and draws each station's first cycle
/// time from a copy of its cycle-time stream.
fn first_cycle_times(seeding: Seeding, stations: &[StationSpec]) -> Vec<(String, f64)> {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(RUN_SEED)),
        LinePlugin(LineSetup {
            run_seed: RUN_SEED,
            seeding,
            stations: stations.to_vec(),
        }),
    ));
    app.world_mut().run_schedule(Startup);

    let world = app.world_mut();
    let mut query = world.query::<(&Name, &Station, &StationParams, &CycleTimeRng)>();
    let mut rows: Vec<_> = query.iter(world).collect();
    rows.sort_by_key(|(_, station, ..)| station.index);
    rows.into_iter()
        .map(|(name, _, params, rng)| {
            let mut copy = rng.0.clone();
            (name.to_string(), sample_cycle(&mut copy, params))
        })
        .collect()
}
// ANCHOR_END: insert
