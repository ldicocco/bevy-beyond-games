// harness: window frame=300 args="--inspect Mill --seed 3"
//! The windowed digital twin: simulation core + 3D visualization + dashboard.
//!
//! Controls: left click a station to inspect it (Esc clears), right drag to
//! orbit, middle drag to pan, wheel to zoom, Space to pause / resume.
//!
//! Run with: `cargo run -p twin-app --bin twin-app`
//! Options:  `-- --seed 7 --speed 60 --warmup-hours 2 --inspect Mill`

use std::time::Duration;

use bevy::prelude::*;
use twin_app::Args;
use twin_core::prelude::*;
use twin_viz::{SelectedStation, TwinVizPlugin};

// ANCHOR: main
fn main() -> AppExit {
    let args = Args::from_env(10.0);
    let warmup = Duration::from_secs_f64(args.warmup_hours * 3600.0);

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Production line digital twin".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            TwinCorePlugin {
                config: args.line_config(),
            },
            TwinVizPlugin,
        ))
        .insert_resource(SimSpeed(args.speed))
        .insert_resource(InitialSelection(args.inspect))
        .add_systems(
            Startup,
            (
                // Start from a "warm" line: simulate the first hours before
                // the first frame, so the KPIs on screen are meaningful.
                move |world: &mut World| fast_forward(world, warmup),
                select_initial_station,
            )
                .after(TwinStartup),
        )
        .run()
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
