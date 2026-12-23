//! An agent-based SIR epidemic on a grid of cells, with the rules of Volume
//! 1, Chapter 11: agents walk to a random cell of their 3 x 3 neighborhood
//! every day, catch the disease from the infected agents in their cell, and
//! recover after a while. Plain Rust and one seeded generator, so that a run
//! is the same every time; the tilemap only shows it.

use std::ops::AddAssign;

use bevy::prelude::Component;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

/// The parameters of a run.
#[derive(Clone, Debug)]
pub struct EpidemicParams {
    pub width: u32,
    pub height: u32,
    pub agents: u32,
    /// Probability that one infected agent infects a susceptible agent in
    /// the same cell on one day.
    pub transmission: f64,
    /// Mean number of days an agent stays infected.
    pub infectious_days: f64,
    /// Agents infected on day 0, all in the cell at the center.
    pub initial_infected: u32,
    pub seed: u64,
}

impl Default for EpidemicParams {
    fn default() -> Self {
        Self {
            width: 100,
            height: 100,
            agents: 30_000,
            transmission: 0.15,
            infectious_days: 8.0,
            initial_infected: 20,
            seed: 42,
        }
    }
}

/// An agent's compartment in the SIR model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Susceptible,
    Infected,
    Recovered,
}

/// One agent: the cell it is in, and its health.
#[derive(Clone, Copy, Debug)]
pub struct Agent {
    pub x: u32,
    pub y: u32,
    pub health: Health,
}

// ANCHOR: cell_counts
/// How many agents of each compartment are in one cell. A component, because
/// each tile of the map carries the counts of its cell.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellCounts {
    pub susceptible: u16,
    pub infected: u16,
    pub recovered: u16,
}

impl CellCounts {
    pub fn total(&self) -> u16 {
        self.susceptible + self.infected + self.recovered
    }
}
// ANCHOR_END: cell_counts

/// Counts one more agent of the given compartment.
impl AddAssign<Health> for CellCounts {
    fn add_assign(&mut self, health: Health) {
        match health {
            Health::Susceptible => self.susceptible += 1,
            Health::Infected => self.infected += 1,
            Health::Recovered => self.recovered += 1,
        }
    }
}

/// Counts agents by compartment.
impl FromIterator<Health> for CellCounts {
    fn from_iter<I: IntoIterator<Item = Health>>(agents: I) -> Self {
        let mut counts = Self::default();
        for health in agents {
            counts += health;
        }
        counts
    }
}

/// The whole model.
pub struct Epidemic {
    pub params: EpidemicParams,
    pub agents: Vec<Agent>,
    pub day: u32,
    /// Counts per cell, row by row from the bottom (index `y * width + x`).
    counts: Vec<CellCounts>,
    /// The first day on which each cell had an infected agent.
    first_infected: Vec<Option<u32>>,
    rng: ChaCha8Rng,
}

impl Epidemic {
    /// A model of `params` on day 0: the infected agents in the center cell,
    /// the others in random cells.
    pub fn new(params: EpidemicParams) -> Self {
        let mut rng = ChaCha8Rng::seed_from_u64(params.seed);
        let (cx, cy) = (params.width / 2, params.height / 2);
        let agents = (0..params.agents)
            .map(|i| {
                if i < params.initial_infected {
                    Agent {
                        x: cx,
                        y: cy,
                        health: Health::Infected,
                    }
                } else {
                    Agent {
                        x: rng.random_range(0..params.width),
                        y: rng.random_range(0..params.height),
                        health: Health::Susceptible,
                    }
                }
            })
            .collect();
        let cells = (params.width * params.height) as usize;
        let mut model = Self {
            params,
            agents,
            day: 0,
            counts: vec![CellCounts::default(); cells],
            first_infected: vec![None; cells],
            rng,
        };
        model.count();
        model
    }

    fn index(&self, x: u32, y: u32) -> usize {
        (y * self.params.width + x) as usize
    }

    /// The counts of cell `(x, y)`.
    pub fn counts(&self, x: u32, y: u32) -> CellCounts {
        self.counts[self.index(x, y)]
    }

    /// The first day on which cell `(x, y)` had an infected agent.
    pub fn first_infected(&self, x: u32, y: u32) -> Option<u32> {
        self.first_infected[self.index(x, y)]
    }

    /// The agents in cell `(x, y)`, by index.
    pub fn agents_in(&self, x: u32, y: u32) -> Vec<usize> {
        self.agents
            .iter()
            .enumerate()
            .filter(|(_, agent)| agent.x == x && agent.y == y)
            .map(|(i, _)| i)
            .collect()
    }

    /// Totals over the whole grid.
    pub fn totals(&self) -> CellCounts {
        self.agents.iter().map(|agent| agent.health).collect()
    }

    // ANCHOR: step
    /// One day: move, then recover and infect from the state after the move.
    pub fn step(&mut self) {
        let (w, h) = (i64::from(self.params.width), i64::from(self.params.height));
        for agent in &mut self.agents {
            // A random cell of the 3 x 3 neighborhood; the grid wraps around.
            let dx = self.rng.random_range(-1..=1i64);
            let dy = self.rng.random_range(-1..=1i64);
            agent.x = (i64::from(agent.x) + dx).rem_euclid(w) as u32;
            agent.y = (i64::from(agent.y) + dy).rem_euclid(h) as u32;
        }
        // The infectious agents per cell at the start of the day.
        let mut infectious = vec![0u32; self.counts.len()];
        for agent in &self.agents {
            if agent.health == Health::Infected {
                infectious[(agent.y * self.params.width + agent.x) as usize] += 1;
            }
        }
        let recover = 1.0 / self.params.infectious_days;
        let escape = 1.0 - self.params.transmission;
        for agent in &mut self.agents {
            let k = infectious[(agent.y * self.params.width + agent.x) as usize];
            agent.health = match agent.health {
                Health::Infected if self.rng.random_bool(recover) => Health::Recovered,
                Health::Susceptible
                    if k > 0 && self.rng.random_bool(1.0 - escape.powi(k as i32)) =>
                {
                    Health::Infected
                }
                health => health,
            };
        }
        self.day += 1;
        self.count();
    }
    // ANCHOR_END: step

    fn count(&mut self) {
        self.counts.fill(CellCounts::default());
        for agent in &self.agents {
            self.counts[(agent.y * self.params.width + agent.x) as usize] +=
                agent.health;
        }
        for (first, c) in self.first_infected.iter_mut().zip(&self.counts) {
            if first.is_none() && c.infected > 0 {
                *first = Some(self.day);
            }
        }
    }
}
