//! The physical twin is reproducible on one machine: the same seed gives the
//! same state to the last bit, twice, and whatever the number of steps per
//! update.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::robot_cell::Finished;
use twin2_physics::{
    LineWatchPlugin, PHYSICS_STEP_S, PhysicalTransportPlugin, RobotCellPlugin,
    TwinPhysicsPlugin,
};

fn twin(seed: u64, steps_per_update: u32) -> App {
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            seed,
            step_s: PHYSICS_STEP_S,
            ..default()
        }),
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .add_plugins((
            TwinPhysicsPlugin,
            PhysicalTransportPlugin,
            RobotCellPlugin,
            LineWatchPlugin,
        ));
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps_per_update))
        .insert_resource(Time::<Virtual>::from_max_delta(
            std::time::Duration::from_secs(3600),
        ));
    app.finish();
    app.cleanup();
    app
}

// ANCHOR: twin_hash
/// Every body of the line, parts and finished parts by serial number, and
/// the arm's links in a fixed order of their names: positions, rotations,
/// velocities. And the line's KPIs.
fn state_hash(world: &mut World) -> u64 {
    let mut rows: Vec<(String, [f32; 13])> = Vec::new();
    let mut bodies = world.query::<(
        Option<&Part>,
        Option<&Finished>,
        Option<&Name>,
        &Position,
        &Rotation,
        &LinearVelocity,
        &AngularVelocity,
    )>();
    for (part, finished, name, p, r, v, w) in bodies.iter(world) {
        let key = match (part, finished, name) {
            (Some(part), ..) => format!("part {:08}", part.serial),
            (_, Some(done), _) => format!("finished {:08}", done.serial),
            (.., Some(name)) => format!("body {name}"),
            _ => continue,
        };
        let values = [
            p.x, p.y, p.z, r.x, r.y, r.z, r.w, v.x, v.y, v.z, w.x, w.y, w.z,
        ];
        rows.push((key, values));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let kpis = line_state::<LineKpis>(world);
    let summary = format!("{} {} {}", kpis.completed, kpis.scrapped, kpis.avg_wip);
    let bytes = rows
        .iter()
        .flat_map(|(key, values)| {
            key.bytes()
                .chain(values.iter().flat_map(|v| v.to_le_bytes()))
                .collect::<Vec<_>>()
        })
        .chain(summary.bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
// ANCHOR_END: twin_hash

/// Runs exactly `minutes` of physics steps, at most `steps_per_update` per
/// update. Counting updates is not enough: the first update of an app
/// driven by `FixedTimesteps` runs no step at all.
fn run(seed: u64, steps_per_update: u32, minutes: u32) -> u64 {
    let mut app = twin(seed, steps_per_update);
    let target = f64::from(minutes) * 60.0;
    loop {
        let now = app.world().resource::<Time<Physics>>().elapsed_secs_f64();
        let left = ((target - now) / PHYSICS_STEP_S).round() as u32;
        if left == 0 {
            break;
        }
        let steps = left.min(steps_per_update);
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps));
        app.update();
    }
    state_hash(app.world_mut())
}

// ANCHOR: twice_test
#[test]
fn the_physical_twin_is_the_same_twice_and_whatever_the_slicing() {
    let first = run(7, 64, 5);
    assert_eq!(run(7, 64, 5), first, "the same run, again");
    assert_eq!(run(7, 1, 5), first, "one step per update");
    assert_eq!(run(7, 3840, 5), first, "a minute per update");
    assert_ne!(run(8, 64, 5), first, "another seed");
}
// ANCHOR_END: twice_test
