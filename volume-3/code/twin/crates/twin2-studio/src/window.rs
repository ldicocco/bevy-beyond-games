//! The engineering tool's window, as `twin2-studio` builds it: Volume 2's
//! twin, or a client of one served elsewhere, with this volume's interface.
//! A function of its own, so that the frame-time example measures exactly
//! the app the binary runs (Chapter 16).

use bevy::prelude::*;
use twin2_app::{add_physics, exit_on_failure};
use twin2_core::prelude::*;
use twin2_viz::{
    PhysicalViewStart, SelectedStation, TwinKeysPlugin, TwinPanelsPlugin,
    TwinPhysicsViewPlugin,
};
use twin2_viz_extras::prelude::*;
use twin2_workbench::WorkbenchPlugin;
use twin2_workbench::prelude::{FileChosen, FileRequest, RecordingStart};

use crate::{PLANT_ASSETS, StudioArgs, add_client, add_twin, warm_up};

// ANCHOR: studio_app
/// The window: the twin (or a client of one), Volume 2's scene, this
/// volume's pieces of the 3D view, the workbench, and in developer builds
/// Chapter 6's tools.
pub fn studio_app(args: &StudioArgs) -> Result<App, String> {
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
        // A client of a twin served elsewhere (Chapter 15).
        Some(server) => {
            add_client(&mut app, args, server);
            app.add_plugins(DiscreteColliderPickingPlugin);
        }
        None => {
            // The physical mode and its view before the twin's view, which
            // sizes its parts when it is built (as in Volume 2's window).
            add_physics(&mut app, args.physical)?;
            if args.physical {
                app.add_plugins(TwinPhysicsViewPlugin)
                    .insert_resource(PhysicalViewStart::Hall);
            } else {
                app.add_plugins(DiscreteColliderPickingPlugin);
            }
            add_twin(&mut app, args);
            app.add_systems(OnEnter(AppState::Ready), warm_up(args).after(TwinStartup));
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
    // Chapter 12's flows at the stations, in builds with `particles`.
    .add_plugins(Flows)
    // Chapter 10's outlines in place of the boxes, in builds with `outlines`.
    .add_plugins(Outlines)
    .add_systems(OnEnter(AppState::Ready), select.after(TwinStartup))
    .add_systems(OnEnter(AppState::Failed), exit_on_failure);
    // A recording named on the command line opens as if chosen in the File
    // menu's dialog.
    if let Some(path) = args.recording.clone() {
        app.insert_resource(RecordingStart(args.recording_at))
            .add_systems(Startup, move |world: &mut World| {
                world.write_message(FileChosen {
                    request: FileRequest::OpenRecording,
                    path: path.clone(),
                });
            });
    }
    Ok(app)
}
// ANCHOR_END: studio_app

/// The developer tools, in builds that have them.
struct DevTools;

impl Plugin for DevTools {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "dev-tools")]
        _app.add_plugins(crate::DevToolsPlugin { read_only: false });
    }
}

/// The flows at the stations, in builds that have them.
struct Flows;

impl Plugin for Flows {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "particles")]
        _app.add_plugins((bevy_hanabi::HanabiPlugin, StationFlowsPlugin));
    }
}

/// The stations' outlines, in builds that have them.
struct Outlines;

impl Plugin for Outlines {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "outlines")]
        _app.add_plugins((
            bevy_mod_outline::OutlinePlugin::EXTRUDE_VERTEX,
            twin2_viz_extras::outlines::StationOutlinesPlugin,
        ));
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
