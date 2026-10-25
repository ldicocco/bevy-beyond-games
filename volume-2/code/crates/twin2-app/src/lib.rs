//! Shared code of the `twin2-app` and `twin2-headless` binaries: command-line
//! options, loading the plant, the plain-text / CSV reports, the terminal
//! dashboard of the headless binary (`dashboard`, Volume 2, Chapter 15), its
//! protocol servers (`protocols`, Volume 2, Chapter 13), recording and
//! replaying the twin's signals (`signal_files`, Chapters 6 and 17), shadow
//! mode (`shadow`, Chapter 17), the ESP32 nodes that feed it (`nodes`,
//! Chapter 14), and the replications and statistics of `twin2-compare`
//! (`compare` and `stats`, Chapter 20).
//!
//! The plants live in this crate's `assets` folder: `plants/<plant>.assets.ron`
//! names the line, layout and tag map files in `plant/` (Volume 2, Chapter 1).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;

pub mod compare;
pub mod dashboard;
pub mod in_the_loop;
pub mod nodes;
pub mod protocols;
pub mod shadow;
pub mod signal_files;
pub mod stats;

use in_the_loop::CellNodeLink;
use nodes::NodeOption;
use protocols::ProtocolOptions;

/// Command-line options (`--name value` pairs; no external parser needed).
#[derive(Debug, Clone)]
pub struct Args {
    /// The plant to load: `plants/<plant>.assets.ron` in the asset folder.
    pub plant: String,
    /// Seed of the random streams; `None` keeps the seed of the line file.
    pub seed: Option<u64>,
    /// Headless: simulated hours to run.
    pub hours: f64,
    /// Simulation speed (simulated seconds per real second).
    pub speed: f64,
    /// Window: simulated hours to fast-forward before the first frame.
    pub warmup_hours: f64,
    /// Headless: where to write the hourly KPI table.
    pub csv: PathBuf,
    /// Headless: run in (scaled) real time with a BRP server.
    pub serve: bool,
    /// Window: name of a station to select at start-up.
    pub inspect: Option<String>,
    /// Headless: the plain report even when standard output is a terminal.
    pub report: bool,
    /// Headless: print the dashboard as text at these simulated hours.
    pub frames: Vec<f64>,
    /// Headless: size of those frames, in columns and rows.
    pub size: (u16, u16),
    /// Headless: start from this saved scenario instead of an empty line,
    /// and run `--hours` more (Volume 2, Chapter 3).
    pub scenario: Option<PathBuf>,
    /// Headless: save the state into this scenario file when the run ends.
    pub save: Option<PathBuf>,
    /// Headless, with `--scenario`: run this many branches of `--hours`
    /// from the scenario, with branch seeds 1 to N, and summarize them.
    pub branches: u64,
    /// Record every sample of the twin's signals into this file (Volume 2,
    /// Chapter 6); the extension chooses the format (`.csv`, or `.mcap`,
    /// Chapter 17).
    pub record_signals: Option<PathBuf>,
    /// Feed the twin's sensors that this recording contains from it.
    pub replay_signals: Option<PathBuf>,
    /// Shadow mode: compare the cycle times of the stations whose counters
    /// the plant feeds (a replay, a device) with the model's (Chapter 17).
    pub shadow: bool,
    /// Headless, with `--serve`: serve the twin's signals over OPC UA,
    /// Modbus and MQTT (Volume 2, Chapter 13).
    pub protocols: ProtocolOptions,
    /// Headless: print the plant's Modbus register map and exit.
    pub print_register_map: bool,
    /// Headless, with `--serve`: ESP32 nodes that feed the twin's sensors
    /// whose addresses are theirs (`--node NAME@LINK`, Volume 2, Chapter 14).
    pub nodes: Vec<NodeOption>,
    /// Headless, with `--serve`: the robot cell's controller in the loop
    /// (`--cell-node LINK`, Volume 2, Chapter 19).
    pub cell_node: Option<CellNodeLink>,
    /// The physical mode: conveyors as belts in Avian, parts as bodies
    /// (`--physical`, Volume 2, Chapter 8).
    pub physical: bool,
    /// Window, physical mode: where the view starts, `belt` (the line's
    /// first belt), `cell` (the robot cell, Volume 2, Chapter 9) or `hall`
    /// (the whole plant, Chapter 20).
    pub view: String,
    /// Physical mode: lay an obstacle across the first belt after this many
    /// simulated minutes, for the jam watch (`--obstacle-at`, Volume 2,
    /// Chapter 10).
    pub obstacle_at_min: Option<f64>,
}

impl Args {
    pub fn from_env(default_speed: f64) -> Self {
        let mut args = Args {
            plant: "line1".to_string(),
            seed: None,
            hours: 8.0,
            speed: default_speed,
            warmup_hours: 2.0,
            csv: PathBuf::from("twin2_kpis.csv"),
            serve: false,
            inspect: None,
            report: false,
            frames: Vec::new(),
            size: (88, 24),
            scenario: None,
            save: None,
            branches: 0,
            record_signals: None,
            replay_signals: None,
            shadow: false,
            protocols: ProtocolOptions::default(),
            print_register_map: false,
            nodes: Vec::new(),
            cell_node: None,
            physical: false,
            view: "belt".to_string(),
            obstacle_at_min: None,
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            // Switches, without a value.
            match flag.as_str() {
                "--serve" => {
                    args.serve = true;
                    continue;
                }
                "--report" => {
                    args.report = true;
                    continue;
                }
                "--print-register-map" => {
                    args.print_register_map = true;
                    continue;
                }
                "--shadow" => {
                    args.shadow = true;
                    continue;
                }
                "--physical" => {
                    args.physical = true;
                    continue;
                }
                _ => {}
            }
            let value = it.next().unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--plant" => args.plant = value,
                "--seed" => args.seed = Some(parse(&flag, &value)),
                "--hours" => args.hours = parse(&flag, &value),
                "--speed" => args.speed = parse(&flag, &value),
                "--warmup-hours" => args.warmup_hours = parse(&flag, &value),
                "--csv" => args.csv = PathBuf::from(&value),
                "--scenario" => args.scenario = Some(PathBuf::from(&value)),
                "--save" => args.save = Some(PathBuf::from(&value)),
                "--branches" => args.branches = parse(&flag, &value),
                "--record-signals" => args.record_signals = Some(PathBuf::from(&value)),
                "--replay-signals" => args.replay_signals = Some(PathBuf::from(&value)),
                "--inspect" => args.inspect = Some(value),
                "--view" => args.view = value,
                "--obstacle-at" => args.obstacle_at_min = Some(parse(&flag, &value)),
                "--opcua" => args.protocols.opcua = Some(parse(&flag, &value)),
                "--modbus" => args.protocols.modbus = Some(parse(&flag, &value)),
                "--modbus-watchdog" => {
                    args.protocols.modbus_watchdog_s = Some(parse(&flag, &value));
                }
                "--hold" => args.protocols.hold_s = Some(parse(&flag, &value)),
                "--watchdog-hold" => {
                    let tags = value.split(',').map(|t| t.trim().to_string());
                    args.protocols.watchdog_hold = tags.collect();
                }
                "--mqtt" => args.protocols.mqtt = Some(value),
                "--mqtt-root" => args.protocols.mqtt_root = value,
                "--mqtt-qos" => {
                    args.protocols.mqtt_qos = parse(&flag, &value);
                    assert!(args.protocols.mqtt_qos <= 2, "--mqtt-qos: 0, 1 or 2");
                }
                "--cell-node" => {
                    args.cell_node =
                        Some(value.parse().unwrap_or_else(|e: String| panic!("{e}")));
                }
                "--node" => args
                    .nodes
                    .push(value.parse().unwrap_or_else(|e: String| panic!("{e}"))),
                "--frames" => {
                    args.frames =
                        value.split(',').map(|h| parse(&flag, h.trim())).collect();
                }
                "--size" => {
                    let (cols, rows) = value
                        .split_once('x')
                        .unwrap_or_else(|| panic!("{flag} needs COLSxROWS"));
                    args.size = (parse(&flag, cols), parse(&flag, rows));
                }
                _ => panic!("unknown option {flag}"),
            }
        }
        args
    }

    /// Loads the chosen plant from its files (Volume 2, Chapter 1).
    pub fn scenarios(&self) -> TwinScenariosPlugin {
        TwinScenariosPlugin {
            plant: self.plant.clone(),
            seed: self.seed,
        }
    }
}

// ANCHOR: add_physics
/// `--physical` (Volume 2, Chapter 8): the physical mode, in builds that
/// have it. The line's step becomes the physics step (Chapter 7), conveyors
/// become belts and parts bodies, a robot cell packs the finished parts
/// (Chapter 9), a watch with lasers looks after the belts (Chapter 10), and
/// vehicles carry the totes away if the line has them (Chapter 12).
pub fn add_physics(app: &mut App, physical: bool) -> Result<(), String> {
    if !physical {
        return Ok(());
    }
    #[cfg(feature = "physics")]
    {
        use twin2_physics::{
            DeliveryPlugin, LineWatchPlugin, PhysicalTransportPlugin, RobotCellPlugin,
            TwinPhysicsPlugin,
        };
        app.add_plugins((
            TwinPhysicsPlugin,
            PhysicalTransportPlugin,
            RobotCellPlugin,
            LineWatchPlugin,
            DeliveryPlugin,
        ));
        Ok(())
    }
    #[cfg(not(feature = "physics"))]
    {
        let _ = app;
        Err("--physical: this build has no physical mode (feature `physics`)".into())
    }
}
// ANCHOR_END: add_physics

/// `--obstacle-at` (Volume 2, Chapter 10): an obstacle across the first
/// belt after that many simulated minutes, in the physical mode.
pub fn add_obstacle(app: &mut App, args: &Args) -> Result<(), String> {
    let Some(minutes) = args.obstacle_at_min else {
        return Ok(());
    };
    if !args.physical {
        return Err("--obstacle-at: only in the physical mode (--physical)".into());
    }
    #[cfg(feature = "physics")]
    app.insert_resource(twin2_physics::watch::ObstacleAt(minutes * 60.0));
    #[cfg(not(feature = "physics"))]
    let _ = (app, minutes);
    Ok(())
}

/// The alarms of the line's watch (Volume 2, Chapter 10), oldest first.
pub fn jam_alarms(world: &World) -> Vec<String> {
    let alarms = line_state::<AlarmLog>(world);
    alarms
        .recent
        .iter()
        .rev()
        .filter(|alarm| alarm.text.contains(" jammed "))
        .map(|alarm| {
            format!(
                "{:>7.1} min  {}: {}",
                alarm.at_s / 60.0,
                alarm.station,
                alarm.text
            )
        })
        .collect()
}

// ANCHOR: load_plant
/// For apps that drive `app.update()` themselves (batch runs, tests): updates
/// the app until the loading state has decided, and returns why it failed if
/// it did. Loading happens on the IO task pool, so the loop gives it time.
pub fn load_plant(app: &mut App) -> Result<(), Vec<String>> {
    let started = Instant::now();
    loop {
        app.update();
        match app.world().resource::<State<AppState>>().get() {
            AppState::Ready => return Ok(()),
            AppState::Failed => {
                return Err(app.world().resource::<LoadErrors>().0.clone());
            }
            AppState::Loading if started.elapsed() > Duration::from_secs(30) => {
                return Err(vec!["loading timed out".to_string()]);
            }
            AppState::Loading => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}
// ANCHOR_END: load_plant

// ANCHOR: run_until_exit
/// Updates the app until a system asks it to exit, like the schedule runner
/// of `MinimalPlugins`, but keeps the app, so that the caller can still read
/// the World (and print a report from it). Each update lasts at least
/// `frame`.
pub fn run_until_exit(app: &mut App, frame: Duration) -> AppExit {
    app.finish();
    app.cleanup();
    loop {
        let started = Instant::now();
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        std::thread::sleep(frame.saturating_sub(started.elapsed()));
    }
}
// ANCHOR_END: run_until_exit

// ANCHOR: start_from_scenario
/// Replaces the line the plant's files built with a saved scenario, as a new
/// run, and lets it run (a scenario saved paused comes back paused).
pub fn start_from_scenario(
    world: &mut World,
    path: &Path,
) -> Result<ScenarioInfo, ScenarioError> {
    let info = load_scenario(world, path)?;
    let mut lines = world.query_filtered::<&mut RunState, With<ProductionLine>>();
    for mut run_state in lines.iter_mut(world) {
        *run_state = RunState::Running;
    }
    Ok(info)
}
// ANCHOR_END: start_from_scenario

/// One line that says which scenario a run started from.
pub fn describe_scenario(path: &Path, info: &ScenarioInfo) -> String {
    format!(
        "Scenario {}: \"{}\", run {} at {:.1} h, format {}",
        path.display(),
        info.name,
        info.run,
        info.run_time_s / 3600.0,
        info.format
    )
}

/// Mean, sample standard deviation, minimum and maximum of some values.
pub fn summary(values: &[f64]) -> (f64, f64, f64, f64) {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var =
        values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (mean, var.sqrt(), min, max)
}

/// `OnEnter(AppState::Failed)` for apps that run on their own: says why the
/// plant could not be loaded, and exits with an error.
pub fn exit_on_failure(errors: Res<LoadErrors>, mut exit: MessageWriter<AppExit>) {
    eprintln!("the plant could not be loaded:");
    for error in &errors.0 {
        eprintln!("  {error}");
    }
    exit.write(AppExit::error());
}

fn parse<T: std::str::FromStr>(flag: &str, value: &str) -> T {
    value
        .parse()
        .unwrap_or_else(|_| panic!("invalid value for {flag}: {value}"))
}

// ANCHOR: tote_report
/// The totes after the line and the vehicles that take them away, if the
/// line has them (Volume 2, Chapter 12). The physical mode also reports the
/// trips that the discrete mode's `pickup_s` and `round_trip_s` model.
pub fn tote_report(world: &mut World) -> Option<String> {
    let dock = world.query::<&ToteDock>().iter(world).next()?.clone();
    let average = |sum: f64, n: u32| if n > 0 { sum / f64::from(n) } else { 0.0 };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Totes: {} filled, {} taken, {} delivered; a full tote waited {:.1} s \
         for a vehicle (average)",
        dock.totes,
        dock.taken,
        dock.delivered,
        average(dock.waited_s, dock.taken)
    );
    if dock.trips > 0 {
        let _ = writeln!(
            out,
            "Trips measured: pickup_s = {:.1}, round_trip_s = {:.1} (averages of {})",
            average(dock.pickup_s, dock.taken),
            average(dock.round_trip_s, dock.trips),
            dock.trips
        );
    }
    Some(out)
}
// ANCHOR_END: tote_report

// ANCHOR: report
/// A plain-text KPI report of the current state of the twin.
pub fn kpi_report(world: &mut World) -> String {
    let kpis = line_state::<LineKpis>(world).clone();
    let alarms = line_state::<AlarmLog>(world).failures;
    let mut out = String::new();
    let _ = writeln!(out, "Line KPIs after {:.1} h", kpis.sim_seconds / 3600.0);
    let _ = writeln!(
        out,
        "  output        {} good, {} scrapped, {} failures",
        kpis.completed, kpis.scrapped, alarms
    );
    let _ = writeln!(
        out,
        "  throughput    {:.1} parts/h",
        kpis.throughput_per_hour
    );
    let _ = writeln!(
        out,
        "  lead time     {:.1} min (average)",
        kpis.avg_lead_time_min
    );
    let _ = writeln!(
        out,
        "  WIP           {} now, {:.2} average",
        kpis.wip, kpis.avg_wip
    );
    let _ = writeln!(out, "  line OEE      {:.1} %", kpis.line_oee * 100.0);
    // Little's law: average WIP = departure rate x average time in line,
    // i.e. (departed / T) x (time_sum / departed) = time_sum / T.
    let little = kpis.departed_time_sum_s / kpis.sim_seconds;
    let _ = writeln!(
        out,
        "  Little's law  L = {:.2}, lambda * W = {little:.2}",
        kpis.avg_wip
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "{:<8} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>5}",
        "station",
        "avail",
        "perf",
        "qual",
        "OEE",
        "util",
        "starved",
        "blocked",
        "fails"
    );
    let mut query = world.query::<(&Station, &Name, &StationParams, &StationStats)>();
    let mut rows: Vec<_> = query.iter(world).collect();
    rows.sort_by_key(|(station, ..)| station.index);
    for (_, name, params, stats) in rows {
        let oee = stats.oee(params.ideal_cycle_s);
        let pct = |seconds: f64| 100.0 * seconds / stats.planned_s();
        let _ = writeln!(
            out,
            concat!(
                "{:<8} {:>5.1}% {:>5.1}% {:>5.1}% {:>5.1}%",
                " {:>5.1}% {:>6.1}% {:>6.1}% {:>5}"
            ),
            name.as_str(),
            oee.availability * 100.0,
            oee.performance * 100.0,
            oee.quality * 100.0,
            oee.overall() * 100.0,
            stats.utilization() * 100.0,
            pct(stats.starved_s),
            pct(stats.blocked_s),
            stats.failures
        );
    }
    rules_report(world, &mut out);
    out
}
// ANCHOR_END: report

// ANCHOR: rules_report
/// The rules of Volume 2, Chapter 4, when a line has any: which stations
/// decide by other rules than Volume 1's, how often each rule file was asked,
/// which version of it ran, and what came of services and due dates. Nothing
/// for a line that runs on Volume 1's rules, whose report stays as it was.
fn rules_report(world: &mut World, out: &mut String) {
    let mut query = world.query::<(&Station, &Name, &StationRules, &StationStats)>();
    let mut stations: Vec<_> = query
        .iter(world)
        .filter(|(_, _, rules, stats)| {
            **rules != StationRules::default() || stats.services > 0
        })
        .map(|(station, name, rules, stats)| {
            (
                station.index,
                name.to_string(),
                rules.clone(),
                stats.clone(),
            )
        })
        .collect();
    stations.sort_by_key(|(index, ..)| *index);
    let due_dates = world
        .get_resource::<LineConfig>()
        .is_some_and(|config| config.due_window_min.is_some());
    if stations.is_empty() && !due_dates {
        return;
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "Rules");
    for (_, name, rules, stats) in &stations {
        let _ = writeln!(
            out,
            "  {name:<8} dispatch {}, service {}: {} services, {:.1} h",
            rules.dispatch,
            rules.service,
            stats.services,
            stats.maintenance_s / 3600.0
        );
    }
    if let Some(log) = world.get_resource::<RuleLog>() {
        for rule in &log.rules {
            let version = rule.versions.last().map_or(0, |v| v.hash);
            let _ = writeln!(
                out,
                "  {} (version {:08x}): {} calls, {} failed",
                rule.path,
                version >> 32,
                rule.calls,
                rule.failures
            );
        }
    }
    if due_dates {
        let kpis = line_state::<LineKpis>(world);
        let _ = writeln!(
            out,
            "  due dates: {} of {} parts late, {:.1} min late on average",
            kpis.late,
            kpis.completed,
            kpis.lateness_sum_s / 60.0 / kpis.completed.max(1) as f64
        );
    }
}
// ANCHOR_END: rules_report

/// The hourly history as CSV (all numeric, so no quoting is needed).
pub fn history_csv(history: &KpiHistory) -> String {
    let mut csv = String::from(concat!(
        "hour,good_in_hour,scrapped_in_hour,wip,",
        "throughput_per_hour,avg_lead_time_min,line_oee\n"
    ));
    for row in &history.hours {
        let _ = writeln!(
            csv,
            "{},{},{},{},{:.2},{:.2},{:.4}",
            row.hour,
            row.good_in_hour,
            row.scrapped_in_hour,
            row.wip,
            row.throughput_per_hour,
            row.avg_lead_time_min,
            row.line_oee
        );
    }
    csv
}
