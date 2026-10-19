// harness: headless timeout=180
//! What Avian's colliders from meshes cost, and how well they fit, without
//! a window. First, building them: a convex hull, a triangle mesh and
//! convex decompositions with several parameter sets, for the fixture's
//! V-block and for the station housing. Then a shaft dropped into the
//! fixture's V-grooves with each kind of collider: where it comes to rest,
//! and what the narrow phase costs per step. Last, a triangle mesh on the
//! moving body.
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_collider_costs`

use std::f32::consts::{FRAC_PI_2, SQRT_2};
use std::time::{Duration, Instant};

use avian3d::collision::CollisionDiagnostics;
use avian3d::prelude::*;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch07_engineering_geometry::collider::describe;
use ch07_engineering_geometry::geometry::{build_mesh, merge_corners};
use ch07_engineering_geometry::samples::{self, Face, GROOVE_BOTTOM_MM, GROOVE_TOP_MM};
use ch07_engineering_geometry::{CadSettings, ColliderShape, LengthUnit, UpAxis};

/// The shaft: 30 mm across, 200 mm long, in meters.
const SHAFT_RADIUS: f32 = 0.015;
const SHAFT_LENGTH: f32 = 0.2;

/// A mesh as the loader builds it from a model in millimeters, Z up.
fn mesh_of(faces: &[Face]) -> Mesh {
    let settings = CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        ..default()
    };
    let (triangles, _) = merge_corners(samples::triangulate(faces));
    build_mesh(&triangles, None, &settings).mesh
}

fn main() {
    let fixture = samples::fixture();
    let vblock = mesh_of(&fixture[1].2);
    let housing = mesh_of(&samples::housing(24));

    // ANCHOR: build_costs
    let decompositions = [(32, 0.01), (64, 0.01), (128, 0.01), (64, 0.05), (64, 0.002)];
    // The first hull pays for one-time setup; build one before timing.
    let _ = ColliderShape::ConvexHull.build(&vblock);
    for (name, mesh) in [("V-block", &vblock), ("housing", &housing)] {
        println!("{name}, {} triangles:", mesh.triangles().unwrap().count());
        let mut shapes = vec![("convex hull".to_string(), ColliderShape::ConvexHull)];
        shapes.push(("triangle mesh".to_string(), ColliderShape::Trimesh));
        for (resolution, concavity) in decompositions {
            let shape = ColliderShape::ConvexDecomposition {
                resolution,
                concavity,
                max_hulls: 1024,
            };
            shapes.push((format!("decomposition {resolution:>3}, {concavity}"), shape));
        }
        for (label, shape) in shapes {
            let started = Instant::now();
            let collider = shape.build(mesh).expect("Avian could not build it");
            let ms = started.elapsed().as_secs_f64() * 1e3;
            println!("  {label:<26} {ms:>8.2} ms  {}", describe(&collider));
        }
    }
    // ANCHOR_END: build_costs

    // ANCHOR: drops
    // Where the shaft's axis comes to rest, above the base plate's
    // underside: in the groove, or on top of a hull that fills it.
    let in_groove = GROOVE_BOTTOM_MM + SHAFT_RADIUS * 1000.0 * SQRT_2;
    let on_hull = GROOVE_TOP_MM + SHAFT_RADIUS * 1000.0;
    println!(
        "{FIXTURES} shafts dropped into V-blocks (exact: {in_groove:.1} mm, \
         on a hull: {on_hull:.1} mm):"
    );
    let cylinder = || Collider::cylinder(SHAFT_RADIUS, SHAFT_LENGTH);
    let decomposition = ColliderShape::DECOMPOSITION;
    for (label, shape) in [
        ("convex hull", ColliderShape::ConvexHull),
        ("decomposition", decomposition),
        ("triangle mesh", ColliderShape::Trimesh),
    ] {
        let result = drop_shaft(&fixture, shape, cylinder());
        println!("  {label:<14} {result}");
    }
    // ANCHOR_END: drops

    // ANCHOR: dynamic_trimesh
    // The shaft's own collider as a triangle mesh, from Bevy's cylinder.
    let shaft_mesh = Mesh::from(Cylinder::new(SHAFT_RADIUS, SHAFT_LENGTH));
    let trimesh = Collider::trimesh_from_mesh(&shaft_mesh).unwrap();
    let volume = |c: &Collider| c.mass_properties(1.0).mass * 1e6;
    println!(
        "a triangle-mesh shaft ({}): {:.1} cm3, the cylinder {:.1} cm3",
        describe(&trimesh),
        volume(&trimesh),
        volume(&cylinder())
    );
    for (label, shape) in [
        ("decomposition", decomposition),
        ("triangle mesh", ColliderShape::Trimesh),
    ] {
        let result = drop_shaft(&fixture, shape, trimesh.clone());
        println!("  onto {label:<14} {result}");
    }
    // ANCHOR_END: dynamic_trimesh
}

/// Fixtures side by side, each with a shaft, so that the narrow phase's
/// time is large enough to measure.
const FIXTURES: usize = 16;

// ANCHOR: drop_shaft
/// Builds the fixtures as static bodies, the V-blocks with `shape` and the
/// other parts with hulls, drops a shaft onto each from 120 mm above the
/// base and runs two simulated seconds. The shafts never sleep, so that
/// the second second measures resting contacts.
fn drop_shaft(
    fixture: &[(&str, &str, Vec<Face>)],
    shape: ColliderShape,
    shaft: Collider,
) -> String {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        // Avian's mesh colliders need the mesh assets, even when unused.
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default().with_length_unit(0.1),
    ))
    // Every update runs exactly one fixed step of 1/64 s.
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();

    // Each collider is built once and shared: cloning one shares its shape.
    let colliders: Vec<Collider> = fixture
        .iter()
        .map(|(name, _, faces)| {
            let shape = if name.starts_with("vblock") {
                shape
            } else {
                ColliderShape::ConvexHull
            };
            shape.build(&mesh_of(faces)).unwrap()
        })
        .collect();
    let rotation = Quat::from_rotation_z(FRAC_PI_2);
    let mut shafts = Vec::new();
    for i in 0..FIXTURES {
        let z = 0.25 * i as f32;
        for collider in &colliders {
            let at = Transform::from_xyz(0.0, 0.0, z);
            app.world_mut()
                .spawn((RigidBody::Static, collider.clone(), at));
        }
        let at = Transform::from_xyz(0.0, 0.12, z).with_rotation(rotation);
        let shaft = (RigidBody::Dynamic, shaft.clone(), SleepingDisabled, at);
        shafts.push(app.world_mut().spawn(shaft).id());
    }

    let mut narrow_phase = Duration::ZERO;
    let mut lowest = f32::MAX;
    for step in 0..128 {
        app.update();
        let world = app.world();
        for &shaft in &shafts {
            lowest = lowest.min(world.get::<Position>(shaft).unwrap().y);
        }
        if step >= 64 {
            narrow_phase += world.resource::<CollisionDiagnostics>().narrow_phase;
        }
    }
    let height = app.world().get::<Position>(shafts[0]).unwrap().y * 1000.0;
    let per_step = narrow_phase.as_secs_f64() * 1e3 / 64.0;
    if lowest < -0.05 {
        return format!("fell through (at {:.0} mm after 2 s)", height);
    }
    format!("rests at {height:.1} mm; narrow phase {per_step:.3} ms per step")
}
// ANCHOR_END: drop_shaft
