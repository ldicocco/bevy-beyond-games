//! The model: parameters, agent components and the initial population.
//!
//! This module only describes *what* exists in the simulated world. How it
//! changes from one day to the next lives in `dynamics.rs`.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

// ANCHOR: params
/// How agents move between two simulated days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mobility {
    /// Every agent steps to a random cell of its 3 x 3 neighborhood
    /// (possibly staying put): contacts are local.
    RandomWalk,
    /// Every agent jumps to a uniformly random cell every day: the
    /// "well-mixed" population assumed by the classic SIR equations.
    WellMixed,
}

/// Everything that defines one experiment. Two runs with equal parameters
/// (including the seed) produce identical results.
#[derive(Resource, Clone, Debug)]
pub struct SimParams {
    pub seed: u64,
    pub grid_width: i32,
    pub grid_height: i32,
    pub population: u32,
    pub initial_infected: u32,
    /// Probability that one infectious cell-mate infects a susceptible
    /// agent during one day.
    pub infection_probability: f64,
    /// Mean number of days an agent stays infectious.
    pub mean_infectious_days: f64,
    pub mobility: Mobility,
    /// Safety net: stop even if the epidemic is still running.
    pub max_days: u32,
}
// ANCHOR_END: params

// ANCHOR: components
/// Cell coordinates of an agent on the (toroidal) grid.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// The epidemiological compartment of an agent (the S, I and R of SIR).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthState {
    Susceptible,
    Infected,
    Recovered,
}

/// The agent's private random-number stream (see "Per-entity streams").
#[derive(Component)]
pub struct AgentRng(pub ChaCha8Rng);
// ANCHOR_END: components

// ANCHOR: grid_resource
/// Number of infectious agents per grid cell, rebuilt every day.
///
/// This is the "contact structure" of the model: a susceptible agent can
/// only be infected by infectious agents that share its cell.
#[derive(Resource)]
pub struct SpatialGrid {
    width: i32,
    height: i32,
    infectious: Vec<u32>,
}

impl SpatialGrid {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            infectious: vec![0; (width * height) as usize],
        }
    }

    fn index(&self, p: Position) -> usize {
        (p.y * self.width + p.x) as usize
    }

    pub fn clear(&mut self) {
        self.infectious.fill(0);
    }

    pub fn add_infectious(&mut self, p: Position) {
        let i = self.index(p);
        self.infectious[i] += 1;
    }

    pub fn infectious_at(&self, p: Position) -> u32 {
        self.infectious[self.index(p)]
    }

    /// Wraps a position around the edges: the grid is a torus, so no agent
    /// ever sits on a "border" with fewer neighbors.
    pub fn wrap(&self, x: i32, y: i32) -> Position {
        Position {
            x: x.rem_euclid(self.width),
            y: y.rem_euclid(self.height),
        }
    }
}
// ANCHOR_END: grid_resource

/// The simulated day. We do not use `Time` here: one `app.update()` is one
/// day, so simulated time is decoupled from wall-clock time by construction.
#[derive(Resource, Default)]
pub struct SimClock {
    pub day: u32,
}

/// The phases of one simulated day, in this order.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    Dynamics,
    Metrics,
    Output,
}

// ANCHOR: model_plugin
/// Owns the parameters, the shared resources and the initial population.
pub struct ModelPlugin {
    pub params: SimParams,
}

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        let p = &self.params;
        app.insert_resource(p.clone())
            .insert_resource(SpatialGrid::new(p.grid_width, p.grid_height))
            .init_resource::<SimClock>()
            .configure_sets(
                Update,
                (SimSet::Dynamics, SimSet::Metrics, SimSet::Output).chain(),
            )
            .add_systems(Startup, spawn_population);
    }
}
// ANCHOR_END: model_plugin

// ANCHOR: spawn
fn spawn_population(mut commands: Commands, params: Res<SimParams>) {
    let params = params.clone();
    // `spawn_batch` takes an iterator of bundles; all agents share one
    // archetype, so Bevy can reserve space for them in one go (Chapter 12).
    commands.spawn_batch((0..params.population).map(move |id| {
        // One generator per agent: same key (the experiment seed), but a
        // different *stream* per agent id. The streams are independent, so
        // what agent 17 draws never depends on what agent 16 drew.
        let mut rng = ChaCha8Rng::seed_from_u64(params.seed);
        rng.set_stream(u64::from(id));
        let position = Position {
            x: rng.random_range(0..params.grid_width),
            y: rng.random_range(0..params.grid_height),
        };
        let state = if id < params.initial_infected {
            HealthState::Infected
        } else {
            HealthState::Susceptible
        };
        (position, state, AgentRng(rng))
    }));
}
// ANCHOR_END: spawn

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_wraps_around_like_a_torus() {
        let grid = SpatialGrid::new(10, 5);
        assert_eq!(grid.wrap(3, 2), Position { x: 3, y: 2 });
        assert_eq!(grid.wrap(-1, -1), Position { x: 9, y: 4 });
        assert_eq!(grid.wrap(10, 5), Position { x: 0, y: 0 });
    }

    #[test]
    fn grid_counts_infectious_agents_per_cell() {
        let mut grid = SpatialGrid::new(10, 5);
        let corner = Position { x: 9, y: 4 };
        grid.add_infectious(corner);
        grid.add_infectious(corner);
        grid.add_infectious(Position { x: 0, y: 0 });
        assert_eq!(grid.infectious_at(corner), 2);
        assert_eq!(grid.infectious_at(Position { x: 8, y: 4 }), 0);
        grid.clear();
        assert_eq!(grid.infectious_at(corner), 0);
    }
}
