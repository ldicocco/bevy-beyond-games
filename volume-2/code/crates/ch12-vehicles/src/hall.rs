//! The chapter's hall: two line ends where full totes wait, a warehouse
//! with four drop docks, and five parking places, joined by a one-way loop
//! with a spur to each dock, and a cross aisle north through its middle.
//!
//! The floor plan, in meters: the loop runs counterclockwise around the
//! rectangle from (4, 2) to (24, 14), east along the bottom aisle, north
//! along the warehouse aisle, west along the top and south past the line
//! ends. Every junction has a waiting point before it, where a vehicle can
//! stop without blocking the junction. Spurs are lanes driven both ways:
//! a vehicle drives in, stops at the dock, turns on the spot and drives
//! out.

use bevy::prelude::*;
use twin2_physics::vehicles::jobs::{Dock, Job, JobSystems, Jobs, JobsPlugin};
use twin2_physics::vehicles::track::TrackPlan;

/// Speed limits: the loop, and the spurs to the docks, m/s.
pub const AISLE_M_S: f32 = 1.0;
pub const SPUR_M_S: f32 = 0.5;

// ANCHOR: plan
/// The hall's track network.
pub fn plan() -> TrackPlan {
    let mut plan = TrackPlan::default();
    let mut node = |name, x: f32, y: f32, waits| {
        plan.nodes.push((name, Vec2::new(x, y), waits));
    };
    // The loop's corners: vehicles stop there to turn, so they may wait.
    node("C1", 4.0, 2.0, true);
    node("C2", 24.0, 2.0, true);
    node("C3", 24.0, 14.0, true);
    node("C4", 4.0, 14.0, true);
    // The bottom aisle: five parking spurs, a waiting point before each.
    for (i, x) in [7.0, 10.0, 13.0, 19.0, 22.0].into_iter().enumerate() {
        node(WAIT_K[i], x - 1.5, 2.0, true);
        node(JUNCTION_K[i], x, 2.0, false);
        node(PARKING[i], x, -0.5, true);
    }
    // The cross aisle, one way north from the bottom aisle to the top one.
    node("WX", 14.5, 2.0, true);
    node("JXB", 16.0, 2.0, false);
    node("WXN", 16.0, 12.5, true);
    node("JXT", 16.0, 14.0, false);
    node("WT", 17.5, 14.0, true);
    // The warehouse aisle: four drop docks.
    for (i, y) in [4.5, 7.5, 10.5, 13.0].into_iter().enumerate() {
        node(WAIT_D[i], 24.0, y - 1.5, true);
        node(JUNCTION_D[i], 24.0, y, false);
        node(DROP[i], 26.5, y, true);
    }
    // The line ends, on the way down the left aisle.
    for (i, y) in [10.0, 6.0].into_iter().enumerate() {
        node(WAIT_P[i], 4.0, y + 1.5, true);
        node(JUNCTION_P[i], 4.0, y, false);
        node(PICKUP[i], 1.5, y, true);
    }

    // The loop and the cross aisle, one way, through every waiting point
    // and junction in order.
    let aisles: [&[&str]; 5] = [
        &[
            "C1", "WK1", "JK1", "WK2", "JK2", "WK3", "JK3", "WX", "JXB", "WK4", "JK4",
            "WK5", "JK5", "C2",
        ],
        &[
            "C2", "WD1", "JD1", "WD2", "JD2", "WD3", "JD3", "WD4", "JD4", "C3",
        ],
        &["C3", "WT", "JXT", "C4"],
        &["C4", "WP1", "JP1", "WP2", "JP2", "C1"],
        &["JXB", "WXN", "JXT"],
    ];
    for aisle in aisles {
        for pair in aisle.windows(2) {
            plan.lanes.push((pair[0], pair[1], AISLE_M_S, false));
        }
    }
    // The spurs, both ways.
    for (junctions, docks) in [
        (&JUNCTION_K[..], &PARKING[..]),
        (&JUNCTION_D[..], &DROP[..]),
        (&JUNCTION_P[..], &PICKUP[..]),
    ] {
        for (junction, dock) in junctions.iter().zip(docks) {
            plan.lanes.push((junction, dock, SPUR_M_S, true));
        }
    }
    plan
}
// ANCHOR_END: plan

/// Where a node of the network is on the floor plan, by name.
pub fn at(name: &str) -> Vec2 {
    plan()
        .nodes
        .into_iter()
        .find(|(n, ..)| *n == name)
        .unwrap_or_else(|| panic!("no node named {name}"))
        .1
}

pub const WAIT_K: [&str; 5] = ["WK1", "WK2", "WK3", "WK4", "WK5"];
pub const JUNCTION_K: [&str; 5] = ["JK1", "JK2", "JK3", "JK4", "JK5"];
pub const PARKING: [&str; 5] = ["K1", "K2", "K3", "K4", "K5"];
pub const WAIT_D: [&str; 4] = ["WD1", "WD2", "WD3", "WD4"];
pub const JUNCTION_D: [&str; 4] = ["JD1", "JD2", "JD3", "JD4"];
pub const DROP: [&str; 4] = ["D1", "D2", "D3", "D4"];
pub const WAIT_P: [&str; 2] = ["WP1", "WP2"];
pub const JUNCTION_P: [&str; 2] = ["JP1", "JP2"];
pub const PICKUP: [&str; 2] = ["P1", "P2"];

/// The hall's walls: the outline of the floor and the warehouse's racks,
/// as rectangles on the floor plan (center, size), m.
pub const WALLS: [(Vec2, Vec2); 6] = [
    (Vec2::new(14.0, -2.2), Vec2::new(30.0, 0.4)),
    (Vec2::new(14.0, 16.2), Vec2::new(30.0, 0.4)),
    (Vec2::new(-1.2, 7.0), Vec2::new(0.4, 18.8)),
    (Vec2::new(29.2, 7.0), Vec2::new(0.4, 18.8)),
    // The line ends' conveyors stop short of the pickup docks.
    (Vec2::new(-0.2, 10.0), Vec2::new(1.6, 0.8)),
    (Vec2::new(-0.2, 6.0), Vec2::new(1.6, 0.8)),
];

// ANCHOR: blocks
/// What stands inside the loop: two blocks of shelving, with the cross
/// aisle between them, as rectangles on the floor plan (center, size), m.
/// The track-guided vehicles never leave their lanes, which keep 1.5 m from
/// the blocks, so the hall of their programs leaves the blocks out; vehicles
/// that plan their own paths need them.
pub const BLOCKS: [(Vec2, Vec2); 2] = [
    (Vec2::new(10.0, 7.75), Vec2::new(9.0, 8.5)),
    (Vec2::new(19.875, 7.75), Vec2::new(5.25, 8.5)),
];
/// The blocks' height, m.
pub const BLOCK_HEIGHT_M: f32 = 2.0;
// ANCHOR_END: blocks

/// One of the hall's walls, with its size on the floor plan.
#[derive(Component, Clone, Copy, Debug)]
pub struct Wall(pub Vec2);

/// One of the blocks inside the loop, with its size on the floor plan.
#[derive(Component, Clone, Copy, Debug)]
pub struct Block(pub Vec2);

/// A pickup dock's timetable: a full tote every `every_s` seconds, the next
/// at `next_s`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ToteSchedule {
    pub every_s: f64,
    pub next_s: f64,
}

/// The hall's nodes by name, once spawned.
#[derive(Resource, Debug, Default)]
pub struct HallNodes(pub Vec<(&'static str, Entity)>);

impl HallNodes {
    /// The node named `name`; panics if there is none.
    pub fn get(&self, name: &str) -> Entity {
        self.0
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no node named {name}"))
            .1
    }
}

/// Spawns the hall's network and marks its docks. A full tote waits at P1
/// every `every_s` seconds and at P2 every 1.25 times that, so that the two
/// line ends drift against each other.
pub fn spawn_hall(commands: &mut Commands, every_s: f64) -> HallNodes {
    let nodes = HallNodes(plan().spawn(commands));
    for (i, name) in PICKUP.iter().enumerate() {
        let every_s = every_s * if i == 0 { 1.0 } else { 1.25 };
        let next_s = 10.0 + 20.0 * i as f64;
        commands
            .entity(nodes.get(name))
            .insert((Dock::Pickup, ToteSchedule { every_s, next_s }));
    }
    for name in DROP {
        commands.entity(nodes.get(name)).insert(Dock::Drop);
    }
    for name in PARKING {
        commands.entity(nodes.get(name)).insert(Dock::Parking);
    }
    nodes
}

/// The hall's tote jobs: totes appear at the pickup docks on their
/// timetables, and the vehicles' dispatcher (`twin2_physics::vehicles::jobs`)
/// hands them to vehicles.
pub struct HallJobsPlugin;

impl Plugin for HallJobsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(JobsPlugin)
            .init_resource::<ToteCount>()
            .add_systems(FixedUpdate, make_totes.before(JobSystems));
    }
}

/// Full totes appear at the pickup docks on their schedules.
fn make_totes(
    time: Res<Time>,
    mut totes: ResMut<ToteCount>,
    mut jobs: ResMut<Jobs>,
    mut docks: Query<(Entity, &Name, &mut ToteSchedule)>,
) {
    let now = time.elapsed_secs_f64();
    let mut docks: Vec<_> = docks.iter_mut().collect();
    docks.sort_by(|a, b| a.1.cmp(b.1));
    for (dock, _, mut schedule) in docks {
        if now >= schedule.next_s {
            schedule.next_s += schedule.every_s;
            totes.0 += 1;
            jobs.waiting.push_back(Job {
                tote: totes.0,
                pickup: dock,
                ready_s: now,
                assigned_s: now,
            });
        }
    }
}

/// How many totes the line ends have filled.
#[derive(Resource, Debug, Default)]
pub struct ToteCount(pub u32);

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_line_ends_fill_72_totes_in_the_first_hour_on_their_timetables() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<ToteCount>();
        world.init_resource::<Jobs>();
        let nodes = spawn_hall(&mut world.commands(), 90.0);
        world.flush();
        let mut schedule = Schedule::default();
        schedule.add_systems(make_totes);
        // Half-second steps land on every time of both timetables.
        for half_seconds in 0..=7200_u32 {
            let now = Duration::from_secs_f64(f64::from(half_seconds) / 2.0);
            world.resource_mut::<Time>().advance_to(now);
            schedule.run(&mut world);
        }
        assert_eq!(world.resource::<ToteCount>().0, 72);
        let jobs = &world.resource::<Jobs>().waiting;
        let ready_at = |pickup: &str| -> Vec<f64> {
            let dock = nodes.get(pickup);
            jobs.iter()
                .filter(|job| job.pickup == dock)
                .map(|job| job.ready_s)
                .collect()
        };
        let every = |first_s: f64, every_s: f64, count: u32| -> Vec<f64> {
            (0..count)
                .map(|k| first_s + every_s * f64::from(k))
                .collect()
        };
        assert_eq!(ready_at("P1"), every(10.0, 90.0, 40));
        assert_eq!(ready_at("P2"), every(30.0, 112.5, 32));
        // Numbered in the order they were filled.
        assert!(jobs.iter().map(|job| job.tote).eq(1..=72));
    }
}
