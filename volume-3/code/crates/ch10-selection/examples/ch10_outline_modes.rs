// harness: window frame=60 args="--width 16"
//! One machine of the cell, three times, outlined three ways by
//! `bevy_mod_outline`: vertex extrusion along the mesh's own normals,
//! vertex extrusion along generated outline normals, and jump flood. The
//! housing's edges are sharp, as a CAD export's are: each corner is one
//! vertex per face.
//!
//! Controls: [1] [2] [3] outline width 3, 8 or 16 px; [S] stencils on or
//! off; left drag orbit, right drag pan, wheel zoom.
//!
//! Options: `--width PX` starts with that width; `--no-stencils` starts
//! without stencils; `--along` looks along the row, so that each machine
//! hides part of the one behind it.
//!
//! Run with: `cargo run -p ch10-selection --example ch10_outline_modes`

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;
use bevy_mod_outline::{
    GenerateOutlineNormalsSettings, OutlineMeshExt, OutlineMode, OutlinePlugin,
    OutlineStencil, OutlineStencilEnabled, OutlineVolume, PropagateOutline,
};
use ch04_cameras::input::CameraInputPlugin;
use ch10_selection::channels::SELECTION;
use ch10_selection::models::{FIXTURE_OFFSET, HOUSING_OFFSET, fixture_parts, housing};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let width = args
        .iter()
        .position(|a| a == "--width")
        .and_then(|i| args.get(i + 1)?.parse::<f32>().ok())
        .unwrap_or(8.0);
    let stencils = !args.iter().any(|a| a == "--no-stencils");
    let along = args.iter().any(|a| a == "--along");
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Outline modes".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            DefaultPanOrbitCameraPlugins,
            CameraInputPlugin,
            OutlinePlugin::EXTRUDE_VERTEX,
        ))
        .insert_resource(Width(width))
        .insert_resource(Options { stencils, along })
        .add_systems(Startup, (spawn_machines, spawn_view, spawn_labels))
        .add_systems(Update, (keys, apply_width))
        .run();
}

#[derive(Resource)]
struct Width(f32);

#[derive(Resource)]
struct Options {
    stencils: bool,
    along: bool,
}

/// The three ways, left to right.
#[derive(Clone, Copy)]
enum Way {
    MeshNormals,
    OutlineNormals,
    JumpFlood,
}

impl Way {
    fn label(self) -> &'static str {
        match self {
            Self::MeshNormals => "extrusion, the mesh's normals",
            Self::OutlineNormals => "extrusion, generated outline normals",
            Self::JumpFlood => "jump flood",
        }
    }
}

const WAYS: [(Way, f32); 3] = [
    (Way::MeshNormals, -1.15),
    (Way::OutlineNormals, 0.0),
    (Way::JumpFlood, 1.15),
];

// ANCHOR: spawn_machines
/// Each machine has its own meshes, so that only the middle one has outline
/// normals; the outline is set on the machine and propagates to its parts.
fn spawn_machines(
    mut commands: Commands,
    options: Res<Options>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.68, 0.58),
        perceptual_roughness: 0.6,
        ..default()
    });
    let steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.72, 0.74, 0.76),
        perceptual_roughness: 0.45,
        ..default()
    });
    let settings = GenerateOutlineNormalsSettings::default();
    for (way, x) in WAYS {
        let mut prepare = |mesh: Mesh| match way {
            Way::OutlineNormals => {
                meshes.add(mesh.with_generated_outline_normals(&settings).unwrap())
            }
            Way::MeshNormals | Way::JumpFlood => meshes.add(mesh),
        };
        let shell = prepare(housing(1).mesh);
        let fixture: Vec<_> = fixture_parts()
            .into_iter()
            .map(|part| prepare(part.mesh))
            .collect();
        let mode = match way {
            Way::JumpFlood => OutlineMode::FloodFlat,
            _ => OutlineMode::ExtrudeFlat,
        };
        commands
            .spawn((
                Name::new(way.label()),
                Transform::from_xyz(x, 0.0, 0.0),
                Visibility::default(),
                OutlineVolume {
                    visible: true,
                    width: 8.0,
                    colour: SELECTION,
                },
                OutlineStencil {
                    enabled: if options.stencils {
                        OutlineStencilEnabled::Always
                    } else {
                        OutlineStencilEnabled::Never
                    },
                    ..default()
                },
                mode,
                PropagateOutline,
            ))
            .with_children(|machine| {
                machine.spawn((
                    Mesh3d(shell),
                    MeshMaterial3d(body.clone()),
                    Transform::from_translation(HOUSING_OFFSET),
                ));
                machine
                    .spawn((
                        Transform::from_translation(FIXTURE_OFFSET),
                        Visibility::default(),
                    ))
                    .with_children(|model| {
                        for mesh in fixture {
                            model.spawn((Mesh3d(mesh), MeshMaterial3d(steel.clone())));
                        }
                    });
            });
    }
}
// ANCHOR_END: spawn_machines

fn spawn_view(
    mut commands: Commands,
    options: Res<Options>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (eye, target) = if options.along {
        (Vec3::new(3.1, 0.9, 1.3), Vec3::new(0.0, 0.2, 0.0))
    } else {
        (Vec3::new(0.55, 1.25, 2.6), Vec3::new(0.0, 0.18, 0.0))
    };
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        PanOrbitCamera::default()
            .with_initial_anchor_depth(f64::from(eye.distance(target))),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(5.0, 3.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.30, 0.31, 0.33))),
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

#[derive(Component)]
struct Panel;

fn spawn_labels(mut commands: Commands) {
    let font = TextFont {
        font_size: FontSize::Px(16.0),
        ..default()
    };
    commands.spawn((
        Panel,
        Text::default(),
        font.clone(),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(12),
            ..default()
        },
    ));
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            width: percent(100),
            justify_content: JustifyContent::SpaceAround,
            ..default()
        })
        .with_children(|row| {
            for (way, _) in WAYS {
                row.spawn((Text::new(way.label()), font.clone()));
            }
        });
}

fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut width: ResMut<Width>,
    mut stencils: Query<&mut OutlineStencil>,
) {
    for (key, px) in [
        (KeyCode::Digit1, 3.0),
        (KeyCode::Digit2, 8.0),
        (KeyCode::Digit3, 16.0),
    ] {
        if keys.just_pressed(key) {
            width.0 = px;
        }
    }
    if keys.just_pressed(KeyCode::KeyS) {
        for mut stencil in &mut stencils {
            stencil.enabled = match stencil.enabled {
                OutlineStencilEnabled::Always => OutlineStencilEnabled::Never,
                _ => OutlineStencilEnabled::Always,
            };
        }
    }
}

fn apply_width(
    width: Res<Width>,
    mut volumes: Query<&mut OutlineVolume>,
    stencils: Query<&OutlineStencil>,
    mut panel: Single<&mut Text, With<Panel>>,
) {
    if width.is_changed() {
        for mut volume in &mut volumes {
            volume.width = width.0;
        }
    }
    let stencil = stencils
        .iter()
        .next()
        .is_some_and(|s| s.enabled != OutlineStencilEnabled::Never);
    panel.0 = format!(
        "outline width {} px  [1] 3  [2] 8  [3] 16\n\
         stencils {}  [S]\n\
         left drag orbit, right drag pan, wheel zoom",
        width.0,
        if stencil { "on" } else { "off" },
    );
}
