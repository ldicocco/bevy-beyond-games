// harness: window frame=150 args="--demo"
//! A machining cell of six machines, each a station housing with a shaft
//! fixture inside, from Chapter 7's model files. Status is the surface
//! color, hover a thin dashed box, selection a thick box whose hidden edges
//! show dashed, an alarm a marker that pulses until it is acknowledged; or
//! hover, selection and alarm as one outline around the machine.
//! The machines are picked by their triangles or by their colliders, and
//! the panel shows what the chosen backend costs per frame.
//!
//! Controls: click select, Ctrl or Cmd and click toggle, Shift and drag a
//! rectangle (left to right: entirely inside; right to left: touched), Esc
//! or a click on the floor clear; [P] mesh or collider picking; [T] hover
//! as a box, a tint or an outline; [F] raise an alarm on the selection, [A]
//! acknowledge it, [C] clear it; left drag orbit, right drag pan, wheel
//! zoom.
//!
//! Options: `--detail K` builds the housings in memory with every face
//! split into K x K pairs of triangles (Chapter 7's heavy housing);
//! `--colliders` starts with collider picking; `--outlines` starts with
//! outlines; `--demo` plays a script with
//! a pointer of its own: it clicks M2, adds M6 to the selection, rests on
//! M4, and M5 raises an alarm. On exit, the program prints what picking
//! cost per frame.
//!
//! Run with: `cargo run -p ch10-selection --example ch10_select_cell`

use avian3d::prelude::*;
use bevy::camera::RenderTarget;
use bevy::camera::primitives::Aabb;
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::picking::pointer::{
    Location, PointerAction, PointerButton, PointerId, PointerInput,
};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};
use bevy_mod_outline::{GenerateOutlineNormalsSettings, OutlineMeshExt, OutlinePlugin};
use ch04_cameras::input::{CameraInputPlugin, PointerGate};
use ch07_engineering_geometry::{CadModelRoot, CadPlugin, CadSettings, ColliderShape};
use ch10_selection::bounds::machine_bounds;
use ch10_selection::channels::own_material;
use ch10_selection::models::{FIXTURE_OFFSET, HOUSING_OFFSET, housing};
use ch10_selection::{
    Alarm, AlarmMark, ChannelsPlugin, Highlight, HighlightPlugin, HoverStyle, Machine,
    MachineMaterial, OutlinesPlugin, PickingCost, PickingCostPlugin, PickingMode,
    SelectPlugin, Selected, Status, TimedMeshPickingPlugin,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let detail = args
        .iter()
        .position(|a| a == "--detail")
        .and_then(|i| args.get(i + 1)?.parse::<usize>().ok());
    let demo = args.iter().any(|a| a == "--demo");
    let mode = if args.iter().any(|a| a == "--colliders") {
        PickingMode::Colliders
    } else {
        PickingMode::Meshes
    };
    let style = if args.iter().any(|a| a == "--outlines") {
        HoverStyle::Outline
    } else {
        HoverStyle::Frame
    };
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Selection and highlighting".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            })
            // The model files are Chapter 7's.
            .set(AssetPlugin {
                file_path: "../ch07-engineering-geometry/assets".into(),
                ..default()
            }),
        DefaultPanOrbitCameraPlugins,
        CameraInputPlugin,
        CadPlugin,
    ))
    // ANCHOR: plugins
    .add_plugins((
        // Both picking backends: Bevy's against triangles (here with a
        // clock, in place of `MeshPickingPlugin`), Avian's against colliders.
        // Neither is part of `DefaultPlugins` or `PhysicsPlugins`.
        TimedMeshPickingPlugin,
        PhysicsPlugins::default(),
        PhysicsPickingPlugin,
        HighlightPlugin,
        ChannelsPlugin,
        // Outlines by vertex extrusion, unless an entity asks otherwise.
        OutlinePlugin::EXTRUDE_VERTEX,
        OutlinesPlugin,
        SelectPlugin,
        PickingCostPlugin,
    ))
    // ANCHOR_END: plugins
    .insert_resource(Detail(detail))
    .insert_resource(mode)
    .insert_resource(style)
    .add_systems(Startup, (spawn_cell, spawn_view, spawn_panel))
    .add_systems(Update, (keys, gate_camera, show_panel))
    .add_systems(Last, report_on_exit);
    if demo {
        app.add_systems(Update, play_demo);
    }
    app.run();
}

#[derive(Resource)]
struct Detail(Option<usize>);

const MACHINES: [(&str, Vec3, Status); 6] = [
    ("M1", Vec3::new(-1.6, 0.0, 0.0), Status::Running),
    ("M2", Vec3::new(0.0, 0.0, 0.0), Status::Running),
    ("M3", Vec3::new(1.6, 0.0, 0.0), Status::Idle),
    ("M4", Vec3::new(-1.6, 0.0, -1.6), Status::Blocked),
    ("M5", Vec3::new(0.0, 0.0, -1.6), Status::Running),
    ("M6", Vec3::new(1.6, 0.0, -1.6), Status::Running),
];

// ANCHOR: spawn_cell
/// Each machine is an entity with two models below it: the housing and,
/// inside it, the fixture. Their parts arrive when the files are loaded,
/// as children of the models; the machine answers for all of them.
fn spawn_cell(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    detail: Res<Detail>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // The fixture's colliders are built by the loader, on its thread.
    let fixture = asset_server
        .load_builder()
        .with_settings(|settings: &mut CadSettings| {
            settings.collider = Some(ColliderShape::Trimesh);
        })
        .load("models/fixture.obj");
    // With `--detail`, one detailed housing and its collider, shared.
    let heavy = detail.0.map(|k| {
        let part = housing(k);
        let collider = ColliderShape::Trimesh.build(&part.mesh).unwrap();
        let mesh = part
            .mesh
            .with_generated_outline_normals(&GenerateOutlineNormalsSettings::default())
            .unwrap();
        (meshes.add(mesh), collider)
    });
    let body = materials.add(StandardMaterial {
        perceptual_roughness: 0.6,
        ..default()
    });
    for (name, at, status) in MACHINES {
        let material = own_material(&mut materials, &body);
        let mut machine = commands.spawn((
            Machine,
            Name::new(name),
            status,
            MachineMaterial(material.clone()),
            Transform::from_translation(at),
        ));
        machine.with_child((
            CadModelRoot {
                model: fixture.clone(),
                material: None,
            },
            Transform::from_translation(FIXTURE_OFFSET),
        ));
        match &heavy {
            // Chapter 7's housing file says millimeters, Z up, and a
            // triangle-mesh collider in its `.meta` file.
            None => machine.with_child((
                CadModelRoot {
                    model: asset_server.load("models/housing.stl"),
                    material: Some(material),
                },
                Transform::from_translation(HOUSING_OFFSET),
            )),
            Some((mesh, collider)) => machine.with_child((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                collider.clone(),
                Transform::from_translation(HOUSING_OFFSET),
            )),
        };
    }
}
// ANCHOR_END: spawn_cell

fn spawn_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let eye = Vec3::new(0.9, 2.6, 3.9);
    let target = Vec3::new(0.0, 0.2, -0.8);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        PanOrbitCamera::default()
            .with_initial_anchor_depth(f64::from(eye.distance(target))),
    ));
    // The floor is not pickable: a click on it reaches the window, which
    // clears the selection.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(7.0, 6.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.30, 0.31, 0.33))),
        Transform::from_xyz(0.0, 0.0, -0.8),
        Pickable::IGNORE,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-2.0, 5.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

// ANCHOR: gate
/// Shift drags a selection box, so the camera must not orbit meanwhile:
/// Chapter 4's input starts no gesture while its gate is closed.
fn gate_camera(keys: Res<ButtonInput<KeyCode>>, mut gate: ResMut<PointerGate>) {
    let open = !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if gate.open != open {
        gate.open = open;
    }
}
// ANCHOR_END: gate

// ANCHOR: keys
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<PickingMode>,
    mut style: ResMut<HoverStyle>,
    mut selected: Query<(Entity, &mut Status, Option<&mut Alarm>), With<Selected>>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        *mode = match *mode {
            PickingMode::Meshes => PickingMode::Colliders,
            PickingMode::Colliders => PickingMode::Meshes,
        };
    }
    if keys.just_pressed(KeyCode::KeyT) {
        *style = match *style {
            HoverStyle::Frame => HoverStyle::Tint,
            HoverStyle::Tint => HoverStyle::Outline,
            HoverStyle::Outline => HoverStyle::Frame,
        };
    }
    for (machine, mut status, alarm) in &mut selected {
        if keys.just_pressed(KeyCode::KeyF) {
            raise_alarm(&mut commands, machine, &mut status);
        }
        if keys.just_pressed(KeyCode::KeyA)
            && let Some(mut alarm) = alarm
        {
            alarm.acknowledged = true;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            commands.entity(machine).remove::<Alarm>();
            *status = Status::Running;
        }
    }
}

fn raise_alarm(commands: &mut Commands, machine: Entity, status: &mut Status) {
    *status = Status::Down;
    commands.entity(machine).insert(Alarm {
        text: "spindle overload".into(),
        acknowledged: false,
    });
}
// ANCHOR_END: keys

#[derive(Component)]
struct Panel;

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Panel,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    mode: Res<PickingMode>,
    style: Res<HoverStyle>,
    cost: Res<PickingCost>,
    machines: Query<(&Name, &Highlight, &Status, Option<&Alarm>), With<Machine>>,
) {
    let names = |pick: &dyn Fn(&Highlight) -> bool| {
        let mut names: Vec<&str> = machines
            .iter()
            .filter(|(_, h, ..)| pick(h))
            .map(|(name, ..)| name.as_str())
            .collect();
        names.sort();
        if names.is_empty() {
            "-".to_string()
        } else {
            names.join(", ")
        }
    };
    let backend = match *mode {
        PickingMode::Meshes => "triangles (Bevy's mesh backend)",
        PickingMode::Colliders => "colliders (Avian's backend)",
    };
    let cost = cost
        .median_us(*mode)
        .map_or("-".to_string(), |us| format!("{us:.1} us per frame"));
    let hover = match *style {
        HoverStyle::Frame => "a box",
        HoverStyle::Tint => "a tint",
        HoverStyle::Outline => "an outline",
    };
    let mut alarms: Vec<String> = machines
        .iter()
        .filter_map(|(name, h, status, alarm)| {
            let alarm = alarm?;
            let state = if h.alarm == AlarmMark::Acknowledged {
                "acknowledged"
            } else {
                "active"
            };
            Some(format!("{name} {} ({state}, {status:?})", alarm.text))
        })
        .collect();
    alarms.sort();
    panel.0 = format!(
        "[P] picking by {backend}: {cost}\n\
         [T] hover shown as {hover}\n\
         hovered: {}\n\
         selected: {}\n\
         alarms: {}\n\
         click select, Ctrl/Cmd+click toggle, Shift+drag box, Esc clear\n\
         [F] alarm on selection, [A] acknowledge, [C] clear\n\
         left drag orbit, right drag pan, wheel zoom",
        names(&|h| h.hovered),
        names(&|h| h.selected),
        if alarms.is_empty() {
            "-".to_string()
        } else {
            alarms.join("; ")
        },
    );
}

/// What each backend cost per frame, over the last frames it ran.
fn report_on_exit(mut exit: MessageReader<AppExit>, cost: Res<PickingCost>) {
    if exit.read().next().is_none() {
        return;
    }
    for (mode, label) in [
        (PickingMode::Meshes, "triangles"),
        (PickingMode::Colliders, "colliders"),
    ] {
        if let Some(us) = cost.median_us(mode) {
            println!("picking by {label}: median {us:.1} us per frame");
        }
    }
}

/// The machines the script points at, and what finds them on the screen:
/// the camera, and the hierarchy and boxes of the machines' parts.
#[derive(SystemParam)]
struct ScriptTargets<'w, 's> {
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    machines: Query<
        'w,
        's,
        (
            Entity,
            &'static Name,
            &'static GlobalTransform,
            &'static mut Status,
        ),
        With<Machine>,
    >,
    children: Query<'w, 's, &'static Children>,
    parts: Query<'w, 's, (&'static GlobalTransform, &'static Aabb)>,
}

// ANCHOR: demo
/// A pointer of the script's own: `PointerInput` messages are what Bevy's
/// picking reads from the mouse, so the scripted click goes through the
/// backends, the hover map and the click observers like a real one.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    targets: ScriptTargets,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: Commands,
) {
    let ScriptTargets {
        camera,
        machines,
        children,
        parts,
    } = targets;
    *frame += 1;
    let (camera, camera_transform) = *camera;
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    // The middle of a machine's box, on the screen.
    let on_screen = |name: &str| {
        let (machine, _, transform, _) =
            machines.iter().find(|(_, n, ..)| n.as_str() == name)?;
        let bounds = machine_bounds(machine, transform, &children, &parts)?;
        let middle = transform.transform_point(bounds.center().into());
        camera.world_to_viewport(camera_transform, middle).ok()
    };
    let mut send = |name: &str, action: PointerAction| {
        if let Some(position) = on_screen(name) {
            let location = Location {
                target: target.clone(),
                position,
            };
            pointer.write(PointerInput::new(PointerId::Mouse, location, action));
        }
    };
    let primary = PointerButton::Primary;
    match *frame {
        60 => send("M2", PointerAction::Move { delta: Vec2::ZERO }),
        62 => send("M2", PointerAction::Press(primary)),
        64 => send("M2", PointerAction::Release(primary)),
        70 => {
            // As Ctrl and a click would.
            if let Some((m6, ..)) =
                machines.iter().find(|(_, n, ..)| n.as_str() == "M6")
            {
                commands.entity(m6).insert(Selected);
            }
        }
        80 => send("M4", PointerAction::Move { delta: Vec2::ZERO }),
        90 => {
            for (machine, name, _, mut status) in machines {
                if name.as_str() == "M5" {
                    raise_alarm(&mut commands, machine, &mut status);
                }
            }
        }
        _ => {}
    }
}
// ANCHOR_END: demo
