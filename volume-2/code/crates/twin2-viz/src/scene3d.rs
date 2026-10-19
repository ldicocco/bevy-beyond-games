//! The 3D view: decorates the simulation's entities with meshes.
//!
//! The pattern is "view components on model entities": the core spawns a
//! station, and a system here adds `Mesh3d`, a material and a `Transform` to
//! *the same entity*. The core never knows it is being drawn, and a saved
//! scenario contains none of it (the model's allow-list, `twin2_core::saved`).
//!
//! Where things stand comes from the model's `Placement` (the layout of the
//! line's configuration), not from the view: version 2 removed Volume 1's
//! `station_position` and `STATION_SPACING` from this file.

use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use twin2_core::prelude::*;

/// The belt mesh's thickness; its top is the model's belt surface.
const BELT_THICKNESS: f32 = 0.12;

/// The size of the boxes that stand for parts. The discrete mode draws
/// half-meter cubes, which read well across the hall; the physical mode
/// draws parts at the size of their bodies (Volume 2, Chapter 8). Insert
/// it before `TwinVizPlugin` to change it.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct PartLook {
    pub size: Vec3,
}

impl Default for PartLook {
    fn default() -> Self {
        Self {
            size: Vec3::splat(0.5),
        }
    }
}

/// Meshes and materials shared by every decorated entity. Created when the
/// plugin is built, so they exist before the line is spawned, whenever that
/// happens.
#[derive(Resource)]
pub struct VizAssets {
    station_mesh: Handle<Mesh>,
    belt_mesh: Handle<Mesh>,
    part_mesh: Handle<Mesh>,
    part_material: Handle<StandardMaterial>,
    belt_material: Handle<StandardMaterial>,
    status_materials: [Handle<StandardMaterial>; 5],
}

// ANCHOR: status_color
/// The color code used in the 3D view and in the dashboard legend.
pub fn status_color(status: StationStatus) -> Color {
    match status {
        StationStatus::Working => tailwind::GREEN_500.into(),
        StationStatus::Starved => tailwind::AMBER_400.into(),
        StationStatus::Blocked => tailwind::INDIGO_400.into(),
        StationStatus::Down => tailwind::RED_500.into(),
        // Planned maintenance, decided by a rule (Volume 2, Chapter 4).
        StationStatus::Maintenance => tailwind::SKY_400.into(),
    }
}
// ANCHOR_END: status_color

impl VizAssets {
    fn status_material(&self, status: StationStatus) -> Handle<StandardMaterial> {
        self.status_materials[status as usize].clone()
    }
}

impl FromWorld for VizAssets {
    fn from_world(world: &mut World) -> Self {
        let part_size = world.get_resource_or_init::<PartLook>().size;
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut material = |color: Color| {
            materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.6,
                ..default()
            })
        };
        let status_materials = [
            StationStatus::Starved,
            StationStatus::Working,
            StationStatus::Blocked,
            StationStatus::Down,
            StationStatus::Maintenance,
        ]
        .map(|status| material(status_color(status)));
        let part_material = material(tailwind::ORANGE_200.into());
        let belt_material = material(tailwind::SLATE_600.into());
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        Self {
            // A unit cube, scaled to each station's size by its transform.
            station_mesh: meshes.add(Cuboid::from_length(1.0)),
            belt_mesh: meshes.add(Cuboid::new(1.0, BELT_THICKNESS, 1.0)),
            part_mesh: meshes.add(Cuboid::from_size(part_size)),
            part_material,
            belt_material,
            status_materials,
        }
    }
}

/// The transform of a station's box: centered above its footprint.
fn station_transform(placement: &Placement) -> Transform {
    Transform::from_translation(placement.floor + Vec3::Y * placement.size.y / 2.0)
        .with_scale(placement.size)
}

/// The transform of a belt between two stations, along the model's belt
/// path. The belt mesh is 1 m long along its local `z`; the transform turns
/// it to face the downstream station and stretches it.
fn belt_transform(from: &Placement, to: &Placement) -> Transform {
    let path = belt_path(from, to);
    let center = path.start.midpoint(path.end) - Vec3::Y * BELT_THICKNESS / 2.0;
    Transform::from_translation(center)
        .looking_to(path.direction(), Vec3::Y)
        .with_scale(Vec3::new(1.0, 1.0, path.length().max(0.1)))
}

/// Startup: floor and lights.
pub(crate) fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Floor"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(400.0, 400.0))),
        MeshMaterial3d(materials.add(Color::from(tailwind::SLATE_800))),
        // Clicking the floor should not select anything.
        Pickable::IGNORE,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: lux::OVERCAST_DAY * 4.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-8.0, 20.0, 12.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 400.0,
        ..default()
    });
}

// ANCHOR: decorate_station
/// Decorates every new station: a box in the color of its status. A system
/// with `Added`, not an observer of `Add<Station>`: when a scenario is
/// loaded (Volume 2, Chapter 3), components arrive one at a time, and an
/// observer would meet a station without its status or placement yet. This
/// system runs after the load, on complete entities.
pub(crate) fn decorate_stations(
    stations: Query<(Entity, &StationStatus, &Placement), Added<Station>>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) {
    for (entity, status, placement) in &stations {
        commands.entity(entity).insert((
            Mesh3d(assets.station_mesh.clone()),
            MeshMaterial3d(assets.status_material(*status)),
            station_transform(placement),
        ));
    }
}
// ANCHOR_END: decorate_station

/// Decorates every new conveyor of the discrete transport: a belt between
/// its two stations. The physical mode's belts are bodies with views of
/// their own (Volume 2, Chapter 8).
pub(crate) fn decorate_conveyors(
    conveyors: Query<(Entity, &Transport, &FromStation, &ToStation), Added<Conveyor>>,
    placements: Query<&Placement>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) -> Result {
    for (entity, transport, from, to) in &conveyors {
        if *transport != Transport::Discrete {
            continue;
        }
        let transform = belt_transform(placements.get(from.0)?, placements.get(to.0)?);
        commands.entity(entity).insert((
            Mesh3d(assets.belt_mesh.clone()),
            MeshMaterial3d(assets.belt_material.clone()),
            transform,
            Pickable::IGNORE,
        ));
    }
    Ok(())
}

// ANCHOR: follow_placement
/// A patched layout moves stations in place: their boxes, and every belt.
pub(crate) fn follow_placements(
    moved: Query<(), Changed<Placement>>,
    mut stations: Query<(&Placement, &mut Transform), With<Station>>,
    mut belts: Query<
        (&FromStation, &ToStation, &mut Transform),
        (With<Mesh3d>, Without<Station>),
    >,
) {
    if moved.is_empty() {
        return;
    }
    for (placement, mut transform) in &mut stations {
        transform.set_if_neq(station_transform(placement));
    }
    for (from, to, mut transform) in &mut belts {
        if let (Ok((a, _)), Ok((b, _))) = (stations.get(from.0), stations.get(to.0)) {
            transform.set_if_neq(belt_transform(a, b));
        }
    }
}
// ANCHOR_END: follow_placement

/// Lifecycle observer for parts: every new part becomes a small box.
pub(crate) fn decorate_part(
    add: On<Add<Part>>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) {
    commands.entity(add.entity).insert((
        Mesh3d(assets.part_mesh.clone()),
        MeshMaterial3d(assets.part_material.clone()),
        Transform::default(),
        Pickable::IGNORE,
    ));
}

// ANCHOR: recolor
/// Change detection keeps this cheap: only stations whose status changed
/// since the last frame are visited.
pub(crate) fn recolor_stations(
    assets: Res<VizAssets>,
    mut stations: Query<
        (&StationStatus, &mut MeshMaterial3d<StandardMaterial>),
        Changed<StationStatus>,
    >,
) {
    for (status, mut material) in &mut stations {
        material.0 = assets.status_material(*status);
    }
}
// ANCHOR_END: recolor

// ANCHOR: place_parts
/// Positions the parts the discrete transport moves, and the parts inside
/// stations. The simulation advances in discrete 0.5 s steps; adding the
/// fixed clock's overstep to the model's clock gives a continuous "now", so
/// parts glide smoothly even at real-time speed. Where a part is at that
/// moment, the model says (`discrete_positions`, Volume 2, Chapter 8); in
/// the physical mode, Avian moves the parts on the belts itself.
pub(crate) fn place_parts(
    fixed: Res<Time<Fixed>>,
    clock: Single<&SimClock>,
    look: Res<PartLook>,
    conveyors: Query<(&Conveyor, &Transport, &FromStation, &ToStation)>,
    placements: Query<&Placement>,
    stations: Query<(&WorkSlot, &Transform), (With<Station>, Without<Part>)>,
    mut parts: Query<&mut Transform, With<Part>>,
) {
    // The model's clock, plus the part of a step that has already elapsed
    // in real time (none while the line is paused: its clock stands still).
    let now = clock.now_s + fixed.overstep().as_secs_f64();
    for (conveyor, transport, from, to) in &conveyors {
        if *transport != Transport::Discrete {
            continue;
        }
        let (Ok(from), Ok(to)) = (placements.get(from.0), placements.get(to.0)) else {
            continue;
        };
        let path = belt_path(from, to);
        for (part, position) in discrete_positions(conveyor, path, look.size, now) {
            if let Ok(mut transform) = parts.get_mut(part) {
                transform.translation = position;
            }
        }
    }
    for (slot, station) in &stations {
        if let Some(part) = slot.part
            && let Ok(mut transform) = parts.get_mut(part)
        {
            transform.translation =
                station.translation + Vec3::Y * (station.scale.y + look.size.y) / 2.0;
        }
    }
}
// ANCHOR_END: place_parts
