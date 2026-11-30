//! The twin's vehicles (Volume 2, Chapter 12): totes at the end of the
//! packing belt, carried to a warehouse by tote carriers on a track.
//!
//! With a `[vehicles]` table in the line file, the robot cell's packers put
//! every part into the tote at the dock (`ToteDock`, in `twin2-core`), and
//! stop while there is no room. This plugin lays a track from the packing
//! belt's end to a warehouse `distance_m` beyond it, parks the fleet beside
//! it, posts a job for every full tote, and tells the dock when a vehicle
//! took a tote and when it delivered it. It replaces the discrete mode's
//! model of the vehicles, as the robot cell replaces the discrete cell.

use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::robot_cell::{BuildCell, CellPartOf, RobotCell, cell_layout};
use crate::sensing::SensingPlugin;
use crate::vehicles::body::{VehicleBodyPlugin, vehicle_body};
use crate::vehicles::jobs::{
    Dock, Job, JobSystems, Jobs, JobsPlugin, Task, ToteDelivered, ToteLoaded,
};
use crate::vehicles::track::TrackPlan;
use crate::vehicles::{Vehicle, VehiclesPlugin, parked_at};

/// Names of the parking places, their junctions and waiting points.
const PARKING: [(&str, &str, &str); 3] = [
    ("K1", "JK1", "WK1"),
    ("K2", "JK2", "WK2"),
    ("K3", "JK3", "WK3"),
];

/// On the last station, with vehicles: the pickup dock's node, and how many
/// of the dock's full totes have been posted as jobs.
#[derive(Component, Debug, Clone, Copy)]
pub struct Delivery {
    pub pickup: Entity,
    pub posted: u32,
}

// ANCHOR: track_plan
/// The track after the line, on the floor plan. `end` is the packing belt's
/// end, `u` its direction, `v` to its left; `distance_m` from the dock to
/// the warehouse. A one-way loop, the dock on a spur from its near side,
/// two drop docks on spurs from its far side, three parking places on the
/// side between.
pub fn track_plan(end: Vec2, u: Vec2, distance_m: f32) -> TrackPlan {
    let v = u.perp();
    let at = |a: f32, b: f32| end + u * a + v * b;
    let (near, far) = (3.5, 3.5 + distance_m);
    let mut nodes = vec![
        ("P", at(1.2, 0.0), true),
        ("C1", at(near, -4.0), true),
        ("C2", at(far, -4.0), true),
        ("C3", at(far, 4.0), true),
        ("C4", at(near, 4.0), true),
        ("WP", at(near, 1.5), true),
        ("JP", at(near, 0.0), false),
        ("WD1", at(far, -2.5), true),
        ("JD1", at(far, -1.0), false),
        ("D1", at(far + 2.0, -1.0), true),
        ("WD2", at(far, 0.5), true),
        ("JD2", at(far, 2.0), false),
        ("D2", at(far + 2.0, 2.0), true),
    ];
    let mut bottom = vec!["C1"];
    for (k, (place, junction, wait)) in PARKING.into_iter().enumerate() {
        let a = near + 3.0 * (k + 1) as f32;
        nodes.push((wait, at(a - 1.5, -4.0), true));
        nodes.push((junction, at(a, -4.0), false));
        nodes.push((place, at(a, -6.5), true));
        bottom.extend([wait, junction]);
    }
    bottom.push("C2");
    let mut lanes = Vec::new();
    for aisle in [
        &bottom[..],
        &["C2", "WD1", "JD1", "WD2", "JD2", "C3"],
        &["C3", "C4"],
        &["C4", "WP", "JP", "C1"],
    ] {
        for pair in aisle.windows(2) {
            lanes.push((pair[0], pair[1], 1.0, false));
        }
    }
    for (junction, dock) in [("JP", "P"), ("JD1", "D1"), ("JD2", "D2")]
        .into_iter()
        .chain(PARKING.map(|(place, junction, _)| (junction, place)))
    {
        lanes.push((junction, dock, 0.5, true));
    }
    TrackPlan { nodes, lanes }
}
// ANCHOR_END: track_plan

/// A point of the world on the floor plan: the vehicles' `x` and `-z`.
fn plan(at: Vec3) -> Vec2 {
    Vec2::new(at.x, 0.0 - at.z)
}

// ANCHOR: build_delivery
/// A station as `build_delivery` sees it: where it stands, whether it is a
/// robot cell and whether it is delivered from already.
type DeliveryStation = (
    Entity,
    &'static Station,
    &'static Placement,
    Has<RobotCell>,
    Has<Delivery>,
);

/// Lays the track and parks the fleet when the robot cell has been built
/// and the line has vehicles: at startup, after a rebuild and after a
/// scenario is loaded. Everything goes with the last station.
fn build_delivery(
    mut commands: Commands,
    config: Res<LineConfig>,
    mut jobs: ResMut<Jobs>,
    stations: Query<DeliveryStation>,
) {
    let Some(params) = config.vehicles else {
        return;
    };
    let mut line: Vec<_> = stations.iter().collect();
    line.sort_by_key(|(_, station, ..)| station.index);
    let [.., (_, _, previous, ..), (last, _, placement, true, false)] = line.as_slice()
    else {
        return;
    };
    let last = *last;
    let packing = cell_layout(previous, placement).packing;
    let (end, start) = (plan(packing.end), plan(packing.start));
    let track = track_plan(end, (end - start).normalize(), params.distance_m);
    let nodes = track.spawn(&mut commands);
    let node = |name: &str| nodes.iter().find(|(n, _)| *n == name).unwrap().1;
    for &(_, entity) in &nodes {
        commands.entity(entity).insert(CellPartOf(last));
    }
    commands.entity(node("P")).insert(Dock::Pickup);
    for name in ["D1", "D2"] {
        commands.entity(node(name)).insert(Dock::Drop);
    }
    for (k, (place, junction, _)) in PARKING.into_iter().enumerate() {
        commands.entity(node(place)).insert(Dock::Parking);
        if k as u32 >= params.fleet {
            continue;
        }
        let at = track.nodes.iter().find(|(n, ..)| *n == place).unwrap().1;
        let toward = track.nodes.iter().find(|(n, ..)| *n == junction).unwrap().1;
        let vehicle = Vehicle::TOTE_CARRIER;
        commands.spawn((
            parked_at(format!("AGV{}", k + 1), vehicle, node(place)),
            Task::default(),
            vehicle_body(&vehicle, at, (toward - at).to_angle()),
            CellPartOf(last),
        ));
    }
    jobs.transfer_s = f64::from(params.transfer_s);
    commands
        .entity(last)
        .remove::<DiscreteDelivery>()
        .insert(Delivery {
            pickup: node("P"),
            posted: 0,
        });
}
// ANCHOR_END: build_delivery

// ANCHOR: post_jobs
/// A job for every tote that filled up at the dock.
fn post_jobs(
    clock: Single<&SimClock, With<ProductionLine>>,
    mut jobs: ResMut<Jobs>,
    mut docks: Query<(&ToteDock, &mut Delivery)>,
) {
    for (dock, mut delivery) in &mut docks {
        while delivery.posted < dock.totes {
            delivery.posted += 1;
            jobs.waiting.push_back(Job {
                tote: delivery.posted,
                pickup: delivery.pickup,
                ready_s: clock.now_s,
                assigned_s: clock.now_s,
            });
        }
    }
}

/// The dock learns when its totes leave and arrive, and measures the trips
/// that the discrete mode's `pickup_s` and `round_trip_s` model.
fn follow_totes(
    time: Res<Time>,
    config: Res<LineConfig>,
    clock: Single<&SimClock, With<ProductionLine>>,
    mut loaded: MessageReader<ToteLoaded>,
    mut delivered: MessageReader<ToteDelivered>,
    mut docks: Query<(&mut ToteDock, &Delivery)>,
) {
    let Some(params) = config.vehicles else {
        loaded.clear();
        delivered.clear();
        return;
    };
    let now = time.elapsed_secs_f64();
    for event in loaded.read() {
        for (mut dock, delivery) in &mut docks {
            if delivery.pickup == event.job.pickup {
                dock.take(&params, clock.now_s);
                dock.pickup_s += now - event.job.assigned_s;
            }
        }
    }
    for event in delivered.read() {
        for (mut dock, delivery) in &mut docks {
            if delivery.pickup == event.job.pickup {
                dock.delivered += 1;
                dock.trips += 1;
                dock.round_trip_s += now - event.job.assigned_s;
            }
        }
    }
}
// ANCHOR_END: post_jobs

/// Vehicles after the robot cell. Add it next to `RobotCellPlugin`; it does
/// nothing for a line without `[vehicles]`.
pub struct DeliveryPlugin;

impl Plugin for DeliveryPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<SensingPlugin>() {
            app.add_plugins(SensingPlugin);
        }
        app.add_plugins((VehiclesPlugin::default(), VehicleBodyPlugin, JobsPlugin))
            .add_systems(
                FixedUpdate,
                build_delivery
                    .after(BuildCell)
                    .run_if(in_state(AppState::Ready)),
            )
            .add_systems(
                FixedUpdate,
                (post_jobs.before(JobSystems), follow_totes.after(JobSystems))
                    .after(SimSystems::Transfer)
                    .run_if(in_state(SimState::Running)),
            );
    }
}
