// harness: headless timeout=300
//! What picking costs on CAD meshes, and where its hits land.
//!
//! 1. Pointer rays against one housing at four levels of detail: its
//!    triangles (`MeshRayCast`, as the mesh backend casts them) or its
//!    colliders (`SpatialQuery`, as Avian's backend casts them).
//! 2. The same rays in halls of 1 to 1,000 housings.
//! 3. Where the hits land: the same rays against the housing and the
//!    fixture, through their triangles and through three kinds of collider.
//! 4. Colliders without the solver: picking with physics paused.
//!
//! Run with: `cargo run -p ch10-selection --example ch10_pick_cost`

use std::time::Instant;

use avian3d::prelude::*;
use bevy::camera::primitives::MeshAabb;
use bevy::ecs::system::RunSystemOnce;
use bevy::picking::mesh_picking::ray_cast::{
    MeshRayCast, MeshRayCastSettings, RayCastVisibility,
};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch07_engineering_geometry::ColliderShape;
use ch10_selection::models::{
    FIXTURE_OFFSET, HOUSING_OFFSET, Part, fixture_parts, housing,
};

fn main() {
    by_detail();
    by_count();
    where_hits_land();
    without_the_solver();
    idle_step();
}

/// A headless app with meshes and Avian, one fixed step per update.
fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app
}

// ANCHOR: rays
/// 400 pointer rays from `eye`, aimed at a 20 x 20 grid of points on a
/// square `size` across, facing the eye, around `center`: some pass beside
/// the model, as a pointer's rays do.
fn pointer_rays(eye: Vec3, center: Vec3, size: f32) -> Vec<Ray3d> {
    let look = (center - eye).normalize();
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look);
    let mut rays = Vec::new();
    for i in 0..20 {
        for j in 0..20 {
            let (u, v) = ((i as f32 + 0.5) / 20.0 - 0.5, (j as f32 + 0.5) / 20.0 - 0.5);
            let target = center + (right * u + up * v) * size;
            rays.push(Ray3d::new(eye, Dir3::new(target - eye).unwrap()));
        }
    }
    rays
}

/// A camera 1.6 m in front of a housing at `machine`, a little to the
/// right, its eye 0.7 m above the floor.
fn housing_rays(machine: Vec3) -> Vec<Ray3d> {
    pointer_rays(
        machine + Vec3::new(0.25, 0.7, 1.6),
        machine + Vec3::new(0.0, 0.31, 0.0),
        0.9,
    )
}
// ANCHOR_END: rays

/// What a mesh entity needs for `MeshRayCast`: its mesh, its box (which a
/// window's `PostUpdate` would compute) and visibility components.
fn mesh_bundle(meshes: &mut Assets<Mesh>, mesh: &Mesh, at: Vec3) -> impl Bundle {
    let aabb = mesh.get_aabb().unwrap();
    (
        Mesh3d(meshes.add(mesh.clone())),
        aabb,
        Visibility::default(),
        Transform::from_translation(at),
    )
}

/// A collider on a layer of its own, so that a query can choose it.
fn collider_bundle(collider: Collider, layer: u32, at: Vec3) -> impl Bundle {
    (
        collider,
        CollisionLayers::new(LayerMask(1 << layer), LayerMask::ALL),
        Transform::from_translation(at),
    )
}

const HULL: u32 = 1;
const DECOMPOSITION: u32 = 2;
const TRIMESH: u32 = 3;

// ANCHOR: cast
/// Which meshes a mesh cast may hit.
type Pick = Box<dyn Fn(Entity) -> bool + Send + Sync>;

/// Casts every ray through the triangles of the meshes `pick` accepts: the
/// nearest hit's distance per ray, and the microseconds per ray.
fn cast_meshes(
    world: &mut World,
    rays: &[Ray3d],
    pick: Pick,
) -> (Vec<Option<f32>>, f64) {
    world
        .run_system_once_with(
            |In((rays, pick)): In<(Vec<Ray3d>, Pick)>, mut cast: MeshRayCast| {
                // Headless, no camera decides what is visible: cast against all.
                let settings = MeshRayCastSettings::default()
                    .with_filter(&pick)
                    .with_visibility(RayCastVisibility::Any)
                    .always_early_exit();
                timed(&rays, |ray| {
                    cast.cast_ray(ray, &settings)
                        .first()
                        .map(|(_, hit)| hit.distance)
                })
            },
            (rays.to_vec(), pick),
        )
        .unwrap()
}

/// The same through the colliders on one layer, as Avian's backend casts.
fn cast_colliders(
    world: &mut World,
    rays: &[Ray3d],
    layer: u32,
) -> (Vec<Option<f32>>, f64) {
    world
        .run_system_once_with(
            move |In(rays): In<Vec<Ray3d>>, spatial: SpatialQuery| {
                let filter = SpatialQueryFilter::from_mask(LayerMask(1 << layer));
                timed(&rays, |ray| {
                    spatial
                        .cast_ray(ray.origin, ray.direction, 100.0, true, &filter)
                        .map(|hit| hit.distance)
                })
            },
            rays.to_vec(),
        )
        .unwrap()
}
// ANCHOR_END: cast

/// Every ray once, then the whole set five more times: the hits of the
/// first pass, and the median pass's time per ray in microseconds.
fn timed(
    rays: &[Ray3d],
    mut cast: impl FnMut(Ray3d) -> Option<f32>,
) -> (Vec<Option<f32>>, f64) {
    let hits: Vec<Option<f32>> = rays.iter().map(|ray| cast(*ray)).collect();
    let mut passes: Vec<f64> = (0..5)
        .map(|_| {
            let start = Instant::now();
            for ray in rays {
                std::hint::black_box(cast(*ray));
            }
            start.elapsed().as_secs_f64() * 1e6 / rays.len() as f64
        })
        .collect();
    passes.sort_by(f64::total_cmp);
    (hits, passes[2])
}

fn build_ms(build: impl FnOnce() -> Option<Collider>) -> (Collider, f64) {
    let start = Instant::now();
    let collider = build().expect("Avian builds the collider");
    (collider, start.elapsed().as_secs_f64() * 1e3)
}

// ---------------------------------------------------------------------------
// 1. By detail

// ANCHOR: by_detail
fn by_detail() {
    println!("-- 400 pointer rays at one housing: microseconds per ray");
    println!("detail  triangles    mesh     hull   trimesh   (trimesh built in)");
    for k in [1, 4, 16, 34] {
        let Part {
            mesh, triangles, ..
        } = housing(k);
        let (hull, _) = build_ms(|| ColliderShape::ConvexHull.build(&mesh));
        let (trimesh, trimesh_ms) = build_ms(|| ColliderShape::Trimesh.build(&mesh));
        let mut app = headless_app();
        let world = app.world_mut();
        let bundle = mesh_bundle(&mut world.resource_mut(), &mesh, HOUSING_OFFSET);
        let target = world.spawn(bundle).id();
        world.spawn(collider_bundle(hull, HULL, HOUSING_OFFSET));
        world.spawn(collider_bundle(trimesh, TRIMESH, HOUSING_OFFSET));
        app.update();
        let rays = housing_rays(Vec3::ZERO);
        let world = app.world_mut();
        let (_, on_mesh) = cast_meshes(world, &rays, Box::new(move |e| e == target));
        let (_, on_hull) = cast_colliders(world, &rays, HULL);
        let (_, on_trimesh) = cast_colliders(world, &rays, TRIMESH);
        println!(
            "k = {k:<3} {triangles:>9}  {on_mesh:>7.2}  {on_hull:>7.2}  {on_trimesh:>7.2}   \
             ({trimesh_ms:.1} ms)"
        );
    }
}
// ANCHOR_END: by_detail

// ---------------------------------------------------------------------------
// 2. By count

// ANCHOR: by_count
/// Halls of housings in a square grid, 1.2 m apart, all sharing one mesh
/// and one collider; the rays aim at the machine in the middle.
fn by_count() {
    println!("-- the same rays in a hall of light housings: microseconds per ray");
    println!("housings      mesh   trimesh");
    let Part { mesh, .. } = housing(1);
    let trimesh = ColliderShape::Trimesh.build(&mesh).unwrap();
    for count in [1usize, 10, 100, 1000] {
        let mut app = headless_app();
        let side = (count as f32).sqrt().ceil() as usize;
        let middle =
            Vec3::new((side / 2) as f32 * 1.2, 0.0, -((side / 2) as f32) * 1.2);
        let world = app.world_mut();
        let handle = world.resource_mut::<Assets<Mesh>>().add(mesh.clone());
        let aabb = mesh.get_aabb().unwrap();
        for i in 0..count {
            let at =
                Vec3::new((i % side) as f32 * 1.2, 0.0, -((i / side) as f32) * 1.2);
            world.spawn((
                Mesh3d(handle.clone()),
                aabb,
                Visibility::default(),
                Transform::from_translation(at + HOUSING_OFFSET),
            ));
            world.spawn(collider_bundle(
                trimesh.clone(),
                TRIMESH,
                at + HOUSING_OFFSET,
            ));
        }
        app.update();
        let rays = housing_rays(middle);
        let world = app.world_mut();
        let (_, on_mesh) = cast_meshes(world, &rays, Box::new(|_| true));
        let (_, on_trimesh) = cast_colliders(world, &rays, TRIMESH);
        println!("{count:>8}  {on_mesh:>8.2}  {on_trimesh:>8.2}");
    }
}
// ANCHOR_END: by_count

// ---------------------------------------------------------------------------
// 3. Where the hits land

/// How the hits of one kind of collider compare with the triangles'.
struct Comparison {
    /// Rays that hit the collider but not the triangles.
    false_hits: usize,
    /// Rays that hit the triangles but not the collider.
    misses: usize,
    /// Where both hit: how far apart along the ray, in mm, for each ray
    /// whose hits are more than 1 mm apart.
    off: Vec<f32>,
}

fn compare(mesh: &[Option<f32>], collider: &[Option<f32>]) -> Comparison {
    let mut c = Comparison {
        false_hits: 0,
        misses: 0,
        off: Vec::new(),
    };
    for (m, k) in mesh.iter().zip(collider) {
        match (m, k) {
            (None, Some(_)) => c.false_hits += 1,
            (Some(_), None) => c.misses += 1,
            (Some(m), Some(k)) if (m - k).abs() > 0.001 => {
                c.off.push((m - k).abs() * 1000.0)
            }
            _ => {}
        }
    }
    c.off.sort_by(f32::total_cmp);
    c
}

// ANCHOR: where_hits_land
/// One model, its parts as meshes and as three kinds of collider each.
fn where_hits_land() {
    println!("-- where 400 rays hit: colliders against the visible triangles");
    println!(
        "model    collider       hits  false hits  misses  off by > 1 mm: rays  median    max"
    );
    let shapes = [
        ("hull", HULL, ColliderShape::ConvexHull),
        ("decomposition", DECOMPOSITION, ColliderShape::DECOMPOSITION),
        ("trimesh", TRIMESH, ColliderShape::Trimesh),
    ];
    let models = [
        ("housing", vec![(housing(1), HOUSING_OFFSET)]),
        (
            "fixture",
            fixture_parts()
                .into_iter()
                .map(|part| (part, FIXTURE_OFFSET))
                .collect(),
        ),
    ];
    for (name, parts) in models {
        let mut app = headless_app();
        let world = app.world_mut();
        for (part, at) in &parts {
            let bundle = mesh_bundle(&mut world.resource_mut(), &part.mesh, *at);
            world.spawn(bundle);
            for (_, layer, shape) in shapes {
                let collider = shape.build(&part.mesh).unwrap();
                world.spawn(collider_bundle(collider, layer, *at));
            }
        }
        app.update();
        // The fixture is small: rays from closer, at a smaller square.
        let rays = if name == "fixture" {
            pointer_rays(Vec3::new(0.1, 0.4, 0.55), Vec3::new(0.0, 0.06, 0.0), 0.4)
        } else {
            housing_rays(Vec3::ZERO)
        };
        let world = app.world_mut();
        let (on_mesh, _) = cast_meshes(world, &rays, Box::new(|_| true));
        let hits = on_mesh.iter().flatten().count();
        for (label, layer, _) in shapes {
            let (on_collider, _) = cast_colliders(world, &rays, layer);
            let c = compare(&on_mesh, &on_collider);
            let median = c.off.get(c.off.len() / 2).copied().unwrap_or(0.0);
            let max = c.off.last().copied().unwrap_or(0.0);
            println!(
                "{name:<8} {label:<13} {hits:>5}  {:>10}  {:>6}  {:>19}  {median:>6.0}  {max:>5.0} mm",
                c.false_hits,
                c.misses,
                c.off.len()
            );
        }
    }
}
// ANCHOR_END: where_hits_land

// ---------------------------------------------------------------------------
// 4. Without the solver

#[derive(Component)]
struct MachineRoot;

// ANCHOR: without_the_solver
/// A machine whose housing is a static collider, a child of the machine,
/// in an app whose physics clock is paused from the start: is it found,
/// and is it found again after the machine moves?
fn without_the_solver() {
    println!("-- colliders with physics paused");
    let mut app = headless_app();
    app.world_mut().resource_mut::<Time<Physics>>().pause();
    let Part { mesh, .. } = housing(1);
    let collider = ColliderShape::Trimesh.build(&mesh).unwrap();
    app.world_mut()
        .spawn((MachineRoot, Transform::default(), Visibility::default()))
        .with_child(collider_bundle(collider, TRIMESH, HOUSING_OFFSET));
    app.update();
    let ask = |app: &mut App, at: Vec3| {
        let rays = housing_rays(at);
        let (hits, _) = cast_colliders(app.world_mut(), &rays, TRIMESH);
        hits.iter().flatten().count()
    };
    let moved = Vec3::new(3.0, 0.0, 0.0);
    println!(
        "spawned while paused:  {} of 400 rays hit it, {} where it is not",
        ask(&mut app, Vec3::ZERO),
        ask(&mut app, moved)
    );
    let mut machine = app
        .world_mut()
        .query_filtered::<&mut Transform, With<MachineRoot>>();
    machine.single_mut(app.world_mut()).unwrap().translation = moved;
    for _ in 0..3 {
        app.update();
    }
    println!(
        "moved 3 m, 3 frames:   {} rays hit it where it is now, {} where it was",
        ask(&mut app, moved),
        ask(&mut app, Vec3::ZERO)
    );
    app.world_mut().resource_mut::<Time<Physics>>().unpause();
    app.update();
    println!(
        "after one physics step: {} where it is now, {} where it was",
        ask(&mut app, moved),
        ask(&mut app, Vec3::ZERO)
    );
}
// ANCHOR_END: without_the_solver

// ANCHOR: idle_step
/// What physics costs when nothing moves: 100 machines, each a static
/// housing collider, and no bodies. One fixed step per update; the median
/// update, paused and running.
fn idle_step() {
    let Part { mesh, .. } = housing(1);
    let collider = ColliderShape::Trimesh.build(&mesh).unwrap();
    let mut medians = Vec::new();
    for paused in [true, false] {
        let mut app = headless_app();
        if paused {
            app.world_mut().resource_mut::<Time<Physics>>().pause();
        }
        for i in 0..100 {
            let at = Vec3::new((i % 10) as f32 * 1.2, 0.0, -((i / 10) as f32) * 1.2);
            app.world_mut()
                .spawn((Transform::from_translation(at), Visibility::default()))
                .with_child(collider_bundle(collider.clone(), TRIMESH, HOUSING_OFFSET));
        }
        let mut samples: Vec<f64> = (0..300)
            .map(|_| {
                let start = Instant::now();
                app.update();
                start.elapsed().as_secs_f64() * 1e6
            })
            .skip(100)
            .collect();
        samples.sort_by(f64::total_cmp);
        medians.push(samples[samples.len() / 2]);
    }
    println!(
        "an update with 100 static colliders: {:.0} us paused, {:.0} us running",
        medians[0], medians[1]
    );
}
// ANCHOR_END: idle_step
