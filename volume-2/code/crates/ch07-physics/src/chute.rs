//! A gravity chute between two levels of a line, without any rendering.
//!
//! Pump housings leave an upper belt at its speed, slide down an inclined
//! sheet-metal chute between two guards, and land on a run-out table with a
//! rubber mat, where they come to rest and are taken off. The plugin feeds
//! parts, takes off the ones at rest, and measures what the chapter
//! compares between settings: transit times, how far parts slide, and how
//! deep contacts overlap. A view adds meshes to the entities marked `Slab`.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;

/// Inclination of the chute.
pub const CHUTE_ANGLE: f32 = 25.0 * PI / 180.0;
/// The top edge of the chute, where parts leave the upper belt.
pub const CHUTE_TOP: Vec3 = Vec3::new(-0.75, 1.40, 0.0);
/// Length of the chute's sheet, along its slope, and its width between the
/// guards, in meters.
pub const CHUTE_LENGTH: f32 = 1.6;
pub const CHUTE_WIDTH: f32 = 0.30;
/// Sheet metal: one centimeter.
pub const SHEET: f32 = 0.01;
/// Height of the run-out table's top surface.
pub const TABLE_TOP: f32 = 0.70;
/// A pump housing, as a box: length, height, width in meters.
pub const PART_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.10);
/// The housing weighs 1.2 kg (data sheet).
pub const PART_MASS: f32 = 1.2;
/// Speed of the upper belt.
pub const BELT_SPEED: f32 = 0.4;
/// One part every two seconds.
pub const RELEASE_INTERVAL_S: f64 = 2.0;

/// What a box of the scene is made of. The view picks a material from it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Frame,
    Belt,
    Sheet,
    Rubber,
    Part,
}

/// A box-shaped entity: its full size, for the view's mesh. Its collider
/// has the same size.
#[derive(Component, Clone, Copy, Debug)]
pub struct Slab {
    pub size: Vec3,
    pub look: Look,
}

/// A part on its way down, with the simulated time it was released.
#[derive(Component, Debug)]
pub struct Part {
    pub released_s: f64,
    /// When it passed the bottom edge of the chute, once it has.
    pub left_chute_s: Option<f64>,
    /// How long it has been at rest, in simulated seconds.
    pub resting_s: f64,
}

/// What the chute measured during a run.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct ChuteStats {
    pub released: u32,
    pub taken_off: u32,
    /// Parts that left the chute or the table and fell to the floor.
    pub lost: u32,
    /// Parts that passed the bottom edge of the chute, and the sum of their
    /// times on the chute, release to bottom edge, in seconds.
    pub left_chute: u32,
    pub chute_time_sum_s: f64,
    /// Sum of transit times, release to rest, in seconds.
    pub transit_sum_s: f64,
    /// Sum of the positions along the line where parts came to rest.
    pub rest_x_sum: f64,
    /// The deepest overlap of any contact, in meters.
    pub max_penetration: f32,
    /// The sum over all steps of the deepest overlap in that step.
    pub penetration_sum: f64,
    pub steps: u64,
}

impl ChuteStats {
    /// Mean time on the chute, release to bottom edge, in seconds.
    pub fn mean_chute_time_s(&self) -> f64 {
        self.chute_time_sum_s / f64::from(self.left_chute.max(1))
    }
    /// Mean transit time, release to rest, in seconds.
    pub fn mean_transit_s(&self) -> f64 {
        self.transit_sum_s / f64::from(self.taken_off.max(1))
    }
    /// Mean position along the line where parts came to rest, in meters.
    pub fn mean_rest_x(&self) -> f64 {
        self.rest_x_sum / f64::from(self.taken_off.max(1))
    }
    /// Mean over all steps of the deepest overlap in that step, in meters.
    pub fn mean_step_penetration(&self) -> f64 {
        self.penetration_sum / self.steps.max(1) as f64
    }
}

// ANCHOR: systems_sets
/// The chute's systems, on either side of the physics step.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChuteSystems {
    /// `FixedUpdate`, before the step: read the state the last step left
    /// (sensors), then act (feed a part).
    Sense,
    Act,
    /// `FixedPostUpdate`, after the step: measure what it just did.
    Measure,
}
// ANCHOR_END: systems_sets

/// The chute's scene, its feeder, its take-off and its measurements. Needs
/// Avian's `PhysicsPlugins`.
pub struct ChutePlugin;

// ANCHOR: plugin
impl Plugin for ChutePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChuteStats>()
            .configure_sets(
                FixedUpdate,
                (ChuteSystems::Sense, ChuteSystems::Act).chain(),
            )
            .configure_sets(
                FixedPostUpdate,
                ChuteSystems::Measure.after(PhysicsSystems::StepSimulation),
            )
            .add_systems(Startup, spawn_chute)
            .add_systems(
                FixedUpdate,
                (
                    (take_off_parts, count_lost_parts).in_set(ChuteSystems::Sense),
                    feed_parts.in_set(ChuteSystems::Act),
                ),
            )
            .add_systems(
                FixedPostUpdate,
                measure_contacts.in_set(ChuteSystems::Measure),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: static_slab
/// A static box with friction, whose top face is centered on `top` and
/// which is turned by `rotation` about that point.
fn static_slab(
    name: &'static str,
    size: Vec3,
    top: Vec3,
    rotation: Quat,
    friction: f32,
    look: Look,
) -> impl Bundle {
    let center = top - rotation * Vec3::new(0.0, size.y / 2.0, 0.0);
    (
        Name::new(name),
        Slab { size, look },
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Friction::new(friction),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
// ANCHOR_END: static_slab

/// The bottom edge of the chute's top surface.
pub fn chute_bottom() -> Vec3 {
    CHUTE_TOP + Quat::from_rotation_z(-CHUTE_ANGLE) * Vec3::X * CHUTE_LENGTH
}

// ANCHOR: spawn_chute
fn spawn_chute(mut commands: Commands) {
    let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
    let mid_chute = CHUTE_TOP + tilt * Vec3::X * (CHUTE_LENGTH / 2.0);
    let bottom = chute_bottom();

    // The end of the upper belt: scenery that parts leave behind them.
    let belt_size = Vec3::new(0.85, 0.08, CHUTE_WIDTH);
    let belt_top = CHUTE_TOP - Vec3::X * (belt_size.x / 2.0);
    commands.spawn(static_slab(
        "upper belt",
        belt_size,
        belt_top,
        Quat::IDENTITY,
        0.6,
        Look::Belt,
    ));

    // The chute: a sheet one centimeter thick, and two guards.
    let chute = Vec3::new(CHUTE_LENGTH, SHEET, CHUTE_WIDTH);
    commands.spawn(static_slab(
        "chute",
        chute,
        mid_chute,
        tilt,
        0.25,
        Look::Sheet,
    ));
    for side in [-1.0, 1.0] {
        let guard = Vec3::new(CHUTE_LENGTH, 0.08, SHEET);
        let offset = tilt * Vec3::new(0.0, 0.08, side * (CHUTE_WIDTH + SHEET) / 2.0);
        commands.spawn(static_slab(
            "chute guard",
            guard,
            mid_chute + offset,
            tilt,
            0.25,
            Look::Sheet,
        ));
    }

    // The run-out table, with a rubber mat, low rails and an end stop.
    let table = Vec3::new(1.5, 0.04, 0.40);
    let table_top = Vec3::new(bottom.x + table.x / 2.0, TABLE_TOP, 0.0);
    commands.spawn(static_slab(
        "run-out table",
        table,
        table_top,
        Quat::IDENTITY,
        0.6,
        Look::Rubber,
    ));
    for side in [-1.0, 1.0] {
        let rail = Vec3::new(table.x, 0.05, SHEET);
        let top = table_top + Vec3::new(0.0, 0.05, side * (table.z + SHEET) / 2.0);
        commands.spawn(static_slab(
            "table rail",
            rail,
            top,
            Quat::IDENTITY,
            0.25,
            Look::Frame,
        ));
    }
    let stop = Vec3::new(0.02, 0.10, table.z);
    let stop_top = table_top + Vec3::new(table.x / 2.0 + stop.x / 2.0, stop.y, 0.0);
    commands.spawn(static_slab(
        "end stop",
        stop,
        stop_top,
        Quat::IDENTITY,
        0.25,
        Look::Frame,
    ));

    // The floor catches what falls off.
    let floor = Vec3::new(8.0, 0.1, 4.0);
    commands.spawn(static_slab(
        "floor",
        floor,
        Vec3::ZERO,
        Quat::IDENTITY,
        0.6,
        Look::Frame,
    ));
}
// ANCHOR_END: spawn_chute

// ANCHOR: feed_parts
/// Releases a part onto the chute every `RELEASE_INTERVAL_S` seconds, with
/// the speed of the upper belt.
fn feed_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut stats: ResMut<ChuteStats>,
    mut next_release_s: Local<f64>,
) {
    let now = time.elapsed_secs_f64();
    if now < *next_release_s {
        return;
    }
    *next_release_s += RELEASE_INTERVAL_S;
    stats.released += 1;

    let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
    let start = CHUTE_TOP + tilt * Vec3::new(0.08, PART_SIZE.y / 2.0, 0.0);
    commands.spawn((
        Name::new("part"),
        Part {
            released_s: now,
            left_chute_s: None,
            resting_s: 0.0,
        },
        Slab {
            size: PART_SIZE,
            look: Look::Part,
        },
        RigidBody::Dynamic,
        Collider::cuboid(PART_SIZE.x, PART_SIZE.y, PART_SIZE.z),
        // The mass from the data sheet; Avian scales the inertia it computes
        // from the shape to match. Without it, the collider's density of 1
        // would make the housing weigh less than a gram.
        Mass(PART_MASS),
        Friction::new(0.5),
        LinearVelocity(tilt * Vec3::X * BELT_SPEED),
        Transform::from_translation(start).with_rotation(tilt),
    ));
}
// ANCHOR_END: feed_parts

// ANCHOR: take_off_parts
/// Notes when a part passes the bottom edge of the chute, and takes a part
/// off the table once it has rested for a quarter of a second. Reads the
/// positions and velocities the last physics step left.
fn take_off_parts(
    mut commands: Commands,
    time: Res<Time>,
    mut parts: Query<(
        Entity,
        &mut Part,
        &Position,
        &LinearVelocity,
        &AngularVelocity,
    )>,
    mut stats: ResMut<ChuteStats>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut part, position, linear, angular) in &mut parts {
        let past_edge = position.x - chute_bottom().x;
        if part.left_chute_s.is_none() && past_edge > 0.0 {
            // The step overshot the edge: back up by the distance past it.
            let crossed_s = now - f64::from(past_edge / linear.x);
            part.left_chute_s = Some(crossed_s);
            stats.left_chute += 1;
            stats.chute_time_sum_s += crossed_s - part.released_s;
        }
        let at_rest = linear.length() < 0.01 && angular.length() < 0.05;
        part.resting_s = if at_rest {
            part.resting_s + time.delta_secs_f64()
        } else {
            0.0
        };
        if part.resting_s >= 0.25 && position.y > TABLE_TOP {
            let rested_since = now - part.resting_s;
            stats.taken_off += 1;
            stats.transit_sum_s += rested_since - part.released_s;
            stats.rest_x_sum += f64::from(position.x);
            commands.entity(entity).despawn();
        }
    }
}
// ANCHOR_END: take_off_parts

/// Parts below the table have fallen off the line.
fn count_lost_parts(
    mut commands: Commands,
    parts: Query<(Entity, &Position), With<Part>>,
    mut stats: ResMut<ChuteStats>,
) {
    for (entity, position) in &parts {
        if position.y < 0.3 {
            stats.lost += 1;
            commands.entity(entity).despawn();
        }
    }
}

// ANCHOR: measure_contacts
/// The deepest overlap among all touching contacts of this step.
fn measure_contacts(collisions: Collisions, mut stats: ResMut<ChuteStats>) {
    let deepest = collisions
        .iter()
        .flat_map(|pair| pair.manifolds.iter())
        .flat_map(|manifold| manifold.points.iter())
        .map(|point| point.penetration)
        .fold(0.0_f32, f32::max);
    stats.max_penetration = stats.max_penetration.max(deepest);
    stats.penetration_sum += f64::from(deepest);
    stats.steps += 1;
}
// ANCHOR_END: measure_contacts

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::headless_physics_app;

    /// A world for the sensor side: the generic clock at `now_s`, its last
    /// step a 64th of a second, and empty statistics.
    fn sensor_world(now_s: f64) -> World {
        let step = Duration::from_secs_f64(1.0 / 64.0);
        let mut time = Time::<()>::default();
        time.advance_to(Duration::from_secs_f64(now_s) - step);
        time.advance_by(step);
        let mut world = World::new();
        world.insert_resource(time);
        world.init_resource::<ChuteStats>();
        world
    }

    fn part(released_s: f64, left_chute_s: Option<f64>, resting_s: f64) -> Part {
        Part {
            released_s,
            left_chute_s,
            resting_s,
        }
    }

    #[test]
    fn the_time_off_the_chute_is_backed_up_by_the_overshoot() {
        let mut world = sensor_world(1.0);
        // A centimeter past the edge at 0.5 m/s: it crossed 20 ms ago.
        let sliding = world
            .spawn((
                part(0.0, None, 0.1),
                Position(chute_bottom() + Vec3::X * 0.01),
                LinearVelocity(Vec3::new(0.5, -0.2, 0.0)),
                AngularVelocity(Vec3::ZERO),
            ))
            .id();
        world.run_system_once(take_off_parts).unwrap();
        let crossed = world.get::<Part>(sliding).unwrap().left_chute_s.unwrap();
        assert!((crossed - 0.98).abs() < 1e-5, "{crossed}");
        // Moving: no longer at rest, and still on the line.
        assert_eq!(world.get::<Part>(sliding).unwrap().resting_s, 0.0);
        let stats = world.resource::<ChuteStats>();
        assert_eq!((stats.left_chute, stats.chute_time_sum_s), (1, crossed));
        // The next step does not count it again.
        world.run_system_once(take_off_parts).unwrap();
        assert_eq!(world.resource::<ChuteStats>().left_chute, 1);
    }

    #[test]
    fn a_part_at_rest_on_the_table_for_a_quarter_second_is_taken_off() {
        let mut world = sensor_world(10.0);
        let on_table = Position(Vec3::new(1.0, TABLE_TOP + PART_SIZE.y / 2.0, 0.0));
        let still = (LinearVelocity::ZERO, AngularVelocity::ZERO);
        // At rest for 0.2 s, and for a step short of a quarter second.
        let resting = world.spawn((part(2.0, Some(3.5), 0.2), on_table, still));
        let resting = resting.id();
        let done =
            world.spawn((part(2.0, Some(3.5), 0.25 - 1.0 / 64.0), on_table, still));
        let done = done.id();
        world.run_system_once(take_off_parts).unwrap();
        assert!(world.get_entity(done).is_err());
        let still_resting = world.get::<Part>(resting).unwrap().resting_s;
        assert_eq!(still_resting, 0.2 + 1.0 / 64.0);
        // Its transit ends when its rest began: 10 - 0.25 - 2 s.
        let stats = world.resource::<ChuteStats>();
        assert_eq!(stats.taken_off, 1);
        assert_eq!((stats.transit_sum_s, stats.rest_x_sum), (7.75, 1.0));
    }

    #[test]
    fn parts_below_the_table_are_lost() {
        let mut world = sensor_world(1.0);
        let fell = world.spawn((part(0.0, None, 0.0), Position(Vec3::Y * 0.1)));
        let fell = fell.id();
        let table = Position(Vec3::new(1.0, TABLE_TOP + PART_SIZE.y / 2.0, 0.0));
        let kept = world.spawn((part(0.0, None, 0.0), table)).id();
        world.run_system_once(count_lost_parts).unwrap();
        assert!(world.get_entity(fell).is_err());
        assert!(world.get_entity(kept).is_ok());
        assert_eq!(world.resource::<ChuteStats>().lost, 1);
    }

    #[test]
    fn the_chute_ends_its_length_down_the_slope_above_the_table() {
        let bottom = chute_bottom();
        let drop = CHUTE_TOP - bottom;
        assert!((drop.length() - CHUTE_LENGTH).abs() < 1e-6);
        assert!((drop.y / CHUTE_LENGTH - CHUTE_ANGLE.sin()).abs() < 1e-6);
        assert!(bottom.x > CHUTE_TOP.x && bottom.z == 0.0);
        assert!(bottom.y > TABLE_TOP);
    }

    #[test]
    fn means_divide_by_what_was_counted_and_start_at_zero() {
        let empty = ChuteStats::default();
        assert_eq!(empty.mean_chute_time_s(), 0.0);
        assert_eq!(empty.mean_transit_s(), 0.0);
        assert_eq!(empty.mean_rest_x(), 0.0);
        assert_eq!(empty.mean_step_penetration(), 0.0);
        let stats = ChuteStats {
            left_chute: 4,
            chute_time_sum_s: 6.0,
            taken_off: 2,
            transit_sum_s: 5.0,
            rest_x_sum: 1.5,
            steps: 8,
            penetration_sum: 0.002,
            ..default()
        };
        assert_eq!(stats.mean_chute_time_s(), 1.5);
        assert_eq!(stats.mean_transit_s(), 2.5);
        assert_eq!(stats.mean_rest_x(), 0.75);
        assert_eq!(stats.mean_step_penetration(), 0.00025);
    }

    #[test]
    fn a_slab_is_placed_by_the_center_of_its_top_face() {
        let mut world = World::new();
        let tilt = Quat::from_rotation_z(-CHUTE_ANGLE);
        let (size, top) = (Vec3::new(1.6, 0.01, 0.3), Vec3::new(1.0, 2.0, 3.0));
        let slab = static_slab("chute", size, top, tilt, 0.25, Look::Sheet);
        let slab = world.spawn(slab).id();
        let transform = world.get::<Transform>(slab).unwrap();
        let top_face = transform.transform_point(Vec3::Y * size.y / 2.0);
        assert!(top_face.distance(top) < 1e-6, "{top_face}");
        assert_eq!(transform.rotation, tilt);
    }

    #[test]
    fn parts_slide_down_and_come_to_rest_on_the_table() {
        let mut app = headless_physics_app();
        app.add_plugins(ChutePlugin)
            // Half a second per update, at the default 64 Hz.
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(32))
            .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(1)));
        app.finish();
        app.cleanup();
        for _ in 0..19 {
            app.update();
        }
        let stats = app.world().resource::<ChuteStats>();
        let fixed = app.world().resource::<Time<Fixed>>();
        let steps = fixed.elapsed_secs_f64() / fixed.timestep().as_secs_f64();
        // Measured once after every physics step.
        assert_eq!(stats.steps, steps.round() as u64);
        // Released at 0, 2, 4, 6 and 8 s; none fell off the line.
        assert_eq!(stats.released, 5);
        assert_eq!(stats.lost, 0);
        assert!(stats.left_chute >= 4 && stats.taken_off >= 2, "{stats:?}");
        assert!((1.4..1.6).contains(&stats.mean_chute_time_s()), "{stats:?}");
        let table = f64::from(chute_bottom().x)..f64::from(chute_bottom().x) + 1.5;
        assert!(table.contains(&stats.mean_rest_x()), "{stats:?}");
        assert!(stats.max_penetration < 0.002, "{stats:?}");
    }
}
