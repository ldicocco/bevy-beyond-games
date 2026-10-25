// harness: window frame=300 args="--inspect Mill --seed 3"
//! The windowed digital twin: simulation core + 3D visualization + dashboard.
//!
//! Controls: left click a station to inspect it (Esc clears), right drag to
//! orbit, middle drag to pan, wheel to zoom, Space to pause / resume, S to
//! save a scenario into `scenarios/`, L to load the newest one (the buttons
//! under the legend do the same; Volume 2, Chapter 3), G to hide or show
//! the signal panel (Volume 2, Chapter 6).
//!
//! Run with: `cargo run -p twin2-app --bin twin2-app`
//! Options:  `-- --plant line1 --seed 7 --speed 60 --warmup-hours 2 --inspect Mill`
//!           `--record-signals FILE.csv|FILE.mcap`, `--replay-signals
//!           FILE.csv|FILE.mcap`, `--shadow` (Volume 2, Chapters 6 and 17)
//!           `--physical`: belts and parts in Avian, `P` shows the colliders;
//!           at most 16x real time and a quarter hour of warm-up (Chapter 8);
//!           a robot cell packs the finished parts, `--view cell` starts the
//!           view next to it (Chapter 9); stations are picked by their
//!           colliders, `J` lays an obstacle across the first belt and
//!           clears it, `--obstacle-at MIN` lays it after MIN simulated
//!           minutes (Chapter 10); `--view hall` starts above the whole
//!           plant, vehicles included (Chapter 20)
//!
//! Serving the twin's signals over OPC UA, Modbus and MQTT is the headless
//! binary's job: `twin2-headless --serve --opcua ADDR` (Volume 2, Chapter 13).

// The macOS linker reports that this debug binary's unwind tables (its
// `__eh_frame` section, just over 16 MB since Volume 2, Chapter 9) no longer
// fit the compact encoding. Harmless: unwinding falls back to the full
// tables. Other platforms say nothing.
#![allow(linker_messages)]

use std::time::Duration;

use bevy::prelude::*;
use twin2_app::shadow::{ShadowPlugin, shadow_report};
use twin2_app::signal_files::add_signal_files;
use twin2_app::{Args, add_obstacle, add_physics, exit_on_failure};
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
#[cfg(feature = "physics")]
use twin2_viz::{PhysicalViewStart, TwinPhysicsViewPlugin};
use twin2_viz::{SelectedStation, TwinSignalPanelPlugin, TwinVizPlugins};

// ANCHOR: main
fn main() -> AppExit {
    let args = Args::from_env(10.0);
    // The physical mode steps 230,400 times per simulated hour: a quarter
    // of an hour of warm-up is plenty (Volume 2, Chapter 8).
    let warmup_hours = match args.physical {
        true => args.warmup_hours.min(0.25),
        false => args.warmup_hours,
    };
    let warmup = Duration::from_secs_f64(warmup_hours * 3600.0);

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Production line digital twin".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    }));
    // ANCHOR: physical_window
    // `--physical`: belts and parts in Avian, and their view. Before the
    // twin's view, which sizes its part meshes when it is built.
    if let Err(error) = add_physics(&mut app, args.physical)
        .and_then(|()| add_obstacle(&mut app, &args))
    {
        eprintln!("{error}");
        return AppExit::error();
    }
    #[cfg(feature = "physics")]
    if args.physical {
        let start = match args.view.as_str() {
            "cell" => PhysicalViewStart::RobotCell,
            "hall" => PhysicalViewStart::Hall,
            _ => PhysicalViewStart::FirstBelt,
        };
        app.add_plugins(TwinPhysicsViewPlugin)
            .insert_resource(start);
    }
    // ANCHOR_END: physical_window
    // ANCHOR: assemble
    app.add_plugins((
        // The line comes from the plant's files (Volume 2, Chapter 1).
        TwinCorePlugin::default().with_speed(args.speed),
        args.scenarios(),
        // The stations' rules, built in or in files (Volume 2, Chapter 4).
        TwinControlPlugin,
        TwinVizPlugins,
        // Each station's sensors and actuators (Volume 2, Chapter 6).
        TwinSignalPanelPlugin,
    ))
    .insert_resource(InitialSelection(args.inspect))
    .add_systems(
        OnEnter(AppState::Ready),
        (
            // Start from a "warm" line: simulate the first hours before
            // the line is shown, so the KPIs on screen are meaningful.
            move |world: &mut World| fast_forward(world, warmup),
            select_initial_station,
        )
            .after(TwinStartup),
    )
    .add_systems(OnEnter(AppState::Failed), exit_on_failure);
    // ANCHOR_END: assemble
    let record = args.record_signals.as_deref();
    if let Err(error) =
        add_signal_files(&mut app, record, args.replay_signals.as_deref())
    {
        eprintln!("{error}");
        return AppExit::error();
    }
    // Shadow mode: the residuals are signals of their own, on the panel.
    if args.shadow {
        app.add_plugins(ShadowPlugin).add_systems(
            Last,
            (|world: &mut World| {
                shadow_report(world).iter().for_each(|l| println!("{l}"));
            })
            .run_if(on_message::<AppExit>),
        );
    }
    if args.protocols.any() {
        eprintln!("serving the twin's signals: use twin2-headless --serve");
        return AppExit::error();
    }
    if !args.nodes.is_empty() {
        eprintln!("following ESP32 nodes: use twin2-headless --serve --node ...");
        return AppExit::error();
    }
    app.run()
}
// ANCHOR_END: main

/// The station named with `--inspect`, if any.
#[derive(Resource)]
struct InitialSelection(Option<String>);

fn select_initial_station(
    initial: Res<InitialSelection>,
    stations: Query<(Entity, &Name), With<Station>>,
    mut selected: ResMut<SelectedStation>,
) {
    selected.0 = stations
        .iter()
        .find(|(_, name)| Some(name.as_str()) == initial.0.as_deref())
        .map(|(entity, _)| entity);
}
