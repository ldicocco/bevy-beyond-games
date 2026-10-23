// harness: window frame=240
//! The materials of a plant, side by side in the hall: paint with and
//! without a clear lacquer, stainless steel with a satin and a polished
//! finish, rubber and a ball of polycarbonate, under a work light, with
//! hazard stripes painted in front of them as a decal.
//!
//! Controls:
//! - T: screen-space transmission on and off (the polycarbonate turns opaque
//!   without it)
//!
//! Run with: `cargo run -p ch13-realistic-views --example ch13_plant_materials`
//! Options:  `-- --no-sky-light` (no environment light: what the metals and
//!           the lacquer reflect without it)

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::pbr::ScreenSpaceTransmission;
use bevy::pbr::decal::{ForwardDecal, ForwardDecalMaterial, ForwardDecalMaterialExt};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ch13_realistic_views::hall::{HallPlugin, PlantMaterials, add_mesh};
use ch13_realistic_views::looks::{LooksPlugin, Quality, presentation_camera};
use ch13_realistic_views::sky::SkyPlugin;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Plant materials".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins((HallPlugin, SkyPlugin, LooksPlugin))
        // After `HallPlugin` has made the shared materials.
        .add_systems(PostStartup, spawn_board)
        .add_systems(Update, (place_labels, toggle_transmission))
        .run();
}

/// A text that follows a point in the scene.
#[derive(Component)]
struct Label(Vec3);

/// Where the board stands: on the north side of the hall, between the Mill
/// and the Drill.
const BOARD_Z: f32 = -6.0;

// ANCHOR: samples
fn samples(
    plant: &PlantMaterials,
    materials: &mut Assets<StandardMaterial>,
) -> Vec<(&'static str, Handle<StandardMaterial>)> {
    // The plant's materials are shared assets; the variants are copies.
    let mut variant = |of: &Handle<StandardMaterial>,
                       change: fn(&mut StandardMaterial)| {
        let mut material = materials.get(of).expect("made by HallPlugin").clone();
        change(&mut material);
        materials.add(material)
    };
    // The machines' blue paint, as it is (with lacquer) and without.
    let paint = variant(&plant.accent, |m| m.clearcoat = 0.0);
    let polished = variant(&plant.stainless, |m| m.perceptual_roughness = 0.08);
    let polycarbonate = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        // Light passes through and is bent: 90% transmitted, a refractive
        // index of 1.58, and a thickness (the ball's diameter) for the bend.
        specular_transmission: 0.9,
        ior: 1.58,
        thickness: 0.44,
        perceptual_roughness: 0.05,
        ..default()
    });
    vec![
        ("paint", paint),
        ("paint + lacquer", plant.accent.clone()),
        ("satin steel", plant.stainless.clone()),
        ("polished steel", polished),
        ("rubber", plant.rubber.clone()),
        ("polycarbonate", polycarbonate),
    ]
}
// ANCHOR_END: samples

fn spawn_board(
    mut commands: Commands,
    plant: Res<PlantMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut decals: ResMut<Assets<ForwardDecalMaterial<StandardMaterial>>>,
    mut images: ResMut<Assets<Image>>,
) {
    let ball = add_mesh(&mut meshes, Sphere::new(0.22).mesh().uv(48, 24));
    let pedestal = add_mesh(&mut meshes, Cylinder::new(0.12, 0.9));
    let samples = samples(&plant, &mut materials);
    for (i, (name, material)) in samples.into_iter().enumerate() {
        let x = -5.5 + 0.8 * i as f32;
        commands.spawn((
            Mesh3d(pedestal.clone()),
            MeshMaterial3d(plant.structure.clone()),
            Transform::from_xyz(x, 0.45, BOARD_Z),
        ));
        commands.spawn((
            Mesh3d(ball.clone()),
            MeshMaterial3d(material),
            Transform::from_xyz(x, 1.12, BOARD_Z),
        ));
        commands.spawn((
            Label(Vec3::new(x, 0.8, BOARD_Z + 0.2)),
            Text::new(name),
            TextFont::from_font_size(14.0),
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            Node {
                position_type: PositionType::Absolute,
                padding: px(3).all(),
                ..default()
            },
        ));
    }

    // ANCHOR: work_light
    // A work light above the board, a small and strong source (12,000 lm):
    // its sharp highlights show what the hall's large, soft lights blur.
    commands.spawn((
        PointLight {
            intensity: 12_000.0,
            radius: 0.05,
            range: 8.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-3.5, 2.4, BOARD_Z + 2.6),
    ));
    // ANCHOR_END: work_light

    // ANCHOR: decal
    // Hazard stripes in front of the board, painted by a decal: a textured
    // quad that blends into whatever surface lies under it.
    let stripes = images.add(hazard_stripes());
    commands.spawn((
        ForwardDecal,
        MeshMaterial3d(decals.add(ForwardDecalMaterial {
            base: StandardMaterial {
                base_color_texture: Some(stripes),
                perceptual_roughness: 0.7,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: ForwardDecalMaterialExt {
                depth_fade_factor: 1.0,
            },
        })),
        // 4.8 m along the board, 0.3 m deep; the decal's quad lies in its
        // local XZ plane.
        Transform::from_xyz(-3.5, 0.0, BOARD_Z + 0.45)
            .with_scale(Vec3::new(4.8, 1.0, 0.3)),
    ));
    // ANCHOR_END: decal

    // ANCHOR: camera
    let mut camera = commands.spawn((
        presentation_camera(Quality::High),
        // Specular transmission reads the picture behind a transparent
        // object from a copy of the frame, an opt-in since Bevy 0.20.
        ScreenSpaceTransmission::default(),
        // Forward decals compare their depth with the scene's.
        DepthPrepass,
        Transform::from_xyz(-3.5, 1.55, BOARD_Z + 3.2)
            .looking_at(Vec3::new(-3.5, 0.95, BOARD_Z), Vec3::Y),
    ));
    if std::env::args().any(|arg| arg == "--no-sky-light") {
        // Inserted again, so that the new intensity is read.
        camera.insert(AtmosphereEnvironmentMapLight {
            intensity: 0.0,
            ..default()
        });
    }
    // ANCHOR_END: camera
}

/// Yellow and black diagonal stripes, 128 by 16 pixels, made in memory.
fn hazard_stripes() -> Image {
    let (w, h) = (128u32, 16u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let yellow = ((x + y) / 8) % 2 == 0;
            pixels.extend_from_slice(if yellow {
                &[245, 190, 10, 255]
            } else {
                &[20, 20, 20, 255]
            });
        }
    }
    Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Keeps each label under its sample, where the camera sees it.
fn place_labels(
    camera: Single<(&Camera, &GlobalTransform)>,
    mut labels: Query<(&Label, &mut Node, &ComputedNode)>,
) {
    let (camera, transform) = *camera;
    for (Label(at), mut node, computed) in &mut labels {
        if let Ok(position) = camera.world_to_viewport(transform, *at) {
            let size = computed.size() * computed.inverse_scale_factor();
            node.left = px(position.x - size.x / 2.0);
            node.top = px(position.y);
        }
    }
}

fn toggle_transmission(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    camera: Single<(Entity, Has<ScreenSpaceTransmission>), With<Camera3d>>,
) {
    if keys.just_pressed(KeyCode::KeyT) {
        let (entity, on) = *camera;
        if on {
            commands.entity(entity).remove::<ScreenSpaceTransmission>();
        } else {
            commands
                .entity(entity)
                .insert(ScreenSpaceTransmission::default());
        }
    }
}
