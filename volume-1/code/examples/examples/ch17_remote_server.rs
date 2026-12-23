// harness: headless timeout=30
//! A headless production line that exposes the Bevy Remote Protocol (BRP).
//!
//! Three stations connected by conveyors process parts. The app adds
//! `RemotePlugin` (the protocol and its built-in methods, plus two custom
//! methods: `line.status` and `line.step`) and `RemoteHttpPlugin` (the HTTP
//! transport on 127.0.0.1). All domain types derive `Reflect`, which is what
//! makes them visible to remote clients.
//!
//! Run with: `cargo run --example ch17_remote_server`
//! Options:
//!   `--port <PORT>`       port to listen on (default 15702, the BRP default)
//!   `--exit-after <SECS>` stop after this many seconds (default 10; 0 = never)
//!   `--paused`            start with the line stopped (drive it with `line.step`)
//!   `--read-only`         disable every method that changes the world
//! Example: `cargo run --example ch17_remote_server -- --exit-after 0 --paused`
//!
//! The `ch17_remote_client` example includes this file as a module and runs the
//! same app on a background thread.

use std::net::TcpListener;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::remote::builtin_methods::parse_some;
use bevy::remote::http::RemoteHttpPlugin;
use bevy::remote::{BrpError, BrpResult, RemotePlugin, error_codes};
use bevy::time::common_conditions::on_real_timer;
use serde::Deserialize;
use serde_json::{Value, json};

// ANCHOR: reflect_types
/// A machine on the line. `#[reflect(Component)]` lets BRP find, read and
/// write it by name; `#[type_path]` gives it a stable name for remote clients.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Station {
    /// Position on the line, starting at 0.
    pub order: u32,
    /// Ticks needed to process one part.
    pub cycle_ticks: u32,
}

#[derive(Reflect, Default, Debug, Clone, Copy, PartialEq)]
#[type_path = "production_line"]
pub enum MachineState {
    /// Waiting for a part from upstream.
    #[default]
    Starved,
    Working,
    /// Finished a part but the downstream conveyor is full.
    Blocked,
}

#[derive(Component, Reflect, Default, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct StationStatus {
    pub state: MachineState,
    pub progress: u32,
}

#[derive(Component, Reflect, Default, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Counters {
    pub parts_done: u64,
    pub working_ticks: u64,
    pub blocked_ticks: u64,
    pub starved_ticks: u64,
}

/// A buffer between two stations.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Conveyor {
    pub parts: u32,
    pub capacity: u32,
}

/// Line-level KPIs. `#[reflect(Resource)]` makes it reachable with
/// `world.get_resources`.
#[derive(Resource, Reflect, Default, Debug)]
#[reflect(Resource)]
#[type_path = "production_line"]
pub struct LineKpis {
    pub tick: u64,
    pub finished_parts: u64,
}

/// Remote clients can start and stop the line with `world.mutate_resources`.
#[derive(Resource, Reflect, Debug)]
#[reflect(Resource)]
#[type_path = "production_line"]
pub struct LineControl {
    pub running: bool,
    pub ticks_per_frame: u32,
}
// ANCHOR_END: reflect_types

/// Internal bookkeeping, deliberately *not* reflected: invisible to BRP.
#[derive(Resource, Default)]
struct LineLayout {
    stations: Vec<Entity>,
    /// `conveyors[i]` sits between station `i` and station `i + 1`.
    conveyors: Vec<Entity>,
}

/// One simulation step of the whole line.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct LineTick;

pub struct ServerOptions {
    pub port: u16,
    pub exit_after: Option<Duration>,
    pub start_paused: bool,
    pub read_only: bool,
    pub log_status: bool,
}

#[derive(Resource)]
struct ExitAfter(Duration);

fn main() -> AppExit {
    let options = parse_args();
    // BRP's HTTP server starts in a background task and fails silently if the
    // port is taken, so check up front and give a clear message instead.
    if let Err(error) = TcpListener::bind(("127.0.0.1", options.port)) {
        eprintln!("cannot listen on 127.0.0.1:{}: {error}", options.port);
        return AppExit::error();
    }
    println!("BRP listening on http://127.0.0.1:{}/", options.port);
    match options.exit_after {
        Some(after) => println!("(stopping after {} s)", after.as_secs()),
        None => println!("(running until stopped)"),
    }
    build_app(options).run()
}

// ANCHOR: build_app
pub fn build_app(options: ServerOptions) -> App {
    let mut app = App::new();
    app.add_plugins(
        // 60 updates per second: BRP requests are answered once per update.
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / 60.0,
        ))),
    )
    .add_plugins(remote_plugin(options.read_only))
    .add_plugins(RemoteHttpPlugin::default().with_port(options.port))
    .init_resource::<LineKpis>()
    .init_resource::<LineLayout>()
    .insert_resource(LineControl {
        running: !options.start_paused,
        ticks_per_frame: 10,
    })
    .add_systems(Startup, spawn_line)
    .add_systems(LineTick, tick_line)
    .add_systems(Update, run_line_in_real_time);

    if options.log_status {
        app.add_systems(
            Update,
            log_status.run_if(on_real_timer(Duration::from_secs(2))),
        );
    }
    if let Some(after) = options.exit_after {
        app.insert_resource(ExitAfter(after))
            .add_systems(Update, exit_after_deadline);
    }
    app
}
// ANCHOR_END: build_app

// ANCHOR: remote_plugin
fn remote_plugin(read_only: bool) -> RemotePlugin {
    // `default()` registers all built-in methods; we add our own on top.
    let plugin = RemotePlugin::default().with_method_main("line.status", line_status);
    if !read_only {
        return plugin.with_method_main("line.step", line_step);
    }
    // A method registered later replaces a built-in one with the same name.
    MUTATING_METHODS.into_iter().fold(plugin, |plugin, name| {
        plugin.with_method_main(name, refuse_write)
    })
}

/// The built-in methods that change the world.
const MUTATING_METHODS: [&str; 11] = [
    "world.spawn_entity",
    "world.despawn_entity",
    "world.insert_components",
    "world.remove_components",
    "world.mutate_components",
    "world.reparent_entities",
    "world.insert_resources",
    "world.remove_resources",
    "world.mutate_resources",
    "world.trigger_event",
    "world.write_message",
];

fn refuse_write(In(_params): In<Option<Value>>) -> BrpResult {
    Err(BrpError {
        code: error_codes::INVALID_REQUEST,
        message: "this server is read-only".into(),
        data: None,
    })
}
// ANCHOR_END: remote_plugin

fn spawn_line(mut commands: Commands, mut layout: ResMut<LineLayout>) {
    let stations = [("Cutting", 4), ("Welding", 6), ("Painting", 5)];
    for (order, (name, cycle_ticks)) in stations.into_iter().enumerate() {
        let station = commands
            .spawn((
                Name::new(name),
                Station {
                    order: order as u32,
                    cycle_ticks,
                },
                StationStatus::default(),
                Counters::default(),
            ))
            .id();
        layout.stations.push(station);
        if order + 1 < stations.len() {
            let conveyor = commands
                .spawn((
                    Name::new(format!("Conveyor {}", order + 1)),
                    Conveyor {
                        parts: 0,
                        capacity: 3,
                    },
                ))
                .id();
            layout.conveyors.push(conveyor);
        }
    }
}

/// Advances every station by one tick, from the end of the line to the start,
/// so that downstream space is freed before upstream stations try to use it.
fn tick_line(
    layout: Res<LineLayout>,
    mut stations: Query<(&Station, &mut StationStatus, &mut Counters)>,
    mut conveyors: Query<&mut Conveyor>,
    mut kpis: ResMut<LineKpis>,
) -> Result {
    kpis.tick += 1;
    let last = layout.stations.len() - 1;
    for (i, &entity) in layout.stations.iter().enumerate().rev() {
        let Ok((station, mut status, mut counters)) = stations.get_mut(entity) else {
            continue;
        };
        let finished = status.state == MachineState::Working
            && status.progress >= station.cycle_ticks;
        if finished || status.state == MachineState::Blocked {
            // Hand the part over: to the finished-goods area or the next conveyor.
            let handed_over = if i == last {
                kpis.finished_parts += 1;
                true
            } else {
                let mut out = conveyors.get_mut(layout.conveyors[i])?;
                let has_room = out.parts < out.capacity;
                if has_room {
                    out.parts += 1;
                }
                has_room
            };
            if !handed_over {
                status.state = MachineState::Blocked;
                counters.blocked_ticks += 1;
                continue;
            }
            counters.parts_done += 1;
            status.state = MachineState::Starved;
        }
        if status.state == MachineState::Starved {
            // Take a part: raw material is unlimited for the first station.
            let took_part = i == 0 || {
                let mut input = conveyors.get_mut(layout.conveyors[i - 1])?;
                let available = input.parts > 0;
                if available {
                    input.parts -= 1;
                }
                available
            };
            if !took_part {
                counters.starved_ticks += 1;
                continue;
            }
            status.state = MachineState::Working;
            status.progress = 0;
        }
        status.progress += 1;
        counters.working_ticks += 1;
    }
    Ok(())
}

fn run_line_in_real_time(world: &mut World) {
    let control = world.resource::<LineControl>();
    if !control.running {
        return;
    }
    for _ in 0..control.ticks_per_frame {
        world.run_schedule(LineTick);
    }
}

// ANCHOR: custom_methods
/// `line.status`: a domain-level view that no single component provides.
/// Handlers are systems: besides the `In` parameters they can use any system
/// parameter, and they always run with exclusive access to the world.
fn line_status(
    In(_params): In<Option<Value>>,
    stations: Query<(&Name, &Station, &StationStatus, &Counters)>,
    kpis: Res<LineKpis>,
) -> BrpResult {
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(_, station, _, _)| station.order);
    let ticks = kpis.tick.max(1) as f64;
    // In a serial line the busiest station limits the throughput.
    let bottleneck = rows
        .iter()
        .max_by_key(|(_, _, _, counters)| counters.working_ticks)
        .map(|(name, ..)| name.as_str().to_owned());
    let stations: Vec<Value> = rows
        .iter()
        .map(|(name, station, status, counters)| {
            json!({
                "name": name.as_str(),
                "cycle_ticks": station.cycle_ticks,
                "state": format!("{:?}", status.state),
                "utilization": round2(counters.working_ticks as f64 / ticks),
                "parts_done": counters.parts_done,
            })
        })
        .collect();
    Ok(json!({
        "tick": kpis.tick,
        "finished_parts": kpis.finished_parts,
        "parts_per_100_ticks": round2(kpis.finished_parts as f64 * 100.0 / ticks),
        "bottleneck": bottleneck,
        "stations": stations,
    }))
}

#[derive(Deserialize)]
struct StepParams {
    ticks: u32,
}

/// `line.step`: advance the simulation by an exact number of ticks, no matter
/// whether the line is running. Ideal for deterministic tests and automation.
fn line_step(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // `parse_some` turns missing or malformed params into a JSON-RPC error.
    let StepParams { ticks } = parse_some(params)?;
    if ticks > 1_000_000 {
        return Err(BrpError {
            code: error_codes::INVALID_PARAMS,
            message: format!("ticks must be at most 1000000, got {ticks}"),
            data: None,
        });
    }
    for _ in 0..ticks {
        world.run_schedule(LineTick);
    }
    Ok(json!({ "tick": world.resource::<LineKpis>().tick }))
}
// ANCHOR_END: custom_methods

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Prints the line's progress every two seconds, but only if it changed.
fn log_status(kpis: Res<LineKpis>, control: Res<LineControl>, mut last: Local<u64>) {
    if kpis.tick == *last {
        return;
    }
    *last = kpis.tick;
    let state = if control.running { "running" } else { "paused" };
    println!(
        "[server] line {state}: tick {}, {} parts finished",
        kpis.tick, kpis.finished_parts
    );
}

fn exit_after_deadline(
    time: Res<Time<Real>>,
    deadline: Res<ExitAfter>,
    mut exit: MessageWriter<AppExit>,
) {
    if time.elapsed() >= deadline.0 {
        println!("[server] {} s elapsed, shutting down", deadline.0.as_secs());
        exit.write(AppExit::Success);
    }
}

fn parse_args() -> ServerOptions {
    let mut options = ServerOptions {
        port: bevy::remote::http::DEFAULT_PORT,
        exit_after: Some(Duration::from_secs(10)),
        start_paused: false,
        read_only: false,
        log_status: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                options.port = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--port <PORT>");
            }
            "--exit-after" => {
                let secs: u64 = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--exit-after <SECS>");
                options.exit_after = (secs > 0).then(|| Duration::from_secs(secs));
            }
            "--paused" => options.start_paused = true,
            "--read-only" => options.read_only = true,
            other => panic!("unknown argument {other:?}"),
        }
    }
    options
}

#[cfg(test)]
mod tests {
    use bevy::remote::{RemoteMethodSystemId, RemoteMethods};

    use super::*;

    /// The simulation part of `build_app`, without plugins, transport or timers.
    fn line() -> World {
        let mut world = World::new();
        world.init_resource::<LineKpis>();
        world.init_resource::<LineLayout>();
        world.add_schedule(Schedule::new(LineTick));
        world.schedule_scope(LineTick, |_, schedule| {
            schedule.add_systems(tick_line);
        });
        world.run_system_cached(spawn_line).unwrap();
        world
    }

    fn step(world: &mut World, ticks: u32) -> BrpResult {
        world
            .run_system_cached_with(line_step, Some(json!({ "ticks": ticks })))
            .unwrap()
    }

    fn conveyors(world: &World) -> Vec<u32> {
        let layout = world.resource::<LineLayout>().conveyors.clone();
        layout
            .iter()
            .map(|&entity| world.get::<Conveyor>(entity).unwrap().parts)
            .collect()
    }

    #[test]
    fn the_first_part_needs_one_full_pass_through_the_line() {
        let mut world = line();
        // 4 + 6 + 5 ticks of work, plus one tick per hand-over (two conveyors
        // and the finished-goods area).
        step(&mut world, 17).unwrap();
        assert_eq!(world.resource::<LineKpis>().finished_parts, 0);
        step(&mut world, 1).unwrap();
        assert_eq!(world.resource::<LineKpis>().finished_parts, 1);
    }

    #[test]
    fn the_slowest_station_sets_the_pace() {
        let mut world = line();
        assert_eq!(step(&mut world, 6000).unwrap(), json!({ "tick": 6000 }));
        // Welding needs 6 ticks per part: at most 1000 parts in 6000 ticks.
        let finished = world.resource::<LineKpis>().finished_parts;
        assert!((990..1000).contains(&finished), "{finished}");
        // The conveyor in front of the bottleneck is full, the one after it
        // nearly empty.
        let parts = conveyors(&world);
        assert_eq!(parts[0], 3, "{parts:?}");
        assert!(parts[1] <= 1, "{parts:?}");

        let status = world
            .run_system_cached_with(line_status, None)
            .unwrap()
            .unwrap();
        assert_eq!(status["bottleneck"], "Welding");
        assert_eq!(status["stations"][1]["name"], "Welding");
        assert_eq!(status["stations"][1]["utilization"], 1.0);
    }

    #[test]
    fn every_tick_is_counted_exactly_once_per_station() {
        let mut world = line();
        step(&mut world, 1234).unwrap();
        let mut counters = world.query::<&Counters>();
        for c in counters.iter(&world) {
            assert_eq!(c.working_ticks + c.blocked_ticks + c.starved_ticks, 1234);
        }
    }

    #[test]
    fn line_step_rejects_bad_params() {
        let mut world = line();
        let too_many = step(&mut world, 1_000_001).unwrap_err();
        assert_eq!(too_many.code, error_codes::INVALID_PARAMS);
        let missing = world.run_system_cached_with(line_step, None).unwrap();
        assert_eq!(missing.unwrap_err().code, error_codes::INVALID_PARAMS);
        assert_eq!(world.resource::<LineKpis>().tick, 0, "nothing ran");
    }

    /// An app with just `plugin`, for looking at the methods it registers.
    fn methods_of(plugin: RemotePlugin) -> App {
        let mut app = App::new();
        app.add_plugins(plugin);
        app
    }

    #[test]
    fn a_read_only_server_refuses_every_built_in_write() {
        // A misspelled name would add a method instead of replacing one.
        let built_in = methods_of(RemotePlugin::default());
        let methods = built_in.world().resource::<RemoteMethods>();
        for name in MUTATING_METHODS {
            assert!(
                methods.get(name).is_some(),
                "{name} is not a built-in method"
            );
        }

        let writable = methods_of(remote_plugin(false));
        assert!(
            writable
                .world()
                .resource::<RemoteMethods>()
                .get("line.step")
                .is_some()
        );

        let mut app = methods_of(remote_plugin(true));
        let methods = app.world().resource::<RemoteMethods>();
        assert!(methods.get("line.status").is_some());
        assert!(methods.get("line.step").is_none());
        for name in MUTATING_METHODS {
            let Some(&RemoteMethodSystemId::Instant(method)) =
                app.world().resource::<RemoteMethods>().get(name)
            else {
                panic!("{name} is not an instant method");
            };
            let error = app
                .world_mut()
                .run_system_with(method, None)
                .unwrap()
                .unwrap_err();
            assert_eq!(error.code, error_codes::INVALID_REQUEST, "{name}");
            assert_eq!(error.message, "this server is read-only", "{name}");
        }
    }
}
