//! The 3D view: decorates the simulation's entities with meshes.
//!
//! The pattern is "view components on model entities": the core spawns a
//! station, and a system here adds a `Transform` to *the same entity*, and a
//! box below it. The core never knows it is being drawn, and a saved
//! scenario contains none of it (the model's allow-list, `twin2_core::saved`).
//!
//! Where things stand comes from the model's `Placement` (the layout of the
//! line's configuration), not from the view: version 2 removed Volume 1's
//! `station_position` and `STATION_SPACING` from this file.
//!
//! Two plugins (refactoring 7): `TwinScenePlugin` draws the hall, the belts
//! and the parts, and places every station at its footprint, unscaled;
//! `TwinStationBoxesPlugin` puts a box on every station, as a child, so that
//! a view with models of its own (Volume 3) leaves it out and keeps the rest.

use bevy::color::palettes::tailwind;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use twin2_core::prelude::*;

// ANCHOR: scene_plugins
/// The hall, the belts and the parts, and every station's place: the 3D
/// view without anything that stands for a station.
pub struct TwinScenePlugin;

impl Plugin for TwinScenePlugin {
    fn build(&self, app: &mut App) {
        // The shared meshes and materials are created now, so they exist
        // whenever the core spawns, rebuilds or loads the line: the systems
        // below decorate stations and conveyors as they appear.
        app.insert_resource(ClearColor(Color::srgb(0.09, 0.10, 0.12)))
            .init_resource::<VizAssets>()
            .add_systems(Startup, setup_scene)
            .add_observer(decorate_part)
            .add_systems(
                Update,
                (
                    (place_stations, decorate_conveyors).chain(),
                    follow_placements,
                    place_parts,
                )
                    .chain()
                    .run_if(in_state(AppState::Ready)),
            );
    }
}

/// A box on every station, in the color of its status. A view that draws
/// stations its own way leaves this plugin out.
pub struct TwinStationBoxesPlugin;

impl Plugin for TwinStationBoxesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VizAssets>().add_systems(
            Update,
            (add_station_boxes, follow_stations, recolor_stations)
                .chain()
                .run_if(in_state(AppState::Ready)),
        );
    }
}
// ANCHOR_END: scene_plugins

/// The belt mesh's thickness; its top is the model's belt surface.
const BELT_THICKNESS: f32 = 0.12;

/// The size of the boxes that stand for parts. The discrete mode draws
/// half-meter cubes, which read well across the hall; the physical mode
/// draws parts at the size of their bodies (Volume 2, Chapter 8). Insert
/// it before `TwinScenePlugin` (or `TwinVizPlugins`) to change it.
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

/// A station's transform: at its footprint on the floor, unscaled. What
/// stands for the station, its box or a model, is a child placed from here.
fn station_transform(placement: &Placement) -> Transform {
    Transform::from_translation(placement.floor)
}

/// The box's transform below its station: the unit cube, scaled to the
/// station's size and standing on the floor.
fn box_transform(size: Vec3) -> Transform {
    Transform::from_translation(Vec3::Y * size.y / 2.0).with_scale(size)
}

/// The box that stands for a station, a child of the station entity.
#[derive(Component, Debug)]
pub struct StationBox;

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

/// Places every new station at its footprint. A system with `Added`, not an
/// observer of `Add<Station>`: when a scenario is loaded (Volume 2, Chapter
/// 3), components arrive one at a time, and an observer would meet a
/// station without its placement yet. This system runs after the load, on
/// complete entities.
pub(crate) fn place_stations(
    stations: Query<(Entity, &Placement), Added<Station>>,
    mut commands: Commands,
) {
    for (entity, placement) in &stations {
        commands
            .entity(entity)
            .insert((station_transform(placement), Visibility::default()));
    }
}

// ANCHOR: decorate_station
/// Gives every new station its box, in the color of its status. The box
/// takes over the station's `Pickable`: the physical mode, whose stations
/// are picked by their bodies, sets `Pickable::IGNORE` on the station
/// (Volume 2, Chapter 10), and `follow_stations` keeps the two in step.
pub(crate) fn add_station_boxes(
    stations: Query<
        (Entity, &StationStatus, &Placement, Option<&Pickable>),
        Added<Station>,
    >,
    assets: Res<VizAssets>,
    mut commands: Commands,
) {
    for (station, status, placement, pickable) in &stations {
        commands.spawn((
            StationBox,
            Mesh3d(assets.station_mesh.clone()),
            MeshMaterial3d(assets.status_material(*status)),
            box_transform(placement.size),
            pickable.copied().unwrap_or_default(),
            ChildOf(station),
        ));
    }
}
// ANCHOR_END: decorate_station

/// A station whose size or pickability changed.
type StationChanged = (With<Station>, Or<(Changed<Placement>, Changed<Pickable>)>);

/// A station's box, which is not the station itself.
type BoxOnly = (With<StationBox>, Without<Station>);

/// A patched layout may change a station's size, and a view may change
/// whether it is picked: its box follows both.
pub(crate) fn follow_stations(
    stations: Query<(&Placement, Option<&Pickable>, &Children), StationChanged>,
    mut boxes: Query<(&mut Transform, &mut Pickable), BoxOnly>,
) {
    for (placement, pickable, children) in &stations {
        for child in children {
            if let Ok((mut transform, mut box_pickable)) = boxes.get_mut(*child) {
                transform.set_if_neq(box_transform(placement.size));
                box_pickable.set_if_neq(pickable.copied().unwrap_or_default());
            }
        }
    }
}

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

/// A belt's mesh, which is not a station.
type BeltMesh = (With<Mesh3d>, Without<Station>);

// ANCHOR: follow_placement
/// A patched layout moves stations in place, with what stands for them,
/// and every belt.
pub(crate) fn follow_placements(
    moved: Query<(), Changed<Placement>>,
    mut stations: Query<(&Placement, &mut Transform), With<Station>>,
    mut belts: Query<(&FromStation, &ToStation, &mut Transform), BeltMesh>,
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
/// since the last frame are visited, and their boxes recolored.
pub(crate) fn recolor_stations(
    assets: Res<VizAssets>,
    stations: Query<(&StationStatus, &Children), Changed<StationStatus>>,
    mut boxes: Query<&mut MeshMaterial3d<StandardMaterial>, With<StationBox>>,
) {
    for (status, children) in &stations {
        for child in children {
            if let Ok(mut material) = boxes.get_mut(*child) {
                material.0 = assets.status_material(*status);
            }
        }
    }
}
// ANCHOR_END: recolor

// ANCHOR: place_parts
/// Positions the parts the discrete transport moves, and the parts inside
/// stations. The simulation advances in discrete steps (0.5 s by default);
/// adding the fixed clock's overstep to the model's clock gives a
/// continuous "now", so parts glide smoothly even at real-time speed.
/// Where a part is at that moment, the model says (`discrete_positions`,
/// Volume 2, Chapter 8); in the physical mode, Avian moves the parts on the
/// belts itself.
pub(crate) fn place_parts(
    fixed: Res<Time<Fixed>>,
    clock: Single<&SimClock>,
    look: Res<PartLook>,
    conveyors: Query<(&Conveyor, &Transport, &FromStation, &ToStation)>,
    placements: Query<&Placement>,
    stations: Query<(&WorkSlot, &Placement), With<Station>>,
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
    for (slot, placement) in &stations {
        if let Some(part) = slot.part
            && let Ok(mut transform) = parts.get_mut(part)
        {
            // On top of the station.
            transform.translation =
                placement.floor + Vec3::Y * (placement.size.y + look.size.y / 2.0);
        }
    }
}
// ANCHOR_END: place_parts

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn every_status_has_the_material_of_its_color() {
        let mut world = World::new();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<Mesh>>();
        let assets = VizAssets::from_world(&mut world);
        let materials = world.resource::<Assets<StandardMaterial>>();
        for status in [
            StationStatus::Starved,
            StationStatus::Working,
            StationStatus::Blocked,
            StationStatus::Down,
            StationStatus::Maintenance,
        ] {
            let material = materials.get(&assets.status_material(status)).unwrap();
            assert_eq!(material.base_color, status_color(status), "{status:?}");
        }
        // Without a `PartLook`, parts are half-meter cubes.
        assert_eq!(*world.resource::<PartLook>(), PartLook::default());
    }

    #[test]
    fn a_stations_box_follows_its_status_size_and_pickability() {
        let mut world = World::new();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<VizAssets>();
        let placement = Placement {
            floor: Vec3::new(4.0, 0.0, 0.0),
            size: Vec3::new(2.6, 1.8, 2.0),
        };
        let station = world.spawn((Station { index: 0 }, placement)).id();
        world.run_system_once(add_station_boxes).unwrap();
        let [station_box] = world.get::<Children>(station).unwrap()[..] else {
            panic!("a station has exactly one box");
        };
        let material = |world: &World, status| {
            let assets = world.resource::<VizAssets>();
            let shown = world.get::<MeshMaterial3d<StandardMaterial>>(station_box);
            shown.unwrap().0 == assets.status_material(status)
        };
        assert!(material(&world, StationStatus::Starved));
        assert_eq!(
            world.get::<Transform>(station_box),
            Some(&box_transform(placement.size))
        );
        assert_eq!(
            world.get::<Pickable>(station_box),
            Some(&Pickable::default())
        );

        // The physical mode picks the station by its body (Chapter 10), a
        // patched layout makes it taller, and it breaks down.
        let taller = Placement {
            size: Vec3::new(2.6, 2.4, 2.0),
            ..placement
        };
        world.entity_mut(station).insert((
            taller,
            Pickable::IGNORE,
            StationStatus::Down,
        ));
        world.run_system_once(follow_stations).unwrap();
        world.run_system_once(recolor_stations).unwrap();
        assert!(material(&world, StationStatus::Down));
        assert_eq!(
            world.get::<Transform>(station_box),
            Some(&box_transform(taller.size))
        );
        assert_eq!(world.get::<Pickable>(station_box), Some(&Pickable::IGNORE));
    }

    #[test]
    fn a_box_stands_on_the_floor_at_its_stations_size() {
        let size = Vec3::new(2.6, 1.8, 2.0);
        let transform = box_transform(size);
        assert_eq!(transform.translation, Vec3::new(0.0, 0.9, 0.0));
        assert_eq!(transform.scale, size);
    }

    #[test]
    fn a_belt_spans_its_path_between_two_stations() {
        let size = Vec3::new(2.6, 1.8, 2.6);
        let from = Placement {
            floor: Vec3::new(-7.0, 0.0, 0.0),
            size,
        };
        let to = Placement {
            floor: Vec3::new(0.0, 0.0, 3.0),
            size,
        };
        let path = belt_path(&from, &to);
        let transform = belt_transform(&from, &to);
        // The mesh's ends, half a meter either side of its center along
        // its local `z`, land on the path's ends, just below the surface.
        let below = Vec3::Y * BELT_THICKNESS / 2.0;
        let ends =
            [Vec3::Z * 0.5, Vec3::NEG_Z * 0.5].map(|z| transform.transform_point(z));
        assert!(ends[0].distance(path.start - below) < 1e-4, "{ends:?}");
        assert!(ends[1].distance(path.end - below) < 1e-4, "{ends:?}");
    }
}
