//! A corridor driven both ways, where two vehicles meet head-on: the
//! chapter's example of a deadlock, and of the rule that avoids it.

use std::collections::BTreeMap;

use bevy::prelude::*;
use twin2_physics::vehicles::body::vehicle_body;
use twin2_physics::vehicles::follow::Route;
use twin2_physics::vehicles::track::{TrackGraph, TrackPlan};
use twin2_physics::vehicles::traffic::{ReservePolicy, WaitingFor, Zone, deadlocked};
use twin2_physics::vehicles::{AtNode, Vehicle, VehicleStats, parked_at, send_to};

use crate::hall::HallNodes;
use crate::headless_app;

// ANCHOR: corridor
/// A corridor from A to B through M, driven both ways, with two places to
/// wait at each end. V1 drives from L1 to R1, V2 from R2 to L2.
pub fn corridor_plan() -> TrackPlan {
    TrackPlan {
        nodes: vec![
            ("L1", Vec2::new(-6.0, 1.0), true),
            ("L2", Vec2::new(-6.0, -1.0), true),
            ("A", Vec2::new(-3.0, 0.0), false),
            ("M", Vec2::new(0.0, 0.0), false),
            ("B", Vec2::new(3.0, 0.0), false),
            ("R1", Vec2::new(6.0, 1.0), true),
            ("R2", Vec2::new(6.0, -1.0), true),
        ],
        lanes: vec![
            ("L1", "A", 1.0, true),
            ("L2", "A", 1.0, true),
            ("A", "M", 1.0, true),
            ("M", "B", 1.0, true),
            ("B", "R1", 1.0, true),
            ("B", "R2", 1.0, true),
        ],
    }
}
// ANCHOR_END: corridor

/// How a run of the corridor ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// After `after_s`, the vehicles waited for each other: for each, its
    /// name, the node it last passed, the zone it needs and who holds it.
    Deadlock {
        after_s: f32,
        waits: Vec<(String, String, String, String)>,
    },
    /// Both arrived after `after_s`; each waited so long for track.
    Arrived {
        after_s: f32,
        waited_s: Vec<(String, f64)>,
    },
    /// Neither, within a minute.
    Undecided,
}

/// V1 and V2 start together, V1 first, and drive through the corridor in
/// opposite directions.
pub fn run(policy: ReservePolicy) -> Outcome {
    let mut app = headless_app(policy);
    let world = app.world_mut();
    let mut commands = world.commands();
    let plan = corridor_plan();
    let nodes = HallNodes(plan.spawn(&mut commands));
    for (name, from, to) in [("V1", "L1", "R1"), ("V2", "R2", "L2")] {
        let at = plan.nodes.iter().find(|(n, ..)| *n == from).unwrap().1;
        // Facing the corridor's end.
        let toward = if at.x < 0.0 {
            Vec2::new(-3.0, 0.0)
        } else {
            Vec2::new(3.0, 0.0)
        };
        let heading = (toward - at).to_angle();
        let vehicle = Vehicle::TOTE_CARRIER;
        commands.spawn((
            parked_at(name, vehicle, nodes.get(from)),
            vehicle_body(&vehicle, at, heading),
            Goal(nodes.get(to)),
        ));
    }
    commands.insert_resource(nodes);
    world.flush();
    app.finish();
    app.cleanup();
    app.update();
    app.update();
    let world = app.world_mut();
    let graph = world.remove_resource::<TrackGraph>().unwrap();
    for (mut route, at, goal) in world
        .query::<(&mut Route, &AtNode, &Goal)>()
        .iter_mut(world)
    {
        send_to(&graph, &mut route, at, goal.0).expect("the corridor joins both ends");
    }
    world.insert_resource(graph);

    for step in 1..=64 * 60 {
        app.update();
        let world = app.world_mut();
        let after_s = step as f32 / 64.0;
        // ANCHOR: watch_deadlock
        let waits: BTreeMap<Entity, Entity> = world
            .query::<(Entity, &WaitingFor)>()
            .iter(world)
            .filter_map(|(vehicle, waiting)| Some((vehicle, waiting.holder?)))
            .collect();
        if let Some(cycle) = deadlocked(&waits) {
            // ANCHOR_END: watch_deadlock
            let waits = cycle
                .into_iter()
                .map(|vehicle| {
                    let waiting = *world.get::<WaitingFor>(vehicle).unwrap();
                    let past = world.get::<AtNode>(vehicle).unwrap().0;
                    (
                        name_of(world, vehicle),
                        name_of(world, past),
                        zone_name(world, waiting.zone.unwrap()),
                        name_of(world, waiting.holder.unwrap()),
                    )
                })
                .collect();
            return Outcome::Deadlock { after_s, waits };
        }
        if world.query::<&Route>().iter(world).all(Route::is_done) {
            let mut waited_s: Vec<(String, f64)> = world
                .query::<(&Name, &VehicleStats)>()
                .iter(world)
                .map(|(name, stats)| (name.to_string(), stats.waiting_s))
                .collect();
            waited_s.sort_by(|a, b| a.0.cmp(&b.0));
            return Outcome::Arrived { after_s, waited_s };
        }
    }
    Outcome::Undecided
}

/// Where a corridor vehicle is going.
#[derive(Component)]
struct Goal(Entity);

/// The entity's name, or the entity itself if it has none.
pub fn name_of(world: &World, entity: Entity) -> String {
    world
        .get::<Name>(entity)
        .map_or_else(|| format!("{entity}"), ToString::to_string)
}

/// A zone of the traffic rules, by the names of its nodes.
pub fn zone_name(world: &World, zone: Zone) -> String {
    match zone {
        Zone::Node(node) => format!("node {}", name_of(world, node)),
        Zone::Lane(a, b) => format!("lane {}-{}", name_of(world, a), name_of(world, b)),
    }
}
