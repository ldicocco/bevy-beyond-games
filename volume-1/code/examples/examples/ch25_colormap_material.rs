// harness: window frame=90
//! A custom `Material2d` that turns a scalar field into colors on the GPU.
//!
//! The CPU computes a wave-interference field every frame and writes it into a
//! storage buffer. Two panels show the *same* buffer through two materials with
//! different colormaps, value ranges and contour settings; only a few bytes of
//! uniforms differ between them. Each panel has a colorbar that uses the same
//! material with a tiny 0..1 ramp buffer.
//!
//! Demonstrates: `Material2d`, `Material2dPlugin`, `#[derive(AsBindGroup)]` with
//! `#[uniform]` and `#[storage]`, a `ShaderType` uniform struct, `ShaderBuffer`
//! updates, pipeline specialization with `bind_group_data` and a WESL `@if`,
//! WESL imports, shader hot reloading (edit `assets/ch25/*.wesl` while it runs).
//!
//! Controls (right panel): `C` next colormap, `Up`/`Down` change the upper end
//! of the range, `K` toggle contour lines, `Space` pause the field.
//!
//! Run with: `cargo run --example ch25_colormap_material`

use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::{
        render_resource::{
            AsBindGroup, RenderPipelineDescriptor, ShaderType,
            SpecializedMeshPipelineError,
        },
        storage::ShaderBuffer,
    },
    shader::ShaderRef,
    sprite_render::{Material2d, Material2dKey, Material2dPipeline, Material2dPlugin},
};

const SHADER_PATH: &str = "ch25/colormap_material.wesl";
/// Resolution of the scalar field (cells).
const GRID: UVec2 = UVec2::new(240, 150);
/// Size of each panel on screen (logical pixels).
const PANEL: Vec2 = Vec2::new(560.0, 350.0);
const COLORMAP_NAMES: [&str; 4] = ["viridis", "inferno", "RdBu (diverging)", "gray"];

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "A colormap material".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            // Registers the asset type and the render-world machinery
            // (extraction, bind groups, pipelines) for our material.
            Material2dPlugin::<ColormapMaterial>::default(),
        ))
        .insert_resource(ClearColor(Color::srgb(0.09, 0.09, 0.11)))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (update_field, handle_keys, sync_views.after(handle_keys)),
        )
        .run();
}

// ---------------------------------------------------------------------------
// The material: Rust side of the shader interface
// ---------------------------------------------------------------------------

// ANCHOR: material
/// Everything the fragment shader needs. `AsBindGroup` turns the annotated
/// fields into GPU bindings: binding 0 is a uniform buffer, binding 1 a
/// read-only storage buffer. The plain `bool` is not a binding: it selects a
/// pipeline variant (see `specialize`).
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(ColormapMaterialKey)]
struct ColormapMaterial {
    #[uniform(0)]
    settings: ColormapSettings,
    #[storage(1, read_only)]
    field: Handle<ShaderBuffer>,
    contours: bool,
}

/// Uniform data; the layout must match the WESL struct `ColormapSettings`.
/// `ShaderType` (from the `encase` crate) handles GPU alignment rules.
#[derive(Clone, Copy, ShaderType)]
struct ColormapSettings {
    range_min: f32,
    range_max: f32,
    colormap: u32,
    contour_levels: f32,
    grid_size: UVec2,
}
// ANCHOR_END: material

// ANCHOR: specialize
/// The part of the material that decides *which pipeline* is used. Materials
/// with equal keys share a compiled pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ColormapMaterialKey {
    contours: bool,
}

impl From<&ColormapMaterial> for ColormapMaterialKey {
    fn from(material: &ColormapMaterial) -> Self {
        Self {
            contours: material.contours,
        }
    }
}

impl Material2d for ColormapMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.contours {
            // Becomes a WESL feature flag: enables `@if(CONTOURS)` code.
            let fragment = descriptor.fragment.as_mut().expect("has a fragment stage");
            fragment.shader_defs.push("CONTOURS".into());
        }
        Ok(())
    }
}
// ANCHOR_END: specialize

// ---------------------------------------------------------------------------
// Scene
// ---------------------------------------------------------------------------

/// The shared scalar field, written by the CPU every frame.
#[derive(Resource)]
struct Field {
    buffer: Handle<ShaderBuffer>,
    time: f32,
    paused: bool,
}

/// How one panel presents the field. Changing it updates both materials.
#[derive(Component)]
struct ColormapView {
    colormap: u32,
    range: (f32, f32),
    contour_levels: f32,
    panel_material: Handle<ColormapMaterial>,
    colorbar_material: Handle<ColormapMaterial>,
    title: Entity,
    min_label: Entity,
    max_label: Entity,
}

/// Marks the panel that reacts to the keyboard.
#[derive(Component)]
struct Interactive;

// ANCHOR: setup_field
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<ColormapMaterial>>,
) {
    commands.spawn(Camera2d);

    // One storage buffer for the field, shared by both panels.
    let cells = (GRID.x * GRID.y) as usize;
    let field = buffers.add(ShaderBuffer::from(vec![0.0f32; cells]));
    // A second, tiny buffer: a 0..1 ramp that the colorbars display.
    let ramp: Vec<f32> = (0..256).map(|i| i as f32 / 255.0).collect();
    let ramp = buffers.add(ShaderBuffer::from(ramp));
    // ANCHOR_END: setup_field

    let panel_mesh = meshes.add(Rectangle::from_size(PANEL));
    let bar_mesh = meshes.add(Rectangle::new(PANEL.x, 16.0));

    let views = [
        // Left: signed data with a diverging map and a symmetric range.
        (-310.0, 2, (-1.5, 1.5), 0.0, false),
        // Right: only the crests, clipped to [0, 1.2], with 12 contour lines.
        (310.0, 1, (0.0, 1.2), 12.0, true),
    ];
    for (x, colormap, range, contour_levels, interactive) in views {
        let settings = ColormapSettings {
            range_min: range.0,
            range_max: range.1,
            colormap,
            contour_levels,
            grid_size: GRID,
        };
        let panel_material = materials.add(ColormapMaterial {
            settings,
            field: field.clone(),
            contours: contour_levels > 0.0,
        });
        let colorbar_material = materials.add(ColormapMaterial {
            settings: ColormapSettings {
                range_min: 0.0,
                range_max: 1.0,
                grid_size: UVec2::new(256, 1),
                ..settings
            },
            field: ramp.clone(),
            contours: contour_levels > 0.0,
        });

        commands.spawn((
            Mesh2d(bar_mesh.clone()),
            MeshMaterial2d(colorbar_material.clone()),
            Transform::from_xyz(x, 40.0 - PANEL.y / 2.0 - 30.0, 0.0),
        ));
        let label = |text: String, dx: f32, dy: f32| {
            (
                Text2d::new(text),
                TextFont::from_font_size(FontSize::Px(17.0)),
                Transform::from_xyz(x + dx, dy, 0.0),
            )
        };
        let title = commands.spawn(label(String::new(), 0.0, 240.0)).id();
        let bar_y = 40.0 - PANEL.y / 2.0 - 56.0;
        let min_label = commands
            .spawn(label(String::new(), -PANEL.x / 2.0, bar_y))
            .id();
        let max_label = commands
            .spawn(label(String::new(), PANEL.x / 2.0, bar_y))
            .id();

        let mut panel = commands.spawn((
            Mesh2d(panel_mesh.clone()),
            MeshMaterial2d(panel_material.clone()),
            Transform::from_xyz(x, 40.0, 0.0),
            ColormapView {
                colormap,
                range,
                contour_levels,
                panel_material,
                colorbar_material,
                title,
                min_label,
                max_label,
            },
        ));
        if interactive {
            panel.insert(Interactive);
        }
    }

    commands.spawn((
        Text2d::new("Two point sources: one storage buffer, two colormap materials"),
        TextFont::from_font_size(FontSize::Px(24.0)),
        Transform::from_xyz(0.0, 310.0, 0.0),
    ));
    commands.spawn((
        Text::new(
            "Right panel:  C colormap   Up/Down range   K contours   Space pause",
        ),
        TextFont::from_font_size(FontSize::Px(16.0)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(14),
            left: px(16),
            ..default()
        },
    ));
    commands.insert_resource(Field {
        buffer: field,
        time: 0.0,
        paused: false,
    });
}

// ---------------------------------------------------------------------------
// Updating the data and the settings
// ---------------------------------------------------------------------------

// ANCHOR: update_field
/// Two point sources emit circular waves; their separation drifts slowly.
/// Writing through `get_mut` marks the asset as changed, so Bevy re-uploads
/// the buffer (in place, with `write_buffer`) before the next frame is drawn.
fn update_field(
    time: Res<Time>,
    mut field: ResMut<Field>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if !field.paused {
        field.time += time.delta_secs();
    }
    let t = field.time;
    let Some(mut buffer) = buffers.get_mut(&field.buffer) else {
        return;
    };
    let values = buffer
        .cast_slice_mut::<f32>()
        .expect("buffer holds f32 data");

    let separation = 2.5 + 1.0 * (0.3 * t).sin();
    let sources = [Vec2::new(-separation, -3.5), Vec2::new(separation, -3.5)];
    let (wave_number, angular_frequency) = (2.2, 3.0);
    for row in 0..GRID.y {
        for col in 0..GRID.x {
            // Row 0 is the top of the panel (UV v = 0), so y decreases with row.
            let p = Vec2::new(
                -8.0 + 16.0 * (col as f32 + 0.5) / GRID.x as f32,
                5.0 - 10.0 * (row as f32 + 0.5) / GRID.y as f32,
            );
            let value: f32 = sources
                .iter()
                .map(|s| {
                    let r = p.distance(*s);
                    (wave_number * r - angular_frequency * t).cos()
                        / (1.0 + 0.5 * r).sqrt()
                })
                .sum();
            values[(row * GRID.x + col) as usize] = value;
        }
    }
}
// ANCHOR_END: update_field

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut field: ResMut<Field>,
    mut view: Single<&mut ColormapView, With<Interactive>>,
) {
    if keys.just_pressed(KeyCode::Space) {
        field.paused.toggle();
    }
    if keys.just_pressed(KeyCode::KeyC) {
        view.colormap = (view.colormap + 1) % COLORMAP_NAMES.len() as u32;
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        view.range.1 += 0.1;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        view.range.1 = (view.range.1 - 0.1).max(view.range.0 + 0.1);
    }
    if keys.just_pressed(KeyCode::KeyK) {
        view.contour_levels = if view.contour_levels > 0.0 { 0.0 } else { 12.0 };
    }
}

// ANCHOR: sync_views
/// Pushes a changed `ColormapView` into its two materials and its labels.
/// Mutating a material asset rebuilds its bind group (and, if the key
/// changed, selects another pipeline variant).
fn sync_views(
    views: Query<&ColormapView, Changed<ColormapView>>,
    mut materials: ResMut<Assets<ColormapMaterial>>,
    mut texts: Query<&mut Text2d>,
) {
    for view in &views {
        let contours = view.contour_levels > 0.0;
        if let Some(mut panel) = materials.get_mut(&view.panel_material) {
            panel.settings.colormap = view.colormap;
            panel.settings.range_min = view.range.0;
            panel.settings.range_max = view.range.1;
            panel.settings.contour_levels = view.contour_levels;
            panel.contours = contours;
        }
        if let Some(mut bar) = materials.get_mut(&view.colorbar_material) {
            bar.settings.colormap = view.colormap;
            bar.settings.contour_levels = view.contour_levels;
            bar.contours = contours;
        }
        let name = COLORMAP_NAMES[view.colormap as usize];
        let title = if contours {
            format!("{name}, {} contour levels", view.contour_levels)
        } else {
            name.to_string()
        };
        for (entity, text) in [
            (view.title, title),
            (view.min_label, format!("{:.1}", view.range.0)),
            (view.max_label, format!("{:.1}", view.range.1)),
        ] {
            if let Ok(mut label) = texts.get_mut(entity) {
                label.0 = text;
            }
        }
    }
}
// ANCHOR_END: sync_views

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// A world with the right panel's view, its two materials and its labels.
    fn view_world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Assets<ColormapMaterial>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(Field {
            buffer: Handle::default(),
            time: 0.0,
            paused: false,
        });
        let panel = ColormapMaterial {
            settings: ColormapSettings {
                range_min: 0.0,
                range_max: 1.2,
                colormap: 1,
                contour_levels: 12.0,
                grid_size: GRID,
            },
            field: Handle::default(),
            contours: true,
        };
        let bar = ColormapMaterial {
            settings: ColormapSettings {
                range_max: 1.0,
                grid_size: UVec2::new(256, 1),
                ..panel.settings
            },
            ..panel.clone()
        };
        let mut materials = world.resource_mut::<Assets<ColormapMaterial>>();
        let (panel_material, colorbar_material) =
            (materials.add(panel), materials.add(bar));
        let [title, min_label, max_label] =
            [(); 3].map(|()| world.spawn(Text2d::default()).id());
        let view = world
            .spawn((
                ColormapView {
                    colormap: 1,
                    range: (0.0, 1.2),
                    contour_levels: 12.0,
                    panel_material,
                    colorbar_material,
                    title,
                    min_label,
                    max_label,
                },
                Interactive,
            ))
            .id();
        (world, view)
    }

    /// One frame in which only `key` was just pressed.
    fn press(world: &mut World, key: KeyCode) {
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        world.run_system_once(handle_keys).unwrap();
    }

    fn get(world: &World, view: Entity) -> &ColormapView {
        world.get::<ColormapView>(view).unwrap()
    }

    #[test]
    fn keys_change_the_interactive_view_and_pause_the_field() {
        let (mut world, view) = view_world();
        let colormaps: Vec<u32> = (0..4)
            .map(|_| {
                press(&mut world, KeyCode::KeyC);
                get(&world, view).colormap
            })
            .collect();
        assert_eq!(colormaps, [2, 3, 0, 1]);

        press(&mut world, KeyCode::ArrowUp);
        assert!((get(&world, view).range.1 - 1.3).abs() < 1e-6);
        // The upper end never drops below the lower end plus 0.1.
        for _ in 0..20 {
            press(&mut world, KeyCode::ArrowDown);
        }
        assert_eq!(get(&world, view).range, (0.0, 0.1));

        press(&mut world, KeyCode::KeyK);
        assert_eq!(get(&world, view).contour_levels, 0.0);
        press(&mut world, KeyCode::KeyK);
        assert_eq!(get(&world, view).contour_levels, 12.0);

        press(&mut world, KeyCode::Space);
        assert!(world.resource::<Field>().paused);
        press(&mut world, KeyCode::Space);
        assert!(!world.resource::<Field>().paused);
    }

    #[test]
    fn a_changed_view_updates_both_materials_and_its_labels() {
        let (mut world, view) = view_world();
        let sync = world.register_system(sync_views);
        let v = get(&world, view);
        let (panel, bar) = (v.panel_material.clone(), v.colorbar_material.clone());
        let (title, max_label) = (v.title, v.max_label);
        let material = |world: &World, handle: &Handle<ColormapMaterial>| {
            let materials = world.resource::<Assets<ColormapMaterial>>();
            materials.get(handle).unwrap().clone()
        };
        let label =
            |world: &World, entity| world.get::<Text2d>(entity).unwrap().0.clone();

        world.run_system(sync).unwrap();
        assert_eq!(label(&world, title), "inferno, 12 contour levels");
        assert_eq!(label(&world, max_label), "1.2");

        // An unchanged view leaves its materials alone.
        let mut materials = world.resource_mut::<Assets<ColormapMaterial>>();
        materials.get_mut(&panel).unwrap().settings.colormap = 0;
        world.run_system(sync).unwrap();
        assert_eq!(material(&world, &panel).settings.colormap, 0);

        let mut v = world.get_mut::<ColormapView>(view).unwrap();
        v.colormap = 3;
        v.range.1 = 0.8;
        v.contour_levels = 0.0;
        world.run_system(sync).unwrap();

        let panel = material(&world, &panel);
        assert_eq!(panel.settings.colormap, 3);
        assert_eq!(
            (panel.settings.range_min, panel.settings.range_max),
            (0.0, 0.8)
        );
        assert!(!panel.contours);
        // The colorbar shows the same colormap over its own 0..1 ramp.
        let bar = material(&world, &bar);
        assert_eq!(bar.settings.colormap, 3);
        assert_eq!((bar.settings.range_min, bar.settings.range_max), (0.0, 1.0));
        assert!(!bar.contours);
        assert_eq!(label(&world, title), "gray");
        assert_eq!(label(&world, max_label), "0.8");
    }

    #[test]
    fn the_field_is_mirror_symmetric_and_stands_still_when_paused() {
        let mut world = World::new();
        let cells = (GRID.x * GRID.y) as usize;
        let mut buffers = Assets::<ShaderBuffer>::default();
        let buffer = buffers.add(ShaderBuffer::from(vec![0.0f32; cells]));
        world.insert_resource(buffers);
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_millis(250));
        world.insert_resource(time);
        world.insert_resource(Field {
            buffer: buffer.clone(),
            time: 0.0,
            paused: false,
        });
        let values = |world: &World| {
            let buffers = world.resource::<Assets<ShaderBuffer>>();
            buffers
                .get(&buffer)
                .unwrap()
                .cast_slice::<f32>()
                .unwrap()
                .to_vec()
        };

        world.run_system_once(update_field).unwrap();
        assert_eq!(world.resource::<Field>().time, 0.25);
        let field = values(&world);
        // Two sources, each contributing at most 1.
        assert!(field.iter().all(|value| value.abs() <= 2.0));
        // The sources sit symmetrically about x = 0, and so does the field.
        let width = GRID.x as usize;
        for row in field.chunks_exact(width) {
            for (left, right) in row.iter().zip(row.iter().rev()) {
                assert!((left - right).abs() < 1e-4, "{left} != {right}");
            }
        }

        world.resource_mut::<Field>().paused = true;
        world.run_system_once(update_field).unwrap();
        assert_eq!(world.resource::<Field>().time, 0.25);
        assert_eq!(values(&world), field);
    }
}
