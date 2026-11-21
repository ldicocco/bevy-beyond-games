//! Line configuration and the startup system that turns it into entities.

use std::collections::VecDeque;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use crate::model::*;
use crate::sim::{PartSerials, sample_exponential};

/// Everything needed to build (and rebuild) a line. A resource, so other
/// plugins and remote tools can read the configuration the twin runs with.
#[derive(Resource, Reflect, Debug, Clone)]
#[reflect(Resource)]
pub struct LineConfig {
    /// Display name, also the `Name` of the line entity.
    pub name: String,
    /// Master seed; every station derives its own stream from it.
    pub seed: u64,
    /// Length of one simulation step, in simulated seconds.
    pub step_s: f64,
    /// The stations in process order; a conveyor joins each pair of neighbors.
    pub stations: Vec<StationConfig>,
    /// Parts each conveyor holds at most.
    pub conveyor_capacity: usize,
    /// Simulated seconds a part takes to ride a conveyor from end to end.
    pub conveyor_transit_s: f32,
    /// Parts already waiting on each conveyor at time zero. A twin starts
    /// from the current state of the real plant, which is never empty.
    pub initial_parts_per_conveyor: usize,
}

/// The name and parameters of one station of a `LineConfig`.
#[derive(Reflect, Debug, Clone)]
pub struct StationConfig {
    pub name: String,
    pub params: StationParams,
}

impl StationConfig {
    /// Convenience constructor: times in seconds / minutes / hours as noted.
    pub fn new(
        name: &str,
        mean_cycle_s: f32,
        cycle_cv: f32,
        mtbf_h: f32,
        mttr_min: f32,
        scrap_rate: f32,
    ) -> Self {
        Self {
            name: name.to_string(),
            params: StationParams {
                mean_cycle_s,
                cycle_cv,
                // The design cycle time is 10% faster than the observed mean.
                ideal_cycle_s: 0.9 * mean_cycle_s,
                mtbf_s: mtbf_h * 3600.0,
                mttr_s: mttr_min * 60.0,
                scrap_rate,
            },
        }
    }
}

// ANCHOR: demo_line
impl Default for LineConfig {
    /// A five-step machining line for pump housings. Milling is the
    /// designed bottleneck; inspection scraps the most parts.
    fn default() -> Self {
        Self {
            name: "Line 1 - pump housings".to_string(),
            seed: 42,
            step_s: 0.5,
            stations: vec![
                //                  name   cycle s  cv  MTBF h  MTTR min  scrap
                StationConfig::new("Saw", 40.0, 0.15, 2.0, 6.0, 0.005),
                StationConfig::new("Mill", 55.0, 0.20, 1.5, 10.0, 0.010),
                StationConfig::new("Drill", 45.0, 0.20, 3.0, 5.0, 0.005),
                StationConfig::new("Wash", 35.0, 0.10, 4.0, 8.0, 0.0),
                StationConfig::new("Inspect", 30.0, 0.25, 6.0, 4.0, 0.020),
            ],
            conveyor_capacity: 4,
            conveyor_transit_s: 20.0,
            initial_parts_per_conveyor: 2,
        }
    }
}
// ANCHOR_END: demo_line

/// Derives an independent, reproducible seed for station `index`.
pub fn station_seed(master: u64, index: usize) -> u64 {
    master ^ (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

// ANCHOR: spawn_line
/// Startup system: builds the line entity, its stations and the conveyors
/// between them, then places the initial work in progress.
pub fn spawn_line(
    mut commands: Commands,
    config: Res<LineConfig>,
    mut serials: ResMut<PartSerials>,
) {
    let line = commands
        .spawn((Name::new(config.name.clone()), ProductionLine))
        .id();

    let mut upstream: Option<Entity> = None;
    for (index, station) in config.stations.iter().enumerate() {
        let mut rng = ChaCha8Rng::seed_from_u64(station_seed(config.seed, index));
        let first_failure = sample_exponential(&mut rng, station.params.mtbf_s);
        let entity = commands
            .spawn((
                Name::new(station.name.clone()),
                Station { index },
                station.params.clone(),
                Reliability {
                    until_failure_s: first_failure,
                    repair_left_s: 0.0,
                },
                StationRng(rng),
                StationOf(line),
            ))
            .id();

        if let Some(from) = upstream {
            // Initial WIP: parts that have already reached the end of the
            // conveyor (entered one transit time "before" time zero).
            let load: VecDeque<Carried> = (0..config.initial_parts_per_conveyor)
                .map(|_| Carried {
                    part: commands.spawn(serials.new_part(0.0)).id(),
                    entered_at: -f64::from(config.conveyor_transit_s),
                })
                .collect();
            commands.spawn((
                Name::new(format!("Conveyor {} -> {}", index - 1, index)),
                Conveyor {
                    capacity: config.conveyor_capacity,
                    transit_s: config.conveyor_transit_s,
                    load,
                },
                FromStation(from),
                ToStation(entity),
            ));
        }
        upstream = Some(entity);
    }
}
// ANCHOR_END: spawn_line
