//! The track network: nodes and segments as entities (Volume 1, Chapter 8's
//! edge entities), and a `petgraph` graph of them for routing, rebuilt when
//! the network changes.
//!
//! Coordinates are on the floor plan, in meters: `x` and `y` of a 2D world,
//! `x` and `z` of the twin's 3D one. Nothing here knows which.

use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use petgraph::algo::astar;
use petgraph::graph::{DiGraph, NodeIndex};

// ANCHOR: network
/// A point of the track network: a dock, a junction, a place to wait.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct TrackNode {
    /// Where it is on the floor plan, in meters.
    pub at: Vec2,
    /// Whether a vehicle may stop here and wait for the track ahead without
    /// blocking anyone: a dock or a place before a junction, not a junction
    /// itself or the middle of a lane both directions use.
    pub waits: bool,
}

/// One direction of travel from one node to another. A lane that vehicles
/// drive both ways has a segment each way.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component)]
pub struct TrackSegment {
    /// The speed limit on this segment, m/s.
    pub speed_m_s: f32,
}

/// Relationship: the node this segment leaves.
#[derive(Component, Debug)]
#[relationship(relationship_target = SegmentsOut)]
pub struct SegmentFrom(pub Entity);

/// On a node: the segments that leave it.
#[derive(Component, Debug)]
#[relationship_target(relationship = SegmentFrom, linked_spawn)]
pub struct SegmentsOut(Vec<Entity>);

/// Relationship: the node this segment enters.
#[derive(Component, Debug)]
#[relationship(relationship_target = SegmentsIn)]
pub struct SegmentTo(pub Entity);

/// On a node: the segments that enter it.
#[derive(Component, Debug)]
#[relationship_target(relationship = SegmentTo, linked_spawn)]
pub struct SegmentsIn(Vec<Entity>);
// ANCHOR_END: network

// ANCHOR: plan
/// A network written down: named nodes, and lanes between them. Spawned
/// with `spawn`, which returns the node entities by name.
#[derive(Clone, Debug, Default)]
pub struct TrackPlan {
    /// Name, position, and whether vehicles may wait there.
    pub nodes: Vec<(&'static str, Vec2, bool)>,
    /// From, to, speed limit, and whether vehicles drive it both ways.
    pub lanes: Vec<(&'static str, &'static str, f32, bool)>,
}

impl TrackPlan {
    pub fn spawn(&self, commands: &mut Commands) -> Vec<(&'static str, Entity)> {
        let nodes: Vec<(&'static str, Entity)> = self
            .nodes
            .iter()
            .map(|&(name, at, waits)| {
                (
                    name,
                    commands
                        .spawn((Name::new(name), TrackNode { at, waits }))
                        .id(),
                )
            })
            .collect();
        let node = |name: &str| {
            nodes
                .iter()
                .find(|(n, _)| *n == name)
                .unwrap_or_else(|| panic!("no node named {name}"))
                .1
        };
        for &(from, to, speed_m_s, both_ways) in &self.lanes {
            let (a, b) = (node(from), node(to));
            let ways: &[(Entity, Entity)] = if both_ways {
                &[(a, b), (b, a)]
            } else {
                &[(a, b)]
            };
            for &(from, to) in ways {
                commands.spawn((
                    TrackSegment { speed_m_s },
                    SegmentFrom(from),
                    SegmentTo(to),
                ));
            }
        }
        nodes
    }
}
// ANCHOR_END: plan

// ANCHOR: leg
/// One segment of a route, with what the vehicle needs to drive it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    pub segment: Entity,
    pub from: Entity,
    pub to: Entity,
    /// Where the segment starts and ends on the floor.
    pub start: Vec2,
    pub end: Vec2,
    pub speed_m_s: f32,
    /// Whether a vehicle may wait at `to`.
    pub waits_at_end: bool,
}

impl Leg {
    pub fn length(&self) -> f32 {
        self.start.distance(self.end)
    }

    pub fn direction(&self) -> Vec2 {
        (self.end - self.start).normalize_or_zero()
    }

    /// The heading of the segment, counterclockwise from the floor's `x`.
    pub fn heading(&self) -> f32 {
        let d = self.end - self.start;
        d.y.atan2(d.x)
    }
}
// ANCHOR_END: leg

/// A node of the cache: the node entity and what routing reads from it.
#[derive(Clone, Copy, Debug)]
struct Stop {
    entity: Entity,
    at: Vec2,
    waits: bool,
}

/// An edge of the cache: the segment entity and its travel time.
#[derive(Clone, Copy, Debug)]
struct Hop {
    segment: Entity,
    speed_m_s: f32,
    time_s: f32,
}

// ANCHOR: graph
/// The network as a `petgraph` graph, for routing. The entities stay the
/// source of truth; this is a cache, rebuilt by `rebuild_track_graph`
/// whenever a node or a segment is added, changed or removed.
#[derive(Resource, Default)]
pub struct TrackGraph {
    graph: DiGraph<Stop, Hop>,
    index: EntityHashMap<NodeIndex>,
    /// The fastest speed limit of the network: the routing heuristic
    /// divides distances by it, so it never overestimates a travel time.
    top_speed_m_s: f32,
    /// How often the cache was rebuilt.
    pub rebuilds: u32,
}
// ANCHOR_END: graph

impl TrackGraph {
    /// Number of nodes and segments in the cache.
    pub fn size(&self) -> (usize, usize) {
        (self.graph.node_count(), self.graph.edge_count())
    }

    // ANCHOR: route
    /// The fastest route from `start` to `goal`: A* on travel times, with
    /// the straight-line distance at the network's top speed as the
    /// heuristic. Returns the travel time at the speed limits and the legs,
    /// or `None` if `goal` cannot be reached.
    pub fn route(&self, start: Entity, goal: Entity) -> Option<(f32, Vec<Leg>)> {
        let (&from, &to) = (self.index.get(&start)?, self.index.get(&goal)?);
        let target = self.graph[to].at;
        let (time_s, path) = astar(
            &self.graph,
            from,
            |node| node == to,
            |edge| edge.weight().time_s,
            |node| self.graph[node].at.distance(target) / self.top_speed_m_s,
        )?;
        let legs = path
            .windows(2)
            .map(|pair| {
                // The fastest of the segments between two nodes, if
                // there are several.
                let edge = self
                    .graph
                    .edges_connecting(pair[0], pair[1])
                    .min_by(|a, b| a.weight().time_s.total_cmp(&b.weight().time_s))
                    .expect("A* returned a path along existing edges");
                let (a, b) = (self.graph[pair[0]], self.graph[pair[1]]);
                Leg {
                    segment: edge.weight().segment,
                    from: a.entity,
                    to: b.entity,
                    start: a.at,
                    end: b.at,
                    speed_m_s: edge.weight().speed_m_s,
                    waits_at_end: b.waits,
                }
            })
            .collect();
        Some((time_s, legs))
    }
    // ANCHOR_END: route

    /// Where a node is, if it is in the network.
    pub fn position(&self, node: Entity) -> Option<Vec2> {
        self.index.get(&node).map(|&index| self.graph[index].at)
    }
}

// ANCHOR: rebuild
/// Rebuilds the cache when the network changed since the last run. The
/// nodes go in in entity order, so the same network gives the same graph,
/// and the same routes, in every run.
#[allow(clippy::type_complexity)]
pub fn rebuild_track_graph(
    mut cache: ResMut<TrackGraph>,
    nodes: Query<(Entity, &TrackNode)>,
    segments: Query<(Entity, &TrackSegment, &SegmentFrom, &SegmentTo)>,
    changed: Query<
        (),
        Or<(
            Changed<TrackNode>,
            Changed<TrackSegment>,
            Changed<SegmentFrom>,
            Changed<SegmentTo>,
        )>,
    >,
    mut removed_nodes: RemovedComponents<TrackNode>,
    mut removed_segments: RemovedComponents<TrackSegment>,
) {
    let removed = removed_nodes.read().count() + removed_segments.read().count();
    if changed.is_empty() && removed == 0 {
        return;
    }
    let mut graph = DiGraph::new();
    let mut index = EntityHashMap::default();
    let mut sorted: Vec<_> = nodes.iter().collect();
    sorted.sort_by_key(|(entity, _)| *entity);
    for (entity, node) in sorted {
        let stop = Stop {
            entity,
            at: node.at,
            waits: node.waits,
        };
        index.insert(entity, graph.add_node(stop));
    }
    let mut top_speed_m_s: f32 = 0.0;
    let mut sorted: Vec<_> = segments.iter().collect();
    sorted.sort_by_key(|(entity, ..)| *entity);
    for (entity, segment, from, to) in sorted {
        let (Some(&a), Some(&b)) = (index.get(&from.0), index.get(&to.0)) else {
            continue;
        };
        let length = graph[a].at.distance(graph[b].at);
        let hop = Hop {
            segment: entity,
            speed_m_s: segment.speed_m_s,
            time_s: length / segment.speed_m_s,
        };
        graph.add_edge(a, b, hop);
        top_speed_m_s = top_speed_m_s.max(segment.speed_m_s);
    }
    cache.graph = graph;
    cache.index = index;
    cache.top_speed_m_s = top_speed_m_s.max(f32::EPSILON);
    cache.rebuilds += 1;
}
// ANCHOR_END: rebuild
