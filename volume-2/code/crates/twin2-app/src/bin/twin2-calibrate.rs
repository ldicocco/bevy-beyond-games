// harness: headless timeout=900 args="--plant line1-fast --hours 0.25 --seeds 4"
//! Calibrates the discrete mode from the physical one (Volume 2, Chapter
//! 11). The physical mode runs the plant's line with the robot cell after it
//! for several seeds and measures the cell: how long a finished part rides the
//! exit belt before the cell can take it, and how long the cell needs per
//! part. The fit becomes the line file's `[cell]` table, which gives the
//! discrete mode a model of the cell. Then the
//! discrete mode runs the same seeds without the cell and with it, and the
//! table compares the three.
//!
//! Run with: `cargo run -p twin2-app --bin twin2-calibrate -- --plant line1-fast`
//! Options:  `--hours H` per seed (default 1), `--seeds N` (default 8),
//!           `--out FILE` writes the plant's line file with the `[cell]`
//!           table to FILE

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use std::collections::HashMap;
use twin2_app::{add_physics, load_plant, summary};
use twin2_control::prelude::*;
use twin2_core::prelude::*;

use twin2_physics::avian3d::prelude::CollidingEntities;
use twin2_physics::cell::{PickPlaceCell, Sequence, Step, position};
use twin2_physics::robot_cell::Finished;
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::Reading;

/// Steps of the twin per `app.update()`.
const STEPS_PER_UPDATE: u32 = 256;

struct Options {
    plant: String,
    hours: f64,
    seeds: u64,
    out: Option<PathBuf>,
}

fn options() -> Options {
    let mut options = Options {
        plant: "line1-fast".into(),
        hours: 1.0,
        seeds: 8,
        out: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .unwrap_or_else(|| panic!("{flag} needs a value"));
        match flag.as_str() {
            "--plant" => options.plant = value,
            "--hours" => options.hours = value.parse().expect("--hours: a number"),
            "--seeds" => options.seeds = value.parse().expect("--seeds: a number"),
            "--out" => options.out = Some(PathBuf::from(value)),
            _ => panic!("unknown option {flag}"),
        }
    }
    options
}

/// What one run of the line did.
#[derive(Default)]
struct Run {
    throughput: f64,
    lead_time_min: f64,
    wip: f64,
    last_blocked: f64,
    /// The robot cell's transit and service times, physical runs only.
    transits: Vec<f64>,
    services: Vec<f64>,
    wall: Duration,
}

// ANCHOR: service_times
/// What the calibration measures of the robot cell, in the physical mode.
#[derive(Resource, Default)]
struct CellTimes {
    /// For each finished part: from the moment it left the line to the
    /// moment the barrier at the pick spot first saw it.
    transits: Vec<f64>,
    /// For each part the cell took: from the moment its sequence left
    /// `WaitPart` for `Down` to the moment the arm, sent back to the pick
    /// spot, reported itself there, ready for the next part, or started on
    /// a part that was already waiting.
    services: Vec<f64>,
    left_line: HashMap<Entity, f64>,
    started_s: Option<f64>,
    last: Option<Step>,
}

fn measure_cell(
    line: Single<&SimClock, With<ProductionLine>>,
    cells: Query<(&PickPlaceCell, &Sequence)>,
    readings: Query<&Reading>,
    barriers: Query<&CollidingEntities>,
    new_parts: Query<Entity, Added<Finished>>,
    mut times: ResMut<CellTimes>,
) {
    let now = line.now_s;
    for part in &new_parts {
        times.left_line.insert(part, now);
    }
    let Some((cell, sequence)) = cells.iter().next() else {
        return;
    };
    if let Ok(at_pick) = barriers.get(cell.pick_barrier) {
        for part in at_pick.iter() {
            if let Some(left) = times.left_line.remove(part) {
                times.transits.push(now - left);
            }
        }
    }
    match (times.last, sequence.step) {
        // A pick starts. If the last one has not ended yet, the arm came
        // back to a part that was already waiting: this start is its end.
        (Some(Step::WaitPart), Step::Down) => {
            if let Some(started) = times.started_s.take() {
                times.services.push(sequence.since_s - started);
            }
            times.started_s = Some(sequence.since_s);
        }
        (_, Step::Fault) => times.started_s = None,
        _ => {}
    }
    if let (Step::WaitPart, Some(started)) = (sequence.step, times.started_s)
        && let Ok(arm) = readings.get(cell.signals.arm)
        && arm.value.to_f64() == position::PICK
    {
        times.services.push(arm.at_s - started);
        times.started_s = None;
    }
    times.last = Some(sequence.step);
}
// ANCHOR_END: service_times

/// One run of `config` with `seed`, in the physical mode or not.
fn run(config: &LineConfig, seed: u64, hours: f64, physical: bool) -> Run {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        StatesPlugin,
        TwinCorePlugin {
            config: Some(LineConfig {
                seed,
                ..config.clone()
            }),
            ..default()
        },
        TwinControlPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE))
    .init_resource::<CellTimes>();
    add_physics(&mut app, physical).expect("a build with the physical mode");
    if physical {
        app.add_systems(FixedPostUpdate, measure_cell);
    }
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    let started = Instant::now();
    let target_s = hours * 3600.0;
    while run_time_s(app.world()) < target_s {
        app.update();
    }
    let wall = started.elapsed();
    let world = app.world_mut();
    let kpis = line_state::<LineKpis>(world).clone();
    let mut stations = world.query::<(&Station, &StationStats)>();
    let last = stations
        .iter(world)
        .max_by_key(|(station, _)| station.index)
        .map_or(0.0, |(_, stats)| stats.blocked_s);
    Run {
        throughput: kpis.throughput_per_hour,
        lead_time_min: kpis.avg_lead_time_min,
        wip: kpis.avg_wip,
        last_blocked: last / kpis.sim_seconds,
        transits: std::mem::take(&mut world.resource_mut::<CellTimes>().transits),
        services: std::mem::take(&mut world.resource_mut::<CellTimes>().services),
        wall,
    }
}

/// Runs every seed, one after another. Several physical runs side by side
/// would compete for the one compute pool that Avian's parallel work uses,
/// and finish later than one at a time.
fn run_seeds(config: &LineConfig, options: &Options, physical: bool) -> Vec<Run> {
    (1..=options.seeds)
        .map(|seed| run(config, seed, options.hours, physical))
        .collect()
}

fn main() -> AppExit {
    let options = options();
    // The plant's files, loaded once, as the batch runs of `twin2-headless`.
    let mut loader = App::new();
    loader.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: options.plant.clone(),
            seed: None,
        },
    ));
    loader.finish();
    loader.cleanup();
    if let Err(errors) = load_plant(&mut loader) {
        for error in errors {
            eprintln!("{error}");
        }
        return AppExit::error();
    }
    let config = loader.world().resource::<LineConfig>().clone();
    println!(
        "Plant {}: {}; {} seeds of {} h each",
        options.plant, config.name, options.seeds, options.hours
    );

    // ANCHOR: calibrate
    // The physical mode measures the cell: the exit belt's transit on a
    // free belt (the shortest of them), and the cell's service...
    let physical = run_seeds(&config, &options, true);
    let transits: Vec<f64> = physical.iter().flat_map(|r| r.transits.clone()).collect();
    let services: Vec<f64> = physical.iter().flat_map(|r| r.services.clone()).collect();
    let (_, _, transit, slowest) = summary(&transits);
    let (mean, sd, min, max) = summary(&services);
    let cell = CellConfig {
        transit_s: transit as f32,
        cycle_s: mean as f32,
        cycle_cv: (sd / mean) as f32,
        buffer: twin2_physics::robot_cell::EXIT_CAPACITY,
    };
    println!(
        "The exit belt, {} parts: {transit:.2} s on a free belt, up to {slowest:.2} s",
        transits.len()
    );
    println!(
        "The robot cell, {} parts: service {mean:.2} s mean, sd {sd:.2} s, \
         {min:.2} to {max:.2} s",
        services.len()
    );
    // ...and the discrete mode runs the same seeds without and with it.
    let without = run_seeds(&config, &options, false);
    let calibrated = LineConfig {
        cell: Some(cell),
        ..config.clone()
    };
    let with = run_seeds(&calibrated, &options, false);
    // ANCHOR_END: calibrate

    println!(
        "\nmode, mean of {} seeds    parts/h   lead time   WIP   last station   wall time",
        options.seeds
    );
    println!(
        "                                       [min]          blocked [%]    per run [s]"
    );
    for (label, runs) in [
        ("physical", &physical),
        ("discrete, no cell", &without),
        ("discrete, calibrated cell", &with),
    ] {
        let mean = |value: fn(&Run) -> f64| {
            runs.iter().map(value).sum::<f64>() / runs.len() as f64
        };
        let sd = summary(&runs.iter().map(|r| r.throughput).collect::<Vec<_>>()).1;
        println!(
            "{label:<27} {:>6.0} +-{sd:>3.0} {:>8.2} {:>6.1} {:>12.1} {:>14.3}",
            mean(|r| r.throughput),
            mean(|r| r.lead_time_min),
            mean(|r| r.wip),
            100.0 * mean(|r| r.last_blocked),
            mean(|r| r.wall.as_secs_f64()),
        );
    }
    // ANCHOR: write_table
    let table = format!(
        "\n# The robot cell after the line, measured in the physical mode by\n\
         # twin2-calibrate: {} parts, {} seeds of {} h.\n\
         [cell]\ntransit_s = {:.3}\ncycle_s = {:.3}\ncycle_cv = {:.3}\nbuffer = {}\n",
        services.len(),
        options.seeds,
        options.hours,
        cell.transit_s,
        cell.cycle_s,
        cell.cycle_cv,
        cell.buffer
    );
    print!("{table}");
    if let Some(out) = &options.out {
        let source = format!("assets/plant/{}.line.toml", options.plant);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
        let line = std::fs::read_to_string(&path).expect("the plant's line file");
        // An older `[cell]` table, and everything after it, is replaced.
        let line = line
            .split("\n# The robot cell after the line")
            .next()
            .unwrap();
        std::fs::write(out, format!("{}{table}", line.trim_end()))
            .expect("the output file");
        println!("written to {}", out.display());
    }
    // ANCHOR_END: write_table
    AppExit::Success
}
