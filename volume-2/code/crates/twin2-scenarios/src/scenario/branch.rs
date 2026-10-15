//! Branching: many runs from one saved state (Volume 2, Chapter 3).

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_core::sim::sample_exponential;

// ANCHOR: branch
/// Turns a loaded state into the start of a new branch. Every station gets
/// new streams, keyed on the branch seed and its name (Chapter 2), and draws
/// again the futures that the saved run had already drawn: the operating
/// time to its next failure and, if it is down, the rest of its repair.
/// Both are exponential, so a fresh draw of the time left is exactly as
/// likely as the old one; the rest of a cycle in progress is not memoryless,
/// and stays.
pub fn branch(world: &mut World, branch_seed: u64) {
    let mut stations = world.query::<(
        &Name,
        &StationParams,
        &StationStatus,
        &mut Reliability,
        &mut CycleTimeRng,
        &mut QualityRng,
        &mut FailureRng,
        &mut RepairRng,
    )>();
    for (name, params, status, mut reliability, mut c, mut q, mut f, mut r) in
        stations.iter_mut(world)
    {
        let streams = StationStreams::new(branch_seed, name);
        (*c, *q, *f, *r) = (
            streams.cycle_time,
            streams.quality,
            streams.failure,
            streams.repair,
        );
        reliability.until_failure_s = sample_exponential(&mut f.0, params.mtbf_s);
        if *status == StationStatus::Down {
            reliability.repair_left_s = sample_exponential(&mut r.0, params.mttr_s);
        }
    }
}
// ANCHOR_END: branch
