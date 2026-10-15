//! The dynamics: how the population changes from one day to the next.
//!
//! Copied from Volume 1, Chapter 11, with the systems in `SimDay`.

use bevy::prelude::*;
use rand::RngExt;

use super::SimDay;
use super::model::{
    AgentRng, HealthState, Mobility, Position, SimClock, SimParams, SimSet, SpatialGrid,
};

pub struct DynamicsPlugin;

impl Plugin for DynamicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            SimDay,
            (advance_clock, move_agents, rebuild_grid, recover, transmit)
                .chain()
                .in_set(SimSet::Dynamics),
        );
    }
}

fn advance_clock(mut clock: ResMut<SimClock>) {
    clock.day += 1;
}

fn move_agents(
    params: Res<SimParams>,
    grid: Res<SpatialGrid>,
    mut agents: Query<(&mut Position, &mut AgentRng)>,
) {
    // Each agent only touches its own components and its own RNG stream,
    // so the work can be split across threads without changing the result.
    agents.par_iter_mut().for_each(|(mut pos, mut rng)| {
        let rng = &mut rng.0;
        *pos = match params.mobility {
            Mobility::RandomWalk => grid.wrap(
                pos.x + rng.random_range(-1..=1),
                pos.y + rng.random_range(-1..=1),
            ),
            Mobility::WellMixed => Position {
                x: rng.random_range(0..params.grid_width),
                y: rng.random_range(0..params.grid_height),
            },
        };
    });
}

fn rebuild_grid(
    mut grid: ResMut<SpatialGrid>,
    agents: Query<(&Position, &HealthState)>,
) {
    grid.clear();
    for (pos, state) in &agents {
        if *state == HealthState::Infected {
            grid.add_infectious(*pos);
        }
    }
}

fn recover(
    params: Res<SimParams>,
    mut agents: Query<(&mut HealthState, &mut AgentRng)>,
) {
    // A constant daily recovery probability gives a geometrically
    // distributed infectious period with the requested mean.
    let recovery_probability = 1.0 / params.mean_infectious_days;
    agents.par_iter_mut().for_each(|(mut state, mut rng)| {
        if *state == HealthState::Infected && rng.0.random_bool(recovery_probability) {
            *state = HealthState::Recovered;
        }
    });
}

fn transmit(
    params: Res<SimParams>,
    grid: Res<SpatialGrid>,
    mut agents: Query<(&Position, &mut HealthState, &mut AgentRng)>,
) {
    let p = params.infection_probability;
    agents.par_iter_mut().for_each(|(pos, mut state, mut rng)| {
        if *state != HealthState::Susceptible {
            return;
        }
        // The grid was built *before* `recover` ran, so it holds the
        // infectious agents as they were at the start of the day.
        let k = grid.infectious_at(*pos);
        if k == 0 {
            return;
        }
        // Each of the k infectious cell-mates independently fails to
        // infect with probability (1 - p).
        let p_infection = 1.0 - (1.0 - p).powi(k as i32);
        if rng.0.random_bool(p_infection) {
            *state = HealthState::Infected;
        }
    });
}
