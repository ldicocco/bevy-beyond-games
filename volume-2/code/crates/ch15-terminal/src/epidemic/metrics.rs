//! Metrics: turn the state of the population into numbers.
//!
//! Copied from Volume 1, Chapter 11, with two changes: the systems run in
//! `SimDay`, and ending the run is left to the program (`is_over`), because
//! a dashboard stays open after the last simulated day.

use bevy::prelude::*;

use super::SimDay;
use super::model::{HealthState, SimClock, SimSet};

/// Size of each compartment at the end of one day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DailyCounts {
    pub day: u32,
    pub susceptible: u32,
    pub infected: u32,
    pub recovered: u32,
}

/// The epidemic curve: one entry per simulated day, starting with day 0.
#[derive(Resource, Default)]
pub struct TimeSeries(pub Vec<DailyCounts>);

/// The handful of numbers an epidemiologist asks for first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub days: u32,
    pub peak_infected: u32,
    pub peak_day: u32,
    /// Fraction of the population that was ever infected.
    pub attack_rate: f64,
}

impl TimeSeries {
    pub fn summary(&self) -> Summary {
        let last = self.today();
        let peak = self
            .0
            .iter()
            .max_by_key(|c| (c.infected, std::cmp::Reverse(c.day)))
            .expect("at least day 0 is recorded");
        let population = last.susceptible + last.infected + last.recovered;
        Summary {
            days: last.day,
            peak_infected: peak.infected,
            peak_day: peak.day,
            attack_rate: f64::from(population - last.susceptible)
                / f64::from(population),
        }
    }

    /// The most recent day (day 0 once `PostStartup` has run).
    pub fn today(&self) -> &DailyCounts {
        self.0.last().expect("at least day 0 is recorded")
    }

    /// The run is over when nobody is infectious any more, or at the safety
    /// limit of `max_days` (Volume 1's `stop_when_finished` condition).
    pub fn is_over(&self, max_days: u32) -> bool {
        self.0
            .last()
            .is_some_and(|today| today.infected == 0 || today.day >= max_days)
    }
}

pub struct MetricsPlugin;

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TimeSeries>()
            // Day 0: the initial population exists once Startup's commands
            // have been applied, so count it in PostStartup.
            .add_systems(PostStartup, record_counts)
            .add_systems(SimDay, record_counts.in_set(SimSet::Metrics));
    }
}

fn record_counts(
    clock: Res<SimClock>,
    agents: Query<&HealthState>,
    mut series: ResMut<TimeSeries>,
) {
    let mut counts = DailyCounts {
        day: clock.day,
        susceptible: 0,
        infected: 0,
        recovered: 0,
    };
    for state in &agents {
        match state {
            HealthState::Susceptible => counts.susceptible += 1,
            HealthState::Infected => counts.infected += 1,
            HealthState::Recovered => counts.recovered += 1,
        }
    }
    series.0.push(counts);
}
