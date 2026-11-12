// harness: window frame=150 args="--demo"
//! Chapter 8's line schematic, annotated: a symbol from an SVG file above
//! every station, tinted red while the station is down, its blade or fan
//! turning while the station runs; dimension lines between the stations in
//! meters; notes on leaders; and, in Bevy UI, a legend of the status colors
//! and a scale bar that follows the zoom.
//!
//! Controls: click a station or its symbol to select it; wheel zoom, right
//! drag pan.
//!
//! Options: `--demo` clicks the Wash's symbol, which selects the Wash.
//!
//! Run with: `cargo run -p ch09-symbols --example ch09_annotated_line`

use bevy::camera::RenderTarget;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::pointer::{
    Location, PointerAction, PointerButton, PointerId, PointerInput,
};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};
use bevy_prototype_lyon::prelude::*;
use ch08_shapes::line::Place;
use ch08_shapes::schematic::{PAPER, status_color};
use ch08_shapes::{LinePlugin, SchematicPlugin, Selected, Station, Status};
use ch09_symbols::{
    Dimension, DrawingPlugins, Leader, OutlineCost, ScaleBar, Symbol, SymbolMesh,
    SymbolSettings, SymbolSpawned, legend,
};

/// The drawing's scale: 50 units to the meter, so the stations, 250 units
/// apart, stand 5 m apart.
const UNITS_PER_METER: f32 = 50.0;
const INK: Color = Color::srgb(0.12, 0.14, 0.16);
const ALARM: Color = Color::srgb(0.80, 0.16, 0.12);

fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "An annotated line".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }),
        ShapePlugin,
        MeshPickingPlugin,
        LinePlugin,
        SchematicPlugin,
        DrawingPlugins,
    ))
    .insert_resource(ClearColor(PAPER))
    .add_systems(Startup, (spawn_camera, spawn_annotations, spawn_ui))
    .add_systems(
        Update,
        (
            add_symbols,
            tint_symbols,
            turn_parts,
            pan_and_zoom,
            show_panel,
        ),
    );
    if demo {
        app.add_systems(Update, play_demo);
    }
    app.run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((Camera2d, Msaa::Sample4, Transform::from_xyz(0.0, 30.0, 0.0)));
}

// ANCHOR: add_symbols
/// Every new station gets the symbol of its kind above its body, loaded
/// monochrome so that a material decides its color. The symbol is a child,
/// so it moves with the station, and a click on it bubbles up to the
/// station.
fn add_symbols(
    stations: Query<(Entity, &Station), Added<Station>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
) {
    for (entity, station) in &stations {
        let path = format!("symbols/{}.svg", station.name.to_lowercase());
        let symbol = asset_server
            .load_builder()
            .with_settings(|settings: &mut SymbolSettings| settings.monochrome = true)
            .load(path);
        commands.spawn((
            Symbol(symbol),
            Transform::from_xyz(0.0, 85.0, 0.3),
            ChildOf(entity),
        ));
    }
}
// ANCHOR_END: add_symbols

// ANCHOR: tint_symbols
/// A symbol is drawn in ink, and in red while its station is down: a
/// change of material color, nothing tessellated. Also when the symbol's
/// meshes appear, since their materials are new.
fn tint_symbols(
    stations: Query<(Ref<Status>, &Children)>,
    symbols: Query<Ref<SymbolSpawned>>,
    meshes: Query<&SymbolMesh>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (status, children) in &stations {
        for child in children {
            let Ok(spawned) = symbols.get(*child) else {
                continue;
            };
            if !(status.is_changed() || spawned.is_changed()) {
                continue;
            }
            let color = if *status == Status::Down { ALARM } else { INK };
            for part in
                std::iter::once(spawned.body).chain(spawned.parts.iter().copied())
            {
                if let Ok(mesh) = meshes.get(part)
                    && let Some(mut material) = materials.get_mut(&mesh.material)
                {
                    material.color = color;
                }
            }
        }
    }
}
// ANCHOR_END: tint_symbols

// ANCHOR: turn_parts
/// The saw's blade and the washer's fan turn while their station runs. A
/// part is an entity centered on its pivot, so turning it is a rotation of
/// its transform.
fn turn_parts(
    time: Res<Time>,
    stations: Query<(&Status, &Children)>,
    symbols: Query<&SymbolSpawned>,
    mut parts: Query<(&SymbolMesh, &mut Transform)>,
) {
    for (status, children) in &stations {
        if *status != Status::Running {
            continue;
        }
        for spawned in children.iter().filter_map(|c| symbols.get(c).ok()) {
            for &part in &spawned.parts {
                if let Ok((mesh, mut transform)) = parts.get_mut(part)
                    && matches!(mesh.part.as_str(), "blade" | "fan")
                {
                    transform.rotate_z(-3.0 * time.delta_secs());
                }
            }
        }
    }
}
// ANCHOR_END: turn_parts

// ANCHOR: annotations
fn spawn_annotations(mut commands: Commands) {
    let xs = [-500.0, -250.0, 0.0, 250.0, 500.0];
    // Between neighbors, from the tops of the symbols, which stand on the
    // stations' center lines; and the whole line once more above.
    for pair in xs.windows(2) {
        let meters = (pair[1] - pair[0]) / UNITS_PER_METER;
        commands.spawn(Dimension {
            from: Vec2::new(pair[0], 180.0),
            to: Vec2::new(pair[1], 180.0),
            offset: 16.0,
            label: format!("{meters:.2} m"),
        });
    }
    commands.spawn(Dimension {
        from: Vec2::new(xs[0], 180.0),
        to: Vec2::new(xs[4], 180.0),
        offset: 48.0,
        label: format!("{:.2} m", (xs[4] - xs[0]) / UNITS_PER_METER),
    });
    // Notes on the light barrier before the Wash, and on the rework loop.
    commands.spawn(Leader {
        at: Vec2::new(145.0, 53.0),
        bend: Vec2::new(105.0, -25.0),
        note: "B3 cleaned on 11 Nov".into(),
    });
    commands.spawn(Leader {
        at: Vec2::new(-60.0, -120.0),
        bend: Vec2::new(-120.0, -170.0),
        note: "rework, back to the Mill: 8 places".into(),
    });
}
// ANCHOR_END: annotations

#[derive(Component)]
struct Panel;

// ANCHOR: ui
fn spawn_ui(asset_server: Res<AssetServer>, mut commands: Commands) {
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
        font_size: FontSize::Px(14.0),
        ..default()
    };
    let entries = [
        (status_color(Status::Running), "running"),
        (status_color(Status::Idle), "idle"),
        (status_color(Status::Blocked), "blocked"),
        (status_color(Status::Down), "down"),
    ];
    commands.spawn(legend("Status", &entries, font.clone()));
    // The scale bar: a 2-meter bar whose width follows the zoom.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(16),
            bottom: px(14),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (Text::new("2 m"), font.clone(), TextColor(INK)),
            (
                ScaleBar {
                    meters: 2.0,
                    units_per_meter: UNITS_PER_METER,
                },
                Node {
                    height: px(6),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BackgroundColor(INK),
                BorderColor::all(INK),
            ),
        ],
    ));
    // ANCHOR_END: ui
    commands.spawn((
        Panel,
        Text::default(),
        font,
        TextColor(INK),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
    ));
}

fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    projection: Single<&Projection, With<Camera2d>>,
    selection: Query<&Station, With<Selected>>,
    outlines: Res<OutlineCost>,
    mut built: Local<(usize, f64)>,
) {
    if outlines.labels > 0 {
        *built = (outlines.labels, outlines.ms);
    }
    let zoom = match *projection {
        Projection::Orthographic(ortho) => 1.0 / ortho.scale,
        _ => 1.0,
    };
    let selected: Vec<&str> = selection.iter().map(|s| s.name).collect();
    panel.0 = format!(
        "zoom {zoom:.1}x   selected: {}\n\
         outline labels built: {} in {:.2} ms\n\
         click select, wheel zoom, right drag pan",
        if selected.is_empty() {
            "-".into()
        } else {
            selected.join(", ")
        },
        built.0,
        built.1,
    );
}

/// Wheel zooms around the window's center, right drag pans.
fn pan_and_zoom(
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    buttons: Res<ButtonInput<MouseButton>>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>,
) {
    let (mut transform, mut projection) = camera.into_inner();
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    if scroll.delta.y != 0.0 {
        ortho.scale = (ortho.scale * 0.9_f32.powf(scroll.delta.y)).clamp(0.05, 10.0);
    }
    if buttons.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO {
        let delta = Vec2::new(-motion.delta.x, motion.delta.y) * ortho.scale;
        transform.translation += delta.extend(0.0);
    }
}

/// Clicks the Wash's symbol with the mouse's own pointer, as Chapter 8's
/// demo did: the click lands on the symbol's mesh and bubbles up to the
/// station.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera2d>>,
    stations: Query<(&Station, &Place)>,
    mut pointer: MessageWriter<PointerInput>,
) {
    *frame += 1;
    let (camera, camera_transform) = *camera;
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    // On the washer's basin, 85 units above the station's center.
    let Some(at) = stations
        .iter()
        .find(|(s, _)| s.name == "Wash")
        .map(|(_, place)| place.0 + Vec2::new(-24.0, 85.0 - 20.0))
    else {
        return;
    };
    let Ok(position) = camera.world_to_viewport(camera_transform, at.extend(0.0))
    else {
        return;
    };
    let action = match *frame {
        60 => PointerAction::Move { delta: Vec2::ZERO },
        62 => PointerAction::Press(PointerButton::Primary),
        64 => PointerAction::Release(PointerButton::Primary),
        _ => return,
    };
    let location = Location { target, position };
    pointer.write(PointerInput::new(PointerId::Mouse, location, action));
}
