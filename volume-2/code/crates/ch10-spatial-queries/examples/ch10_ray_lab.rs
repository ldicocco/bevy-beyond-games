// harness: headless timeout=180
//! What spatial queries answer, and when: six small experiments.
//!
//! 1. A beam barrier (a ray) and Chapter 8's barrier (a sensor collider) on
//!    the same part: which step each switches in, and the time it stamps.
//! 2. What a ray hits: sensors, disabled bodies, held parts; filters.
//! 3. A part set down at a belt's entry: when a shape query sees it, and
//!    when a sensor collider does.
//! 4. A part at rest against a stop: what lies ahead of it, cast as itself
//!    and as a slimmer copy.
//! 5. The cost of rays: `RayCaster` components and on-demand casts, and
//!    whether the two agree.
//! 6. A pointer's ray against a detailed part: its triangles, or its
//!    collider.
//!
//! Run with: `cargo run -p ch10-spatial-queries --example ch10_ray_lab`

use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::camera::primitives::MeshAabb;
use bevy::picking::mesh_picking::ray_cast::{
    MeshRayCast, MeshRayCastSettings, RayCastVisibility,
};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch10_spatial_queries::{
    BELT_TOP, Look, PartKind, fixture, headless_app, part, straight_belt,
};
use rand::{RngExt, SeedableRng};
use twin2_physics::flow::{Barrier, FlowLayer, barrier};
use twin2_physics::sensing::{
    BoxPose, RayBarrier, SensingSystems, ahead, ray_barrier, spot_is_free,
};

const HOUSING: PartKind = PartKind::Housing;

fn main() {
    beam_race();
    what_a_ray_sees();
    set_down();
    what_lies_ahead();
    ray_costs();
    pointer_ray();
}

/// One fixed step per `app.update()`, after the app is built.
fn stepped(mut app: App) -> App {
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app
}

fn mid_height() -> f32 {
    BELT_TOP + HOUSING.size().y / 2.0
}

// ---------------------------------------------------------------------------
// 1. A beam and a sensor collider

#[derive(Component)]
struct Tracked;

/// After a step: the time, the part's front and back, and whether the ray
/// and the collider are interrupted.
#[derive(Clone, Copy)]
struct Row {
    time_s: f64,
    front: f32,
    back: f32,
    ray: bool,
    collider: bool,
}

/// One row per step, the first step first.
#[derive(Resource, Default)]
struct Rows(Vec<Row>);

// ANCHOR: beam_race
const BEAM_X: f32 = 0.8;

fn beam_race() {
    let mut app = stepped(headless_app());
    app.init_resource::<Rows>()
        .init_resource::<Stamps>()
        .add_systems(FixedPostUpdate, record_beams.after(SensingSystems));
    let world = app.world_mut();
    let mut commands = world.commands();
    straight_belt(&mut commands, "belt", (-0.2, 2.2), 0.0, 0.14, 0.3);
    let y = mid_height();
    commands.spawn((
        part(
            HOUSING,
            "part".into(),
            Vec3::new(0.2, y, 0.0),
            Quat::IDENTITY,
        ),
        Tracked,
    ));
    // Chapter 8's barrier, a box 1 cm thick, and a beam through its middle.
    commands.spawn(barrier(
        Vec3::new(0.01, 0.01, 0.12),
        Vec3::new(BEAM_X, y, 0.0),
        Quat::IDENTITY,
    ));
    commands.spawn(ray_barrier(
        Vec3::new(BEAM_X, y, -0.10),
        Vec3::new(BEAM_X, y, 0.10),
        FlowLayer::sees_parts(),
    ));
    world.flush();
    for _ in 0..240 {
        app.update();
    }
    // ANCHOR_END: beam_race
    let rows = app.world().resource::<Rows>().0.clone();
    println!("-- one part at 0.3 m/s through a beam at x = {BEAM_X:.3} m (64 Hz)");
    println!("step  time [s]   front    back    ray  collider");
    // The steps in which a barrier switched, and the steps around them.
    let changed = |k: usize| {
        k > 0
            && (rows[k].ray != rows[k - 1].ray
                || rows[k].collider != rows[k - 1].collider)
    };
    for (k, row) in rows.iter().enumerate() {
        if (k.saturating_sub(1)..=k + 1).any(|j| j < rows.len() && changed(j)) {
            let yes = |b: bool| if b { "yes" } else { "no" };
            println!(
                "{:>4}  {:>8.4}  {:.4}  {:.4}  {:>4}  {:>8}",
                k + 1,
                row.time_s,
                row.front,
                row.back,
                yes(row.ray),
                yes(row.collider)
            );
        }
    }
    // When the part really crossed the beam: between the two steps around
    // each edge, at the belt's constant speed.
    let crossing = |edge: f32| {
        let k = rows.iter().position(|r| r.front + edge >= BEAM_X).unwrap();
        let (before, after) = (rows[k - 1], rows[k]);
        let share = (BEAM_X - edge - before.front) / (after.front - before.front);
        before.time_s + (after.time_s - before.time_s) * f64::from(share)
    };
    let (front, back) = (crossing(0.0), crossing(-HOUSING.size().x));
    println!(
        "the front reached the beam at {front:.4} s, the back left it at {back:.4} s"
    );
    let stamps = app.world().resource::<Stamps>();
    for (label, [up, down]) in [("ray", stamps.ray), ("collider", stamps.collider)] {
        println!(
            "  {label:<8} stamped {up:.4} s ({:+5.1} ms) and {down:.4} s ({:+5.1} ms)",
            (up - front) * 1000.0,
            (down - back) * 1000.0
        );
    }
}

/// The times each barrier stamped on its rising and its falling edge.
#[derive(Resource, Default)]
struct Stamps {
    ray: [f64; 2],
    collider: [f64; 2],
}

fn record_beams(
    physics: Res<Time<Physics>>,
    part: Single<&Position, With<Tracked>>,
    ray: Single<&RayBarrier>,
    collider: Single<&Barrier>,
    mut rows: ResMut<Rows>,
    mut stamps: ResMut<Stamps>,
) {
    let edge = |interrupted: bool| usize::from(!interrupted);
    stamps.ray[edge(ray.interrupted)] = ray.changed_at_s;
    stamps.collider[edge(collider.interrupted)] = collider.changed_at_s;
    let center = part.x;
    let half = HOUSING.size().x / 2.0;
    rows.0.push(Row {
        time_s: physics.elapsed_secs_f64(),
        front: center + half,
        back: center - half,
        ray: ray.interrupted,
        collider: collider.interrupted,
    });
}

// ---------------------------------------------------------------------------
// 2. What a ray sees

// ANCHOR: what_a_ray_sees
fn what_a_ray_sees() {
    let mut app = stepped(headless_app());
    let world = app.world_mut();
    let mut commands = world.commands();
    // A belt at rest, and things in a row on it.
    straight_belt(&mut commands, "belt", (-0.2, 2.2), 0.0, 0.14, 0.0);
    let y = mid_height();
    let at = |x: f32| Vec3::new(x, y, 0.0);
    commands.spawn((
        Name::new("barrier (a sensor)"),
        barrier(Vec3::new(0.01, 0.01, 0.12), at(0.3), Quat::IDENTITY),
    ));
    let mut place = |name: &str, x: f32| {
        commands
            .spawn(part(HOUSING, name.into(), at(x), Quat::IDENTITY))
            .id()
    };
    let disabled = place("part, body disabled", 0.6);
    let no_collider = place("part, collider disabled", 0.9);
    place("part", 1.2);
    let held = place("part, held", 1.5);
    commands.entity(disabled).insert(RigidBodyDisabled);
    commands.entity(no_collider).insert(ColliderDisabled);
    commands.entity(held).insert(FlowLayer::held());
    commands.spawn(fixture(
        "stop",
        Vec3::new(0.02, 0.10, 0.14),
        at(2.21),
        Quat::IDENTITY,
        0.15,
        Look::Steel,
    ));
    world.flush();
    app.update();

    let filters = [
        ("all layers", SpatialQueryFilter::default()),
        ("parts only", FlowLayer::sees_parts()),
    ];
    for (label, filter) in filters {
        let hits = app
            .world_mut()
            .run_system_cached_with(cast_along_belt, filter)
            .unwrap();
        // ANCHOR_END: what_a_ray_sees
        if label == "all layers" {
            println!("-- a ray along the belt at mid-height, `ray_hits` (10 at most)");
            let order: Vec<_> = hits.iter().map(|(_, d)| format!("{d:.2}")).collect();
            println!("  in the order returned: {}", order.join(", "));
        }
        let mut sorted = hits.clone();
        sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let list: Vec<_> = sorted
            .iter()
            .map(|(name, d)| format!("{name} {d:.3}"))
            .collect();
        println!("  {label}: {}", list.join("; "));
    }
    // Solid or hollow: a ray that starts inside a part.
    for solid in [true, false] {
        let hit = app
            .world_mut()
            .run_system_cached_with(cast_from_inside, solid)
            .unwrap();
        println!(
            "  from inside the part at x = 1.2, solid: {solid:<5} -> {}",
            hit.map_or("no hit".into(), |d| format!("hit at {d:.3} m"))
        );
    }
}

fn cast_along_belt(
    In(filter): In<SpatialQueryFilter>,
    spatial: SpatialQuery,
    names: Query<&Name>,
) -> Vec<(String, f32)> {
    let origin = Vec3::new(-0.1, mid_height(), 0.0);
    spatial
        .ray_hits(origin, Dir3::X, 3.0, 10, true, &filter)
        .into_iter()
        .map(|hit| (names.get(hit.entity).unwrap().to_string(), hit.distance))
        .collect()
}

fn cast_from_inside(In(solid): In<bool>, spatial: SpatialQuery) -> Option<f32> {
    let origin = Vec3::new(1.2, mid_height(), 0.0);
    spatial
        .cast_ray(origin, Dir3::X, 3.0, solid, &FlowLayer::sees_parts())
        .map(|hit| hit.distance)
}

// ---------------------------------------------------------------------------
// 3. A part set down at the entry

#[derive(Resource, Default)]
struct SetDown {
    step: u32,
    placed_at: Option<u32>,
    query_saw: Option<u32>,
    barrier_saw: Option<u32>,
}

#[derive(Component)]
struct EntryBarrier;

const ENTRY: Vec3 = Vec3::new(0.0, 0.0, 0.0);

fn entry_center() -> Vec3 {
    ENTRY + Vec3::Y * mid_height()
}

fn set_down() {
    let mut app = stepped(headless_app());
    app.init_resource::<SetDown>()
        .add_systems(FixedUpdate, (place_once, look_at_entry).chain());
    let world = app.world_mut();
    let mut commands = world.commands();
    straight_belt(&mut commands, "belt", (-0.2, 2.2), 0.0, 0.14, 0.3);
    commands.spawn((
        EntryBarrier,
        barrier(
            HOUSING.size() + Vec3::new(0.02, -0.07, 0.0),
            entry_center(),
            Quat::IDENTITY,
        ),
    ));
    world.flush();
    for _ in 0..20 {
        app.update();
    }
    let s = app.world().resource::<SetDown>();
    let after = |seen: Option<u32>| match seen.zip(s.placed_at) {
        Some((seen, placed)) if seen == placed => "in the same tick".to_string(),
        Some((seen, placed)) if seen == placed + 1 => "in the next tick".to_string(),
        Some((seen, placed)) => format!("{} ticks later", seen - placed),
        None => "never".to_string(),
    };
    println!("-- a part set down at a belt's entry: when is the spot taken?");
    println!("  spot_is_free (a shape query): {}", after(s.query_saw));
    println!(
        "  the entry barrier (a sensor collider): {}",
        after(s.barrier_saw)
    );
}

fn place_once(mut s: ResMut<SetDown>, mut commands: Commands) {
    s.step += 1;
    if s.step == 10 {
        s.placed_at = Some(s.step);
        commands.spawn(part(HOUSING, "new".into(), entry_center(), Quat::IDENTITY));
    }
}

// ANCHOR: look_at_entry
/// Runs after `place_once` in the same tick: its commands are applied
/// in between, so the part exists when this system asks.
fn look_at_entry(
    mut s: ResMut<SetDown>,
    spatial: SpatialQuery,
    barrier: Single<&Barrier, With<EntryBarrier>>,
) {
    let free = spot_is_free(
        &spatial,
        HOUSING.size(),
        entry_center(),
        Quat::IDENTITY,
        &FlowLayer::sees_parts(),
    );
    if !free && s.query_saw.is_none() {
        s.query_saw = Some(s.step);
    }
    if barrier.interrupted && s.barrier_saw.is_none() {
        s.barrier_saw = Some(s.step);
    }
}
// ANCHOR_END: look_at_entry

// ---------------------------------------------------------------------------
// 4. What lies ahead

fn what_lies_ahead() {
    let mut app = stepped(headless_app());
    let world = app.world_mut();
    let mut commands = world.commands();
    // Two lanes: a belt at rest with a part in the middle, and a running
    // belt with a stop, against which a part comes to rest.
    let y = mid_height();
    let lanes = [
        ("on a belt at rest", 0.0, 0.0),
        ("against a stop", 0.5, 0.3),
    ];
    for (name, z, speed) in lanes {
        straight_belt(&mut commands, "belt", (-0.2, 1.0), z, 0.14, speed);
        commands.spawn((
            part(HOUSING, name.into(), Vec3::new(0.6, y, z), Quat::IDENTITY),
            Tracked,
        ));
    }
    commands.spawn(fixture(
        "stop",
        Vec3::new(0.02, 0.10, 0.14),
        Vec3::new(1.01, BELT_TOP + 0.05, 0.5),
        Quat::IDENTITY,
        0.15,
        Look::Steel,
    ));
    world.flush();
    // Two seconds: the second part reaches the stop and rests against it.
    for _ in 0..128 {
        app.update();
    }
    println!("-- what lies within 2 cm ahead of a part at rest, a cast of its shape");
    for slim in [0.0, 0.004] {
        let hits = app
            .world_mut()
            .run_system_cached_with(look_ahead, slim)
            .unwrap();
        let label = if slim == 0.0 {
            "its own shape".to_string()
        } else {
            format!("{:.0} mm slimmer", slim * 1000.0)
        };
        for (part, hit) in hits {
            println!(
                "  {label:<14} {part:<18} {}",
                hit.map_or("nothing".into(), |(name, d)| format!("{name} at {d:.4} m"))
            );
        }
    }
}

// ANCHOR: look_ahead
fn look_ahead(
    In(slim): In<f32>,
    spatial: SpatialQuery,
    parts: Query<(Entity, &Name, &Position, &Rotation), With<Tracked>>,
    names: Query<&Name>,
) -> Vec<(String, Option<(String, f32)>)> {
    let size = HOUSING.size();
    let mut found = Vec::new();
    for (entity, name, position, rotation) in &parts {
        // Everything but the part itself.
        let sees = SpatialQueryFilter::from_excluded_entities([entity]);
        let body = BoxPose {
            size,
            center: position.0,
            rotation: rotation.0,
        };
        let hit = ahead(&spatial, body, Dir3::X, 0.02, slim, &sees)
            .map(|hit| (names.get(hit.entity).unwrap().to_string(), hit.distance));
        found.push((name.to_string(), hit));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}
// ANCHOR_END: look_ahead

// ---------------------------------------------------------------------------
// 5. The cost of rays

/// Rays cast by a system, for comparison with the casters.
#[derive(Resource, Default)]
struct OnDemand {
    rays: Vec<(Vec3, Dir3)>,
    measuring: bool,
    spent: Duration,
    disagree: u32,
}

#[derive(Component)]
struct Probe(usize);

fn ray_costs() {
    println!("-- rays per step among 400 moving parts and 40 pillars");
    println!("   rays  RayCaster [us/ray]  on demand [us/ray]  disagree  tick [ms]");
    for rays in [0usize, 100, 1_000, 10_000] {
        let cost = cost_of(rays);
        if rays == 0 {
            println!(
                "  {rays:>5}  {:>18}  {:>18}  {:>8}  {:>9.3}",
                "-", "-", "-", cost.tick_ms
            );
            continue;
        }
        println!(
            "  {rays:>5}  {:>18.3}  {:>18.3}  {:>8}  {:>9.3}",
            cost.casters_us, cost.on_demand_us, cost.disagree, cost.tick_ms
        );
    }
}

struct Cost {
    casters_us: f64,
    on_demand_us: f64,
    disagree: u32,
    tick_ms: f64,
}

// ANCHOR: cost_of
fn cost_of(rays: usize) -> Cost {
    let mut app = stepped(headless_app());
    app.insert_resource(Gravity::ZERO)
        .init_resource::<OnDemand>()
        .add_systems(FixedPostUpdate, cast_on_demand.in_set(SensingSystems));
    let world = app.world_mut();
    let mut rng = chacha20::ChaCha8Rng::seed_from_u64(10);
    let mut commands = world.commands();
    // Parts in rows half a meter apart, all drifting along x at 0.5 m/s,
    // between pillars that stand off their rows.
    for k in 0..400 {
        let center = Vec3::new((k % 20) as f32 * 0.5, 0.0, (k / 20) as f32 * 0.5);
        commands.spawn((
            part(HOUSING, format!("part {k}"), center, Quat::IDENTITY),
            LinearVelocity(Vec3::X * 0.5),
        ));
    }
    for k in 0..40 {
        let center =
            Vec3::new((k % 8) as f32 * 1.2 + 0.6, 0.0, (k / 8) as f32 * 2.0 + 0.2);
        let size = Vec3::new(0.2, 1.0, 0.2);
        commands.spawn(fixture(
            "pillar",
            size,
            center,
            Quat::IDENTITY,
            0.5,
            Look::Frame,
        ));
    }
    // Random horizontal rays across the field, 5 m long, each cast twice:
    // by a `RayCaster` on an entity of its own, and by a system.
    let mut list = Vec::new();
    for k in 0..rays {
        let origin =
            Vec3::new(rng.random_range(0.0..9.5), 0.0, rng.random_range(0.0..9.5));
        let angle: f32 = rng.random_range(0.0..std::f32::consts::TAU);
        let direction = Dir3::new(Vec3::new(angle.cos(), 0.0, angle.sin())).unwrap();
        commands.spawn((
            Probe(k),
            RayCaster::new(origin, direction)
                .with_max_distance(5.0)
                .with_max_hits(1),
        ));
        list.push((origin, direction));
    }
    world.flush();
    world.resource_mut::<OnDemand>().rays = list;
    // Warm up, then measure 64 steps.
    for _ in 0..8 {
        app.update();
    }
    app.world_mut().resource_mut::<OnDemand>().measuring = true;
    let (mut casters, mut tick) = (Duration::ZERO, Duration::ZERO);
    for _ in 0..64 {
        let start = Instant::now();
        app.update();
        tick += start.elapsed();
        casters += app
            .world()
            .resource::<SpatialQueryDiagnostics>()
            .update_ray_casters;
    }
    let s = app.world().resource::<OnDemand>();
    let per_ray =
        |spent: Duration| spent.as_secs_f64() * 1e6 / (64.0 * rays.max(1) as f64);
    Cost {
        casters_us: per_ray(casters),
        on_demand_us: per_ray(s.spent),
        disagree: s.disagree,
        tick_ms: tick.as_secs_f64() * 1000.0 / 64.0,
    }
}

/// Casts the same rays after Avian has cast its `RayCaster`s, and counts
/// the rays whose first hit differs.
fn cast_on_demand(
    spatial: SpatialQuery,
    probes: Query<(&Probe, &RayHits)>,
    mut s: ResMut<OnDemand>,
) {
    if !s.measuring {
        return;
    }
    let start = Instant::now();
    let filter = SpatialQueryFilter::default();
    let hits: Vec<_> = s
        .rays
        .iter()
        .map(|&(origin, direction)| {
            spatial.cast_ray(origin, direction, 5.0, true, &filter)
        })
        .collect();
    s.spent += start.elapsed();
    for (probe, caster_hits) in &probes {
        let mine = hits[probe.0].map(|h| h.entity);
        let theirs = caster_hits.iter().next().map(|h| h.entity);
        if mine != theirs {
            s.disagree += 1;
        }
    }
}
// ANCHOR_END: cost_of

// ---------------------------------------------------------------------------
// 6. A pointer's ray: triangles or a collider

#[derive(Component)]
struct Detailed;

// ANCHOR: pointer_ray
fn pointer_ray() {
    let mut app = stepped(headless_app());
    // A detailed part, as a CAD export would give it: a ball 20 cm across
    // made of 81,920 triangles, with a sphere as its collider.
    let mesh = Sphere::new(0.1).mesh().ico(63).unwrap();
    let triangles = mesh.indices().unwrap().len() / 3;
    let aabb = mesh.get_aabb().unwrap();
    let world = app.world_mut();
    let handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
    world.spawn((
        Detailed,
        Mesh3d(handle),
        aabb,
        // Mesh ray casts look at visibility, which a window would compute.
        Visibility::default(),
        RigidBody::Static,
        Collider::sphere(0.1),
        Transform::default(),
    ));
    app.update();
    let (mesh_us, collider_us) = app
        .world_mut()
        .run_system_cached(time_pointer_rays)
        .unwrap();
    println!("-- a pointer's ray against a part of {triangles} triangles");
    println!("  its triangles (MeshRayCast): {mesh_us:>8.2} us");
    println!("  its collider (SpatialQuery): {collider_us:>8.2} us");
}

/// The median of 101 rays from a camera 1 m away, each way.
fn time_pointer_rays(
    mut meshes: MeshRayCast,
    spatial: SpatialQuery,
    detailed: Query<(), With<Detailed>>,
) -> (f64, f64) {
    let ray = Ray3d::new(Vec3::new(-1.0, 0.03, 0.02), Dir3::X);
    // Headless: no camera decides what is visible, so cast against all.
    let filter = |entity| detailed.contains(entity);
    let settings = MeshRayCastSettings::default()
        .with_filter(&filter)
        .with_visibility(RayCastVisibility::Any);
    let median = |mut cast: Box<dyn FnMut() -> bool + '_>| {
        let mut samples: Vec<f64> = (0..101)
            .map(|_| {
                let start = Instant::now();
                assert!(cast(), "the ray hits the part");
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        samples.sort_by(f64::total_cmp);
        samples[50]
    };
    let filter = SpatialQueryFilter::default();
    let on_mesh = median(Box::new(|| !meshes.cast_ray(ray, &settings).is_empty()));
    let on_collider = median(Box::new(|| {
        spatial
            .cast_ray(ray.origin, ray.direction, 10.0, true, &filter)
            .is_some()
    }));
    (on_mesh, on_collider)
}
// ANCHOR_END: pointer_ray
