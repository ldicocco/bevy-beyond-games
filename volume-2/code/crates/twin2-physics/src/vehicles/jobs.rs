//! Jobs for vehicles: totes waiting at pickup docks, a dispatcher that hands
//! each to a vehicle, and the trip from pickup to drop dock.
//!
//! Where the totes come from is not this module's business: a program puts
//! a `Job` in `Jobs::waiting` when a full tote is ready, and learns from the
//! messages `ToteLoaded` and `ToteDelivered` when it left the pickup dock
//! and reached the warehouse.

use std::collections::VecDeque;

use bevy::prelude::*;

use super::follow::Route;
use super::{AtNode, VehicleSystems, commit_point, send_to};
use crate::vehicles::track::TrackGraph;
use crate::vehicles::traffic::{Reservations, Zone};

// ANCHOR: dock
/// What kind of dock a node is.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component)]
pub enum Dock {
    /// Where full totes wait to be taken away.
    Pickup,
    /// A drop dock at the warehouse.
    Drop,
    /// A parking place.
    Parking,
}
// ANCHOR_END: dock

// ANCHOR: task
/// What a vehicle is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum Task {
    /// Nothing to do, parked or on its way to park.
    #[default]
    Idle,
    /// Driving to a pickup dock for a tote, loading it, driving it to a
    /// drop dock, unloading it.
    ToPickup(Job),
    Loading(Job, f64),
    ToDrop(Job, Entity),
    Unloading(Job, f64),
}

/// A full tote, waiting at a pickup dock since `ready_s`; the dispatcher
/// sets when it sent a vehicle for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Job {
    pub tote: u32,
    pub pickup: Entity,
    pub ready_s: f64,
    pub assigned_s: f64,
}

/// The totes waiting for a vehicle, and what happened to those delivered.
#[derive(Resource, Debug)]
pub struct Jobs {
    pub waiting: VecDeque<Job>,
    /// Time to move a tote onto or off a vehicle, s.
    pub transfer_s: f64,
    pub delivered: u32,
    /// From a tote being ready to a vehicle starting to load it, s.
    pub tote_waits_s: Vec<f64>,
    /// The next drop dock, in turn.
    next_drop: usize,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            transfer_s: 15.0,
            delivered: 0,
            tote_waits_s: Vec::new(),
            next_drop: 0,
        }
    }
}

/// A vehicle has loaded a tote and leaves the pickup dock with it.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToteLoaded {
    pub job: Job,
    pub vehicle: Entity,
}

/// A vehicle has unloaded a tote at the warehouse.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToteDelivered {
    pub job: Job,
    pub vehicle: Entity,
}
// ANCHOR_END: task

/// The dispatcher and the vehicles' tasks, in `FixedUpdate` before the
/// vehicles plan their moves.
pub struct JobsPlugin;

impl Plugin for JobsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Jobs>()
            .add_message::<ToteLoaded>()
            .add_message::<ToteDelivered>()
            .add_systems(
                FixedUpdate,
                (run_tasks, dispatch)
                    .chain()
                    .in_set(JobSystems)
                    .after(VehicleSystems::Sense)
                    .before(VehicleSystems::Plan),
            );
    }
}

/// The jobs' systems: put new jobs in `Jobs::waiting` before them.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JobSystems;

// ANCHOR: run_tasks
/// Moves every vehicle's task along when its route is done or its transfer
/// is over.
fn run_tasks(
    time: Res<Time>,
    graph: Res<TrackGraph>,
    mut jobs: ResMut<Jobs>,
    docks: Query<(Entity, &Dock)>,
    mut vehicles: Query<(Entity, &Name, &mut Task, &mut Route, &AtNode)>,
    mut loaded: MessageWriter<ToteLoaded>,
    mut delivered: MessageWriter<ToteDelivered>,
) {
    let now = time.elapsed_secs_f64();
    let mut drop_docks: Vec<Entity> = docks
        .iter()
        .filter(|(_, dock)| **dock == Dock::Drop)
        .map(|(entity, _)| entity)
        .collect();
    drop_docks.sort();
    let transfer_s = jobs.transfer_s;
    let mut order: Vec<_> = vehicles.iter_mut().collect();
    order.sort_by(|a, b| a.1.cmp(b.1));
    for (vehicle, _, mut task, mut route, at) in order {
        match *task {
            Task::ToPickup(job) if route.is_done() => {
                jobs.tote_waits_s.push(now - job.ready_s);
                *task = Task::Loading(job, now + transfer_s);
            }
            Task::Loading(job, until) if now >= until => {
                let dock = drop_docks[jobs.next_drop % drop_docks.len()];
                jobs.next_drop += 1;
                send_to(&graph, &mut route, at, dock).expect("every dock is reachable");
                loaded.write(ToteLoaded { job, vehicle });
                *task = Task::ToDrop(job, dock);
            }
            Task::ToDrop(job, _) if route.is_done() => {
                *task = Task::Unloading(job, now + transfer_s);
            }
            Task::Unloading(job, until) if now >= until => {
                jobs.delivered += 1;
                delivered.write(ToteDelivered { job, vehicle });
                *task = Task::Idle;
            }
            _ => {}
        }
    }
}
// ANCHOR_END: run_tasks

// ANCHOR: dispatch
/// Hands the oldest waiting tote to the idle vehicle that can reach it
/// first, parked or on its way to park, and sends idle vehicles without a
/// tote to a free parking place.
fn dispatch(
    time: Res<Time>,
    graph: Res<TrackGraph>,
    reservations: Res<Reservations>,
    mut jobs: ResMut<Jobs>,
    docks: Query<(Entity, &Dock)>,
    mut vehicles: Query<(Entity, &Name, &mut Task, &mut Route, &AtNode)>,
) {
    while let Some(&job) = jobs.waiting.front() {
        let best = vehicles
            .iter()
            .filter(|(_, _, task, _, _)| **task == Task::Idle)
            .filter_map(|(entity, name, _, route, at)| {
                // From the end of the track it holds, which it drives first,
                // or from where it is parked.
                let (time_s, _) = graph.route(commit_point(route, at), job.pickup)?;
                let ahead_s = route
                    .legs
                    .front()
                    .map_or(0.0, |leg| route.reserved_ahead() / leg.speed_m_s);
                Some((time_s + ahead_s, name.as_str().to_owned(), entity))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let Some((_, _, vehicle)) = best else {
            break;
        };
        jobs.waiting.pop_front();
        let (_, _, mut task, mut route, at) = vehicles.get_mut(vehicle).unwrap();
        send_to(&graph, &mut route, at, job.pickup).expect("checked above");
        *task = Task::ToPickup(Job {
            assigned_s: time.elapsed_secs_f64(),
            ..job
        });
    }

    // Idle vehicles away from a parking place go to the nearest free one: a
    // place no vehicle holds and none is driving to.
    let mut places: Vec<Entity> = docks
        .iter()
        .filter(|(_, dock)| **dock == Dock::Parking)
        .map(|(entity, _)| entity)
        .collect();
    places.sort();
    let mut taken: Vec<Entity> = vehicles
        .iter()
        .map(|(_, _, _, route, at)| route.legs.back().map_or(at.0, |leg| leg.to))
        .collect();
    taken.extend(reservations.held.keys().filter_map(|zone| match zone {
        Zone::Node(node) => Some(*node),
        Zone::Lane(..) => None,
    }));
    let mut idle: Vec<_> = vehicles
        .iter_mut()
        .filter(|(_, _, task, route, at)| {
            **task == Task::Idle && route.is_done() && !places.contains(&at.0)
        })
        .collect();
    idle.sort_by(|a, b| a.1.cmp(b.1));
    for (_, _, _, mut route, at) in idle {
        let nearest = places
            .iter()
            .filter(|place| !taken.contains(place))
            .filter_map(|&place| Some((graph.route(at.0, place)?.0, place)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, place)) = nearest {
            send_to(&graph, &mut route, at, place);
            taken.push(place);
        }
    }
}
// ANCHOR_END: dispatch
