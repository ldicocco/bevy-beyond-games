//! Avian's colliders from meshes at the pinned commit: how they fit, where
//! they come from, and three behaviors to know.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use avian3d::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch07_engineering_geometry::geometry::{build_mesh, merge_corners};
use ch07_engineering_geometry::samples::{self, triangulate};
use ch07_engineering_geometry::{CadSettings, ColliderShape, LengthUnit, UpAxis};

fn mm_z_up(convert: bool) -> CadSettings {
    CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        convert,
        ..default()
    }
}

/// The fixture's first V-block, as the loader builds it.
fn vblock(convert: bool) -> Mesh {
    let faces = samples::fixture().swap_remove(1).2;
    let (triangles, _) = merge_corners(triangulate(&faces));
    build_mesh(&triangles, None, &mm_z_up(convert)).mesh
}

fn physics_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default().with_length_unit(0.1),
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app
}

// ANCHOR: fit_test
#[test]
fn a_hull_fills_the_groove_and_a_decomposition_does_not() {
    let mesh = vblock(true);
    // The middle of the groove, 20 mm above its bottom: x -90, z 65 mm in
    // the file, which is Z up; Bevy's Y is up.
    let in_groove = Vec3::new(-0.09, 0.065, 0.0);
    let inside = |shape: ColliderShape| {
        let collider = shape.build(&mesh).unwrap();
        collider.contains_point(Vec3::ZERO, Quat::IDENTITY, in_groove)
    };
    assert!(inside(ColliderShape::ConvexHull));
    assert!(!inside(ColliderShape::DECOMPOSITION));
}

#[test]
fn a_closed_triangle_mesh_has_the_volume_of_the_solid() {
    let mesh = vblock(true);
    let volume =
        |shape: ColliderShape| shape.build(&mesh).unwrap().mass_properties(1.0).mass;
    // The profile, 100 x 60 mm less the 60 x 30 mm groove, 40 mm long.
    let solid = (100.0 * 60.0 - 60.0 * 30.0 / 2.0) * 40.0 * 1e-9;
    assert!((volume(ColliderShape::Trimesh) - solid).abs() < 1e-9);
    assert!(
        (volume(ColliderShape::ConvexHull) - 100.0 * 60.0 * 40.0 * 1e-9).abs() < 1e-9
    );
}
// ANCHOR_END: fit_test

// ANCHOR: frame_test
#[test]
fn a_collider_in_a_scaled_frame_matches_a_converted_one() {
    let mut app = physics_app();
    let world = app.world_mut();
    // In millimeters, under a frame that scales by 0.001 and turns Z up...
    let frame = mm_z_up(false).to_bevy();
    let raw = Collider::trimesh_from_mesh(&vblock(false)).unwrap();
    let child = world.spawn(raw).id();
    world.spawn((RigidBody::Static, frame)).add_child(child);
    // ...and in meters, converted by the loader.
    let converted = Collider::trimesh_from_mesh(&vblock(true)).unwrap();
    let other = world.spawn((RigidBody::Static, converted)).id();
    app.update();
    app.update();

    let world = app.world();
    let aabb = |e| *world.get::<ColliderAabb>(e).unwrap();
    let (a, b) = (aabb(child), aabb(other));
    assert!(a.min.abs_diff_eq(b.min, 1e-6) && a.max.abs_diff_eq(b.max, 1e-6));
    // Avian keeps the shape in millimeters and a scaled copy of it.
    let collider = world.get::<Collider>(child).unwrap();
    assert_eq!(collider.scale(), Vec3::splat(0.001));
    assert!(!Arc::ptr_eq(
        &collider.shape().0,
        &collider.shape_scaled().0
    ));
}
// ANCHOR_END: frame_test

// ANCHOR: extracted_test
#[test]
fn a_mesh_sent_to_the_gpu_alone_has_no_triangles_for_avian() {
    let mut mesh = vblock(true);
    mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // What extraction does to a mesh that lives in the render world only.
    let _for_the_gpu = mesh.take_gpu_data().unwrap();
    // Mesh picking asks politely, and finds nothing to test...
    assert!(mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).is_err());
    // ...Avian's constructors do not ask, and panic.
    let hull =
        catch_unwind(AssertUnwindSafe(|| Collider::convex_hull_from_mesh(&mesh)));
    let message = *hull.unwrap_err().downcast::<String>().unwrap();
    assert!(message.starts_with("Mesh has been extracted to RenderWorld"));
}
// ANCHOR_END: extracted_test

// ANCHOR: cache_test
#[test]
fn the_cache_shares_colliders_and_keeps_them_when_the_mesh_changes() {
    let mut app = physics_app();
    let handle = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(vblock(true));
    let spawn = |app: &mut App| {
        let constructor = ColliderConstructor::ConvexHullFromMesh;
        let entity = app
            .world_mut()
            .spawn((constructor, Mesh3d(handle.clone())))
            .id();
        app.update();
        app.world().get::<Collider>(entity).unwrap().clone()
    };
    let first = spawn(&mut app);
    let second = spawn(&mut app);
    assert!(Arc::ptr_eq(&first.shape().0, &second.shape().0));

    // Twice the size, as after a hot reload: the cache still answers with
    // the old hull, because it forgets a mesh only when it is removed.
    let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
    meshes.get_mut(&handle).unwrap().scale_by(Vec3::splat(2.0));
    app.update();
    let third = spawn(&mut app);
    assert!(Arc::ptr_eq(&first.shape().0, &third.shape().0));
}
// ANCHOR_END: cache_test

// ANCHOR: hierarchy_test
#[test]
fn a_hierarchy_skips_parts_whose_mesh_is_not_loaded_yet() {
    let mut app = physics_app();
    let handle = app.world_mut().resource::<Assets<Mesh>>().reserve_handle();
    let part = app.world_mut().spawn(Mesh3d(handle.clone())).id();
    let constructor =
        ColliderConstructorHierarchy::new(ColliderConstructor::ConvexHullFromMesh);
    let root = app.world_mut().spawn(constructor).add_child(part).id();
    app.update();
    // The hierarchy has done its one pass, without the mesh...
    assert!(
        app.world()
            .get::<ColliderConstructorHierarchy>(root)
            .is_none()
    );
    // ...and does not come back when it arrives.
    let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
    meshes.insert(&handle, vblock(true)).unwrap();
    app.update();
    app.update();
    assert!(app.world().get::<Collider>(part).is_none());
}
// ANCHOR_END: hierarchy_test
