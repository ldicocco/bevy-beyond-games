// harness: headless timeout=120
//! Neighbor search: for every point, count the other points within a fixed
//! radius. All-pairs search versus a uniform grid ("spatial hash").
//!
//! Demonstrates: an index stored in a resource and rebuilt every frame,
//! algorithmic complexity versus parallelism, random access with
//! `Query::get` versus copying data into a cache-friendly layout,
//! `par_iter_mut` reading a shared index, validating optimizations.
//!
//! Timings depend on your machine and on the build profile. Compare
//! `cargo run --example ch12_spatial_hash` with
//! `cargo run --release --example ch12_spatial_hash`.

use std::time::{Duration, Instant};

use bevy::{
    ecs::system::ScheduleSystem,
    platform::collections::HashMap,
    prelude::*,
    tasks::{ComputeTaskPool, TaskPool},
};
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

/// Two points are neighbors if they are at most this far apart.
const RADIUS: f32 = 1.0;
/// The domain is sized so that a point has this many neighbors on average.
const MEAN_NEIGHBORS: f32 = 10.0;
const SIZES: [usize; 3] = [1_000, 10_000, 100_000];
/// The all-pairs search is skipped above this size (it would take minutes).
const ALL_PAIRS_LIMIT: usize = 10_000;
const SAMPLES: usize = 5;

#[derive(Component, Clone, Copy)]
struct Position(Vec2);

/// The result of the search, written by every method.
#[derive(Component, Default)]
struct Neighbors(u32);

// ANCHOR: all_pairs
/// O(N^2): compare every point with every other point.
fn all_pairs(
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    others: Query<(Entity, &Position)>,
) {
    for (entity, position, mut neighbors) in &mut points {
        neighbors.0 = others
            .iter()
            .filter(|&(other, p)| {
                other != entity && position.0.distance_squared(p.0) <= RADIUS * RADIUS
            })
            .count() as u32;
    }
}

/// The same O(N^2) work, spread over all cores.
fn all_pairs_parallel(
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    others: Query<(Entity, &Position)>,
) {
    points
        .par_iter_mut()
        .for_each(|(entity, position, mut neighbors)| {
            neighbors.0 = others
                .iter()
                .filter(|&(other, p)| {
                    other != entity
                        && position.0.distance_squared(p.0) <= RADIUS * RADIUS
                })
                .count() as u32;
        });
}
// ANCHOR_END: all_pairs

// ANCHOR: hash_grid
/// The first grid everybody writes: cell coordinates -> entities in the cell.
#[derive(Resource, Default)]
struct HashGrid(HashMap<IVec2, Vec<Entity>>);

fn cell_of(p: Vec2) -> IVec2 {
    (p / RADIUS).floor().as_ivec2()
}

fn build_hash_grid(mut grid: ResMut<HashGrid>, points: Query<(Entity, &Position)>) {
    grid.0.clear();
    for (entity, position) in &points {
        grid.0.entry(cell_of(position.0)).or_default().push(entity);
    }
}

fn search_hash_grid(
    grid: Res<HashGrid>,
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    positions: Query<&Position>,
) {
    for (entity, position, mut neighbors) in &mut points {
        let cell = cell_of(position.0);
        let mut count = 0;
        // With cells as large as the radius, all neighbors are in the 3 x 3
        // block of cells around the point's own cell.
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(candidates) = grid.0.get(&(cell + IVec2::new(dx, dy))) else {
                    continue;
                };
                for &other in candidates {
                    // Random access: jump to wherever `other` lives in its table.
                    let p = positions.get(other).expect("every point has a position");
                    if other != entity
                        && position.0.distance_squared(p.0) <= RADIUS * RADIUS
                    {
                        count += 1;
                    }
                }
            }
        }
        neighbors.0 = count;
    }
}
// ANCHOR_END: hash_grid

// ANCHOR: sorted_grid
/// A flat grid: all points sorted by cell, plus the index of the first point
/// of every cell. The positions are *copied* into the grid, next to each
/// other, so a search reads contiguous memory instead of chasing entities.
#[derive(Resource)]
struct SortedGrid {
    columns: i32,
    rows: i32,
    /// `cell_start[c]..cell_start[c + 1]` are the points of cell `c`.
    cell_start: Vec<usize>,
    entities: Vec<Entity>,
    positions: Vec<Vec2>,
    /// Scratch buffer reused every frame: (cell index, entity, position).
    scratch: Vec<(usize, Entity, Vec2)>,
}

impl SortedGrid {
    fn new(side: f32) -> Self {
        let cells_per_side = (side / RADIUS).ceil() as i32;
        Self {
            columns: cells_per_side,
            rows: cells_per_side,
            cell_start: Vec::new(),
            entities: Vec::new(),
            positions: Vec::new(),
            scratch: Vec::new(),
        }
    }

    fn cell_index(&self, cell: IVec2) -> Option<usize> {
        let inside =
            cell.x >= 0 && cell.y >= 0 && cell.x < self.columns && cell.y < self.rows;
        inside.then(|| (cell.y * self.columns + cell.x) as usize)
    }

    /// Number of points within `RADIUS` of `p`, including `p` itself if it
    /// is one of the indexed points.
    fn count_within(&self, p: Vec2) -> u32 {
        let cell = cell_of(p);
        let mut count = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(c) = self.cell_index(cell + IVec2::new(dx, dy)) {
                    let candidates =
                        &self.positions[self.cell_start[c]..self.cell_start[c + 1]];
                    count += candidates
                        .iter()
                        .filter(|q| p.distance_squared(**q) <= RADIUS * RADIUS)
                        .count() as u32;
                }
            }
        }
        count
    }
}

fn build_sorted_grid(mut grid: ResMut<SortedGrid>, points: Query<(Entity, &Position)>) {
    let grid = &mut *grid; // borrow the fields separately below
    let mut scratch = std::mem::take(&mut grid.scratch);
    scratch.clear();
    for (entity, position) in &points {
        let cell = grid
            .cell_index(cell_of(position.0))
            .expect("points are inside the domain");
        scratch.push((cell, entity, position.0));
    }
    scratch.sort_unstable_by_key(|&(cell, _, _)| cell);

    grid.entities.clear();
    grid.positions.clear();
    grid.cell_start.clear();
    for &(cell, entity, position) in &scratch {
        // Every cell up to and including this one starts at or before here.
        while grid.cell_start.len() <= cell {
            grid.cell_start.push(grid.entities.len());
        }
        grid.entities.push(entity);
        grid.positions.push(position);
    }
    let cells = (grid.columns * grid.rows) as usize;
    while grid.cell_start.len() <= cells {
        grid.cell_start.push(grid.entities.len());
    }
    grid.scratch = scratch;
}

fn search_sorted_grid(
    grid: Res<SortedGrid>,
    mut points: Query<(&Position, &mut Neighbors)>,
) {
    for (position, mut neighbors) in &mut points {
        // The point finds itself at distance 0: subtract it.
        neighbors.0 = grid.count_within(position.0) - 1;
    }
}

fn search_sorted_grid_parallel(
    grid: Res<SortedGrid>,
    mut points: Query<(&Position, &mut Neighbors)>,
) {
    // The grid is only read, so every thread can share it.
    points.par_iter_mut().for_each(|(position, mut neighbors)| {
        neighbors.0 = grid.count_within(position.0) - 1;
    });
}
// ANCHOR_END: sorted_grid

/// The sorted grid, but reading positions with random `Query::get` calls
/// (to separate the cost of random access from the cost of hashing).
fn search_sorted_entities(
    grid: Res<SortedGrid>,
    mut points: Query<(Entity, &Position, &mut Neighbors)>,
    positions: Query<&Position>,
) {
    for (entity, position, mut neighbors) in &mut points {
        let cell = cell_of(position.0);
        let mut count = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(c) = grid.cell_index(cell + IVec2::new(dx, dy)) {
                    for &other in
                        &grid.entities[grid.cell_start[c]..grid.cell_start[c + 1]]
                    {
                        let p =
                            positions.get(other).expect("every point has a position");
                        if other != entity
                            && position.0.distance_squared(p.0) <= RADIUS * RADIUS
                        {
                            count += 1;
                        }
                    }
                }
            }
        }
        neighbors.0 = count;
    }
}

/// A world with `n` random points in a square sized for `MEAN_NEIGHBORS`.
fn world_with_points(n: usize) -> World {
    let density = MEAN_NEIGHBORS / (std::f32::consts::PI * RADIUS * RADIUS);
    let side = (n as f32 / density).sqrt();
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let mut world = World::new();
    world.spawn_batch((0..n).map(|_| {
        let p = Vec2::new(rng.random_range(0.0..side), rng.random_range(0.0..side));
        (Position(p), Neighbors::default())
    }));
    world.insert_resource(HashGrid::default());
    world.insert_resource(SortedGrid::new(side));
    world
}

/// Median wall-clock time of one run of `schedule`, in milliseconds.
fn median_ms(world: &mut World, schedule: &mut Schedule) -> f64 {
    schedule.run(world); // warm-up
    let mut samples: Vec<Duration> = (0..SAMPLES)
        .map(|_| {
            let start = Instant::now();
            schedule.run(world);
            start.elapsed()
        })
        .collect();
    samples.sort();
    samples[SAMPLES / 2].as_secs_f64() * 1000.0
}

fn main() {
    // A raw `World` + `Schedule` has no `TaskPoolPlugin`: create the global
    // compute pool ourselves (one thread per core).
    ComputeTaskPool::get_or_init(TaskPool::default);
    println!(
        "Neighbor search within radius {RADIUS}, about {MEAN_NEIGHBORS} neighbors \
         per point, {} threads",
        ComputeTaskPool::get().thread_num()
    );
    println!("Median of {SAMPLES} runs in ms, index rebuild included:");
    print!("  {:<38}", "points");
    for n in SIZES {
        print!("{n:>12}");
    }
    println!();

    let mut worlds: Vec<World> = SIZES.iter().map(|&n| world_with_points(n)).collect();
    // Total neighbor count per size, per method: they must all agree.
    let mut totals: Vec<Vec<u64>> = vec![Vec::new(); SIZES.len()];
    for (label, make_schedule) in methods() {
        print!("  {label:<38}");
        for ((world, total), points) in worlds.iter_mut().zip(&mut totals).zip(SIZES) {
            if label.starts_with("all pairs") && points > ALL_PAIRS_LIMIT {
                print!("{:>12}", "-");
                continue;
            }
            print!("{:>12.3}", median_ms(world, &mut make_schedule()));
            let sum = world
                .query::<&Neighbors>()
                .iter(world)
                .map(|n| u64::from(n.0))
                .sum();
            total.push(sum);
        }
        println!();
    }
    print!("  {:<38}", "neighbor pairs found");
    for total in &totals {
        print!("{:>12}", total[0] / 2);
    }
    println!();
    let consistent = totals.iter().all(|t| t.iter().all(|&x| x == t[0]));
    println!(
        "  all methods agree: {}",
        if consistent { "yes" } else { "NO" }
    );
}

/// Builds a fresh schedule that runs one search method.
type MakeSchedule = fn() -> Schedule;

/// Every search method, with its label in the table. A schedule's systems are
/// bound to the World they first ran on, so we keep *constructors* and build a
/// fresh schedule for every world.
fn methods() -> [(&'static str, MakeSchedule); 6] {
    [
        ("all pairs, iter_mut", || schedule(all_pairs)),
        ("all pairs, par_iter_mut", || schedule(all_pairs_parallel)),
        ("HashMap grid + Query::get", || {
            schedule((build_hash_grid, search_hash_grid).chain())
        }),
        ("sorted grid + Query::get", || {
            schedule((build_sorted_grid, search_sorted_entities).chain())
        }),
        ("sorted grid, positions copied", || {
            schedule((build_sorted_grid, search_sorted_grid).chain())
        }),
        ("sorted grid, positions copied, par_iter", || {
            schedule((build_sorted_grid, search_sorted_grid_parallel).chain())
        }),
    ]
}

fn schedule<M>(systems: impl IntoScheduleConfigs<ScheduleSystem, M>) -> Schedule {
    let mut schedule = Schedule::default();
    schedule.add_systems(systems);
    schedule
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neighbor_counts(world: &mut World) -> Vec<u32> {
        world
            .query::<&Neighbors>()
            .iter(world)
            .map(|n| n.0)
            .collect()
    }

    #[test]
    fn every_method_finds_the_same_neighbors() {
        ComputeTaskPool::get_or_init(TaskPool::default);
        let mut world = world_with_points(500);
        let mut reference = None;
        for (label, make_schedule) in methods() {
            // Overwrite the previous result, so a method that writes nothing fails.
            for mut neighbors in world.query::<&mut Neighbors>().iter_mut(&mut world) {
                neighbors.0 = u32::MAX;
            }
            make_schedule().run(&mut world);
            let counts = neighbor_counts(&mut world);
            let reference = reference.get_or_insert_with(|| counts.clone());
            assert_eq!(&counts, reference, "{label}");
        }
        let total: u32 = reference.unwrap().iter().sum();
        assert!(total > 500, "only {total} neighbors found");
    }

    #[test]
    fn cells_outside_the_domain_have_no_index() {
        let grid = SortedGrid::new(2.5); // 3 x 3 cells of size RADIUS
        assert_eq!(grid.cell_index(IVec2::new(0, 0)), Some(0));
        assert_eq!(grid.cell_index(IVec2::new(2, 1)), Some(5));
        assert_eq!(grid.cell_index(IVec2::new(-1, 0)), None);
        assert_eq!(grid.cell_index(IVec2::new(0, 3)), None);
    }
}
