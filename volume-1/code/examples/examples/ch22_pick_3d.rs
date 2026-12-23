// harness: window frame=150
//! Selecting 3D machines on a production line with mesh picking.
//!
//! Demonstrates: `MeshPickingPlugin`, observers on a parent entity that receive
//! events bubbled up from its child meshes, the `Hovered` component,
//! `Pickable::IGNORE`, `PointerInteraction` (hit position and normal), `MeshRayCast`
//! used directly for a light-barrier sensor, and a UI label that follows a 3D object.
//!
//! Controls: hover a machine to highlight it, click it to select it, click the
//! floor to clear the selection.
//!
//! Run with: `cargo run --example ch22_pick_3d`

use bevy::picking::hover::Hovered;
use bevy::picking::pointer::{PointerId, PointerInteraction};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

const BARRIER_START: Vec3 = Vec3::new(5.0, 0.8, -1.0);
const BARRIER_LENGTH: f32 = 2.0;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, MeshPickingPlugin))
        .insert_resource(ClearColor(Color::srgb_u8(24, 27, 33)))
        .init_resource::<LightBarrier>()
        .insert_resource(PartTimer(Timer::from_seconds(1.1, TimerMode::Repeating)))
        .add_systems(Startup, (setup_scene, setup_ui, observe_background_clicks))
        .add_systems(
            Update,
            (
                highlight_hovered,
                move_parts,
                light_barrier,
                draw_pointer_hits,
                draw_selection,
                update_info_panel,
                follow_selected_machine,
            ),
        )
        .run();
}

// ANCHOR: components
/// A machine is a root entity without a mesh; its visible parts are children.
#[derive(Component)]
struct Machine {
    kind: &'static str,
    parts_per_hour: u32,
}

/// The material shared by a machine's body parts (tinted while hovered).
#[derive(Component)]
struct BodyMaterial(Handle<StandardMaterial>);

#[derive(Component)]
struct Selected;

/// A workpiece moving on the conveyor.
#[derive(Component)]
struct Part;
// ANCHOR_END: components

#[derive(Resource, Default)]
struct LightBarrier {
    blocked: bool,
    count: u32,
}

#[derive(Resource)]
struct PartTimer(Timer);

#[derive(Resource)]
struct PartAssets(Handle<Mesh>, Handle<StandardMaterial>);

const PART_SIZE: f32 = 0.45;

#[derive(Component)]
struct InfoPanel;

#[derive(Component)]
struct FloatingLabel;

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 6.2, 9.0)
            .looking_at(Vec3::new(0.0, 0.9, -1.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 300.0,
        ..default()
    });

    // ANCHOR: ignore
    // Floor, conveyor and barrier posts are scenery: `Pickable::IGNORE` makes the
    // picking backends skip them, so a click there reaches the window instead.
    let scenery = materials.add(Color::srgb_u8(70, 76, 88));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(40.0, 24.0))),
        MeshMaterial3d(materials.add(Color::srgb_u8(46, 50, 58))),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(15.0, 0.5, 1.4))),
        MeshMaterial3d(scenery.clone()),
        Transform::from_xyz(0.0, 0.25, 0.0),
        Pickable::IGNORE,
    ));
    // ANCHOR_END: ignore
    for z in [-1.1, 1.1] {
        commands.spawn((
            Mesh3d(meshes.add(Cylinder::new(0.08, 1.4))),
            MeshMaterial3d(scenery.clone()),
            Transform::from_xyz(BARRIER_START.x, 0.7, z),
            Pickable::IGNORE,
        ));
    }

    // Start with workpieces already spread along the conveyor.
    let part_mesh = meshes.add(Cuboid::from_length(PART_SIZE));
    let part_material = materials.add(Color::srgb_u8(226, 232, 240));
    for k in 0..8 {
        commands.spawn((
            Part,
            Mesh3d(part_mesh.clone()),
            MeshMaterial3d(part_material.clone()),
            Transform::from_xyz(-7.2 + 1.76 * k as f32, 0.73, 0.0),
            Pickable::IGNORE,
        ));
    }
    commands.insert_resource(PartAssets(part_mesh, part_material));

    let machines = [
        MachineSpec {
            name: "Press P-1",
            kind: "hydraulic press",
            parts_per_hour: 120,
            x: -5.0,
            color: Color::srgb_u8(59, 130, 246),
        },
        MachineSpec {
            name: "Drill D-2",
            kind: "CNC drill",
            parts_per_hour: 95,
            x: -1.7,
            color: Color::srgb_u8(234, 179, 8),
        },
        MachineSpec {
            name: "Oven O-3",
            kind: "curing oven",
            parts_per_hour: 140,
            x: 1.8,
            color: Color::srgb_u8(239, 68, 68),
        },
    ];
    for spec in machines {
        spawn_machine(&mut commands, &mut meshes, &mut materials, spec);
    }
}

// ANCHOR: spawn_machine
/// One machine of the line: what it is, where it stands, and its color.
struct MachineSpec {
    name: &'static str,
    kind: &'static str,
    parts_per_hour: u32,
    x: f32,
    color: Color,
}

fn spawn_machine(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    spec: MachineSpec,
) {
    let MachineSpec {
        name,
        kind,
        parts_per_hour,
        x,
        color,
    } = spec;
    let body = materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.6,
        ..default()
    });
    let steel = materials.add(Color::srgb_u8(148, 163, 184));
    let light = materials.add(StandardMaterial {
        emissive: LinearRgba::rgb(0.2, 3.0, 0.4),
        ..default()
    });
    let mut machine = commands.spawn((
        Name::new(name),
        Machine {
            kind,
            parts_per_hour,
        },
        BodyMaterial(body.clone()),
        // Opt in to `Hovered`: true while the pointer is over this entity *or any
        // of its descendants*, like the CSS `:hover` pseudo-class.
        Hovered::default(),
        Transform::from_xyz(x, 0.0, -2.4),
        Visibility::default(),
        children![
            (
                Name::new("base"),
                Mesh3d(meshes.add(Cuboid::new(2.0, 0.4, 1.8))),
                MeshMaterial3d(steel.clone()),
                Transform::from_xyz(0.0, 0.2, 0.0),
            ),
            (
                Name::new("housing"),
                Mesh3d(meshes.add(Cuboid::new(1.5, 1.8, 1.4))),
                MeshMaterial3d(body.clone()),
                Transform::from_xyz(0.0, 1.3, 0.0),
            ),
            (
                Name::new("tool head"),
                Mesh3d(meshes.add(Cylinder::new(0.25, 1.0))),
                MeshMaterial3d(steel),
                Transform::from_xyz(0.0, 1.6, 1.05)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ),
            (
                Name::new("status light"),
                Mesh3d(meshes.add(Sphere::new(0.16))),
                MeshMaterial3d(light),
                Transform::from_xyz(0.5, 2.4, 0.0),
            ),
        ],
    ));
    // One observer on the root handles clicks on every part: the click on a
    // child mesh bubbles up the `ChildOf` hierarchy.
    machine.observe(select_machine);
    if name == "Oven O-3" {
        machine.insert(Selected); // start with something selected
    }
}
// ANCHOR_END: spawn_machine

// ANCHOR: select
fn select_machine(
    mut click: On<PointerClick>,
    names: Query<&Name>,
    selected: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    // `entity` is the machine (the current target); the original target is the
    // part that was actually hit.
    let part = names
        .get(click.original_event_target())
        .map_or("?", Name::as_str);
    let machine = names.get(click.entity).map_or("?", Name::as_str);
    info!("clicked the {part} of {machine}");
    for entity in &selected {
        commands.entity(entity).remove::<Selected>();
    }
    commands.entity(click.entity).insert(Selected);
    click.propagate(false); // do not reach the window, which clears the selection
}

fn observe_background_clicks(
    window: Single<Entity, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    commands.entity(*window).observe(
        |_click: On<PointerClick>,
         selected: Query<Entity, With<Selected>>,
         mut commands: Commands| {
            for entity in &selected {
                commands.entity(entity).remove::<Selected>();
            }
        },
    );
}
// ANCHOR_END: select

// ANCHOR: hover
/// `Hovered` only changes when the pointer enters or leaves, so change detection
/// makes this system do work only on those frames.
fn highlight_hovered(
    machines: Query<(&Hovered, &BodyMaterial), Changed<Hovered>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (hovered, body) in &machines {
        if let Some(mut material) = materials.get_mut(&body.0) {
            material.emissive = if hovered.get() {
                LinearRgba::rgb(0.25, 0.25, 0.3)
            } else {
                LinearRgba::BLACK
            };
        }
    }
}
// ANCHOR_END: hover

// ANCHOR: pointer_hits
/// Every pointer entity carries a `PointerInteraction` with its sorted hits.
fn draw_pointer_hits(pointers: Query<&PointerInteraction>, mut gizmos: Gizmos) {
    for (_, hit) in pointers
        .iter()
        .filter_map(PointerInteraction::get_nearest_hit)
    {
        if let (Some(position), Some(normal)) = (hit.position, hit.normal) {
            gizmos.sphere(position, 0.06, Color::WHITE);
            gizmos.arrow(position, position + normal.normalize() * 0.6, Color::WHITE);
        }
    }
}
// ANCHOR_END: pointer_hits

fn move_parts(
    mut commands: Commands,
    mut timer: ResMut<PartTimer>,
    time: Res<Time>,
    mut parts: Query<(Entity, &mut Transform), With<Part>>,
    assets: Res<PartAssets>,
) {
    if timer.0.tick(time.delta()).just_finished() {
        commands.spawn((
            Part,
            Mesh3d(assets.0.clone()),
            MeshMaterial3d(assets.1.clone()),
            Transform::from_xyz(-7.2, 0.73, 0.0),
            Pickable::IGNORE,
        ));
    }
    for (entity, mut transform) in &mut parts {
        transform.translation.x += 1.6 * time.delta_secs();
        if transform.translation.x > 7.2 {
            commands.entity(entity).despawn();
        }
    }
}

// ANCHOR: light_barrier
/// A light barrier across the conveyor. `MeshRayCast` is the ray caster behind
/// the mesh picking backend, available as a system parameter for your own rays.
fn light_barrier(
    mut ray_cast: MeshRayCast,
    parts: Query<(), With<Part>>,
    mut barrier: ResMut<LightBarrier>,
    mut gizmos: Gizmos,
) {
    let ray = Ray3d::new(BARRIER_START, Dir3::Z);
    // Only workpieces interrupt the beam. `Pickable` plays no role here: this is
    // a plain ray cast, not picking.
    let only_parts = |entity| parts.contains(entity);
    let settings = MeshRayCastSettings::default().with_filter(&only_parts);
    let hit = ray_cast
        .cast_ray(ray, &settings)
        .first()
        .filter(|(_, hit)| hit.distance <= BARRIER_LENGTH)
        .map(|(_, hit)| hit.point);
    if hit.is_some() && !barrier.blocked {
        barrier.count += 1;
    }
    barrier.blocked = hit.is_some();
    let end = hit.unwrap_or(BARRIER_START + Vec3::Z * BARRIER_LENGTH);
    let color = if barrier.blocked {
        Color::srgb(1.0, 0.2, 0.2)
    } else {
        Color::srgb(0.2, 1.0, 0.4)
    };
    gizmos.line(BARRIER_START, end, color);
}
// ANCHOR_END: light_barrier

fn draw_selection(
    selected: Query<&GlobalTransform, With<Selected>>,
    mut gizmos: Gizmos,
) {
    for transform in &selected {
        let floor = Isometry3d::new(
            transform.translation() + Vec3::Y * 0.02,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        );
        gizmos.circle(floor, 1.6, Color::srgb(0.98, 0.75, 0.14));
    }
}

fn setup_ui(mut commands: Commands, asset_server: Res<AssetServer>) {
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/MonaSans-VariableFont.ttf")),
        font_size: FontSize::Px(16.0),
        ..default()
    };
    commands.spawn((
        InfoPanel,
        Text::default(),
        font.clone(),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            width: px(330),
            padding: UiRect::all(px(12)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.07, 0.08, 0.1, 0.85)),
    ));
    commands.spawn((
        FloatingLabel,
        Text::default(),
        font,
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(px(8), px(3)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.98, 0.75, 0.14, 0.9)),
        TextColor(Color::BLACK),
        // The label floats over the scene; it must not block picking.
        Pickable::IGNORE,
    ));
}

// ANCHOR: info_panel
fn update_info_panel(
    mut panel: Single<&mut Text, With<InfoPanel>>,
    selected: Query<(&Name, &Machine), With<Selected>>,
    pointers: Query<(&PointerId, &PointerInteraction)>,
    names: Query<&Name>,
    barrier: Res<LightBarrier>,
) {
    let mut text = match selected.single() {
        Ok((name, machine)) => format!(
            "Selected: {name}\nType: {}\nThroughput: {} parts/h\n",
            machine.kind, machine.parts_per_hour
        ),
        Err(_) => "Nothing selected\n".to_string(),
    };
    // What is under the mouse, according to the hover pipeline?
    let mouse_hit = pointers
        .iter()
        .find(|(id, _)| id.is_mouse())
        .and_then(|(_, interaction)| interaction.get_nearest_hit());
    match mouse_hit {
        Some((entity, hit)) => {
            let name = names.get(*entity).map_or("(unnamed)", Name::as_str);
            let depth = hit.depth;
            text += &format!("\nPointer over: {name}\nHit depth: {depth:.2} m\n");
        }
        None => text += "\nPointer over: nothing\n",
    }
    text += &format!("\nLight barrier: {} parts counted", barrier.count);
    if panel.0 != text {
        panel.0 = text;
    }
}
// ANCHOR_END: info_panel

// ANCHOR: follow
fn follow_selected_machine(
    selected: Query<(&Name, &GlobalTransform), With<Selected>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut label: Single<(&mut Node, &mut Text), With<FloatingLabel>>,
) {
    let (camera, camera_transform) = *camera;
    let (node, text) = &mut *label;
    let anchor = selected.single().ok().and_then(|(name, transform)| {
        let above = transform.translation() + Vec3::Y * 3.0;
        // World -> window pixels, the inverse of `viewport_to_world`.
        let position = camera.world_to_viewport(camera_transform, above).ok()?;
        Some((name, position))
    });
    match anchor {
        Some((name, position)) => {
            node.display = Display::Flex;
            node.left = px(position.x - 40.0);
            node.top = px(position.y - 14.0);
            if text.0 != name.as_str() {
                text.0 = name.to_string();
            }
        }
        None => node.display = Display::None,
    }
}
// ANCHOR_END: follow

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn panel_text(world: &mut World) -> String {
        world.run_system_once(update_info_panel).unwrap();
        let mut panel = world.query_filtered::<&Text, With<InfoPanel>>();
        panel.single(world).unwrap().0.clone()
    }

    #[test]
    fn the_info_panel_shows_the_selection_and_the_part_count() {
        let mut world = World::new();
        world.insert_resource(LightBarrier {
            blocked: false,
            count: 7,
        });
        world.spawn((InfoPanel, Text::default()));
        assert_eq!(
            panel_text(&mut world),
            "Nothing selected\n\nPointer over: nothing\n\nLight barrier: 7 parts counted"
        );

        let machine = Machine {
            kind: "curing oven",
            parts_per_hour: 140,
        };
        world.spawn((Name::new("Oven O-3"), machine, Selected));
        assert_eq!(
            panel_text(&mut world),
            "Selected: Oven O-3\nType: curing oven\nThroughput: 140 parts/h\n\n\
             Pointer over: nothing\n\nLight barrier: 7 parts counted"
        );
    }
}
