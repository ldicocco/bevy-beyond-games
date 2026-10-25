// harness: headless timeout=120 args="--hours 8 --seed 7"
//! The engineering tool without a window: the twin as Volume 2's
//! `twin2-headless` runs it, with this volume's command layer, as a batch
//! run or as a server.
//!
//! A batch run (the default) runs `--hours` flat out and prints Volume 2's
//! report, and writes the hourly KPIs as CSV: with the model untouched, both
//! are Volume 2's, number for number. `--serve` runs the twin in scaled real
//! time and serves it over BRP on localhost, with the methods `twin/status`
//! and `twin/command` (a console line, as the local user, who holds control),
//! read-only with `--read-only`; builds with `dev-tools` add
//! `bevy_brp_extras`.
//!
//! Run with: `cargo run -p twin2-studio --bin twin2-studio-headless`
//! Options:  `-- --plant line1 --seed 7 --hours 8 --csv FILE`,
//!           `--serve --speed 60 [--read-only]`

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::{ScheduleRunnerPlugin, TerminalCtrlCHandlerPlugin};
use bevy::prelude::*;
use twin2_app::{history_csv, kpi_report};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_studio::lines::kpi_lines;
use twin2_studio::remote::RemoteTwinPlugin;
use twin2_studio::{PLANT_ASSETS, batch_app, run_batch};

struct Options {
    plant: String,
    seed: Option<u64>,
    hours: f64,
    csv: PathBuf,
    serve: bool,
    speed: f64,
    read_only: bool,
}

fn options() -> Result<Options, String> {
    let mut out = Options {
        plant: "line1".into(),
        seed: None,
        hours: 8.0,
        csv: PathBuf::from("twin2_studio_kpis.csv"),
        serve: false,
        speed: 60.0,
        read_only: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--serve" => out.serve = true,
            "--read-only" => out.read_only = true,
            _ => {
                let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
                match flag.as_str() {
                    "--plant" => out.plant = value.clone(),
                    "--seed" => {
                        out.seed = Some(
                            value.parse().map_err(|_| format!("{flag}: {value}"))?,
                        )
                    }
                    "--hours" => {
                        out.hours =
                            value.parse().map_err(|_| format!("{flag}: {value}"))?
                    }
                    "--speed" => {
                        out.speed =
                            value.parse().map_err(|_| format!("{flag}: {value}"))?
                    }
                    "--csv" => out.csv = PathBuf::from(&value),
                    _ => return Err(format!("unknown option {flag}")),
                }
            }
        }
    }
    Ok(out)
}

fn main() -> AppExit {
    let options = match options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    };
    if options.serve {
        serve(&options)
    } else {
        batch(&options)
    }
}

// ANCHOR: batch
fn batch(options: &Options) -> AppExit {
    let mut app = batch_app(&options.plant, options.seed, true);
    app.add_plugins(TerminalCtrlCHandlerPlugin);
    let wall = match run_batch(&mut app, options.hours) {
        Ok(wall) => wall,
        Err(errors) => {
            eprintln!("the plant could not be loaded:");
            errors.iter().for_each(|e| eprintln!("  {e}"));
            return AppExit::error();
        }
    };
    let seed = app.world().resource::<LineConfig>().seed;
    println!(
        "Simulated {} h of {} (seed {seed}) in {:.2} s of wall time\n",
        options.hours,
        options.plant,
        wall.as_secs_f64()
    );
    print!("{}", kpi_report(app.world_mut()));
    let csv = history_csv(line_state::<KpiHistory>(app.world()));
    if let Err(error) = std::fs::write(&options.csv, csv) {
        eprintln!("could not write {}: {error}", options.csv.display());
        return AppExit::error();
    }
    println!("\nHourly KPIs written to {}", options.csv.display());
    AppExit::Success
}
// ANCHOR_END: batch

// ANCHOR: serve
fn serve(options: &Options) -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / 60.0,
        ))),
        TerminalCtrlCHandlerPlugin,
        AssetPlugin {
            file_path: PLANT_ASSETS.into(),
            ..default()
        },
        bevy::state::app::StatesPlugin,
        TwinCorePlugin::default().with_speed(options.speed),
        twin2_scenarios::TwinScenariosPlugin {
            plant: options.plant.clone(),
            seed: options.seed,
        },
        twin2_control::TwinControlPlugin,
        LocalCommandsPlugin {
            name: "server".into(),
            role: Role::Engineer,
            control: true,
        },
        RemoteTwinPlugin {
            read_only: options.read_only,
        },
    ))
    .add_systems(
        Update,
        report_every_minute.run_if(in_state(AppState::Ready)),
    );
    println!(
        "serving {} over BRP on 127.0.0.1:15702 at {}x{}",
        options.plant,
        options.speed,
        if options.read_only { ", read-only" } else { "" }
    );
    app.run()
}

/// One line of KPIs per minute of wall time.
fn report_every_minute(world: &mut World) {
    let elapsed = world.resource::<Time<Real>>().elapsed_secs_f64();
    let next = world.get_resource::<NextReport>().map_or(0.0, |n| n.0);
    if elapsed >= next {
        world.insert_resource(NextReport(elapsed + 60.0));
        if let Some(line) = kpi_lines(world).first() {
            println!("{line}");
        }
    }
}

#[derive(Resource)]
struct NextReport(f64);
// ANCHOR_END: serve
