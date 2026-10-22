//! Colliders for picking with physics paused, as Avian 0.8 behaves: a
//! collider spawned while paused is found where it is; one moved while
//! paused is found nowhere until the next physics step.

use avian3d::prelude::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

#[derive(Component)]
struct Root;

/// Whether a ray straight down at `x` hits anything.
fn hit_at(app: &mut App, x: f32) -> bool {
    app.world_mut()
        .run_system_once(move |spatial: SpatialQuery| {
            let filter = SpatialQueryFilter::default();
            spatial
                .cast_ray(Vec3::new(x, 5.0, 0.0), Dir3::NEG_Y, 10.0, true, &filter)
                .is_some()
        })
        .unwrap()
}

// ANCHOR: paused_test
#[test]
fn a_collider_moved_while_paused_is_found_nowhere() {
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
    app.world_mut().resource_mut::<Time<Physics>>().pause();

    // A machine with a static collider below it, no rigid body.
    app.world_mut()
        .spawn((Root, Transform::default(), Visibility::default()))
        .with_child((
            Collider::cuboid(0.6, 0.6, 0.4),
            Transform::from_xyz(0.0, 0.3, 0.0),
        ));
    app.update();
    assert!(hit_at(&mut app, 0.0), "spawned while paused: found");

    let mut root = app
        .world_mut()
        .query_filtered::<&mut Transform, With<Root>>();
    root.single_mut(app.world_mut()).unwrap().translation.x = 3.0;
    for _ in 0..3 {
        app.update();
    }
    // `Position` follows the transform, in `FixedPostUpdate`; the box in the
    // query tree is refreshed only inside the physics step.
    assert!(!hit_at(&mut app, 3.0), "not where it is");
    assert!(!hit_at(&mut app, 0.0), "nor where it was");

    app.world_mut().resource_mut::<Time<Physics>>().unpause();
    app.update();
    assert!(hit_at(&mut app, 3.0), "one step later: found");
}
// ANCHOR_END: paused_test
