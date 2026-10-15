// harness: headless timeout=120 args="--hours 8 --seed 42"
//! The headless digital twin: no window, no renderer, just the simulation.
//!
//! Two modes:
//! - batch (default): simulate `--hours` as fast as possible, print a KPI
//!   report and write the hourly KPIs to `--csv`;
//! - `--serve`: run at `--speed` x real time and expose the live twin over
//!   the Bevy Remote Protocol on http://127.0.0.1:15702 until `--hours`.
//!
//! Run with: `cargo run -p twin-app --bin twin-headless -- --hours 8 --seed 42`

use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::remote::{BrpResult, RemotePlugin, http::RemoteHttpPlugin};
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use serde_json::{Value, json};
use twin_app::{Args, history_csv, kpi_report};
use twin_core::prelude::*;

/// Fixed steps per `app.update()` in batch mode: one simulated hour.
const STEPS_PER_UPDATE: u32 = 7200;

fn main() -> AppExit {
    let args = Args::from_env(60.0);
    if args.serve {
        serve(&args)
    } else {
        batch(&args)
    }
}

// ANCHOR: batch
fn batch(args: &Args) -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TwinCorePlugin {
            config: args.line_config(),
        },
    ));
    // Every update pretends that STEPS_PER_UPDATE fixed timesteps of real
    // time have passed, so `FixedUpdate` runs exactly that many times.
    // The virtual clock must be allowed to advance that far in one go.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);

    // We drive the app ourselves instead of calling `app.run()`, so we
    // still own the World (and its results) when the loop ends.
    app.finish();
    app.cleanup();
    let started = Instant::now();
    let target_s = args.hours * 3600.0;
    while app.world().resource::<LineKpis>().sim_seconds < target_s {
        app.update();
    }
    let wall = started.elapsed().as_secs_f64();

    println!(
        "Simulated {} h (seed {}) in {wall:.2} s of wall time: {:.0}x real time\n",
        args.hours,
        args.seed,
        target_s / wall
    );
    print!("{}", kpi_report(app.world_mut()));
    let csv = history_csv(app.world().resource::<KpiHistory>());
    match std::fs::write(&args.csv, csv) {
        Ok(()) => println!("\nHourly KPIs written to {}", args.csv.display()),
        Err(error) => {
            eprintln!("could not write {}: {error}", args.csv.display());
            return AppExit::error();
        }
    }
    AppExit::Success
}
// ANCHOR_END: batch

// ANCHOR: serve
fn serve(args: &Args) -> AppExit {
    let target_s = args.hours * 3600.0;
    App::new()
        .add_plugins((
            // 60 updates per second of real time, like a display would do.
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
                Duration::from_secs_f64(1.0 / 60.0),
            )),
            StatesPlugin,
            TwinCorePlugin {
                config: args.line_config(),
            },
            RemotePlugin::default().with_method_main("twin/kpis", kpis_method),
            RemoteHttpPlugin::default(),
        ))
        .insert_resource(SimSpeed(args.speed))
        .add_systems(Last, move |world: &mut World| {
            if world.resource::<LineKpis>().sim_seconds >= target_s {
                print!("{}", kpi_report(world));
                world.write_message(AppExit::Success);
            }
        })
        .run()
}

/// A custom BRP method: a compact JSON summary for external dashboards.
fn kpis_method(
    In(_params): In<Option<Value>>,
    kpis: Res<LineKpis>,
    state: Res<State<SimState>>,
    stations: Query<(&Name, &StationStatus)>,
) -> BrpResult {
    let statuses: serde_json::Map<String, Value> = stations
        .iter()
        .map(|(name, status)| (name.to_string(), json!(format!("{status:?}"))))
        .collect();
    Ok(json!({
        "sim_hours": kpis.sim_seconds / 3600.0,
        "state": format!("{:?}", state.get()),
        "throughput_per_hour": kpis.throughput_per_hour,
        "wip": kpis.wip,
        "line_oee": kpis.line_oee,
        "stations": statuses,
    }))
}
// ANCHOR_END: serve
