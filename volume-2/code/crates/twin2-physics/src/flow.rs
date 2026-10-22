//! Building blocks of material flow (Volume 2, Chapter 8): belts that carry
//! parts by moving their surface, and light barriers as sensor colliders.
//! They know nothing about the twin: the chapter's examples use them, and so
//! does the twin's physical transport.
//!
//! A belt moves its surface through a collision hook, and Avian takes one
//! set of hooks per app, which a plugin cannot add on your behalf. Build the
//! physics plugins with them, then add [`FlowPlugin`]:
//!
//! ```ignore
//! app.add_plugins((
//!     PhysicsPlugins::default().with_collision_hooks::<BeltHooks>(),
//!     FlowPlugin,
//! ));
//! ```

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

// ANCHOR: layers
/// The collision layers of material flow. Two colliders interact only if
/// each one's memberships meet the other's filters.
#[derive(PhysicsLayer, Clone, Copy, Debug, Default)]
pub enum FlowLayer {
    /// Belts, guides, stops, frames and the floor: Avian's default layer.
    #[default]
    Fixture,
    /// Parts, which touch everything.
    Part,
    /// Barriers, which see parts and nothing else.
    Barrier,
    /// A part held by a gripper (Chapter 9): it touches what a part
    /// touches, but not the gripper's cup, and barriers do not see it.
    Held,
    /// The twin's stations as bodies (Chapter 10): queries and picking see
    /// them, nothing collides with them.
    Station,
    /// Vehicles (Chapter 12): kinematic bodies that push parts they meet,
    /// and that scanners see.
    Vehicle,
}

impl FlowLayer {
    /// The layers of a part.
    pub fn part() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Part, LayerMask::ALL)
    }

    /// The layers of a part held by a gripper (Chapter 9).
    pub fn held() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Held, [FlowLayer::Fixture, FlowLayer::Part])
    }

    /// The layers of a barrier: a member of its own layer, looking at parts.
    pub fn barrier() -> CollisionLayers {
        CollisionLayers::new(FlowLayer::Barrier, FlowLayer::Part)
    }
}
// ANCHOR_END: layers

// ANCHOR: belt
/// A belt: the top surface of this body moves at `speed` (m/s) along the
/// body's local `x` axis and carries what rests on it by friction. The body
/// itself stays where it is; usually it is `RigidBody::Static`.
///
/// Spawn it in one bundle with its collider. Avian reads the collider's
/// hook flags when it adds the collider to its tree, and in Avian 0.8,
/// inserting `ActiveCollisionHooks` later updates only the pair filter: a
/// belt added to an existing collider would never move.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(ActiveCollisionHooks::MODIFY_CONTACTS)]
pub struct Belt {
    pub speed: f32,
}

/// The collision hooks that move the surfaces of belts. Read-only access
/// only: Avian may call hooks from several threads at once.
#[derive(SystemParam)]
pub struct BeltHooks<'w, 's> {
    belts: Query<'w, 's, (&'static Belt, &'static Rotation)>,
}

impl CollisionHooks for BeltHooks<'_, '_> {
    /// Called in the narrow phase for every contact pair with a belt, after
    /// the contacts are found and before the solver uses them.
    fn modify_contacts(&self, contacts: &mut ContactPair, _: &mut Commands) -> bool {
        // A manifold's `tangent_velocity` is the second collider's surface
        // velocity relative to the first's.
        let (belt, rotation, sign) =
            if let Ok((belt, rotation)) = self.belts.get(contacts.collider2) {
                (belt, rotation, 1.0)
            } else if let Ok((belt, rotation)) = self.belts.get(contacts.collider1) {
                (belt, rotation, -1.0)
            } else {
                return true;
            };
        let surface = sign * belt.speed * (rotation.0 * Vec3::X);
        for manifold in &mut contacts.manifolds {
            manifold.tangent_velocity = surface;
        }
        // Keep the contact.
        true
    }
}
// ANCHOR_END: belt

// ANCHOR: barrier
/// A light barrier, or a proximity switch: a sensor collider across the
/// path of the parts. Parts pass through it untouched; its state follows the
/// contacts Avian found in the last physics step. Give it the layers of
/// [`FlowLayer::barrier`] explicitly (or spawn it with [`barrier`]): a
/// required component only fills a gap, and `Collider` already requires
/// the default layers.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(Sensor, CollisionEventsEnabled, CollidingEntities)]
pub struct Barrier {
    /// At least one part is inside: the beam is interrupted.
    pub interrupted: bool,
    /// When `interrupted` last changed, on the physics clock, in seconds.
    pub changed_at_s: f64,
    /// Rising edges so far. Parts that touch each other interrupt the beam
    /// once: a barrier counts gaps, not parts.
    pub edges: u32,
}

impl Default for Barrier {
    fn default() -> Self {
        Self {
            interrupted: false,
            changed_at_s: f64::NEG_INFINITY,
            edges: 0,
        }
    }
}

/// A barrier of `size` (a thin box across the parts' path) at `center`.
pub fn barrier(size: Vec3, center: Vec3, rotation: Quat) -> impl Bundle {
    (
        Barrier::default(),
        FlowLayer::barrier(),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        Transform::from_translation(center).with_rotation(rotation),
    )
}
// ANCHOR_END: barrier

// ANCHOR: contacts_time
/// The time the contacts of the last physics step describe. Avian finds
/// contacts before the solver moves the bodies, so they belong to the
/// positions at the start of the step, one step before the clock's time.
pub fn contacts_time(physics: &Time<Physics>) -> f64 {
    physics.elapsed_secs_f64() - physics.delta_secs_f64()
}
// ANCHOR_END: contacts_time

/// The systems of material flow.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlowSystems {
    /// `FixedPostUpdate`, just before the step: a belt that changed speed
    /// makes the solver see it.
    Restart,
    /// `FixedPostUpdate`, after the step: the barriers follow the contacts.
    Barriers,
}

/// Belts and barriers. Requires `PhysicsPlugins` built with
/// [`BeltHooks`].
pub struct FlowPlugin;

impl Plugin for FlowPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedPostUpdate,
            FlowSystems::Restart.in_set(PhysicsSystems::First),
        )
        .configure_sets(
            FixedPostUpdate,
            FlowSystems::Barriers.after(PhysicsSystems::StepSimulation),
        )
        .add_systems(
            FixedPostUpdate,
            (
                restart_belt_contacts.in_set(FlowSystems::Restart),
                read_barriers.in_set(FlowSystems::Barriers),
            ),
        );
    }
}

// ANCHOR: restart_belt_contacts
/// Makes a belt's new speed reach everything on it. Avian calls the hooks
/// only for contacts it computes afresh: the contacts of a body that has
/// hardly moved since the last step are reused as they were (contact
/// recycling), and a sleeping body is not simulated at all. A part at rest
/// on a belt, against a stop or on a stopped belt, would keep the surface
/// speed it had when it came to rest. So a belt that changes speed drops
/// the cached contacts of its pairs and wakes the bodies it carries.
fn restart_belt_contacts(
    belts: Query<Entity, Changed<Belt>>,
    mut graph: ResMut<ContactGraph>,
    sleeping: Query<(), With<Sleeping>>,
    mut commands: Commands,
) {
    for belt in &belts {
        let edges: Vec<_> = graph
            .contact_edges_with(belt)
            .map(|edge| (edge.id, [edge.body1, edge.body2]))
            .collect();
        for (id, bodies) in edges {
            if let Some((_, pair)) = graph.get_mut_by_id(id) {
                pair.recycling_cache = None;
            }
            for body in bodies.into_iter().flatten() {
                if sleeping.contains(body) {
                    commands.queue(WakeBody(body));
                }
            }
        }
    }
}
// ANCHOR_END: restart_belt_contacts

// ANCHOR: read_barriers
/// The barriers follow the parts inside them, from the contacts of the step
/// that just ran. A level, not an edge: whatever happened to the events, the
/// barrier is right after every step.
fn read_barriers(
    physics: Res<Time<Physics>>,
    mut barriers: Query<(&mut Barrier, &CollidingEntities)>,
) {
    let seen_at = contacts_time(&physics);
    for (mut barrier, inside) in &mut barriers {
        let interrupted = !inside.is_empty();
        if interrupted != barrier.interrupted {
            barrier.interrupted = interrupted;
            barrier.changed_at_s = seen_at;
            if interrupted {
                barrier.edges += 1;
            }
        }
    }
}
// ANCHOR_END: read_barriers
