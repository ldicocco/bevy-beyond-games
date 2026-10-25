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
//! read-only with `--read-only`; and it serves operators in windows elsewhere
//! (`twin2-studio --connect 127.0.0.1:5720 --name Omar --role operator`) on
//! `--port` (5720), whose identities come from their connect tokens (Chapter
//! 14). The server's own user, which BRP's commands act as, takes control
//! like anyone else. `bevy_brp_extras` needs a window, so the window has it,
//! in builds with `dev-tools`.
//!
//! Run with: `cargo run -p twin2-studio --bin twin2-studio-headless`
//! Options:  `-- --plant line1 --seed 7 --hours 8 --csv FILE`,
//!           `--serve --speed 60 [--read-only] [--port 5720]`

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use bevy::app::{ScheduleRunnerPlugin, TerminalCtrlCHandlerPlugin};
use bevy::prelude::*;
use twin2_app::{history_csv, kpi_report};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_net::prelude::{TwinProtocolPlugin, TwinServerPlugin, start_server};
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
    port: u16,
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
        port: twin2_net::PORT,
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
                    "--port" => {
                        out.port =
                            value.parse().map_err(|_| format!("{flag}: {value}"))?
                    }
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
        // The server's own user, for BRP: an engineer who takes control
        // like any operator.
        LocalCommandsPlugin {
            name: "server".into(),
            role: Role::Engineer,
            control: false,
        },
        RemoteTwinPlugin {
            read_only: options.read_only,
            extras: false,
        },
        // Operators in windows elsewhere (Chapter 14).
        TwinProtocolPlugin,
        TwinServerPlugin,
    ))
    .add_systems(
        Update,
        report_every_minute.run_if(in_state(AppState::Ready)),
    );
    let port = options.port;
    app.add_systems(Startup, move |world: &mut World| {
        let public = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
        if let Err(error) = start_server(world, port, public) {
            error!("cannot serve operators on port {port}: {error}");
        }
    });
    println!(
        "serving {} at {}x: operators on port {port}, BRP on 127.0.0.1:15702{}",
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
