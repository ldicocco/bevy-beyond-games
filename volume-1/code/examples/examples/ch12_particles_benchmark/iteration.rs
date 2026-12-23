//! Iteration strategies for the same physics step.

use bevy::{ecs::batching::BatchingStrategy, prelude::*, tasks::ComputeTaskPool};

use crate::{
    PARTICLES, Position, Velocity, median_ms, median_system_ms, particle, row, step,
    time,
};

// ANCHOR: serial
fn serial(mut particles: Query<(&mut Position, &mut Velocity)>) {
    for (mut position, mut velocity) in &mut particles {
        step(&mut position.0, &mut velocity.0);
    }
}
// ANCHOR_END: serial

// ANCHOR: par_iter
fn parallel(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .par_iter_mut()
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
}

fn parallel_small_batches(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .par_iter_mut()
        // Many small batches: better load balancing, more scheduling overhead.
        .batching_strategy(BatchingStrategy::fixed(1024))
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
}
// ANCHOR_END: par_iter

// ANCHOR: contiguous
fn contiguous(mut particles: Query<(&mut Position, &mut Velocity)>) {
    // One item per table (or part of a table): whole columns as slices.
    // `expect`: the query is dense, because both components use table storage.
    for (mut positions, mut velocities) in
        particles.contiguous_iter_mut().expect("dense query")
    {
        // `iter_mut()` goes through `DerefMut`, which marks the whole chunk
        // as changed once, instead of once per entity.
        for (p, v) in positions.iter_mut().zip(velocities.iter_mut()) {
            step(&mut p.0, &mut v.0);
        }
    }
}

fn contiguous_no_ticks(mut particles: Query<(&mut Position, &mut Velocity)>) {
    for (mut positions, mut velocities) in
        particles.contiguous_iter_mut().expect("dense query")
    {
        // Plain `&mut [T]` slices: no change ticks are written at all.
        let positions = positions.bypass_change_detection();
        let velocities = velocities.bypass_change_detection();
        for (p, v) in positions.iter_mut().zip(velocities) {
            step(&mut p.0, &mut v.0);
        }
    }
}

fn contiguous_parallel(mut particles: Query<(&mut Position, &mut Velocity)>) {
    particles
        .contiguous_par_iter_mut()
        .expect("dense query")
        .for_each(|(mut positions, mut velocities)| {
            for (p, v) in positions.iter_mut().zip(velocities.iter_mut()) {
                step(&mut p.0, &mut v.0);
            }
        });
}
// ANCHOR_END: contiguous

// ANCHOR: scope
/// The same data in two plain vectors: our "no ECS at all" baseline.
struct PlainVectors {
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
}

fn scope_on_vectors(data: &mut PlainVectors) {
    let pool = ComputeTaskPool::get();
    let chunk = data.positions.len().div_ceil(pool.thread_num());
    // `scope` lets tasks borrow local data: it only returns once every task
    // spawned inside has finished, so the borrows cannot outlive `data`.
    pool.scope(|scope| {
        let chunks = data
            .positions
            .chunks_mut(chunk)
            .zip(data.velocities.chunks_mut(chunk));
        for (positions, velocities) in chunks {
            scope.spawn(async move {
                for (p, v) in positions.iter_mut().zip(velocities) {
                    step(p, v);
                }
            });
        }
    });
}
// ANCHOR_END: scope

pub fn run() {
    println!();
    println!("3. Iterating: velocity and position update");

    let mut data = PlainVectors {
        positions: (0..PARTICLES).map(|i| particle(i).0.0).collect(),
        velocities: (0..PARTICLES).map(|i| particle(i).1.0).collect(),
    };
    let serial_vectors = median_ms(|| {
        time(|| {
            for (p, v) in data.positions.iter_mut().zip(&mut data.velocities) {
                step(p, v);
            }
        })
    });
    row("plain Vecs, for loop (baseline)", serial_vectors);

    let mut world = World::new();
    world.spawn_batch((0..PARTICLES).map(particle));
    row("Query::iter_mut", median_system_ms(&mut world, serial));
    row(
        "Query::contiguous_iter_mut",
        median_system_ms(&mut world, contiguous),
    );
    row(
        "contiguous_iter_mut + bypass_change_detection",
        median_system_ms(&mut world, contiguous_no_ticks),
    );
    row(
        "Query::par_iter_mut (default batching)",
        median_system_ms(&mut world, parallel),
    );
    row(
        "par_iter_mut, BatchingStrategy::fixed(1024)",
        median_system_ms(&mut world, parallel_small_batches),
    );
    row(
        "Query::contiguous_par_iter_mut",
        median_system_ms(&mut world, contiguous_parallel),
    );
    row(
        "plain Vecs, ComputeTaskPool::scope",
        median_ms(|| time(|| scope_on_vectors(&mut data))),
    );
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::tasks::TaskPool;

    use super::*;

    const N: usize = 1000;

    /// The positions after `system` ran once over `N` fresh particles.
    fn positions_after<M>(system: impl IntoSystem<(), (), M>) -> Vec<Vec3> {
        let mut world = World::new();
        world.spawn_batch((0..N).map(particle));
        world.run_system_once(system).unwrap();
        // One table, so the query visits the particles in spawn order.
        world
            .query::<&Position>()
            .iter(&world)
            .map(|p| p.0)
            .collect()
    }

    #[test]
    fn every_strategy_takes_exactly_one_step_per_particle() {
        ComputeTaskPool::get_or_init(TaskPool::default);
        let expected: Vec<Vec3> = (0..N)
            .map(|i| {
                let (mut position, mut velocity) = particle(i);
                step(&mut position.0, &mut velocity.0);
                position.0
            })
            .collect();
        let strategies = [
            ("iter_mut", positions_after(serial)),
            ("par_iter_mut", positions_after(parallel)),
            (
                "par_iter_mut, small batches",
                positions_after(parallel_small_batches),
            ),
            ("contiguous_iter_mut", positions_after(contiguous)),
            ("contiguous, no ticks", positions_after(contiguous_no_ticks)),
            (
                "contiguous_par_iter_mut",
                positions_after(contiguous_parallel),
            ),
        ];
        for (label, positions) in strategies {
            assert_eq!(positions, expected, "{label}");
        }

        let mut data = PlainVectors {
            positions: (0..N).map(|i| particle(i).0.0).collect(),
            velocities: (0..N).map(|i| particle(i).1.0).collect(),
        };
        scope_on_vectors(&mut data);
        assert_eq!(data.positions, expected, "ComputeTaskPool::scope");
    }
}
