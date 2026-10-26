//! What the server and its clients agree on: which components travel, and
//! the command messages. `replication_rules` runs identically on both
//! sides, since both must register the same rules in the same order.
//!
//! Volume 2's model types derive `Reflect`, not serde's traits, and its
//! crates stay as released. So they travel through reflection: a typed
//! reflection serializer writes a component with postcard, and the client
//! builds it back from the type registry and maps the entities it names
//! (refactoring 5 gave every `Entity` field `#[entities]`). This volume's
//! own components, and Bevy's `Name`, derive serde and travel as they are.

use std::any::TypeId;
use std::time::Duration;

use bevy::prelude::*;
use bevy::reflect::serde::{TypedReflectDeserializer, TypedReflectSerializer};
use bevy::time::common_conditions::on_real_timer;
use bevy_replicon::bytes::Bytes;
use bevy_replicon::postcard;
use bevy_replicon::postcard_utils::{BufFlavor, ExtendMutFlavor};
use bevy_replicon::prelude::*;
use bevy_replicon::server::increment_tick;
use bevy_replicon::shared::replication::registry::ctx::{SerializeCtx, WriteCtx};
use bevy_replicon::shared::replication::registry::receive_fns::MutWrite;
use bevy_replicon::shared::replication::registry::rule_fns::RuleFns;
use bevy_replicon_renet2::RepliconRenetPlugins;
use serde::Serialize;
use serde::de::DeserializeSeed;
use twin2_commands::prelude::*;
use twin2_core::prelude::*;

// ANCHOR: reflect_fns
/// Serializes a component through its reflection.
fn serialize_reflect<C: Component + Reflect>(
    ctx: &mut SerializeCtx,
    component: &C,
    message: &mut Vec<u8>,
) -> Result<()> {
    let mut serializer = postcard::Serializer {
        output: ExtendMutFlavor::new(message),
    };
    let registry = ctx.type_registry.read();
    TypedReflectSerializer::new(component.as_partial_reflect(), &registry)
        .serialize(&mut serializer)?;
    Ok(())
}

/// Builds a component back from the type registry, and maps the server's
/// entities it names to this client's.
fn deserialize_reflect<C: Component + FromReflect + TypePath>(
    ctx: &mut WriteCtx,
    message: &mut Bytes,
) -> Result<C> {
    let value = {
        let registry = ctx.type_registry.read();
        let registration = registry
            .get(TypeId::of::<C>())
            .ok_or_else(|| format!("{} is not registered", C::type_path()))?;
        let mut deserializer =
            postcard::Deserializer::from_flavor(BufFlavor::new(message));
        TypedReflectDeserializer::new(registration, &registry)
            .deserialize(&mut deserializer)?
    };
    let mut component = C::from_reflect(&*value)
        .ok_or_else(|| format!("{} does not match its reflection", C::type_path()))?;
    C::map_entities(&mut component, ctx);
    Ok(component)
}

/// Replicates one of Volume 2's model components through reflection.
fn replicate_reflect<C>(app: &mut App) -> &mut App
where
    C: Component<Mutability: MutWrite<C>> + Reflect + FromReflect + TypePath,
{
    app.replicate_with(RuleFns::<C>::new(
        serialize_reflect::<C>,
        deserialize_reflect::<C>,
    ))
}
// ANCHOR_END: reflect_fns

// ANCHOR: rules
/// The replication rules: which components travel. The line's state, every
/// station, every conveyor with its load, and the parts: in the discrete
/// mode, a part's position follows from its conveyor's load and the clock
/// (decision 20), so nothing else needs to travel. In the physical mode, a
/// part's transform travels too, and clients play it back smoothly.
pub fn replication_rules(app: &mut App) {
    // The line entity (refactoring 10).
    replicate_reflect::<ProductionLine>(app);
    replicate_reflect::<RunState>(app);
    replicate_reflect::<SimSpeed>(app);
    replicate_reflect::<SimClock>(app);
    replicate_reflect::<LineRun>(app);
    replicate_reflect::<LineKpis>(app);
    replicate_reflect::<AlarmLog>(app);
    // The stations, related to the line.
    replicate_reflect::<Station>(app);
    replicate_reflect::<StationOf>(app);
    replicate_reflect::<StationStatus>(app);
    replicate_reflect::<StationParams>(app);
    replicate_reflect::<StationStats>(app);
    replicate_reflect::<WorkSlot>(app);
    replicate_reflect::<Placement>(app);
    // The conveyors, related to their stations, and the parts.
    replicate_reflect::<Conveyor>(app);
    replicate_reflect::<Transport>(app);
    replicate_reflect::<FromStation>(app);
    replicate_reflect::<ToStation>(app);
    replicate_reflect::<Part>(app);
    // Names, and this volume's components, with serde.
    app.replicate::<Name>()
        .replicate::<LineControl>()
        .replicate::<StationAlarm>()
        .replicate_filtered::<Transform, With<Part>>();
}
// ANCHOR_END: rules

/// Replication updates per second of real time: the twin speeds up its
/// virtual time, which must not speed up the network (Chapter 15).
pub const RATE_HZ: f64 = 10.0;

// ANCHOR: protocol
/// Replicon on renet2, the rules and the command messages: what both sides
/// add.
pub struct TwinProtocolPlugin;

impl Plugin for TwinProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            RepliconPlugins
                .set(RepliconSharedPlugin {
                    // The server authorizes a client once it knows who it is.
                    auth_method: AuthMethod::Custom,
                })
                .set(ServerPlugin {
                    // No tick schedule: the real-time timer below ticks.
                    tick_schedule: None,
                    ..default()
                }),
        )
        .add_plugins(RepliconRenetPlugins);
        replication_rules(app);
        app.add_mapped_client_message::<CommandRequest>(Channel::Ordered)
            .add_server_message::<CommandReply>(Channel::Ordered);
        let period = Duration::from_secs_f64(1.0 / RATE_HZ);
        app.add_systems(
            PostUpdate,
            increment_tick
                .run_if(on_real_timer(period))
                .before(ServerSystems::Send),
        );
    }
}
// ANCHOR_END: protocol
