// harness: window frame=420 args="--select Mill"
//! The twin as an engineering tool: Volume 2's twin with this volume's
//! interface, the docked workbench (Chapters 1, 2 and 5) around the 3D view
//! with touch input, station models, highlights and two looks (Chapters 4,
//! 7, 10 and 13), and every command through one layer, checked against the
//! user's role.
//!
//! Run with: `cargo run -p twin2-studio`
//! Options:  `-- --plant line1 --seed 7 --speed 60 --warmup-hours 2`
//!           `--physical` (Volume 2's physical mode), `--look presentation`,
//!           `--lang de`, `--role viewer|operator|engineer --name NAME`,
//!           `--select STATION`, `--layout FILE`, `--view line1`,
//!           `--connect HOST:PORT` to join `twin2-studio-headless --serve`
//!           as `--name` with `--role` (Chapter 14)
//!
//! Keys: F1 lists them. Space pauses, [ and ] change the speed, A
//! acknowledges the selected station's alarm, Cmd or Ctrl and S saves a
//! scenario; in the scene, V switches the look, T and S the top and side
//! views, F frames the selection.

// The macOS linker reports that this debug binary's unwind tables no
// longer fit the compact encoding, as for Volume 2's window. Harmless.
#![allow(linker_messages)]

use bevy::prelude::*;
use twin2_app::{add_physics, exit_on_failure};
use twin2_core::prelude::*;
use twin2_studio::{PLANT_ASSETS, StudioArgs, add_client, add_twin, warm_up};
use twin2_viz::{
    PhysicalViewStart, SelectedStation, TwinKeysPlugin, TwinPanelsPlugin,
    TwinPhysicsViewPlugin,
};
use twin2_viz_extras::prelude::*;
use twin2_workbench::WorkbenchPlugin;

// ANCHOR: main
fn main() -> AppExit {
    let args = match StudioArgs::from_env() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    };
    let mut app = App::new();
    add_view_assets(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: PLANT_ASSETS.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Production line digital twin - engineering tool".into(),
                    resolution: (1600, 900).into(),
                    ..default()
                }),
                ..default()
            }),
    );
    match args.connect {
        // A client of a twin served elsewhere (Chapter 14).
        Some(server) => {
            add_client(&mut app, &args, server);
            app.add_plugins(DiscreteColliderPickingPlugin);
        }
        None => {
            // The physical mode and its view before the twin's view, which
            // sizes its parts when it is built (as in Volume 2's window).
            if let Err(error) = add_physics(&mut app, args.physical) {
                eprintln!("{error}");
                return AppExit::error();
            }
            if args.physical {
                app.add_plugins(TwinPhysicsViewPlugin)
                    .insert_resource(PhysicalViewStart::Hall);
            } else {
                app.add_plugins(DiscreteColliderPickingPlugin);
            }
            add_twin(&mut app, &args);
            app.add_systems(
                OnEnter(AppState::Ready),
                warm_up(&args).after(TwinStartup),
            );
        }
    }
    app.add_plugins(
        // Volume 2's scene; its panels and keys give way to the workbench.
        twin_view()
            .disable::<TwinPanelsPlugin>()
            .disable::<TwinKeysPlugin>(),
    )
    .add_plugins(TwinVizExtrasPlugins)
    .add_plugins(WorkbenchPlugin {
        language: args.language.clone(),
        layout: args.layout.clone(),
    })
    .insert_resource(ViewConfigPath(format!(
        "{VIEW_ASSETS}://views/{}.view.toml",
        args.view
    )))
    .insert_resource(args.look)
    .insert_resource(args.clone())
    // Chapter 6's console and BRP, in developer builds.
    .add_plugins(DevTools)
    .add_systems(OnEnter(AppState::Ready), select.after(TwinStartup))
    .add_systems(OnEnter(AppState::Failed), exit_on_failure);
    app.run()
}
// ANCHOR_END: main

/// The developer tools, in builds that have them.
struct DevTools;

impl Plugin for DevTools {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "dev-tools")]
        _app.add_plugins(twin2_studio::DevToolsPlugin { read_only: false });
    }
}

/// The station named with `--select`, once the line exists.
fn select(
    args: Res<StudioArgs>,
    stations: Query<(Entity, &Name), With<Station>>,
    mut selected: ResMut<SelectedStation>,
) {
    selected.0 = stations
        .iter()
        .find(|(_, name)| Some(name.as_str()) == args.select.as_deref())
        .map(|(entity, _)| entity);
}
