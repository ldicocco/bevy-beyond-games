// harness: headless
//! A laboratory for sensor colliders and collision events.
//!
//! One belt, 2.4 m long, carries pump housings at 0.3 m/s to a fixed stop.
//! Barrier B1 stands across the belt at 0.8 m, barrier B2 in front of the
//! stop. The script releases three parts and then does what a line does to
//! them: it stops and restarts the belt, a station takes a part out of B2
//! (despawned), and another is taken out of the simulation (disabled) and
//! put back at the entry. Each step, the program compares where a part is
//! with what the barriers, the collision messages and the observers say.
//!
//! Demonstrates: `Sensor`, `CollisionEventsEnabled`, `CollidingEntities`,
//! `CollisionStart` and `CollisionEnd` as messages and as observed events,
//! the one-step lag of contacts, sleeping on a belt, `RigidBodyDisabled` and
//! `ColliderDisabled`.
//!
//! Run with: `cargo run -p ch08-material-flow --example ch08_barrier_lab`

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch08_material_flow::{
    BELT_FRICTION, Look, PART_SIZE, STEEL_FRICTION, fixture, headless_flow_app, part,
};
use twin2_physics::flow::{Barrier, Belt, FlowSystems, contacts_time};

const TOP: f32 = 0.70;
const LENGTH: f32 = 2.4;
const SPEED: f32 = 0.3;
const B1_X: f32 = 0.8;

#[derive(Component)]
struct B1;

#[derive(Component)]
struct B2;

/// The part whose passage through B1 is followed step by step.
#[derive(Component)]
struct Tracked;

/// Whether a belt that changes speed wakes what it carries.
#[derive(Resource)]
struct WakeBelts;

/// What the observers saw during the current step.
#[derive(Resource, Default)]
struct Observed(Vec<String>);

/// Messages and observed events, counted over the whole run.
#[derive(Resource, Default)]
struct Tally {
    messages: u32,
    observed: u32,
}

fn main() {
    let mut app = headless_flow_app();
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
        .init_resource::<Observed>()
        .init_resource::<Tally>()
        // The lab decides when belts wake their loads.
        .configure_sets(
            FixedPostUpdate,
            FlowSystems::Restart.run_if(resource_exists::<WakeBelts>),
        )
        .add_systems(Startup, spawn_scene)
        .add_systems(FixedUpdate, script)
        .add_systems(FixedPostUpdate, report.after(FlowSystems::Barriers));
    app.finish();
    app.cleanup();
    println!("-- part 1 meets barrier B1 at x = {B1_X:.3} m ({SPEED} m/s, 64 Hz)");
    println!("step  time [s]  front  back   overlaps  contacts  messages");
    for _ in 0..=(64 * 20) {
        app.update();
    }
    let tally = app.world().resource::<Tally>();
    println!(
        "{} collision messages, {} observed events",
        tally.messages, tally.observed
    );
}

// ANCHOR: spawn_scene
fn spawn_scene(mut commands: Commands) {
    let belt = Vec3::new(LENGTH, 0.04, 0.30);
    commands.spawn((
        fixture(
            "belt",
            belt,
            Vec3::new(LENGTH / 2.0, TOP - belt.y / 2.0, 0.0),
            Quat::IDENTITY,
            BELT_FRICTION,
            Look::Belt,
        ),
        Belt { speed: SPEED },
    ));
    commands.spawn(fixture(
        "stop",
        Vec3::new(0.02, 0.10, 0.30),
        Vec3::new(LENGTH + 0.01, TOP + 0.05, 0.0),
        Quat::IDENTITY,
        STEEL_FRICTION,
        Look::Steel,
    ));
    // Two barriers: thin boxes across the belt at the parts' mid-height.
    // The observers watch B2 only.
    let beam = Collider::cuboid(0.01, 0.01, 0.40);
    commands.spawn((
        Name::new("B1"),
        B1,
        Barrier::default(),
        RigidBody::Static,
        beam.clone(),
        Transform::from_xyz(B1_X + 0.005, TOP + PART_SIZE.y / 2.0, 0.0),
    ));
    commands
        .spawn((
            Name::new("B2"),
            B2,
            Barrier::default(),
            RigidBody::Static,
            beam,
            Transform::from_xyz(
                LENGTH - PART_SIZE.x / 2.0,
                TOP + PART_SIZE.y / 2.0,
                0.0,
            ),
        ))
        .observe(observe_start)
        .observe(observe_end);
}
// ANCHOR_END: spawn_scene

// ANCHOR: observers
fn observe_start(
    start: On<CollisionStart>,
    names: Query<&Name>,
    mut seen: ResMut<Observed>,
) {
    let other = names
        .get(start.collider2)
        .map_or("?".into(), Name::to_string);
    seen.0.push(format!("Start {other}"));
}

fn observe_end(end: On<CollisionEnd>, names: Query<&Name>, mut seen: ResMut<Observed>) {
    let other = names.get(end.collider2).map_or("?".into(), Name::to_string);
    seen.0.push(format!("End {other}"));
}
// ANCHOR_END: observers

// ANCHOR: script
/// What happens to the parts, step by step.
fn script(
    mut commands: Commands,
    physics: Res<Time<Physics>>,
    mut belt: Single<&mut Belt>,
    b2: Single<&CollidingEntities, With<B2>>,
    parts: Query<(Entity, &Name, &Position, Has<Sleeping>)>,
    mut steps: Local<u32>,
) {
    // The physics clock before this fixed step's physics: the state's time.
    let step = *steps;
    *steps += 1;
    let now = physics.elapsed_secs_f64();
    let at = |s: f64| step == (s * 64.0).round() as u32;
    let entry = Vec3::new(0.1, TOP + PART_SIZE.y / 2.0, 0.0);
    for (k, release) in [0.0, 2.0, 4.0].into_iter().enumerate() {
        if at(release) {
            let mut part =
                commands.spawn(part(format!("part {}", k + 1), entry, Quat::IDENTITY));
            if k == 0 {
                part.insert(Tracked);
            }
        }
    }
    let name_of = |e: Entity| parts.get(e).map_or("?".into(), |p| p.1.to_string());
    let x_of = |n: &str| {
        parts
            .iter()
            .find(|p| p.1.as_str() == n)
            .map_or(f32::NAN, |p| p.2.x)
    };
    if at(8.0) {
        belt.speed = 0.0;
        println!("{now:6.2}  belt stops: part 2 at {:.3} m", x_of("part 2"));
    }
    if at(10.0) {
        let asleep = parts.iter().filter(|p| p.3).count();
        println!(
            "{now:6.2}  {asleep} of 3 parts asleep; belt starts again, no wake-up"
        );
        belt.speed = SPEED;
    }
    if at(12.0) {
        println!(
            "{now:6.2}  part 2 still at {:.3} m; belt wakes its load",
            x_of("part 2")
        );
        commands.insert_resource(WakeBelts);
        // Mark the belt changed: the wake-up follows a change of speed.
        belt.set_changed();
    }
    if at(13.0) {
        println!("{now:6.2}  part 2 moving again, at {:.3} m", x_of("part 2"));
    }
    if at(15.0) {
        for part in b2.iter() {
            println!(
                "{now:6.2}  station takes {} out of B2 (despawn)",
                name_of(*part)
            );
            commands.entity(*part).despawn();
        }
    }
    if at(17.0) {
        for part in b2.iter() {
            println!(
                "{now:6.2}  {} taken out of the simulation (disable)",
                name_of(*part)
            );
            commands
                .entity(*part)
                .insert((RigidBodyDisabled, ColliderDisabled));
        }
    }
    if at(18.5) {
        for (entity, name, ..) in &parts {
            if name.as_str() == "part 2" {
                println!("{now:6.2}  part 2 put back at the entry (enable)");
                commands
                    .entity(entity)
                    .remove::<(RigidBodyDisabled, ColliderDisabled)>()
                    .insert((
                        Position(entry),
                        Rotation::IDENTITY,
                        LinearVelocity::ZERO,
                    ));
            }
        }
    }
}
// ANCHOR_END: script

/// The lab's two barriers and the part that is tracked past them.
#[derive(SystemParam)]
struct Lab<'w, 's> {
    tracked: Query<'w, 's, &'static Position, With<Tracked>>,
    b1: Single<
        'w,
        's,
        (Entity, &'static CollidingEntities, &'static Barrier),
        With<B1>,
    >,
    b2: Single<'w, 's, (Entity, &'static Barrier), With<B2>>,
}

/// The collision messages of the step.
#[derive(SystemParam)]
struct CollisionMessages<'w, 's> {
    started: MessageReader<'w, 's, CollisionStart>,
    ended: MessageReader<'w, 's, CollisionEnd>,
}

// ANCHOR: report
/// After every step: the barriers' levels, the collision messages and what
/// the observers saw, next to where part 1 actually is.
fn report(
    physics: Res<Time<Physics>>,
    messages: CollisionMessages,
    mut seen: ResMut<Observed>,
    mut tally: ResMut<Tally>,
    names: Query<&Name>,
    lab: Lab,
    mut step: Local<u32>,
) {
    let CollisionMessages {
        mut started,
        mut ended,
    } = messages;
    let Lab { tracked, b1, b2 } = lab;
    *step += 1;
    let now = physics.elapsed_secs_f64();
    let name = |e: Entity| names.get(e).map_or(format!("{e} (gone)"), Name::to_string);
    let (b1, b1_inside, b1_state) = *b1;
    let (b2, b2_state) = *b2;
    // The other collider of a pair that involves B2.
    let other_than_b2 = |a: Entity, b: Entity| match (a == b2, b == b2) {
        (true, _) => Some(b),
        (_, true) => Some(a),
        _ => None,
    };
    let mut b1_events = Vec::new();
    for event in started.read() {
        tally.messages += 1;
        if event.collider1 == b1 || event.collider2 == b1 {
            b1_events.push("Start");
        }
        if let Some(other) = other_than_b2(event.collider1, event.collider2) {
            println!("{now:6.2}  B2 message: Start {}", name(other));
        }
    }
    for event in ended.read() {
        tally.messages += 1;
        if event.collider1 == b1 || event.collider2 == b1 {
            b1_events.push("End");
        }
        if let Some(other) = other_than_b2(event.collider1, event.collider2) {
            println!("{now:6.2}  B2 message: End {}", name(other));
        }
    }
    for observed in seen.0.drain(..) {
        tally.observed += 1;
        println!("{now:6.2}  B2 observer: {observed}");
    }
    if b2_state.changed_at_s == contacts_time(&physics) {
        let level = if b2_state.interrupted {
            "interrupted"
        } else {
            "clear"
        };
        println!(
            "{now:6.2}  B2 {level}, stamped {:.4} s",
            b2_state.changed_at_s
        );
    }

    // Part 1 at B1: one row per step while its front or its back edge is
    // within a few millimeters of the beam.
    if let Ok(position) = tracked.single() {
        let (front, back) = (
            position.x + PART_SIZE.x / 2.0,
            position.x - PART_SIZE.x / 2.0,
        );
        let beam = B1_X..B1_X + 0.01;
        let entering = (front - beam.start).abs() < 0.007;
        let leaving = (-0.004..0.016).contains(&(back - beam.end));
        if entering || leaving {
            let overlaps = front > beam.start && back < beam.end;
            println!(
                "{:>4}  {:>8.4}  {:>6.4}  {:>6.4}  {:>8}  {:>8}  {}",
                *step,
                now,
                front,
                back,
                if overlaps { "yes" } else { "no" },
                b1_inside.len(),
                b1_events.join(", ")
            );
        }
        let changed = b1_state.changed_at_s == contacts_time(&physics);
        if changed && now < 3.0 {
            let level = if b1_state.interrupted {
                "interrupted"
            } else {
                "clear"
            };
            println!("B1 {level}, stamped {:.4} s", b1_state.changed_at_s);
        }
    }
    if (now - 3.0).abs() < 1e-9 {
        println!("-- three parts, a stopped belt and a station at the stop");
    }
}
// ANCHOR_END: report
