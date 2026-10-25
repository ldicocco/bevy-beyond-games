//! Branching: many runs from one saved state (Volume 2, Chapter 3).

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_core::random::purpose;
use twin2_core::sim::{sample_exponential, sample_remaining_life};

// ANCHOR: branch
/// Turns a loaded state into the start of a new branch. Every stream gets a
/// new seed, keyed on the branch seed and its owner's name (Chapter 2), and
/// each station draws again the futures that the saved run had already
/// drawn: the operating time to its next failure, given how long it has run
/// since it was last as good as new (without wear, a fresh exponential draw
/// is exactly as likely as the old one; with Chapter 4's wear, an old
/// station's remaining life is shorter), and, if it is down, the rest of
/// its repair. The rest of a cycle in progress, and of a service, stay.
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
        let age_s = reliability.operating_s;
        reliability.until_failure_s = sample_remaining_life(&mut f.0, params, age_s);
        if *status == StationStatus::Down {
            reliability.repair_left_s = sample_exponential(&mut r.0, params.mttr_s);
        }
    }
    // The due dates of new parts (Chapter 4) are a source of their own.
    let mut orders = world.query::<(&Name, &mut OrdersRng)>();
    for (name, mut rng) in orders.iter_mut(world) {
        rng.0 = stream_rng(branch_seed, name, purpose::ORDERS);
    }
}
// ANCHOR_END: branch
