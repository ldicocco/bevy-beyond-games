//! A 3D view of the cell: a box per station, colored by its state, a slab
//! per belt with the parts on it, and a status line. The model knows
//! nothing about it; new stations and belts are decorated when they appear.

use bevy::prelude::*;

use crate::cell::{Activity, Belt, CellClock, CellRng, Kpis, Station, StationStatus};
use crate::command::RunControl;

pub struct CellViewPlugin;

impl Plugin for CellViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.93, 0.94, 0.95)))
            .add_systems(Startup, setup_view)
            .add_systems(
                Update,
                (
                    decorate_stations,
                    decorate_belts,
                    color_stations,
                    place_parts,
                    status_text,
                ),
            );
    }
}

/// Where along x each station stands; the belts run between them.
const STATION_X: [f32; 3] = [-6.0, 0.0, 6.0];
const STATION_SIZE: [Vec3; 3] = [
    Vec3::new(1.6, 2.2, 1.8),
    Vec3::new(2.6, 1.6, 1.8),
    Vec3::new(1.4, 1.2, 1.4),
];
const PART_SIZE: f32 = 0.35;

/// The text at the top of the window.
#[derive(Component)]
struct StatusText;

/// A part shown on a belt: slot `index`, counted from the front.
#[derive(Component)]
struct PartSlot {
    belt: Entity,
    index: usize,
}

fn setup_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        // Looking at a point below the cell keeps the cell in the upper half
        // of the window, above the console.
        Transform::from_xyz(0.0, 9.0, 15.0)
            .looking_at(Vec3::new(0.0, -3.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(22.0, 10.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.82, 0.83, 0.85))),
    ));
    commands.spawn((
        StatusText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgb(0.1, 0.1, 0.12)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(14.0),
            ..default()
        },
    ));
}

fn decorate_stations(
    mut commands: Commands,
    stations: Query<(Entity, &Station), Added<Station>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, station) in &stations {
        let size = STATION_SIZE[station.index.min(2)];
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(materials.add(Color::WHITE)),
            Transform::from_xyz(STATION_X[station.index.min(2)], size.y / 2.0, 0.0),
        ));
    }
}

fn decorate_belts(
    mut commands: Commands,
    belts: Query<(Entity, &Belt), Added<Belt>>,
    stations: Query<&Station>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // The shared assets only when there is something to decorate: made in
    // every frame, they would be dropped and freed again in every frame.
    if belts.is_empty() {
        return;
    }
    let belt_material = materials.add(Color::srgb(0.25, 0.27, 0.3));
    let part_mesh = meshes.add(Cuboid::from_length(PART_SIZE));
    let part_material = materials.add(Color::srgb(0.85, 0.55, 0.15));
    for (entity, belt) in &belts {
        // A belt runs from the station that feeds it to the next one.
        let Some(from) = stations.iter().find(|s| s.output == Some(entity)) else {
            continue;
        };
        let x = (STATION_X[from.index] + STATION_X[from.index + 1]) / 2.0;
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::new(3.4, 0.2, 0.9))),
            MeshMaterial3d(belt_material.clone()),
            Transform::from_xyz(x, 0.5, 0.0),
            Visibility::default(),
        ));
        for index in 0..belt.capacity {
            commands.spawn((
                PartSlot {
                    belt: entity,
                    index,
                },
                Mesh3d(part_mesh.clone()),
                MeshMaterial3d(part_material.clone()),
                Transform::default(),
                Visibility::Hidden,
            ));
        }
    }
}

fn color_stations(
    clock: Res<CellClock>,
    stations: Query<(&StationStatus, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (status, material) in &stations {
        let color = if status.is_down(clock.now_s) {
            Color::srgb(0.85, 0.22, 0.2)
        } else {
            match status.activity {
                Activity::Working => Color::srgb(0.30, 0.66, 0.35),
                Activity::Blocked => Color::srgb(0.95, 0.65, 0.15),
                Activity::Starved => Color::srgb(0.55, 0.62, 0.72),
            }
        };
        // Written only when it differs: a write marks the material changed,
        // and a changed material is prepared for the GPU again.
        if let Some(mut material) = materials.get_mut(&material.0)
            && material.base_color != color
        {
            material.base_color = color;
        }
    }
}

/// Parts move along the belt with their time on it, and queue at its end.
fn place_parts(
    clock: Res<CellClock>,
    belts: Query<(&Belt, &Transform), Without<PartSlot>>,
    mut parts: Query<(&PartSlot, &mut Transform, &mut Visibility)>,
) {
    for (slot, mut transform, mut visibility) in &mut parts {
        let Ok((belt, belt_transform)) = belts.get(slot.belt) else {
            continue;
        };
        let Some(&entered) = belt.parts.get(slot.index) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let travelled = ((clock.now_s - entered) / f64::from(belt.transit_s)) as f32;
        let (start, end) = (-1.5, 1.5);
        let queued_at = end - slot.index as f32 * (PART_SIZE + 0.1);
        let x = (start + travelled.clamp(0.0, 1.0) * (end - start)).min(queued_at);
        transform.translation = belt_transform.translation + Vec3::new(x, 0.28, 0.0);
        *visibility = Visibility::Inherited;
    }
}

fn status_text(
    clock: Res<CellClock>,
    run: Res<RunControl>,
    kpis: Res<Kpis>,
    rng: Res<CellRng>,
    stations: Query<(&Station, &StationStatus)>,
    mut text: Single<&mut Text, With<StatusText>>,
) {
    let seconds = clock.now_s as u64;
    let run_state = if run.paused {
        "paused".to_string()
    } else {
        format!("running at {}x", run.speed)
    };
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(station, _)| station.index);
    let machines: Vec<String> = rows
        .iter()
        .map(|(station, status)| {
            format!("{} {}", station.name, status.label(clock.now_s))
        })
        .collect();
    text.0 = format!(
        "t {:02}:{:02}:{:02}   {run_state}   shipped {}   {:.0}/h   wip {}   seed {}\n{}\n\
         ` opens the console   Space pauses   [ ] change the speed",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        kpis.parts_out,
        kpis.per_hour,
        kpis.wip,
        rng.seed,
        machines.join("   "),
    );
}
