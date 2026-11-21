//! Metrics: turn the state of the population into numbers, and decide when
//! the experiment is over.

use bevy::prelude::*;
use serde::Serialize;

use crate::model::{HealthState, SimClock, SimParams, SimSet};

// ANCHOR: time_series
/// Size of each compartment at the end of one day (one CSV row).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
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
        let last = self.0.last().expect("at least day 0 is recorded");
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
}
// ANCHOR_END: time_series

// ANCHOR: metrics_plugin
pub struct MetricsPlugin;

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TimeSeries>()
            // Day 0: the initial population exists once Startup's commands
            // have been applied, so count it in PostStartup.
            .add_systems(PostStartup, record_counts)
            .add_systems(
                Update,
                (record_counts, stop_when_finished)
                    .chain()
                    .in_set(SimSet::Metrics),
            );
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

/// Ends the run when nobody is infectious any more (or at `max_days`).
fn stop_when_finished(
    params: Res<SimParams>,
    series: Res<TimeSeries>,
    mut exit: MessageWriter<AppExit>,
) {
    let today = series.0.last().expect("recorded just before");
    if today.infected == 0 || today.day >= params.max_days {
        exit.write(AppExit::Success);
    }
}
// ANCHOR_END: metrics_plugin

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(
        day: u32,
        susceptible: u32,
        infected: u32,
        recovered: u32,
    ) -> DailyCounts {
        DailyCounts {
            day,
            susceptible,
            infected,
            recovered,
        }
    }

    #[test]
    fn summary_reports_the_first_peak_and_the_attack_rate() {
        let series = TimeSeries(vec![
            counts(0, 95, 5, 0),
            counts(1, 80, 15, 5),
            counts(2, 70, 15, 15), // as high as day 1, but later
            counts(3, 60, 0, 40),
        ]);
        let expected = Summary {
            days: 3,
            peak_infected: 15,
            peak_day: 1,
            attack_rate: 0.4,
        };
        assert_eq!(series.summary(), expected);
    }
}
