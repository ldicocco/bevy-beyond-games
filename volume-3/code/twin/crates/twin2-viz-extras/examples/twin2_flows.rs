// harness: window frame=240
//! Volume 2's twin, line 1, in this crate's view with the flows of the view
//! configuration (Chapter 12): coolant at the Mill's spindle while it works,
//! vapor from the Wash station's stack. The camera starts close to the Mill;
//! `--at Wash` starts it at the Wash station. Volume 2's panels and keys
//! stay; the camera and the selection work as in `twin2_view`.
//!
//! Run with: `cargo run -p twin2-viz-extras --example twin2_flows`
//! Options: `-- --at STATION`, `--look presentation`, `--warmup-hours H`

use std::time::Duration;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;
use bevy_hanabi::HanabiPlugin;
use twin2_commands::prelude::*;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_viz_extras::prelude::*;

/// Volume 2's plants, in the release this workspace depends on.
const PLANT_ASSETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../volume-2-twin-0.1.0/crates/twin2-app/assets"
);

/// The station the camera starts at.
#[derive(Resource)]
struct StartAt(String);

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).cloned()
    };
    let look = match value("--look").as_deref() {
        Some("presentation") => Look::Presentation,
        _ => Look::Engineering,
    };
    let hours: f64 = value("--warmup-hours").map_or(2.0, |h| h.parse().expect("hours"));
    let warmup = Duration::from_secs_f64(hours * 3600.0);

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
                    title: "The twin's flows, Volume 3".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
    )
    .add_plugins((
        TwinCorePlugin::default().with_speed(10.0),
        TwinScenariosPlugin {
            plant: "line1".into(),
            seed: None,
        },
        TwinControlPlugin,
        LocalCommandsPlugin::default(),
    ))
    .add_plugins(twin_view())
    .add_plugins((TwinVizExtrasPlugins, DiscreteColliderPickingPlugin))
    .add_plugins((HanabiPlugin, StationFlowsPlugin))
    .insert_resource(ViewConfigPath(format!(
        "{VIEW_ASSETS}://views/line1.view.toml"
    )))
    .insert_resource(look)
    .insert_resource(StartAt(value("--at").unwrap_or_else(|| "Mill".into())))
    .add_systems(
        OnEnter(AppState::Ready),
        (
            move |world: &mut World| fast_forward(world, warmup),
            close_view,
        )
            .chain()
            .after(TwinStartup),
    )
    .run()
}

/// The camera close to one station, from the front and right, above the
/// Mill's guard, as `SetView` would place it.
fn close_view(
    start: Res<StartAt>,
    stations: Query<(&Name, &Placement), With<Station>>,
    camera: Single<(&mut Transform, &mut PanOrbitCamera), With<TwinSceneCamera>>,
) {
    let Some((_, placement)) =
        stations.iter().find(|(name, _)| name.as_str() == start.0)
    else {
        return;
    };
    let (mut transform, mut controller) = camera.into_inner();
    let focus = placement.floor + Vec3::Y * 0.7 * placement.size.y;
    let radius = 1.4 * placement.size.max_element();
    let rotation = Quat::from_euler(EulerRot::YXZ, 1.1, -0.35, 0.0);
    *transform = Transform::from_translation(focus + rotation * Vec3::Z * radius)
        .looking_at(focus, Vec3::Y);
    controller.current_motion = motion::CurrentMotion::Stationary;
    controller.last_anchor_depth = f64::from(-radius);
}
