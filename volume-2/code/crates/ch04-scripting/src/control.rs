//! The interface between a plant and its control.
//!
//! At a decision point, the plant asks a question and supplies the facts
//! needed to answer it; a controller answers with a decision. A controller
//! is a one-shot system (Volume 1, Chapter 6) that takes the question as its
//! input and returns the decision, so the built-in rules below, a script
//! (`host.rs`) and, in later chapters, an external controller over signals
//! all have the same shape. Nothing in this module knows about scripts.

use bevy::ecs::system::SystemId;
use bevy::prelude::*;

// ANCHOR: question
/// A decision point of the plant: the facts it supplies (the implementing
/// type) and the decisions a controller may take (`Answer`).
pub trait Question: Clone + Send + Sync + 'static {
    type Answer: Clone + std::fmt::Debug + PartialEq + Send + Sync + 'static;
}

/// A controller of one kind of question: a registered system that takes the
/// question and returns the answer, within the same simulation step.
pub type Controller<Q> = SystemId<In<Q>, <Q as Question>::Answer>;
// ANCHOR_END: question

// ANCHOR: dispatch
/// "This station is free, and these parts are waiting: which one next?"
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub station: String,
    /// The simulated time of the question, in seconds.
    pub now_s: f64,
    /// The waiting parts, in the order they arrived.
    pub waiting: Vec<WaitingPart>,
}

/// A waiting part, as a dispatching rule sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingPart {
    pub serial: u64,
    pub kind: &'static str,
    /// When the part arrived in front of the station, in simulated seconds.
    pub arrived_s: f64,
    /// When the part is due at the customer, in simulated seconds.
    pub due_s: f64,
    /// The planned processing time at this station (the routing's standard
    /// time, not the time the part will actually take).
    pub work_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DispatchDecision {
    /// Start the part with this serial number now.
    Take(u64),
    /// Start nothing; the station asks again at the next step.
    Wait,
}

impl Question for Dispatch {
    type Answer = DispatchDecision;
}
// ANCHOR_END: dispatch

// ANCHOR: service
/// "I have run another hour: should I stop for preventive maintenance?"
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub machine: String,
    pub now_s: f64,
    /// Operating hours since the last repair or service.
    pub hours_since_service: f64,
    /// The latest reading of the machine's vibration sensor, in mm/s.
    pub vibration_mm_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServiceDecision {
    Continue,
    /// Stop now for preventive maintenance.
    Service,
}

impl Question for Service {
    type Answer = ServiceDecision;
}
// ANCHOR_END: service

// ANCHOR: builtin
/// First in, first out: the part that has waited longest.
pub fn first_in_first_out(In(question): In<Dispatch>) -> DispatchDecision {
    match question.waiting.first() {
        Some(part) => DispatchDecision::Take(part.serial),
        None => DispatchDecision::Wait,
    }
}

/// Shortest processing time first. `min_by` returns the first of several
/// equal minima, so ties go to the part that arrived first.
pub fn shortest_processing_time(In(question): In<Dispatch>) -> DispatchDecision {
    question
        .waiting
        .iter()
        .min_by(|a, b| a.work_s.total_cmp(&b.work_s))
        .map_or(DispatchDecision::Wait, |part| {
            DispatchDecision::Take(part.serial)
        })
}

/// Earliest due date first; ties go to the part that arrived first.
pub fn earliest_due_date(In(question): In<Dispatch>) -> DispatchDecision {
    question
        .waiting
        .iter()
        .min_by(|a, b| a.due_s.total_cmp(&b.due_s))
        .map_or(DispatchDecision::Wait, |part| {
            DispatchDecision::Take(part.serial)
        })
}

/// No preventive maintenance: a machine runs until it breaks.
pub fn run_to_failure(In(_): In<Service>) -> ServiceDecision {
    ServiceDecision::Continue
}
// ANCHOR_END: builtin

// ANCHOR: ask
/// Asks `controller` the question and returns its answer. The plant calls
/// this from an exclusive system, at the moment the question arises.
pub fn ask<Q: Question>(
    world: &mut World,
    controller: Controller<Q>,
    question: Q,
) -> Q::Answer {
    world
        .run_system_with(controller, question)
        .expect("a controller is a registered system with the right input and output")
}
// ANCHOR_END: ask
