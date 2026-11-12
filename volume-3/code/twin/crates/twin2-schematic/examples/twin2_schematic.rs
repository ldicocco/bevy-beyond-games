// harness: window frame=240 args="--demo --warmup-hours 3.5"
//! Volume 2's twin, line 1, as a schematic and nothing else: the stations in
//! their status colors with their symbols, names and utilization, the belts
//! with their buffers, and a dimension line between neighboring stations.
//! The saw's blade and the washer's fan turn while their stations work; a
//! station that is down draws its symbol in red.
//!
//! Controls: click a station to select it, click the paper to clear (in the
//! workbench, where Chapter 10's selection runs); wheel zoom toward the
//! cursor, right drag pan.
//!
//! The line starts warm, after two simulated hours, as in Volume 2's window;
//! after three and a half, the Mill is down and the Saw blocked behind it.
//!
//! Run with: `cargo run -p twin2-schematic --example twin2_schematic`
//! Options: `-- --demo` (a scripted click selects the Wash),
//! `--select STATION`, `--warmup-hours H`

use std::time::Duration;

use bevy::camera::RenderTarget;
use bevy::picking::pointer::{
    Location, PointerAction, PointerButton, PointerId, PointerInput,
};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_schematic::prelude::*;
use twin2_viz::SelectedStation;
use twin2_viz_extras::cad::CadPlugin;
use twin2_viz_extras::config::{ViewConfigPath, ViewConfigPlugin};
use twin2_viz_extras::highlight::{Selected, status_color};
use twin2_viz_extras::prelude::{VIEW_ASSETS, add_view_assets};

/// Volume 2's plants, in the release this workspace depends on.
const PLANT_ASSETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../volume-2-twin-0.1.0/crates/twin2-app/assets"
);

#[derive(Resource, Default)]
struct Options {
    select: Option<String>,
}

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).cloned()
    };
    let hours: f64 = value("--warmup-hours").map_or(2.0, |h| h.parse().expect("hours"));
    let warmup = Duration::from_secs_f64(hours * 3600.0);

    let mut app = App::new();
    add_view_assets(&mut app);
    // ANCHOR: app
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: PLANT_ASSETS.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "The twin's schematic".into(),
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
    ))
    // The view configuration names each station's type and symbol; its
    // loader loads the station models too, so their loader is needed.
    .add_plugins((CadPlugin, ViewConfigPlugin, SchematicPlugin))
    .insert_resource(ViewConfigPath(format!(
        "{VIEW_ASSETS}://views/line1.view.toml"
    )))
    // ANCHOR_END: app
    .insert_resource(Options {
        select: value("--select"),
    })
    .add_systems(
        OnEnter(AppState::Ready),
        (move |world: &mut World| fast_forward(world, warmup), select)
            .chain()
            .after(TwinStartup),
    )
    .add_systems(Startup, (spawn_panel, spawn_legend))
    .add_systems(Update, show_panel);
    if args.iter().any(|a| a == "--demo") {
        app.add_systems(Update, play_demo);
    }
    app.run()
}

/// The station named with `--select`, once the line exists.
fn select(
    options: Res<Options>,
    stations: Query<(Entity, &Name), With<Station>>,
    mut selected: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    let Some(station) = stations
        .iter()
        .find(|(_, name)| Some(name.as_str()) == options.select.as_deref())
        .map(|(entity, _)| entity)
    else {
        return;
    };
    selected.0 = Some(station);
    commands.entity(station).insert(Selected);
}

#[derive(Component)]
struct Panel;

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::default(),
        TextFont::from_font_size(15.0),
        TextColor(Color::srgb(0.16, 0.18, 0.21)),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
    ));
}

/// The status colors, in a corner of the window.
fn spawn_legend(mut commands: Commands) {
    let ink = Color::srgb(0.16, 0.18, 0.21);
    let rows: Vec<_> = [
        StationStatus::Working,
        StationStatus::Starved,
        StationStatus::Blocked,
        StationStatus::Down,
        StationStatus::Maintenance,
    ]
    .into_iter()
    .map(|status| {
        (
            Node {
                column_gap: px(8),
                align_items: AlignItems::Center,
                ..default()
            },
            children![
                (
                    Node {
                        width: px(14),
                        height: px(14),
                        ..default()
                    },
                    BackgroundColor(status_color(status)),
                ),
                (
                    Text::new(format!("{status:?}")),
                    TextFont::from_font_size(13.0),
                    TextColor(ink),
                ),
            ],
        )
    })
    .collect();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        },
        Children::spawn(SpawnIter(rows.into_iter())),
    ));
}

fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    stations: Query<(&Name, &StationStatus, Has<Selected>), With<Station>>,
    clock: Option<Single<&SimClock, With<ProductionLine>>>,
) {
    let selected: Vec<String> = stations
        .iter()
        .filter(|(_, _, selected)| *selected)
        .map(|(name, status, _)| format!("{name} ({status:?})"))
        .collect();
    let time = clock.map_or(0.0, |clock| clock.now_s);
    let selected = if selected.is_empty() {
        "-".to_string()
    } else {
        selected.join(", ")
    };
    panel.0 = format!(
        "line 1 at {:02}:{:02} simulated, 10x\n\
         selected: {selected}\n\
         click select, wheel zoom, right drag pan",
        (time / 3600.0) as u32,
        (time / 60.0 % 60.0) as u32,
    );
}

// ANCHOR: demo
/// The mouse's own pointer, driven by `PointerInput` messages, as in
/// Chapter 8: the click goes through mesh picking and the observers.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<TwinSchematicCamera>>,
    drawings: Query<(&DrawingOf, &GlobalTransform), With<StationDrawing>>,
    names: Query<&Name>,
    mut pointer: MessageWriter<PointerInput>,
) {
    let (camera, camera_transform) = *camera;
    let Some(wash) = drawings
        .iter()
        .find(|(of, _)| names.get(of.0).is_ok_and(|name| name.as_str() == "Wash"))
        .map(|(_, at)| at.translation() + Vec3::new(-30.0, -25.0, 0.0))
    else {
        return;
    };
    // Frames counted from the first with the drawing, however long the
    // line took to load.
    *frame += 1;
    let Ok(position) = camera.world_to_viewport(camera_transform, wash) else {
        return;
    };
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    let location = Location { target, position };
    let primary = PointerButton::Primary;
    let action = match *frame {
        30 => PointerAction::Move { delta: Vec2::ZERO },
        32 => PointerAction::Press(primary),
        34 => PointerAction::Release(primary),
        _ => return,
    };
    pointer.write(PointerInput::new(PointerId::Mouse, location, action));
}
// ANCHOR_END: demo
