//! The cell after the line, in the discrete mode (Volume 2, Chapter 11).
//!
//! In the physical mode, a robot cell takes the finished parts off a short
//! exit belt and packs them (Chapter 9), and the line's last station holds
//! its finished part while the exit belt is full. The discrete mode knew
//! nothing of it: a finished part left the line, as in Volume 1. With a
//! `[cell]` table in the line file, the discrete mode gets a model of that
//! cell as what it is, a short conveyor and a server: a finished part rides
//! the exit belt for `transit_s` before the cell can take it, the cell
//! serves one part at a time for a time drawn from a log-normal
//! distribution, and the last station is blocked while `buffer` finished
//! parts wait, on the belt or at its end.
//! The parameters come from measurements in the physical mode
//! (`twin2-calibrate`); the physical mode replaces this model with the
//! robot cell itself.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::config::LineConfig;
use crate::control::SimClock;
use crate::delivery::ToteDock;
use crate::events::PartCompleted;
use crate::model::{LineExit, ProductionLine};
use crate::random::ChaCha8Rng;
use crate::sim::sample_lognormal;

// ANCHOR: cell_config
/// The cell after the line, as the discrete mode models it.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct CellConfig {
    /// How long a finished part rides the exit belt before the cell can
    /// take it, on a free belt, in seconds.
    pub transit_s: f32,
    /// Mean time the cell needs for one part, from the moment it starts on
    /// it until it is ready for the next, in seconds.
    pub cycle_s: f32,
    /// Coefficient of variation of that time.
    pub cycle_cv: f32,
    /// How many finished parts may wait for the cell before the line's
    /// last station must hold its part.
    pub buffer: u32,
}

/// On the line's last station, in the discrete mode: the cell's queue.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
#[type_path = "twin"]
#[require(LineExit)]
pub struct DiscreteCell {
    /// The finished parts waiting for the cell, on the exit belt or at its
    /// end: when each can be taken, in the order they left the line.
    pub waiting: VecDeque<f64>,
    /// When the cell is done with the part it works on, if any.
    pub busy_until_s: Option<f64>,
    /// Parts the cell has finished.
    pub packed: u32,
}

/// The cell's service times: a stream of its own (Volume 2, Chapter 2).
#[derive(Component, Reflect, Clone, Debug, PartialEq, Deref, DerefMut)]
#[reflect(Component)]
#[type_path = "twin"]
pub struct CellRng(pub ChaCha8Rng);
// ANCHOR_END: cell_config

// ANCHOR: run_discrete_cells
/// After the tick's transfers: every part the line completed rides onto the
/// exit belt; the cell finishes its part when its time is up, and starts on
/// the first one waiting once it has reached the belt's end; the last
/// station is blocked while `buffer` parts wait, as `LineExit` blocks it in
/// front of the physical cell's exit belt. With totes (Chapter 12), the
/// cell packs into the tote at the dock, and holds its part while there is
/// no room.
pub(crate) fn run_discrete_cells(
    config: Res<LineConfig>,
    line: Single<&SimClock, With<ProductionLine>>,
    mut completed: MessageReader<PartCompleted>,
    mut cells: Query<(
        &mut DiscreteCell,
        &mut CellRng,
        &mut LineExit,
        Option<&mut ToteDock>,
    )>,
) {
    let arrived = completed.read().count();
    let Some(params) = config.cell else {
        return;
    };
    let now = line.now_s;
    for (mut cell, mut rng, mut exit, mut dock) in &mut cells {
        for _ in 0..arrived {
            cell.waiting.push_back(now + f64::from(params.transit_s));
        }
        let room = match (&dock, &config.vehicles) {
            (Some(dock), Some(vehicles)) => dock.has_room(vehicles),
            _ => true,
        };
        if room && cell.busy_until_s.is_some_and(|done| now >= done) {
            cell.busy_until_s = None;
            cell.packed += 1;
            if let (Some(dock), Some(vehicles)) = (dock.as_mut(), &config.vehicles) {
                dock.pack(vehicles, now);
            }
        }
        let ready = cell.waiting.front().is_some_and(|at| *at <= now);
        if cell.busy_until_s.is_none() && ready {
            cell.waiting.pop_front();
            let cycle = sample_lognormal(&mut rng.0, params.cycle_s, params.cycle_cv);
            cell.busy_until_s = Some(now + f64::from(cycle));
        }
        let blocked = cell.waiting.len() >= params.buffer as usize;
        if exit.blocked != blocked {
            exit.blocked = blocked;
        }
    }
}
// ANCHOR_END: run_discrete_cells
