// harness: headless timeout=120 args="--hours 8 --seed 42"
//! The headless digital twin: no window, no renderer, just the simulation.
//!
//! The line comes from the plant's files (`--plant`, default `line1`; see
//! `assets/plants/`), loaded before anything runs. Two modes:
//! - batch (default): simulate `--hours` as fast as possible, print a KPI
//!   report and write the hourly KPIs to `--csv`;
//! - `--serve`: run at `--speed` x real time and expose the live twin over
//!   the Bevy Remote Protocol on http://127.0.0.1:15702 until `--hours` (in
//!   builds with the feature `brp`, the default; not in `twin2-edge`).
//!
//! In a terminal, both modes show a live dashboard (Volume 2, Chapter 15)
//! and print the same report when it closes; with their output in a pipe or
//! a file, or with `--report`, they print only the report. Dashboard keys:
//! Space pauses and resumes, N runs to the next full hour while paused (batch
//! mode), Tab switches between throughput and failures, Q stops and reports.
//!
//! Saved scenarios (Volume 2, Chapter 3): `--scenario FILE` starts from a
//! saved state instead of an empty line and runs `--hours` more; `--save
//! FILE` saves the state when the run ends; `--branches N` with `--scenario`
//! runs N branches of `--hours` from the scenario and summarizes them. With
//! `--serve`, BRP clients save and load with `twin/save` and `twin/load`.
//!
//! Run with: `cargo run -p twin2-app --bin twin2-headless -- --hours 8 --seed 42`
//! Options:  `-- --plant line1-mill2` (another plant), `--csv PATH`, `--serve`,
//!           `--report`, `--frames HOURS,...` (print the dashboard at those
//!           simulated hours as text), `--size COLSxROWS` (for `--frames`),
//!           `--scenario FILE`, `--save FILE`, `--branches N`,
//!           `--record-signals FILE.csv|FILE.mcap` (record the twin's
//!           signals), `--replay-signals FILE.csv|FILE.mcap` (feed its
//!           sensors from a recording), `--shadow` (compare the cycle times
//!           the plant measured with the model's; Volume 2, Chapter 17)
//!
//! The twin as a machine on the network (Volume 2, Chapter 13), with
//! `--serve`: `--opcua ADDR` (an OPC UA server), `--modbus ADDR` (Modbus TCP,
//! `--modbus-watchdog S`), `--mqtt HOST:PORT` (publish through a broker,
//! `--mqtt-root ROOT`, default `twin`; `--mqtt-qos 1` for values that a
//! bridge must keep while its uplink is down, Chapter 16);
//! `--print-register-map` prints the plant's Modbus register map and exits.
//!
//! The physical mode (Volume 2, Chapter 8): `--physical` runs the line with
//! its conveyors as belts in Avian and its parts as bodies, at 64 steps per
//! simulated second, in batch runs and with `--serve`. `--obstacle-at MIN`
//! lays an obstacle across the first belt after MIN simulated minutes, and
//! the report lists what the line's watch found (Chapter 10).
//!
//! ESP32 nodes on the real line (Volume 2, Chapter 14), with `--serve`:
//! `--node NAME@LINK` (repeatable; `LINK` is `serial:PATH`, `usb`,
//! `pty:PATH`, `mqtt:HOST:PORT` or `sim`) feeds the twin's sensors whose
//! tag map addresses are the node's (`NAME/<point>`); with `--shadow`, the
//! stations they measure are compared with the model (try `--plant
//! line1-node --node line1-mill@sim --shadow`).
//!
//! Virtual commissioning (Volume 2, Chapter 19), with `--serve --physical`
//! and a plant whose robot cell is under outside control (`--plant
//! line1-commissioning`): a PLC runs the cell through `--modbus`, or
//! `--cell-node LINK` (`serial:PATH`, `usb`, `pty:PATH` or `sim`) puts the
//! ESP32 that controls the cell in the loop.

use std::collections::VecDeque;
use std::io::IsTerminal;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::app::TerminalCtrlCHandlerPlugin;
use bevy::prelude::*;
#[cfg(feature = "brp")]
use bevy::remote::{BrpError, BrpResult, RemotePlugin, http::RemoteHttpPlugin};
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
#[cfg(feature = "brp")]
use serde_json::{Value, json};
use twin2_app::dashboard::{
    DashboardRun, TwinDashboardPlugin, line_paused, release_terminal, render_frame,
};
use twin2_app::in_the_loop::add_cell_node;
use twin2_app::nodes::{add_nodes, describe_nodes, nodes_report};
use twin2_app::protocols::{
    add_protocols, describe_register_map, protocols_report, serving,
};
use twin2_app::shadow::{ShadowPlugin, shadow_report};
use twin2_app::signal_files::{add_signal_files, finish_signal_files};
use twin2_app::{
    Args, add_obstacle, add_physics, describe_scenario, history_csv, jam_alarms,
    kpi_report, load_plant, run_until_exit, start_from_scenario, summary, tote_report,
};
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;

/// Fixed steps per `app.update()` in a plain batch run: one simulated hour.
const STEPS_PER_UPDATE: u32 = 7200;
/// Simulated time per update under the dashboard: short enough for keys and
/// redraws to stay responsive, long enough to keep the overhead small.
const DASHBOARD_CHUNK_S: f64 = 300.0;

fn main() -> AppExit {
    let args = Args::from_env(60.0);
    if args.print_register_map {
        print_register_map(&args)
    } else if args.protocols.any() && !args.serve {
        eprintln!(
            "--opcua, --modbus and --mqtt need --serve: a batch run is too fast for clients"
        );
        AppExit::error()
    } else if !args.nodes.is_empty() && !args.serve {
        eprintln!("--node needs --serve: a node runs on the wall clock");
        AppExit::error()
    } else if args.cell_node.is_some() && !(args.serve && args.physical) {
        eprintln!("--cell-node needs --serve and --physical: the cell is a mechanism");
        AppExit::error()
    } else if args.branches > 0 {
        branches(&args)
    } else if args.serve {
        serve(&args)
    } else {
        batch(&args)
    }
}

// ANCHOR: headless_output
/// Where a run shows its progress.
enum Output {
    /// Only the final report: a pipe, a file, a CI job, a service.
    Report,
    /// A live dashboard: standard output is a terminal.
    Dashboard,
    /// The dashboard at the given simulated hours, printed as text.
    Frames(Vec<f64>),
}

impl Output {
    fn choose(args: &Args) -> Self {
        if !args.frames.is_empty() {
            Output::Frames(args.frames.clone())
        } else if args.report || !std::io::stdout().is_terminal() {
            Output::Report
        } else {
            Output::Dashboard
        }
    }
}
// ANCHOR_END: headless_output

// ANCHOR: batch
fn batch(args: &Args) -> AppExit {
    let output = Output::choose(args);
    // Updated once the start is known (a scenario starts further on).
    let target_s = args.hours * 3600.0;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        // SIGINT, SIGTERM and SIGHUP end the run cleanly, with its report.
        TerminalCtrlCHandlerPlugin,
        // Headless apps add the asset plugin themselves (Volume 1, Ch. 16).
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        args.scenarios(),
        // The stations' rules, built in or in files (Volume 2, Chapter 4).
        TwinControlPlugin,
    ));
    // `--physical`: belts and parts in Avian (Volume 2, Chapter 8), and
    // `--obstacle-at` (Chapter 10).
    if let Err(error) =
        add_physics(&mut app, args.physical).and_then(|()| add_obstacle(&mut app, args))
    {
        eprintln!("{error}");
        return AppExit::error();
    }
    // Every update pretends that STEPS_PER_UPDATE fixed timesteps of real
    // time have passed, so `FixedUpdate` runs exactly that many times. The
    // dashboard replaces this with shorter chunks, and none while paused.
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    // ANCHOR: signal_files
    // `--record-signals`, `--replay-signals` (Volume 2, Chapters 6 and 17),
    // and `--shadow` (Chapter 17).
    let record = args.record_signals.as_deref();
    let replay = args.replay_signals.as_deref();
    if let Err(error) = add_signal_files(&mut app, record, replay) {
        eprintln!("{error}");
        return AppExit::error();
    }
    if args.shadow {
        app.add_plugins(ShadowPlugin);
    }
    // ANCHOR_END: signal_files
    if !matches!(output, Output::Report) {
        app.add_plugins(TwinDashboardPlugin {
            target_s: Some(target_s),
            chunk_s: Some(DASHBOARD_CHUNK_S),
            terminal: matches!(output, Output::Dashboard),
        });
    }

    // We drive the app ourselves instead of calling `app.run()`, so we
    // still own the World (and its results) when the loop ends. The plant
    // is loaded first; the virtual clock stands still until it is.
    app.finish();
    app.cleanup();
    let loading = Instant::now();
    if let Err(errors) = load_plant(&mut app) {
        release_terminal(app.world_mut());
        print_load_errors(&errors);
        return AppExit::error();
    }
    let config = app.world().resource::<LineConfig>();
    let mut plant = format!(
        "Plant {}: {}, {} stations, loaded in {:.2} s",
        args.plant,
        config.name,
        config.stations.len(),
        loading.elapsed().as_secs_f64()
    );
    if args.physical {
        plant += "\nPhysical mode: conveyors as belts in Avian, 64 steps/s";
    }
    let seed = config.seed;
    // ANCHOR: from_scenario
    // `--scenario`: a saved state replaces the line the files built, as a
    // new run, and the run goes on for `--hours` from there (Chapter 3).
    let mut start_s = 0.0;
    if let Some(path) = &args.scenario {
        match start_from_scenario(app.world_mut(), path) {
            Ok(info) => {
                plant = format!("{plant}\n{}", describe_scenario(path, &info));
                start_s = info.run_time_s;
            }
            Err(error) => {
                release_terminal(app.world_mut());
                eprintln!("{}: {error}", path.display());
                return AppExit::error();
            }
        }
    }
    let target_s = start_s + args.hours * 3600.0;
    if let Some(mut run) = app.world_mut().get_resource_mut::<DashboardRun>() {
        run.target_s = Some(target_s);
    }
    // ANCHOR_END: from_scenario
    // In a terminal, the dashboard owns the screen until the run is over.
    if !matches!(output, Output::Dashboard) {
        println!("{plant}");
    }
    // The step comes from the configuration. The virtual clock must be
    // allowed to advance STEPS_PER_UPDATE steps in one go.
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);

    let started = Instant::now();
    let exit = match &output {
        Output::Report => run_flat_out(&mut app, target_s),
        Output::Dashboard => run_dashboard(&mut app),
        Output::Frames(hours) => print_frames(&mut app, target_s, hours, args.size),
    };
    let wall = match app.world().get_resource::<DashboardRun>() {
        Some(run) if run.reached_at.is_some() => run.wall(),
        _ => started.elapsed(),
    };
    if matches!(output, Output::Dashboard) {
        release_terminal(app.world_mut());
        println!("{plant}");
    }

    // The time this process simulated (a scenario started further on).
    let sim_s = run_time_s(app.world()) - start_s;
    println!(
        "Simulated {} h (seed {seed}) in {:.2} s of wall time: {:.0}x real time\n",
        sim_s / 3600.0,
        wall.as_secs_f64(),
        sim_s / wall.as_secs_f64()
    );
    print!("{}", kpi_report(app.world_mut()));
    if let Some(totes) = tote_report(app.world_mut()) {
        print!("\n{totes}");
    }
    if args.obstacle_at_min.is_some() {
        println!("\nThe line's watch:");
        for alarm in jam_alarms(app.world()) {
            println!("{alarm}");
        }
    }
    let csv = history_csv(line_state::<KpiHistory>(app.world()));
    match std::fs::write(&args.csv, csv) {
        Ok(()) => println!("\nHourly KPIs written to {}", args.csv.display()),
        Err(error) => {
            eprintln!("could not write {}: {error}", args.csv.display());
            return AppExit::error();
        }
    }
    match finish_signal_files(app.world_mut()) {
        Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    }
    if args.shadow {
        println!();
        shadow_report(app.world_mut())
            .iter()
            .for_each(|line| println!("{line}"));
    }
    if let Some(path) = &args.save
        && let Err(error) = save_paused(app.world_mut(), path)
    {
        eprintln!("could not save {}: {error}", path.display());
        return AppExit::error();
    }
    exit
}

// ANCHOR: save_paused
/// `--save`: pauses the line, so the scenario comes back paused, and saves.
fn save_paused(world: &mut World, path: &Path) -> Result<(), ScenarioError> {
    let mut lines = world.query_filtered::<&mut RunState, With<ProductionLine>>();
    for mut run_state in lines.iter_mut(world) {
        *run_state = RunState::Paused;
    }
    let name = path.file_name().map_or(String::new(), |f| {
        f.to_string_lossy().trim_end_matches(".scn.ron").to_string()
    });
    let info = save_scenario(world, path, &name, "saved by twin2-headless")?;
    println!(
        "Scenario saved to {}: run {} at {:.1} h, format {}",
        path.display(),
        info.run,
        info.run_time_s / 3600.0,
        info.format
    );
    Ok(())
}
// ANCHOR_END: save_paused

/// The plain batch run: an hour per update until the target, or a signal.
fn run_flat_out(app: &mut App, target_s: f64) -> AppExit {
    while run_time_s(app.world()) < target_s {
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
    }
    AppExit::Success
}
// ANCHOR_END: batch

// ANCHOR: run_dashboard
/// The batch run under the dashboard: flat out while the line runs, at a
/// relaxed 50 updates per second while it is paused or finished (there is
/// nothing to simulate, only keys to read), until Q, Ctrl+C or a signal.
fn run_dashboard(app: &mut App) -> AppExit {
    app.world_mut().resource_mut::<DashboardRun>().started = Instant::now();
    loop {
        let started = Instant::now();
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        if line_paused(app.world_mut()) {
            std::thread::sleep(
                Duration::from_millis(20).saturating_sub(started.elapsed()),
            );
        }
    }
}
// ANCHOR_END: run_dashboard

// ANCHOR: print_frames
/// Runs like the plain batch, and prints the dashboard as text when the
/// run reaches each of `hours`.
fn print_frames(
    app: &mut App,
    target_s: f64,
    hours: &[f64],
    size: (u16, u16),
) -> AppExit {
    app.world_mut().resource_mut::<DashboardRun>().started = Instant::now();
    let mut pending = hours.to_vec();
    pending.sort_by(f64::total_cmp);
    let mut pending = VecDeque::from(pending);
    loop {
        let sim_s = run_time_s(app.world());
        while let Some(hour) = pending.pop_front_if(|hour| sim_s >= *hour * 3600.0) {
            println!("After {hour} h:");
            print!("{}", render_frame(app.world_mut(), size.0, size.1));
        }
        if sim_s >= target_s {
            return AppExit::Success;
        }
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
    }
}
// ANCHOR_END: print_frames

fn print_load_errors(errors: &[String]) {
    eprintln!("the plant could not be loaded:");
    for error in errors {
        eprintln!("  {error}");
    }
}

// ANCHOR: serve
fn serve(args: &Args) -> AppExit {
    let target_s = args.hours * 3600.0;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TerminalCtrlCHandlerPlugin,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default().with_speed(args.speed),
        args.scenarios(),
        TwinControlPlugin,
        RemoteTwinPlugin,
    ))
    .add_systems(
        OnEnter(AppState::Failed),
        |mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::error());
        },
    )
    .add_systems(
        Last,
        move |kpis: Single<&LineKpis>, mut exit: MessageWriter<AppExit>| {
            if kpis.sim_seconds >= target_s {
                exit.write(AppExit::Success);
            }
        },
    );
    if let Err(error) =
        add_physics(&mut app, args.physical).and_then(|()| add_obstacle(&mut app, args))
    {
        eprintln!("{error}");
        return AppExit::error();
    }
    // ANCHOR: serve_protocols
    // `--opcua`, `--modbus`, `--mqtt` (Volume 2, Chapter 13).
    if let Err(error) = add_protocols(&mut app, &args.protocols, &args.plant) {
        eprintln!("{error}");
        return AppExit::error();
    }
    // ANCHOR_END: serve_protocols
    // ANCHOR: serve_nodes
    // `--node` (Volume 2, Chapter 14): nodes on the real line feed sensors.
    if let Err(error) = add_nodes(&mut app, &args.nodes, args.speed, &args.plant) {
        eprintln!("{error}");
        return AppExit::error();
    }
    // ANCHOR_END: serve_nodes
    // `--cell-node` (Volume 2, Chapter 19): the cell's controller in the loop.
    if let Some(link) = &args.cell_node
        && let Err(error) =
            add_cell_node(&mut app, link, args.speed, &args.protocols.watchdog_hold)
    {
        eprintln!("{error}");
        return AppExit::error();
    }
    // ANCHOR: serve_signal_files
    // A served twin records and replays like a batch run (Chapter 17): a
    // session with devices on its links goes into an MCAP file.
    let record = args.record_signals.as_deref();
    let replay = args.replay_signals.as_deref();
    if let Err(error) = add_signal_files(&mut app, record, replay) {
        eprintln!("{error}");
        return AppExit::error();
    }
    if args.shadow {
        app.add_plugins(ShadowPlugin);
    }
    // ANCHOR_END: serve_signal_files
    let dashboard = !args.report && std::io::stdout().is_terminal();
    if !dashboard {
        serving(app.world())
            .iter()
            .chain(&describe_nodes(app.world()))
            .for_each(|line| println!("{line}"));
    }
    // In a terminal, the live twin gets the dashboard too. Its clock runs by
    // itself here (scaled real time), so the dashboard does not pace it.
    if dashboard {
        app.add_plugins(TwinDashboardPlugin {
            target_s: Some(target_s),
            chunk_s: None,
            terminal: true,
        });
    }

    // 60 updates per second of real time, like a display would do. The loop
    // keeps the World, so the report is printed after the dashboard is gone.
    let exit = run_until_exit(&mut app, Duration::from_secs_f64(1.0 / 60.0));
    release_terminal(app.world_mut());
    let failed = *app.world().resource::<State<AppState>>().get() == AppState::Failed;
    if failed {
        print_load_errors(&app.world().resource::<LoadErrors>().0);
    } else {
        print!("{}", kpi_report(app.world_mut()));
        let served = protocols_report(app.world());
        if !served.is_empty() {
            println!();
            served.iter().for_each(|line| println!("{line}"));
        }
        let nodes = nodes_report(app.world_mut());
        if !nodes.is_empty() {
            println!();
            nodes.iter().for_each(|line| println!("{line}"));
        }
    }
    match finish_signal_files(app.world_mut()) {
        Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    }
    if args.shadow && !failed {
        println!();
        shadow_report(app.world_mut())
            .iter()
            .for_each(|line| println!("{line}"));
    }
    exit
}

// ANCHOR: print_register_map
/// `--print-register-map`: loads the plant and prints its Modbus register
/// map, for the people who program a controller against the twin.
fn print_register_map(args: &Args) -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        args.scenarios(),
    ));
    app.finish();
    app.cleanup();
    if let Err(errors) = load_plant(&mut app) {
        print_load_errors(&errors);
        return AppExit::error();
    }
    match describe_register_map(app.world(), &args.plant) {
        Ok(map) => {
            print!("{map}");
            AppExit::Success
        }
        Err(problems) => {
            eprintln!("{problems}");
            AppExit::error()
        }
    }
}
// ANCHOR_END: print_register_map

// ANCHOR: remote_twin
/// The Bevy Remote Protocol on 127.0.0.1:15702 with the twin's own methods,
/// in builds with the feature `brp` (the default). `twin2-edge` leaves it
/// out: in Bevy 0.20, `bevy_remote` brings the audio and rendering crates
/// along (Volume 2, Chapter 16).
struct RemoteTwinPlugin;

impl Plugin for RemoteTwinPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "brp")]
        app.add_plugins((
            RemotePlugin::default()
                .with_method_main("twin/kpis", kpis_method)
                .with_method_main("twin/save", save_method)
                .with_method_main("twin/load", load_method),
            RemoteHttpPlugin::default(),
        ));
        #[cfg(not(feature = "brp"))]
        let _ = app;
    }
}
// ANCHOR_END: remote_twin

/// A custom BRP method: a compact JSON summary for external dashboards.
/// `SimState` and the line, with its KPIs, exist only once the plant is
/// loaded; until then the KPIs are zeros.
#[cfg(feature = "brp")]
fn kpis_method(
    In(_params): In<Option<Value>>,
    lines: Query<&LineKpis>,
    app_state: Res<State<AppState>>,
    state: Option<Res<State<SimState>>>,
    stations: Query<(&Name, &StationStatus)>,
) -> BrpResult {
    let kpis = lines.single().cloned().unwrap_or_default();
    let statuses: serde_json::Map<String, Value> = stations
        .iter()
        .map(|(name, status)| (name.to_string(), json!(format!("{status:?}"))))
        .collect();
    Ok(json!({
        "sim_hours": kpis.sim_seconds / 3600.0,
        "state": match state {
            Some(state) => format!("{:?}", state.get()),
            None => format!("{:?}", app_state.get()),
        },
        "throughput_per_hour": kpis.throughput_per_hour,
        "wip": kpis.wip,
        "line_oee": kpis.line_oee,
        "stations": statuses,
    }))
}
// ANCHOR_END: serve

// ANCHOR: brp_scenarios
/// `twin/save`: saves the live twin, at the end of the current frame, into
/// the scenario folder. Params (all optional): `{"name": "...", "note":
/// "..."}`; an empty name is made of the run and its time.
#[cfg(feature = "brp")]
fn save_method(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let text = |key: &str| {
        params
            .as_ref()
            .and_then(|p| p.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let path = scenario_path(world, &text("name"));
    let name = path.file_name().map_or(String::new(), |f| {
        f.to_string_lossy().trim_end_matches(".scn.ron").to_string()
    });
    let info = save_scenario(world, &path, &name, &text("note"))
        .map_err(BrpError::resource_error)?;
    Ok(json!({
        "file": path.display().to_string(),
        "format": info.format,
        "run": info.run,
        "run_hours": info.run_time_s / 3600.0,
    }))
}

/// `twin/load`: loads a scenario from the scenario folder (`{"name":
/// "..."}`; without a name, the newest file), or says why it was refused.
#[cfg(feature = "brp")]
fn load_method(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = params
        .as_ref()
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let path = if name.is_empty() {
        newest_scenario(&world.resource::<ScenarioFolder>().0)
            .ok_or_else(|| BrpError::resource_error("no scenario to load"))?
    } else {
        scenario_path(world, name)
    };
    let info = load_scenario(world, &path).map_err(BrpError::resource_error)?;
    Ok(json!({
        "file": path.display().to_string(),
        "name": info.name,
        "format": info.format,
        "run_hours": info.run_time_s / 3600.0,
    }))
}
// ANCHOR_END: brp_scenarios

// ANCHOR: branches
/// `--branches N --scenario FILE`: N runs of `--hours` from the same saved
/// state, each in an app of its own on a worker thread, with branch seeds 1
/// to N (Chapter 3's `branch`: new streams, the drawn futures drawn again).
fn branches(args: &Args) -> AppExit {
    let Some(path) = &args.scenario else {
        eprintln!("--branches needs --scenario FILE");
        return AppExit::error();
    };
    // The plant's files, loaded once: every branch runs this configuration.
    let mut loader = App::new();
    loader.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        args.scenarios(),
    ));
    // The physical mode's step is part of the line's structure: a scenario
    // saved in it loads only into it (Chapter 11).
    if let Err(error) = add_physics(&mut loader, args.physical) {
        eprintln!("{error}");
        return AppExit::error();
    }
    loader.finish();
    loader.cleanup();
    if let Err(errors) = load_plant(&mut loader) {
        print_load_errors(&errors);
        return AppExit::error();
    }
    let config = loader.world().resource::<LineConfig>().clone();
    println!(
        "Plant {}: {}, {} stations",
        args.plant,
        config.name,
        config.stations.len()
    );
    let info = match read_scenario(loader.world(), path) {
        Ok((info, _)) => info,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return AppExit::error();
        }
    };
    println!("{}", describe_scenario(path, &info));

    let started = Instant::now();
    let next = AtomicU64::new(1);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut results: Vec<(u64, BranchResult)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let seed = next.fetch_add(1, Ordering::Relaxed);
                        if seed > args.branches {
                            break;
                        }
                        let result = run_branch(&config, path, seed, args);
                        done.push((seed, result));
                    }
                    done
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a branch panicked"))
            .collect()
    });
    results.sort_by_key(|(seed, _)| *seed);
    println!(
        "{} branches of {} h, branch seeds 1 to {}, in {:.1} s of wall time",
        args.branches,
        args.hours,
        args.branches,
        started.elapsed().as_secs_f64()
    );
    let column = |value: fn(&BranchResult) -> f64| -> Vec<f64> {
        results.iter().map(|(_, result)| value(result)).collect()
    };
    for (label, values) in [
        ("good parts", column(|r| r.good)),
        ("failures", column(|r| r.failures)),
        ("lead time, min", column(|r| r.lead_time_min)),
    ] {
        let (mean, sd, min, max) = summary(&values);
        println!(
            "  {label:<15} mean {mean:6.1}, sd {sd:5.1}, min {min:6.1}, max {max:6.1}"
        );
    }
    AppExit::Success
}

/// What one branch did after the scenario's state.
struct BranchResult {
    good: f64,
    failures: f64,
    lead_time_min: f64,
}

fn run_branch(
    config: &LineConfig,
    path: &Path,
    seed: u64,
    args: &Args,
) -> BranchResult {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        StatesPlugin,
        TwinCorePlugin {
            config: Some(config.clone()),
            ..default()
        },
        ScenarioPlugin,
        TwinControlPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    add_physics(&mut app, args.physical).expect("checked by the loader");
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    // `Ready`: the configured line exists, and is replaced; the rule files
    // are loaded before the branch takes its first decision.
    settle_rules(&mut app);
    let info = start_from_scenario(app.world_mut(), path).expect("checked before");
    branch(app.world_mut(), seed);
    let before = line_state::<LineKpis>(app.world()).clone();
    let failures_before = line_state::<AlarmLog>(app.world()).failures;
    let target_s = info.run_time_s + args.hours * 3600.0;
    while run_time_s(app.world()) < target_s {
        app.update();
    }
    let after = line_state::<LineKpis>(app.world());
    let good = after.completed - before.completed;
    let lead_s = after.lead_time_sum_s - before.lead_time_sum_s;
    BranchResult {
        good: good as f64,
        failures: f64::from(
            line_state::<AlarmLog>(app.world()).failures - failures_before,
        ),
        lead_time_min: lead_s / good.max(1) as f64 / 60.0,
    }
}
// ANCHOR_END: branches
