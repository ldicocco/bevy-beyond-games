//! Cache effects: the same update on an array of structs and on ECS tables.

use bevy::prelude::*;

use crate::{
    DT, PARTICLES, Position, Velocity, median_ms, median_system_ms, particle, time,
};

// ANCHOR: layout_types
/// Extra per-particle data that the update below never reads: think of a
/// label, a material, a history buffer, ... (128 bytes).
#[derive(Component, Clone, Copy)]
pub struct Payload {
    _data: [f32; 32],
}

/// The object-oriented layout: one struct per particle, all fields together.
#[derive(Clone, Copy)]
struct FatParticle {
    position: Vec3,
    velocity: Vec3,
    _payload: [f32; 32],
}

#[derive(Clone, Copy)]
struct LeanParticle {
    position: Vec3,
    velocity: Vec3,
}
// ANCHOR_END: layout_types

// ANCHOR: move_only
/// Only reads `Velocity` and writes `Position`: the `Payload` column of the
/// same table is never touched, so it never enters the cache.
fn move_particles(mut particles: Query<(&mut Position, &Velocity)>) {
    for (mut position, velocity) in &mut particles {
        position.0 += velocity.0 * DT;
    }
}
// ANCHOR_END: move_only

pub fn run() {
    println!();
    println!("1. Memory layout: position += velocity * dt (no other field is read)");

    let mut lean: Vec<LeanParticle> = (0..PARTICLES)
        .map(|i| {
            let (p, v) = particle(i);
            LeanParticle {
                position: p.0,
                velocity: v.0,
            }
        })
        .collect();
    let mut fat: Vec<FatParticle> = lean
        .iter()
        .map(|p| FatParticle {
            position: p.position,
            velocity: p.velocity,
            _payload: [0.0; 32],
        })
        .collect();
    let lean_aos = median_ms(|| {
        time(|| lean.iter_mut().for_each(|p| p.position += p.velocity * DT))
    });
    let fat_aos = median_ms(|| {
        time(|| fat.iter_mut().for_each(|p| p.position += p.velocity * DT))
    });

    let mut lean_world = World::new();
    lean_world.spawn_batch((0..PARTICLES).map(particle));
    let lean_ecs = median_system_ms(&mut lean_world, move_particles);

    let mut fat_world = World::new();
    fat_world.spawn_batch(
        (0..PARTICLES).map(|i| (particle(i), Payload { _data: [0.0; 32] })),
    );
    let fat_ecs = median_system_ms(&mut fat_world, move_particles);

    println!("{:<48} {:>11} {:>18}", "", "no payload", "128-byte payload");
    let aos = "Vec<struct> (array of structs)";
    println!("  {aos:<46} {lean_aos:>8.3} ms {fat_aos:>15.3} ms");
    let ecs = "ECS table (struct of arrays)";
    println!("  {ecs:<46} {lean_ecs:>8.3} ms {fat_ecs:>15.3} ms");
}
