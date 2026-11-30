//! Sensors from spatial queries (Volume 2, Chapter 10): a light barrier as
//! its beam, a laser distance sensor, a measuring light curtain and a
//! scanning laser, all rays; and the two questions shapes answer: is a spot
//! free, and what lies ahead of a body. Like [`crate::flow`], they know
//! nothing about the twin.
//!
//! A query answers from the colliders' positions as the last physics step
//! left them. The sensors read after the step, in [`SensingSystems`], and
//! stamp a change with the physics clock's time: unlike the contacts of
//! Chapter 8's barriers, which describe the start of the step, a ray sees
//! the positions at its end.
//!
//! Two forms of the same query: a barrier and a distance sensor have one
//! beam each and use Avian's `RayCaster` component, which casts after every
//! step on the entity's behalf; a curtain and a scanner cast many beams
//! with the `SpatialQuery` system parameter, on demand.
//!
//! ```ignore
//! app.add_plugins((PhysicsPlugins::default(), SensingPlugin));
//! commands.spawn(ray_barrier(sender, receiver, FlowLayer::sees_parts()));
//! ```

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::flow::FlowLayer;

// ANCHOR: sees_parts
impl FlowLayer {
    /// What a sensor that sees only parts lets through.
    pub fn sees_parts() -> SpatialQueryFilter {
        SpatialQueryFilter::from_mask(FlowLayer::Part)
    }
}
// ANCHOR_END: sees_parts

// ANCHOR: ray_barrier
/// A light barrier as its beam: a ray from the sender to the receiver,
/// interrupted while it hits something it may see. The ray is a
/// `RayCaster`, which Avian casts after every step; the barrier reads its
/// hits. Spawn it without a transform: the caster's origin is then in world
/// coordinates.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct RayBarrier {
    pub interrupted: bool,
    /// When `interrupted` last changed, on the physics clock: the end of the
    /// step whose positions the ray saw.
    pub changed_at_s: f64,
    /// Rising edges: gaps between parts, as with Chapter 8's barriers.
    pub edges: u32,
}

impl Default for RayBarrier {
    fn default() -> Self {
        Self {
            interrupted: false,
            changed_at_s: f64::NEG_INFINITY,
            edges: 0,
        }
    }
}

/// A beam barrier from `sender` to `receiver` that sees what `sees` lets
/// through.
pub fn ray_barrier(
    sender: Vec3,
    receiver: Vec3,
    sees: SpatialQueryFilter,
) -> impl Bundle {
    let beam = receiver - sender;
    let direction = Dir3::new(beam).expect("the sender and the receiver differ");
    (
        RayBarrier::default(),
        // The first hit is all a barrier needs.
        RayCaster::new(sender, direction)
            .with_max_distance(beam.length())
            .with_max_hits(1)
            .with_query_filter(sees),
    )
}
// ANCHOR_END: ray_barrier

// ANCHOR: distance_sensor
/// A laser distance sensor: the distance along its beam to the first thing
/// it may see. `None` is a reading of its own, "no target in range", which a
/// real sensor reports as such, not as zero.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct DistanceSensor {
    pub range_m: f32,
    pub distance_m: Option<f32>,
    /// What the beam hit.
    pub target: Option<Entity>,
    /// The physics time of the positions it measured.
    pub at_s: f64,
}

/// A distance sensor at `origin`, looking along `direction`.
pub fn distance_sensor(
    origin: Vec3,
    direction: Dir3,
    range_m: f32,
    sees: SpatialQueryFilter,
) -> impl Bundle {
    (
        DistanceSensor {
            range_m,
            distance_m: None,
            target: None,
            at_s: f64::NEG_INFINITY,
        },
        RayCaster::new(origin, direction)
            .with_max_distance(range_m)
            .with_max_hits(1)
            .with_query_filter(sees),
    )
}
// ANCHOR_END: distance_sensor

// ANCHOR: light_curtain
/// A measuring light curtain: `beams` parallel beams, `pitch_m` apart along
/// `stack`, each from a sender on one post to its receiver `length_m` away
/// along `across`. Which beams are blocked tells the height and the profile
/// of what passes. At most 64 beams, one bit each, the lowest first.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct LightCurtain {
    /// The sender of the lowest beam, in world coordinates.
    pub first_sender: Vec3,
    pub across: Dir3,
    pub stack: Dir3,
    pub beams: u32,
    pub pitch_m: f32,
    pub length_m: f32,
    pub sees: SpatialQueryFilter,
    /// One bit per beam: set while the beam is blocked.
    pub blocked: u64,
    pub changed_at_s: f64,
}

impl LightCurtain {
    pub fn new(
        first_sender: Vec3,
        across: Dir3,
        stack: Dir3,
        beams: u32,
        pitch_m: f32,
        length_m: f32,
        sees: SpatialQueryFilter,
    ) -> Self {
        assert!((1..=64).contains(&beams), "a curtain has 1 to 64 beams");
        Self {
            first_sender,
            across,
            stack,
            beams,
            pitch_m,
            length_m,
            sees,
            blocked: 0,
            changed_at_s: f64::NEG_INFINITY,
        }
    }

    /// The sender of `beam`, counted from 0 at the lowest.
    pub fn sender(&self, beam: u32) -> Vec3 {
        self.first_sender + self.stack * self.pitch_m * beam as f32
    }

    pub fn is_blocked(&self, beam: u32) -> bool {
        self.blocked & (1 << beam) != 0
    }

    /// The highest blocked beam, if any.
    pub fn highest(&self) -> Option<u32> {
        (self.blocked != 0).then(|| 63 - self.blocked.leading_zeros())
    }
}
// ANCHOR_END: light_curtain

// ANCHOR: scanner
/// A scanning laser, or 2D lidar: a fan of `rays` beams across `up`, from
/// `start_rad` to `end_rad` counterclockwise about `up` from `zero`. A
/// rotating mirror sweeps the fan, so a real scanner measures a sector at a
/// time: `per_step` beams in each physics step (`rays` for a whole fan).
/// `origin`, `zero` and `up` are local to the entity's `Position` and
/// `Rotation` if it has them, as a `RayCaster`'s are, so a scanner on a
/// vehicle (Chapter 12) moves with it.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Scanner {
    pub origin: Vec3,
    pub zero: Dir3,
    pub up: Dir3,
    pub start_rad: f32,
    pub end_rad: f32,
    pub rays: u32,
    pub range_m: f32,
    pub per_step: u32,
    pub sees: SpatialQueryFilter,
    /// The latest range of every beam; `None`: nothing in range.
    pub ranges: Vec<Option<f32>>,
    /// The next beam to cast, and how many sweeps are complete.
    pub next: u32,
    pub sweeps: u32,
}

impl Scanner {
    pub fn new(
        origin: Vec3,
        zero: Dir3,
        up: Dir3,
        (start_rad, end_rad): (f32, f32),
        rays: u32,
        range_m: f32,
        sees: SpatialQueryFilter,
    ) -> Self {
        assert!(rays >= 2, "a fan has at least two beams");
        Self {
            origin,
            zero,
            up,
            start_rad,
            end_rad,
            rays,
            range_m,
            per_step: rays,
            sees,
            ranges: vec![None; rays as usize],
            next: 0,
            sweeps: 0,
        }
    }

    /// The angle of `beam` about `up`, from `zero`.
    pub fn angle(&self, beam: u32) -> f32 {
        let share = beam as f32 / (self.rays - 1) as f32;
        self.start_rad + (self.end_rad - self.start_rad) * share
    }

    /// The local direction of `beam`.
    pub fn direction(&self, beam: u32) -> Vec3 {
        Quat::from_axis_angle(*self.up, self.angle(beam)) * *self.zero
    }
}
// ANCHOR_END: scanner

// ANCHOR: spot_is_free
/// Whether a box of `size`, centered at `center` and turned by `rotation`,
/// overlaps nothing `sees` lets through: the question a feeder or a gripper
/// asks before it sets a part down. Exact for the positions the last step
/// left, and for a body spawned since: Avian adds a collider to its tree as
/// soon as it is inserted.
pub fn spot_is_free(
    spatial: &SpatialQuery,
    size: Vec3,
    center: Vec3,
    rotation: Quat,
    sees: &SpatialQueryFilter,
) -> bool {
    let shape = Collider::cuboid(size.x, size.y, size.z);
    spatial
        .shape_intersections(&shape, center, rotation, sees)
        .is_empty()
}
// ANCHOR_END: spot_is_free

// ANCHOR: ahead
/// A box-shaped body where it stands: its size, the center of its box and
/// its rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxPose {
    pub size: Vec3,
    pub center: Vec3,
    pub rotation: Quat,
}

/// What a box-shaped body would meet first if it moved `gap_m` along
/// `direction`: a cast of its own shape. A body at rest touches what it
/// rests on and what it leans against, and a cast that starts touching hits
/// at once; so the cast uses a copy `slim_m` smaller in every dimension,
/// which clears the belt below and the guides beside, and travels the
/// extra half of `slim_m` ahead. The hit's `distance` is the gap in front
/// of the body itself.
pub fn ahead(
    spatial: &SpatialQuery,
    body: BoxPose,
    direction: Dir3,
    gap_m: f32,
    slim_m: f32,
    sees: &SpatialQueryFilter,
) -> Option<ShapeHitData> {
    let slim = (body.size - Vec3::splat(slim_m)).max(Vec3::splat(0.001));
    let shape = Collider::cuboid(slim.x, slim.y, slim.z);
    let config = ShapeCastConfig::from_max_distance(gap_m + slim_m / 2.0);
    let mut hit = spatial.cast_shape(
        &shape,
        body.center,
        body.rotation,
        direction,
        &config,
        sees,
    )?;
    hit.distance = (hit.distance - slim_m / 2.0).max(0.0);
    Some(hit)
}
// ANCHOR_END: ahead

/// The sensors read after the physics step, and after Avian has cast its
/// `RayCaster`s.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SensingSystems;

// ANCHOR: plugin
/// Reads the sensors of this module after every physics step. Requires
/// `PhysicsPlugins`, whose `SpatialQueryPlugin` casts the `RayCaster`s.
pub struct SensingPlugin;

impl Plugin for SensingPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedPostUpdate,
            SensingSystems
                .after(PhysicsSystems::Writeback)
                .after(SpatialQuerySystems),
        )
        .add_systems(
            FixedPostUpdate,
            (
                read_ray_barriers,
                read_distance_sensors,
                read_curtains,
                sweep_scanners,
            )
                .in_set(SensingSystems),
        );
    }
}
// ANCHOR_END: plugin

// ANCHOR: read_ray_barriers
/// A beam barrier's level, from its caster's hits.
fn read_ray_barriers(
    physics: Res<Time<Physics>>,
    mut barriers: Query<(&mut RayBarrier, &RayHits)>,
) {
    let now = physics.elapsed_secs_f64();
    for (mut barrier, hits) in &mut barriers {
        let interrupted = !hits.is_empty();
        if interrupted != barrier.interrupted {
            barrier.interrupted = interrupted;
            barrier.changed_at_s = now;
            if interrupted {
                barrier.edges += 1;
            }
        }
    }
}
// ANCHOR_END: read_ray_barriers

fn read_distance_sensors(
    physics: Res<Time<Physics>>,
    mut sensors: Query<(&mut DistanceSensor, &RayHits)>,
) {
    let now = physics.elapsed_secs_f64();
    for (mut sensor, hits) in &mut sensors {
        let first = hits.iter().min_by(|a, b| a.distance.total_cmp(&b.distance));
        sensor.distance_m = first.map(|hit| hit.distance);
        sensor.target = first.map(|hit| hit.entity);
        sensor.at_s = now;
    }
}

// ANCHOR: read_curtains
/// Every beam of every curtain, on demand: one ray each.
fn read_curtains(
    physics: Res<Time<Physics>>,
    spatial: SpatialQuery,
    mut curtains: Query<&mut LightCurtain>,
) {
    let now = physics.elapsed_secs_f64();
    for mut curtain in &mut curtains {
        let mut blocked = 0u64;
        for beam in 0..curtain.beams {
            let hit = spatial.cast_ray(
                curtain.sender(beam),
                curtain.across,
                curtain.length_m,
                true,
                &curtain.sees,
            );
            if hit.is_some() {
                blocked |= 1 << beam;
            }
        }
        if blocked != curtain.blocked {
            curtain.blocked = blocked;
            curtain.changed_at_s = now;
        }
    }
}
// ANCHOR_END: read_curtains

// ANCHOR: sweep_scanners
/// The next sector of every scanner, from where its body is now.
fn sweep_scanners(
    spatial: SpatialQuery,
    mut scanners: Query<(&mut Scanner, Option<&Position>, Option<&Rotation>)>,
) {
    for (mut scanner, position, rotation) in &mut scanners {
        let rotation = rotation.map_or(Quat::IDENTITY, |r| r.0);
        let origin = position.map_or(Vec3::ZERO, |p| p.0) + rotation * scanner.origin;
        for _ in 0..scanner.per_step.min(scanner.rays) {
            let beam = scanner.next;
            let direction = Dir3::new(rotation * scanner.direction(beam))
                .expect("a rotated unit vector");
            let hit = spatial.cast_ray(
                origin,
                direction,
                scanner.range_m,
                true,
                &scanner.sees,
            );
            scanner.ranges[beam as usize] = hit.map(|hit| hit.distance);
            scanner.next = (beam + 1) % scanner.rays;
            if scanner.next == 0 {
                scanner.sweeps += 1;
            }
        }
    }
}
// ANCHOR_END: sweep_scanners
