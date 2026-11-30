//! The 3D view: decorates the simulation's entities with meshes.
//!
//! The pattern is "view components on model entities": the core spawns a
//! station, and a lifecycle observer here adds `Mesh3d`, a material and a
//! `Transform` to *the same entity*. The core never knows it is being drawn.

use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use twin_core::prelude::*;

/// Horizontal distance between station centers, in meters.
const STATION_SPACING: f32 = 7.0;
pub(crate) const STATION_SIZE: Vec3 = Vec3::new(2.6, 1.8, 2.6);
const BELT_HEIGHT: f32 = 0.6;
const PART_SIZE: f32 = 0.5;

/// Meshes and materials shared by every decorated entity.
#[derive(Resource)]
pub struct VizAssets {
    station_mesh: Handle<Mesh>,
    belt_mesh: Handle<Mesh>,
    part_mesh: Handle<Mesh>,
    part_material: Handle<StandardMaterial>,
    belt_material: Handle<StandardMaterial>,
    status_materials: [Handle<StandardMaterial>; 4],
}

// ANCHOR: status_color
/// The color code used in the 3D view and in the dashboard legend.
pub fn status_color(status: StationStatus) -> Color {
    match status {
        StationStatus::Working => tailwind::GREEN_500.into(),
        StationStatus::Starved => tailwind::AMBER_400.into(),
        StationStatus::Blocked => tailwind::INDIGO_400.into(),
        StationStatus::Down => tailwind::RED_500.into(),
    }
}
// ANCHOR_END: status_color

impl VizAssets {
    fn status_material(&self, status: StationStatus) -> Handle<StandardMaterial> {
        self.status_materials[status as usize].clone()
    }
}

/// Where station `index` of `count` stands on the floor (line along +X).
fn station_position(index: usize, count: usize) -> Vec3 {
    let offset = count.saturating_sub(1) as f32 / 2.0;
    Vec3::new((index as f32 - offset) * STATION_SPACING, 0.0, 0.0)
}

/// Startup: shared assets, floor and lights. Ordered before `TwinStartup`
/// so the assets exist when the observers below decorate the stations.
pub(crate) fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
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
    ]
    .map(|status| material(status_color(status)));
    commands.insert_resource(VizAssets {
        station_mesh: meshes.add(Cuboid::from_size(STATION_SIZE)),
        belt_mesh: meshes.add(Cuboid::new(1.0, 0.12, 1.0)),
        part_mesh: meshes.add(Cuboid::from_length(PART_SIZE)),
        part_material: material(tailwind::ORANGE_200.into()),
        belt_material: material(tailwind::SLATE_600.into()),
        status_materials,
    });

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
/// Lifecycle observer: runs once for every station the core spawns.
pub(crate) fn decorate_station(
    add: On<Add<Station>>,
    stations: Query<(&Station, &StationStatus)>,
    config: Res<LineConfig>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) -> Result {
    let (station, status) = stations.get(add.entity)?;
    let floor = station_position(station.index, config.stations.len());
    commands.entity(add.entity).insert((
        Mesh3d(assets.station_mesh.clone()),
        MeshMaterial3d(assets.status_material(*status)),
        Transform::from_translation(floor + Vec3::Y * STATION_SIZE.y / 2.0),
    ));
    Ok(())
}
// ANCHOR_END: decorate_station

/// Lifecycle observer for conveyors: a belt between its two stations.
pub(crate) fn decorate_conveyor(
    add: On<Add<Conveyor>>,
    conveyors: Query<(&FromStation, &ToStation)>,
    stations: Query<&Station>,
    config: Res<LineConfig>,
    assets: Res<VizAssets>,
    mut commands: Commands,
) -> Result {
    let (from, to) = conveyors.get(add.entity)?;
    let count = config.stations.len();
    let start = station_position(stations.get(from.0)?.index, count);
    let end = station_position(stations.get(to.0)?.index, count);
    let length = start.distance(end) - STATION_SIZE.x;
    commands.entity(add.entity).insert((
        Mesh3d(assets.belt_mesh.clone()),
        MeshMaterial3d(assets.belt_material.clone()),
        Transform::from_translation(start.midpoint(end) + Vec3::Y * BELT_HEIGHT)
            .with_scale(Vec3::new(length, 1.0, 1.0)),
        Pickable::IGNORE,
    ));
    Ok(())
}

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
/// Positions every part from the simulation state. The simulation advances
/// in discrete 0.5 s steps; adding the fixed clock's overstep gives a
/// continuous "now", so parts glide smoothly even at real-time speed.
pub(crate) fn place_parts(
    fixed: Res<Time<Fixed>>,
    conveyors: Query<(&Conveyor, &Transform), Without<Part>>,
    stations: Query<(&WorkSlot, &Transform), (With<Station>, Without<Part>)>,
    mut parts: Query<&mut Transform, With<Part>>,
) {
    let now = fixed.elapsed_secs_f64() + fixed.overstep().as_secs_f64();
    for (conveyor, belt) in &conveyors {
        // The belt mesh is 1 m long, scaled along X to the real length.
        let travel = belt.scale.x - PART_SIZE;
        let start = belt.translation - Vec3::X * travel / 2.0;
        let slot = 1.0 / conveyor.capacity.max(1) as f32;
        for (queue_position, carried) in conveyor.load.iter().enumerate() {
            let elapsed = (now - carried.entered_at) / f64::from(conveyor.transit_s);
            // Parts accumulate at the end of the belt, one slot apart.
            let along = (elapsed.clamp(0.0, 1.0) as f32)
                .min(1.0 - queue_position as f32 * slot);
            if let Ok(mut transform) = parts.get_mut(carried.part) {
                transform.translation =
                    start + Vec3::new(along * travel, (0.12 + PART_SIZE) / 2.0, 0.0);
            }
        }
    }
    for (slot, station) in &stations {
        if let Some(part) = slot.part
            && let Ok(mut transform) = parts.get_mut(part)
        {
            transform.translation =
                station.translation + Vec3::Y * (STATION_SIZE.y + PART_SIZE) / 2.0;
        }
    }
}
// ANCHOR_END: place_parts

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn stations_stand_centered_and_evenly_spaced() {
        let xs: Vec<f32> = (0..5).map(|i| station_position(i, 5).x).collect();
        assert_eq!(xs, [-14.0, -7.0, 0.0, 7.0, 14.0]);
        let even: Vec<f32> = (0..2).map(|i| station_position(i, 2).x).collect();
        assert_eq!(even, [-3.5, 3.5]);
        assert_eq!(station_position(0, 1), Vec3::ZERO);
    }

    #[test]
    fn each_status_gets_a_material_of_its_color() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.run_system_once(setup_scene).unwrap();
        let assets = world.resource::<VizAssets>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        for status in [
            StationStatus::Starved,
            StationStatus::Working,
            StationStatus::Blocked,
            StationStatus::Down,
        ] {
            let material = materials.get(&assets.status_material(status)).unwrap();
            assert_eq!(material.base_color, status_color(status));
        }
    }
}
