// harness: window frame=150 args="--demo"
//! A line of five stations drawn as a schematic with `bevy_prototype_lyon`:
//! stations as rounded rectangles in their status colors, conveyors as
//! polylines with arrowheads and a row of slots for their buffers, light
//! barriers as small circles, and a rework loop back to the Mill. The line
//! changes once a second on a script.
//!
//! Controls: click a station to select it, click the background or press
//! Esc to clear; hover a conveyor; wheel zoom, right drag pan; [W] strokes
//! in world units or in pixels.
//!
//! Options: `--demo` plays a script with the mouse's pointer: it clicks the
//! Wash and rests on the rework conveyor.
//!
//! Run with: `cargo run -p ch08-shapes --example ch08_line_schematic`

use bevy::camera::RenderTarget;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::pointer::{
    Location, PointerAction, PointerButton, PointerId, PointerInput,
};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};
use bevy_prototype_lyon::prelude::*;
use ch08_shapes::line::{Place, Route};
use ch08_shapes::schematic::PAPER;
use ch08_shapes::{
    Conveyor, LinePlugin, Queue, SchematicPlugin, Selected, Station, Status,
    StrokeWidths, Tessellated,
};

fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let mut app = App::new();
    // ANCHOR: plugins
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "A line schematic".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }),
        // lyon's tessellation, and Bevy's mesh picking, which sees `Mesh2d`
        // as well as `Mesh3d`. Neither is part of `DefaultPlugins`.
        ShapePlugin,
        MeshPickingPlugin,
        LinePlugin,
        SchematicPlugin,
    ))
    // ANCHOR_END: plugins
    .insert_resource(ClearColor(PAPER))
    .add_systems(Startup, (spawn_camera, spawn_panel))
    .add_systems(Update, (pan_and_zoom, keys, show_panel));
    if demo {
        app.add_systems(Update, play_demo);
    }
    app.run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Msaa::Sample4,
        Transform::from_xyz(0.0, -20.0, 0.0),
    ));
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
        ortho.scale = (ortho.scale * 0.9_f32.powf(scroll.delta.y)).clamp(0.1, 10.0);
    }
    if buttons.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO {
        let delta = Vec2::new(-motion.delta.x, motion.delta.y) * ortho.scale;
        transform.translation += delta.extend(0.0);
    }
}

fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut widths: ResMut<StrokeWidths>,
    selection: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::KeyW) {
        *widths = match *widths {
            StrokeWidths::World => StrokeWidths::Pixels,
            StrokeWidths::Pixels => StrokeWidths::World,
        };
    }
    if keys.just_pressed(KeyCode::Escape) {
        for entity in &selection {
            commands.entity(entity).remove::<Selected>();
        }
    }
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

fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    stations: Query<(&Station, &Status, Has<Selected>)>,
    conveyors: Query<(&Conveyor, &Queue, &bevy::picking::hover::Hovered)>,
    names: Query<&Station>,
    widths: Res<StrokeWidths>,
    tessellated: Res<Tessellated>,
    mut most: Local<usize>,
) {
    *most = (*most).max(tessellated.0);
    let selected: Vec<String> = stations
        .iter()
        .filter(|(_, _, selected)| *selected)
        .map(|(station, status, _)| format!("{} ({status:?})", station.name))
        .collect();
    let hovered: Vec<String> = conveyors
        .iter()
        .filter(|(_, _, hovered)| hovered.get())
        .map(|(conveyor, queue, _)| {
            let name = |e| names.get(e).map_or("?", |s| s.name);
            format!(
                "{} -> {}, {} of {} parts",
                name(conveyor.from),
                name(conveyor.to),
                queue.0,
                conveyor.capacity
            )
        })
        .collect();
    let or_dash = |v: Vec<String>| {
        if v.is_empty() {
            "-".to_string()
        } else {
            v.join(", ")
        }
    };
    panel.0 = format!(
        "selected: {}\n\
         conveyor under the pointer: {}\n\
         tessellated in the last frame: {} shapes (most so far: {})\n\
         [W] strokes in {}\n\
         click select, Esc clear, wheel zoom, right drag pan",
        or_dash(selected),
        or_dash(hovered),
        tessellated.0,
        *most,
        match *widths {
            StrokeWidths::World => "world units",
            StrokeWidths::Pixels => "pixels",
        },
    );
}

// ANCHOR: demo
/// The mouse's own pointer, driven by `PointerInput` messages, as in
/// Chapter 10: the click goes through mesh picking and the observers.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera2d>>,
    stations: Query<(&Station, &Place)>,
    conveyors: Query<(&Conveyor, &Route)>,
    names: Query<&Station>,
    mut pointer: MessageWriter<PointerInput>,
) {
    *frame += 1;
    let (camera, camera_transform) = *camera;
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    let mut send = |at: Vec2, action: PointerAction| {
        if let Ok(position) = camera.world_to_viewport(camera_transform, at.extend(0.0))
        {
            let location = Location {
                target: target.clone(),
                position,
            };
            pointer.write(PointerInput::new(PointerId::Mouse, location, action));
        }
    };
    let wash = stations
        .iter()
        .find(|(s, _)| s.name == "Wash")
        .map(|(_, place)| place.0 + Vec2::new(-40.0, 20.0));
    // The rework loop's long bottom segment, 6 pixels beside its center line.
    let rework = conveyors
        .iter()
        .find(|(c, _)| {
            names.get(c.to).is_ok_and(|s| s.name == "Mill") && c.capacity == 8
        })
        .map(|(_, route)| (route.0[1] + route.0[2]) / 2.0 + Vec2::new(0.0, 6.0));
    let primary = PointerButton::Primary;
    match (*frame, wash, rework) {
        (60, Some(at), _) => send(at, PointerAction::Move { delta: Vec2::ZERO }),
        (62, Some(at), _) => send(at, PointerAction::Press(primary)),
        (64, Some(at), _) => send(at, PointerAction::Release(primary)),
        (80, _, Some(at)) => send(at, PointerAction::Move { delta: Vec2::ZERO }),
        _ => {}
    }
}
// ANCHOR_END: demo
