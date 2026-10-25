// harness: headless timeout=300
//! Neighbor search, again: Volume 1, Chapter 12's benchmark, with Avian's
//! spatial queries next to the sorted grid. For every point, count the
//! other points within a fixed radius; the points are those of Volume 1
//! (same generator, same seed), so the counts must match its table.
//!
//! Demonstrates: `SpatialQuery::shape_intersections_callback` and
//! `aabb_intersections_with_aabb_callback` as neighbor search, with an
//! exact distance check; queries from `par_iter_mut`; what keeping Avian's
//! index costs when the points move; validating against a known answer.
//!
//! Timings depend on your machine and on the build profile. Compare
//! `cargo run -p ch10-spatial-queries --example ch10_neighbors` with
//! `cargo run --release -p ch10-spatial-queries --example ch10_neighbors`.

use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, TaskPool};
use bevy::time::TimeUpdateStrategy;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

/// Two points are neighbors if they are at most this far apart.
const RADIUS: f32 = 1.0;
/// The domain is sized so that a point has this many neighbors on average.
const MEAN_NEIGHBORS: f32 = 10.0;
const SIZES: [usize; 3] = [1_000, 10_000, 100_000];
/// The all-pairs search is skipped above this size.
const ALL_PAIRS_LIMIT: usize = 10_000;
const SAMPLES: usize = 5;

/// A point of the benchmark, in the plane `y = 0`.
#[derive(Component, Clone, Copy)]
struct Point(Vec2);

/// The result of the search, written by every method.
#[derive(Component, Default)]
struct Neighbors(u32);

/// The side of the square domain.
#[derive(Resource)]
struct Side(f32);

// ANCHOR: points
/// An app with `n` points of Volume 1's benchmark, each also a collider:
/// a sphere a micrometer across, in the default layer, that interacts with
/// nothing. A dynamic body, so that it moves when given a velocity.
fn app_with_points(n: usize) -> App {
    let density = MEAN_NEIGHBORS / (std::f32::consts::PI * RADIUS * RADIUS);
    let side = (n as f32 / density).sqrt();
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::scene::ScenePlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(Gravity::ZERO)
    .insert_resource(Side(side))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    let points: Vec<_> = (0..n)
        .map(|_| Vec2::new(rng.random_range(0.0..side), rng.random_range(0.0..side)))
        .collect();
    app.world_mut().spawn_batch(points.into_iter().map(|p| {
        (
            Point(p),
            Neighbors::default(),
            RigidBody::Dynamic,
            Collider::sphere(0.5e-6),
            CollisionLayers::new(LayerMask::DEFAULT, LayerMask::NONE),
            Mass(1.0),
            Transform::from_xyz(p.x, 0.0, p.y),
        )
    }));
    app.finish();
    app.cleanup();
    // A few steps, so that Avian builds and optimizes its trees.
    for _ in 0..4 {
        app.update();
    }
    app
}
// ANCHOR_END: points

// ANCHOR: avian_search
/// Every point's neighbors from Avian's trees: the colliders that meet a
/// sphere of the search radius around the point, checked for the exact
/// distance between the points.
fn search_shapes(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    let sphere = Collider::sphere(RADIUS);
    let filter = SpatialQueryFilter::default();
    for (entity, point, mut neighbors) in &mut points {
        let center = Vec3::new(point.0.x, 0.0, point.0.y);
        let mut count = 0;
        spatial.shape_intersections_callback(
            &sphere,
            center,
            Quat::IDENTITY,
            &filter,
            |other| {
                let p = others.get(other).expect("every collider is a point");
                if other != entity && point.0.distance_squared(p.0) <= RADIUS * RADIUS {
                    count += 1;
                }
                true
            },
        );
        neighbors.0 = count;
    }
}

/// The same with the trees as a broad phase only: every collider whose
/// bounding box meets the search square, checked for the exact distance.
fn search_boxes(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    for (entity, point, mut neighbors) in &mut points {
        neighbors.0 = count_in_box(&spatial, &others, entity, point.0);
    }
}

/// The box search, from all cores: queries only read the trees.
fn search_boxes_parallel(
    spatial: SpatialQuery,
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<&Point>,
) {
    points
        .par_iter_mut()
        .for_each(|(entity, point, mut neighbors)| {
            neighbors.0 = count_in_box(&spatial, &others, entity, point.0);
        });
}

fn count_in_box(
    spatial: &SpatialQuery,
    others: &Query<&Point>,
    entity: Entity,
    p: Vec2,
) -> u32 {
    let center = Vec3::new(p.x, 0.0, p.y);
    let half = Vec3::new(RADIUS, 1.0, RADIUS);
    let square = ColliderAabb::new(center, half);
    let mut count = 0;
    spatial.aabb_intersections_with_aabb_callback(square, |other| {
        let q = others.get(other).expect("every collider is a point");
        if other != entity && p.distance_squared(q.0) <= RADIUS * RADIUS {
            count += 1;
        }
        true
    });
    count
}
// ANCHOR_END: avian_search

// ANCHOR: sorted_grid
/// Volume 1's fastest method: all points sorted by cell into flat vectors,
/// positions copied, rebuilt on every run.
fn search_sorted_grid(side: Res<Side>, mut points: Query<(&Point, &mut Neighbors)>) {
    let grid = SortedGrid::build(side.0, points.iter().map(|(p, _)| p.0));
    for (point, mut neighbors) in &mut points {
        neighbors.0 = grid.count_within(point.0) - 1;
    }
}

fn search_sorted_grid_parallel(
    side: Res<Side>,
    mut points: Query<(&Point, &mut Neighbors)>,
) {
    let grid = SortedGrid::build(side.0, points.iter().map(|(p, _)| p.0));
    points.par_iter_mut().for_each(|(point, mut neighbors)| {
        neighbors.0 = grid.count_within(point.0) - 1;
    });
}
// ANCHOR_END: sorted_grid

/// The obviously correct version, for the smaller sizes.
fn all_pairs_parallel(
    mut points: Query<(Entity, &Point, &mut Neighbors)>,
    others: Query<(Entity, &Point)>,
) {
    points
        .par_iter_mut()
        .for_each(|(entity, point, mut neighbors)| {
            neighbors.0 = others
                .iter()
                .filter(|&(other, p)| {
                    other != entity && point.0.distance_squared(p.0) <= RADIUS * RADIUS
                })
                .count() as u32;
        });
}

/// Volume 1, Chapter 12's sorted grid, condensed.
struct SortedGrid {
    columns: i32,
    cell_start: Vec<usize>,
    positions: Vec<Vec2>,
}

fn cell_of(p: Vec2) -> IVec2 {
    (p / RADIUS).floor().as_ivec2()
}

impl SortedGrid {
    fn build(side: f32, points: impl Iterator<Item = Vec2>) -> Self {
        let columns = (side / RADIUS).ceil() as i32;
        let index = |c: IVec2| (c.y * columns + c.x) as usize;
        let mut sorted: Vec<(usize, Vec2)> =
            points.map(|p| (index(cell_of(p)), p)).collect();
        sorted.sort_unstable_by_key(|&(cell, _)| cell);
        let cells = (columns * columns) as usize;
        let mut cell_start = Vec::with_capacity(cells + 1);
        let mut positions = Vec::with_capacity(sorted.len());
        for &(cell, p) in &sorted {
            while cell_start.len() <= cell {
                cell_start.push(positions.len());
            }
            positions.push(p);
        }
        while cell_start.len() <= cells {
            cell_start.push(positions.len());
        }
        Self {
            columns,
            cell_start,
            positions,
        }
    }

    fn count_within(&self, p: Vec2) -> u32 {
        let cell = cell_of(p);
        let mut count = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = cell + IVec2::new(dx, dy);
                if c.x < 0 || c.y < 0 || c.x >= self.columns || c.y >= self.columns {
                    continue;
                }
                let c = (c.y * self.columns + c.x) as usize;
                count += self.positions[self.cell_start[c]..self.cell_start[c + 1]]
                    .iter()
                    .filter(|q| p.distance_squared(**q) <= RADIUS * RADIUS)
                    .count() as u32;
            }
        }
        count
    }
}

/// Median wall-clock time of `run`, in milliseconds.
fn median_ms(mut run: impl FnMut()) -> f64 {
    run(); // warm-up
    let mut samples: Vec<Duration> = (0..SAMPLES)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .collect();
    samples.sort();
    samples[SAMPLES / 2].as_secs_f64() * 1000.0
}

type Method = fn(&mut World);

fn main() {
    // One compute thread per core, as in Volume 1's benchmark. The apps'
    // `TaskPoolPlugin` keeps a pool that already exists.
    ComputeTaskPool::get_or_init(TaskPool::default);
    let methods: [(&str, Method); 6] = [
        ("all pairs, par_iter_mut", |w| {
            w.run_system_cached(all_pairs_parallel).unwrap()
        }),
        ("sorted grid (Volume 1)", |w| {
            w.run_system_cached(search_sorted_grid).unwrap()
        }),
        ("sorted grid, par_iter", |w| {
            w.run_system_cached(search_sorted_grid_parallel).unwrap()
        }),
        ("Avian: sphere intersections", |w| {
            w.run_system_cached(search_shapes).unwrap()
        }),
        ("Avian: box intersections", |w| {
            w.run_system_cached(search_boxes).unwrap()
        }),
        ("Avian: box intersections, par_iter", |w| {
            w.run_system_cached(search_boxes_parallel).unwrap()
        }),
    ];
    let mut apps: Vec<App> = SIZES.iter().map(|&n| app_with_points(n)).collect();
    println!(
        "Neighbor search within radius {RADIUS}, about {MEAN_NEIGHBORS} neighbors \
         per point, {} threads",
        ComputeTaskPool::get().thread_num()
    );
    println!("Median of {SAMPLES} runs in ms:");
    print!("  {:<38}", "points");
    for n in SIZES {
        print!("{n:>11}");
    }
    println!();
    let mut totals: Vec<Vec<u64>> = vec![Vec::new(); SIZES.len()];
    for (label, method) in methods {
        print!("  {label:<38}");
        for ((app, total), n) in apps.iter_mut().zip(&mut totals).zip(SIZES) {
            if label.starts_with("all pairs") && n > ALL_PAIRS_LIMIT {
                print!("{:>11}", "-");
                continue;
            }
            let world = app.world_mut();
            print!("{:>11.3}", median_ms(|| method(world)));
            let sum = world
                .query::<&Neighbors>()
                .iter(world)
                .map(|n| u64::from(n.0))
                .sum();
            total.push(sum);
        }
        println!();
    }
    // ANCHOR: keeping_the_index
    // What Avian's index costs when the points move: one physics step with
    // every point at 1 m/s in a random direction, nothing else to simulate.
    print!("  {:<38}", "Avian: a step with every point moving");
    for app in &mut apps {
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let world = app.world_mut();
        let mut bodies = world.query::<&mut LinearVelocity>();
        for mut velocity in bodies.iter_mut(world) {
            let angle: f32 = rng.random_range(0.0..std::f32::consts::TAU);
            velocity.0 = Vec3::new(angle.cos(), 0.0, angle.sin());
        }
        print!("{:>11.3}", median_ms(|| app.update()));
    }
    println!();
    // ANCHOR_END: keeping_the_index
    print!("  {:<38}", "neighbor pairs found");
    for total in &totals {
        print!("{:>11}", total[0] / 2);
    }
    println!();
    let consistent = totals.iter().all(|t| t.iter().all(|&x| x == t[0]));
    println!(
        "  all methods agree: {}",
        if consistent { "yes" } else { "NO" }
    );
}
