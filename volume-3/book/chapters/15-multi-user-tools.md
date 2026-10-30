# Chapter 15 · Multi-User Tools

A twin rarely has one user. A shift supervisor keeps the line on the control room's
large screen, a maintenance engineer stands at the mill with a tablet, a planner checks
whether tonight's order fits, an automation engineer changes a cycle time from a laptop.
They all need *the same* running twin. Four copies, each with its own random draws,
would drift apart within minutes, and nobody could say which one was right.

So one process runs the twin and decides what happens: the **authority**. Everyone else
is a client that shows the authority's state and asks it to do things. Volume 1, Chapter
17 let other programs into a running twin through the Bevy Remote Protocol, and for one
dashboard or one script that is often enough. This chapter goes further: clients that
hold a mirrored copy of the world, keep it current from a stream of changes, and run
their own Bevy views on it as if the model were local, while the authority checks every
command against who sent it.

Two crates do this for Bevy 0.20, and they turned out to be less different than their
names suggest. `bevy_replicon` replicates and leaves the network to a separate transport
crate; lightyear is a complete networking stack, and since its 0.30 release its
replication *is* Replicon. The chapter builds one line, one set of clients and one set
of commands, runs them over both, and measures what differs. The trial settles which
stack this volume's twin uses.

**In this chapter you will learn:**

- where the Bevy Remote Protocol stops serving several users, and what replication adds
- how Replicon mirrors a world: rules, markers, entity mapping, and a replication tick
  that is not the simulation's step
- why clients need the model's types but must not run its simulation
- how a connection carries an identity, and how the authority checks every command
  against it
- what a client should compute itself, and what it must receive
- how to show a physics simulation on several screens while only one process runs it,
  with interpolation built by hand and built in
- how lightyear relates to Replicon, and which stack fits a twin

## What BRP already gives you

Volume 1, Chapter 17 exposed the twin's world over JSON-RPC: several programs, in any
language, can query entities, call the custom `twin/kpis` method and watch changes. For a
Grafana panel, a notebook or a test harness, that is the right tool, and Chapter 6
added the developer side of it.

It stops where an operator tool begins. A BRP client receives JSON, not entities, and
must rebuild and resynchronize a world to draw the line in 3D. BRP does not know who is
asking, so Volume 1's read-only mode is all or nothing. And nothing helps with motion
between two answers. Replication solves these problems.

| | BRP (Volume 1, Chapter 17) | Replication |
|---|---|---|
| A client holds | query results, as JSON | a mirrored world of entities |
| Client language | any | Rust and Bevy, with the server's types |
| Updates | polling or watching | a stream of changes at a set rate |
| Who may do what | everyone, or read-only for all | decided by the server, per client |
| Motion between updates | up to the client | interpolation |

## Replication: a mirrored world

If you know databases, the model is familiar: the server is the primary, each client a
read replica fed by a change stream. The server marks which entities and components
travel and, at each replication tick, sends what changed since the client last
confirmed. The client spawns its own entities for them, and its 3D view, panels and
inspector run on those entities with ordinary queries.

Replication flows one way. A client that wants something changed, such as pausing the
line or raising its speed, sends a message; the server decides whether to apply it, and
the result comes back through replication like any other change. For a twin this
*server authority* is a requirement, not an option: the model's state is a record of
what happened, and only one process may write it.

![One authority, several clients. The authority runs the line and applies the commands it accepts; every client mirrors the model through replication and runs no tick of its own. An operator's desk sends requests and waits for replies; the viewer only watches.](../images/ch15-session.svg)

## Two crates, one replication engine

**Replicon** (`bevy_replicon` 0.45.4) is server-authoritative replication and nothing
else. It decides what to send and applies what it receives; it has no sockets. A
*messaging backend* moves its bytes: `bevy_replicon_renet2` (renet2: reliability
channels and netcode.io's authenticated, encrypted connections, over UDP or, behind
features, WebTransport and WebSockets) and
`bevy_replicon_quinnet` (QUIC, which always encrypts with TLS) were both released for
Bevy 0.20, and `bevy_replicon_example_backend` serves tests and examples only. Replicon
0.45.0 followed Bevy 0.20 by three days.

**Lightyear** (0.31.0, 21 October 2026, thirteen days after Bevy 0.20) is a networking
stack in the shape of Bevy: servers, clients and every connection are entities, with
transport, messages, time synchronization between peers, client-side prediction with
rollback, interpolation, input networking and Avian integration as plugins. Its own
transports go from UDP to WebTransport, WebSockets and Steam. And its 0.30 release
replaced its replication with Replicon: lightyear's `Replicate` component configures
Replicon's visibility, its prediction and interpolation are Replicon *receive markers*,
and its transport carries Replicon's three replication channels. The two crates you
might compare are, for replication, one crate with two front ends.

![The two stacks. With Replicon, a backend crate connects Replicon's channels to renet2's, which runs over netcode and UDP. With lightyear, Replicon does the replication underneath lightyear's links, messages and timelines, and lightyear's own transport carries its channels.](../images/ch15-stacks.svg)

So the choice is not between two replication designs. It is between Replicon with a
transport, where the application adds what it needs on top, and Replicon inside a stack
that brings prediction, synchronized timelines and its own transports. This chapter's
crate, `code/crates/ch15-multi-user/`, uses both, as Chapter 5 used both input crates:

```toml
# Replication, and the two transports released for Bevy 0.20. renet2's UDP
# socket is behind `native_transport`.
bevy_replicon = "0.45.4"
bevy_replicon_renet2 = { version = "1.0.0", features = ["native_transport"] }
bevy_replicon_quinnet = "0.21.0"
# Only for quinnet's configuration types. Its default features would switch
# on `recv_channels` for the backend too, which then drops every message on
# a channel it does not configure: the same features as the backend.
bevy_quinnet = { version = "0.22.0", default-features = false, features = [
    "client",
    "server",
    "shared-client-id",
] }
# The comparison: lightyear 0.31, its release for Bevy 0.20, without
# prediction (a twin's clients predict nothing), over UDP with netcode.
lightyear = { version = "0.31.0", default-features = false, features = [
    "std",
    "client",
    "server",
    "replication",
    "interpolation",
    "netcode",
    "udp",
] }
```

## The line, shared by both sides

A client needs to know what a `Station` or a `Conveyor` is, to deserialize them and let
its view query them, but it must not run the tick: its own random draws and transfers
would fight every update from the server. The chapter's line, in `src/model.rs`, has the
shape of Volume 2's twin: four stations, three conveyors, parts and alarms, with
line-wide state on the line entity (Volume 2's refactoring 10), because replication
works on entities and their components:

```rust
/// The line entity. Its other components hold the line-wide state that
/// Volume 1 kept in resources: replication works on entities, so a client
/// mirrors these with the rest of the world.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(RunState, SimSpeed, SimClock, LineKpis, LineControl, ModelEntity)]
pub struct Line {
    pub name: String,
}

/// Whether the line runs. Written by operator commands, never by a view.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum RunState {
    #[default]
    Running,
    Paused,
}

/// How many seconds of line time pass per second of wall time.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SimSpeed(pub f32);

impl Default for SimSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The line's own clock, in seconds of line time.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct SimClock {
    pub seconds: f64,
}

/// Parts finished. Rates are not stored: a view computes them from this and
/// the clock, as a client can.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct LineKpis {
    pub produced: u32,
}

/// Who controls the line: one operator at a time may run it.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LineControl {
    pub holder: Option<String>,
}
```

`LineKpis` holds only the count of finished parts. The rate per hour is not stored:
any client can compute it from the count and the clock, and what a client can compute
it should not receive. Stations belong to the line through a relationship (Volume 1,
Chapter 8), and each holds the part it is working on:

```rust
/// A station of the line, related to the line entity with `StationOf`.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(StationStatus, WorkSlot, StationStats, ModelEntity)]
pub struct Station {
    pub name: String,
    /// The station's place along the line, from 0.
    pub index: u8,
    /// The nominal cycle time, which an engineer may change.
    pub cycle_s: f32,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[relationship(relationship_target = Stations)]
pub struct StationOf(pub Entity);

#[derive(Component, Debug)]
#[relationship_target(relationship = StationOf)]
pub struct Stations(Vec<Entity>);

impl Stations {
    pub fn entities(&self) -> &[Entity] {
        &self.0
    }
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum StationStatus {
    #[default]
    Starved,
    Working {
        until_s: f64,
    },
    Blocked,
    Faulted,
}

/// The part a station is working on. A plain `Entity` field: replication
/// maps it to the client's own entity through `#[entities]`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct WorkSlot {
    #[entities]
    pub part: Option<Entity>,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct StationStats {
    pub completed: u32,
}
```

`WorkSlot::part` is a plain `Entity`, and `#[entities]` matters here. The server's part
3 is not the client's part 3: entity ids are local to a world, so a component that names
another entity must be *mapped* when it arrives. Bevy's `Component` derive generates
`map_entities` for fields marked `#[entities]`, which serves scenes, cloning and
saving (Volume 2, Chapter 3) as well as replication. Conveyors carry their parts in a
queue, which needs the same care one level down:

```rust
/// A conveyor between two stations.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(Load, ModelEntity)]
pub struct Conveyor {
    #[entities]
    pub from: Entity,
    #[entities]
    pub to: Entity,
    pub transit_s: f32,
    pub capacity: u8,
}

/// The parts on a conveyor, oldest first. Each names its part entity, so
/// the queue needs mapping too: `VecDeque<T>` maps its items when `T`
/// implements `MapEntities`.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default)]
pub struct Load {
    #[entities]
    pub parts: VecDeque<Carried>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, MapEntities)]
pub struct Carried {
    #[entities]
    pub part: Entity,
    /// When the part got on, in line time: with the clock and the transit
    /// time, this is enough to place it on the belt.
    pub entered_s: f64,
}
```

Bevy implements `MapEntities` for `VecDeque<T>` whenever `T` does, and
`#[derive(MapEntities)]` gives `Carried` its own; so a client's queue holds the
client's part entities. A part has no position in the model. As in Volume 2 (decision
20), a view computes it from the time the part got on the belt and the clock, and that
is what makes replicating a discrete line cheap: a part's position changes every frame,
its `Carried` entry only twice.

```rust
/// A workpiece. Its position is not part of the model: a view computes it
/// from the conveyor's load and the clock (Volume 2, decision 20).
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(ModelEntity)]
pub struct Part {
    pub serial: u32,
}

/// An alarm, alive until its station is reset.
#[derive(Component, Serialize, Deserialize, Clone, Debug)]
#[require(ModelEntity)]
pub struct Alarm {
    #[entities]
    pub station: Entity,
    pub text: String,
    pub raised_s: f64,
}

/// Inserted on an alarm when an operator acknowledges it.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Acknowledged {
    pub by: String,
}
```

Every model type requires a `ModelEntity` marker. The model knows nothing about
networking; the marker lets each server adapter mark model entities for replication in
one observer, whichever crate does the replicating.

The line's behavior is in `src/sim.rs`, in `LineSimPlugin`, which only the authority
adds. It runs a small discrete model in `FixedUpdate` and takes its speed from the line
entity:

```rust
pub struct LineSimPlugin {
    pub seed: u64,
}

impl Plugin for LineSimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LineRng(ChaCha8Rng::seed_from_u64(self.seed)))
            .init_resource::<NextSerial>()
            .add_systems(FixedUpdate, (advance_clock, run_stations).chain())
            .add_systems(PreUpdate, follow_sim_speed);
    }
}

/// The line's speed is model state on the line entity; virtual time
/// follows it, so the fixed step runs that much more often.
fn follow_sim_speed(
    line: Single<&SimSpeed, Changed<SimSpeed>>,
    mut time: ResMut<Time<Virtual>>,
) {
    time.set_relative_speed(line.0);
}
```

Volume 1's twin could not be split this way, because `TwinCorePlugin` registered the
types and added the systems together. Version 2 of the twin split it into a model plugin
and a simulation plugin (Volume 2, refactoring 1), which is exactly what a replication
client needs: the server adds both, a client adds the model and the protocol.

## Replicating the line with Replicon

Replicon replicates nothing by default. *Rules* say which components travel, and the
`Replicated` marker says which entities do. The rules are one function, called
identically on the server and on every client, because both sides must register the
same rules in the same order: a component is identified on the wire by its place in the
list. With its default authorization, Replicon compares a hash of the rules and turns a
client with a different protocol away. This chapter authorizes clients itself (below),
and the protocol id in the connect token takes that role, so it must change whenever
the rules do:

```rust
/// The replication rules: which components travel. Called identically on
/// the server and on every client, since both sides must register the same
/// rules in the same order.
pub fn replication_rules(app: &mut App) {
    app.replicate::<Line>()
        .replicate::<RunState>()
        .replicate::<SimSpeed>()
        .replicate::<SimClock>()
        .replicate::<LineKpis>()
        .replicate::<LineControl>()
        .replicate::<Station>()
        .replicate::<StationOf>()
        .replicate::<StationStatus>()
        .replicate::<WorkSlot>()
        .replicate::<StationStats>()
        .replicate::<Conveyor>()
        .replicate::<Load>()
        .replicate::<Part>()
        .replicate::<Alarm>()
        .replicate::<Acknowledged>();
}
```

Components are serialized with serde and postcard; Bevy types such as `Transform` need
Bevy's `serialize` feature, which this workspace enables. Relationships replicate by
their relationship component alone: `StationOf` travels, and Bevy rebuilds `Stations`
on the client when the relationship arrives, as it does everywhere else.

The protocol plugin adds Replicon, a backend and the rules, plus the two command
messages that later sections use:

```rust
/// Everything both sides must agree on: Replicon itself, the rules, and the
/// two command messages, on the backend's plugins.
pub struct RepliconProtocolPlugin {
    pub backend: Backend,
    /// Replication updates per second of wall time.
    pub rate_hz: f64,
    /// The scene's replication rules: `replication_rules` for the line.
    pub rules: fn(&mut App),
}

impl Plugin for RepliconProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            RepliconPlugins
                .set(RepliconSharedPlugin {
                    // The server authorizes a client itself, once it knows
                    // who connected (below).
                    auth_method: AuthMethod::Custom,
                })
                .set(ServerPlugin {
                    // No tick schedule: the timer below ticks instead.
                    tick_schedule: None,
                    ..default()
                }),
        );
        match self.backend {
            Backend::Renet2 => app.add_plugins(RepliconRenetPlugins),
            Backend::Quinnet => app.add_plugins(RepliconQuinnetPlugins),
        };
        (self.rules)(app);
        app.add_mapped_client_message::<CommandRequest>(Channel::Ordered)
            .add_server_message::<CommandReply>(Channel::Ordered);
        // Replicate at a fixed rate of wall time, whatever the line's speed
        // and whatever the fixed step: the server's tick decides when
        // Replicon sends, and nothing else increments it.
        let period = Duration::from_secs_f64(1.0 / self.rate_hz);
        app.add_systems(
            PostUpdate,
            increment_tick
                .run_if(on_real_timer(period))
                .before(ServerSystems::Send),
        );
    }
}
```

### The replication tick is not the simulation step

Replicon sends when its `ServerTick` advances, and by default the tick advances in
`FixedPostUpdate`, once per fixed step. For a twin that is the wrong clock twice over.
The line steps 64 times a second (Volume 2, decision 18), which is far more updates
than an operator panel needs; and `LineSimPlugin` runs the line faster than real time by
speeding up virtual time, so the fixed step runs ten times as often at speed 10, and so
would replication. `tick_schedule: None` takes the tick away from the schedule, and
`increment_tick` runs on a timer of *real* time instead: ten updates a second of wall
time, whatever the line's speed and whatever its step. The trial below shows what the
other choice costs.

### Marking, starting, connecting

On the server, the model's marker becomes Replicon's:

```rust
/// The authority's side: mark the model for replication, attach identities,
/// route commands.
pub struct RepliconServerPlugin;

impl Plugin for RepliconServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(AuthorityPlugin)
            .add_observer(mark_replicated)
            .add_observer(identify_client)
            .add_systems(
                PreUpdate,
                receive_commands
                    .after(ServerSystems::Receive)
                    .run_if(in_state(ServerState::Running)),
            )
            .add_systems(PostUpdate, send_replies.before(ServerSystems::Send));
    }
}

/// Every model entity travels: the model knows nothing of Replicon, so the
/// server adds the marker when the model spawns an entity.
fn mark_replicated(add: On<Add<ModelEntity>>, mut commands: Commands) {
    commands.entity(add.entity).insert(Replicated);
}
```

A server is two resources from renet2: `RenetServer`, which handles channels and
reliability, and `NetcodeServerTransport`, which owns the UDP socket and the
connections. The channel configuration comes from Replicon, so this runs after the
protocol is registered:

```rust
Backend::Renet2 => {
    let server = RenetServer::new(ConnectionConfig::from_channels(
        RenetChannelsExt::server_configs(channels),
        RenetChannelsExt::client_configs(channels),
    ));
    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let socket = NativeSocket::new(UdpSocket::bind(addr)?)?;
    let transport = NetcodeServerTransport::new(
        ServerSetupConfig {
            current_time: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?,
            max_clients: 16,
            protocol_id: PROTOCOL_ID,
            socket_addresses: vec![vec![addr]],
            // Only tokens encrypted with this key get in, and the
            // connection is encrypted with keys from the token.
            authentication: ServerAuthentication::Secure {
                private_key: DEMO_KEY,
            },
            max_token_lifetime: 300,
        },
        socket,
    )?;
    world.insert_resource(server);
    world.insert_resource(transport);
}
```

A client is the mirror image, `RenetClient` and `NetcodeClientTransport`:

```rust
Backend::Renet2 => {
    let client = RenetClient::new(
        ConnectionConfig::from_channels(
            RenetChannelsExt::server_configs(channels),
            RenetChannelsExt::client_configs(channels),
        ),
        false,
    );
    let token = token.ok_or("renet2 needs a connect token")?;
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let transport = NetcodeClientTransport::new(
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
        ClientAuthentication::Secure {
            connect_token: token,
        },
        NativeSocket::new(socket)?,
    )?;
    world.insert_resource(client);
    world.insert_resource(transport);
}
```

`ServerAuthentication::Secure` and the connect token are the subject of the next
section. The chapter's first program, `ch15_mirror`, runs the authority and one viewer
in one process, each a complete `App` with its own world, stepped together over a real
UDP socket on localhost (`src/local.rs`). It prints the same entities on both sides:

```sh
cargo run -p ch15-multi-user --example ch15_mirror
```

```text
the client mirrors the line after 0.10 s

entity                server    client
Line 1                  90v0      88v0
Saw                     91v0      87v0
Mill                    92v0      90v0
Drill                   93v0      91v0
Inspect                 94v0      92v0
```

The ids differ, and Replicon keeps the correspondence in the client's `ServerEntityMap`.
Every reference between entities was translated on arrival:

```text
server: Line 1's Stations [91v0, 92v0, 93v0, 94v0]
client: Line 1's Stations [87v0, 90v0, 91v0, 92v0]
server: in stations Saw 101v0 (#2)
server: on a conveyor 99v0 (#1)
client: in stations Saw 96v0 (#2)
client: on a conveyor 89v0 (#1)
```

The client's `Stations` lists the client's own stations, rebuilt by Bevy from the
replicated `StationOf`; the Saw's slot and the conveyor's queue name the client's parts,
with the same serial numbers as the server's. The last lines follow the clock on the
client, frame by frame:

```text
the clock on the client, frame by frame:
6.094 6.094 6.094 6.094 6.203 6.203 6.203 6.203 6.203 6.312 6.312 6.312 6.312 6.312
entities marked Remote on the client: 10
```

The client runs no simulation, so its world changes only when an update arrives: about
every tenth of a second, by five to seven fixed steps of 1/64 s. Between updates a view
has to fill in whatever moves, which is where the operator panel's clock and, later,
interpolation come in. Every replicated entity carries Replicon's `Remote` marker on
the client, which views use to tell mirrored entities from their own.

> [!TIP]
> Replicon counts what it receives (messages, bytes, entities and components changed) in
> `ClientReplicationStats`, but only if the resource exists: add
> `init_resource::<ClientReplicationStats>()` on the client, or every count stays zero.

## Who is connecting

The authority cannot trust a client to say who it is. A client may be outdated,
modified or not the program you wrote. So the identity must come from something the
client cannot forge, and netcode.io, which both renet2 and lightyear implement, has
exactly that: the **connect token**. A client connects with a token that a trusted
service issued. Its private part is encrypted with a key that only that service and the
game server know, and it carries 256 bytes of user data that the client can neither read
nor change. The server decrypts it when the client connects, and both sides derive the
keys that encrypt the connection from it.

The chapter puts the operator's role and name into the user data:

```rust
/// Writes a role and a name into a token's user data: one byte for the
/// role, one for the name's length, then the name in UTF-8.
pub fn encode_user_data(operator: &Operator) -> [u8; USER_DATA_BYTES] {
    let mut data = [0u8; USER_DATA_BYTES];
    let name = operator.name.as_bytes();
    let len = name.len().min(USER_DATA_BYTES - 2);
    data[0] = match operator.role {
        Role::Viewer => 1,
        Role::Operator => 2,
        Role::Engineer => 3,
    };
    data[1] = len as u8;
    data[2..2 + len].copy_from_slice(&name[..len]);
    data
}

/// The inverse, for the server; `None` for data it did not write.
pub fn decode_user_data(data: &[u8; USER_DATA_BYTES]) -> Option<Operator> {
    let role = match data[0] {
        1 => Role::Viewer,
        2 => Role::Operator,
        3 => Role::Engineer,
        _ => return None,
    };
    let len = data[1] as usize;
    let name = std::str::from_utf8(data.get(2..2 + len)?).ok()?;
    Some(Operator {
        name: name.to_string(),
        role,
    })
}
```

and issues tokens with renet2's `ConnectToken::generate`:

```rust
/// What the token service hands a user who logged in: a token for these
/// server addresses, tried in order, with the user's identity sealed inside.
pub fn issue_token(
    servers: &[SocketAddr],
    client_id: u64,
    who: &Operator,
) -> ConnectToken {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("clock after 1970");
    ConnectToken::generate(
        now,
        PROTOCOL_ID,
        300, // seconds until the token expires
        client_id,
        15, // seconds of silence before the connection times out
        0,
        servers.to_vec(),
        Some(&encode_user_data(who)),
        &DEMO_KEY,
    )
    .expect("a valid token")
}
```

The token lists the server addresses the client tries in order, and it expires: 300
seconds to use it, 15 seconds of silence before the connection times out. When a client
connects, the backend spawns a `ConnectedClient` entity for it on the server. The
protocol plugin chose `AuthMethod::Custom`, so Replicon waits: the client receives
nothing until the server inserts `AuthorizedClient`. The server does that once it
knows who connected:

```rust
/// A client connected: find out who it is from the token's user data, and
/// only then let replication start. renet2 keeps the user data in its
/// netcode transport; a quinnet client has no token and may only watch.
fn identify_client(
    add: On<Add<ConnectedClient>>,
    mut commands: Commands,
    ids: Query<&NetworkId>,
    netcode: Option<Res<NetcodeServerTransport>>,
) {
    let identity = match (netcode, ids.get(add.entity)) {
        (Some(netcode), Ok(id)) => netcode
            .user_data(id.get())
            .and_then(|data| decode_user_data(&data)),
        _ => Some(Operator {
            name: format!("viewer-{}", add.entity.index()),
            role: Role::Viewer,
        }),
    };
    match identity {
        Some(operator) => {
            commands
                .entity(add.entity)
                .insert((operator, AuthorizedClient));
        }
        // Not ours: disconnect at once.
        None => {
            commands.entity(add.entity).despawn();
        }
    }
}
```

The identity lives on the client's entity on the server, as an `Operator` component, so
every system that handles a client's request can look it up. A token with user data the
server did not write is turned away before a single entity is replicated.

> [!WARNING]
> The examples issue tokens in the client process, so the client knows the key
> (`identity.rs` says so). That is fine for a demo on one machine and never acceptable
> in a plant: there the token comes from a login service that authenticates the user
> (a directory, single sign-on) and keeps the key, and the twin server reads the role
> from a token it can verify.

QUIC brings encryption without identity. A quinnet connection is encrypted with TLS
from the first packet, but the server's certificate in the example is generated at
start and the client skips its verification; a plant would install its own certificate
authority. Who the user is would then be an application message after connecting,
verified by the server, which this chapter does not build: quinnet clients join as
viewers.

## Commands, roles and permissions

Every command is a request, checked in one place: the authority. The client may grey
out a button, but the server cannot assume that a greyed-out button was never pressed.

| Role | May do |
|---|---|
| Viewer | nothing; sees the replicated state |
| Operator | take and release control; with control: pause, resume, speed, reset a station; acknowledge alarms |
| Engineer | as an operator, plus cycle times |

Commands are an enum that names model entities by the client's ids, a request with an
id the client chose, and a reply:

```rust
/// A request from a client. It names model entities (an alarm, a station),
/// which the client knows by its own ids: the adapters map them to the
/// server's on the way in.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum LineCommand {
    TakeControl,
    ReleaseControl,
    Pause,
    Resume,
    SetSpeed(f32),
    Acknowledge(Entity),
    Reset(Entity),
    SetCycleTime { station: Entity, seconds: f32 },
}

#[derive(Message, Event, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct CommandRequest {
    /// Chosen by the client, so it can match the reply to its request.
    pub id: u32,
    pub command: LineCommand,
}

impl MapEntities for CommandRequest {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        match &mut self.command {
            LineCommand::Acknowledge(entity) | LineCommand::Reset(entity) => {
                *entity = mapper.get_mapped(*entity);
            }
            LineCommand::SetCycleTime { station, .. } => {
                *station = mapper.get_mapped(*station);
            }
            _ => {}
        }
    }
}

/// The server's answer, to the sender only.
#[derive(Message, Event, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommandReply {
    pub id: u32,
    pub outcome: Outcome,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Outcome {
    Applied,
    Rejected(String),
}
```

The protocol plugin registered the request with `add_mapped_client_message`, so Replicon
maps the entities inside it from the client's ids to the server's on the way in, with
the same `ServerEntityMap` as before. The reply names nothing and goes back unmapped.

The decision is one pure function of who asks, who holds control and what is asked:

```rust
/// The one place that decides whether a command may run. Pure, so that it
/// can be tested without a server, a client or a network.
pub fn check(
    who: &Operator,
    control: &LineControl,
    command: &LineCommand,
) -> Result<(), String> {
    let holds_control = control.holder.as_deref() == Some(who.name.as_str());
    let needs = match command {
        LineCommand::TakeControl
        | LineCommand::ReleaseControl
        | LineCommand::Acknowledge(_) => Role::Operator,
        LineCommand::Pause
        | LineCommand::Resume
        | LineCommand::SetSpeed(_)
        | LineCommand::Reset(_) => Role::Operator,
        LineCommand::SetCycleTime { .. } => Role::Engineer,
    };
    if who.role < needs {
        return Err(format!("{:?} may not {}", who.role, verb(command)));
    }
    match command {
        LineCommand::TakeControl => match &control.holder {
            Some(holder) if *holder != who.name => Err(format!("{holder} has control")),
            _ => Ok(()),
        },
        LineCommand::ReleaseControl if !holds_control => {
            Err("you do not have control".into())
        }
        // Acknowledging tells everyone that someone saw the alarm; it
        // changes nothing in the line, so it needs no control.
        LineCommand::Acknowledge(_) | LineCommand::ReleaseControl => Ok(()),
        _ if !holds_control => Err("take control first".into()),
        LineCommand::SetSpeed(speed) if !(0.5..=20.0).contains(speed) => {
            Err(format!("speed {speed} is outside 0.5 to 20"))
        }
        LineCommand::SetCycleTime { seconds, .. }
            if !(1.0..=60.0).contains(seconds) =>
        {
            Err(format!("cycle time {seconds} s is outside 1 to 60 s"))
        }
        _ => Ok(()),
    }
}
```

A *control token* keeps two operators from running the line at once: running, pausing,
changing the speed and resetting need it, and only one user holds it. Acknowledging an
alarm does not: it tells everyone that someone saw it and changes nothing in the line.
Ranges are checked too, because a client can send a speed of a thousand. Being pure,
the function is tested without a server, a client or a network (`tests/check.rs`):

```rust
#[test]
fn a_viewer_may_do_nothing() {
    let vera = who("Vera", Role::Viewer);
    for command in [
        LineCommand::TakeControl,
        LineCommand::Pause,
        LineCommand::Acknowledge(Entity::PLACEHOLDER),
    ] {
        assert!(check(&vera, &LineControl::default(), &command).is_err());
    }
}

#[test]
fn running_the_line_needs_control() {
    let omar = who("Omar", Role::Operator);
    let free = LineControl::default();
    assert_eq!(
        check(&omar, &free, &LineCommand::Pause),
        Err("take control first".into())
    );
    assert_eq!(check(&omar, &held_by("Omar"), &LineCommand::Pause), Ok(()));
    // Acknowledging changes nothing in the line: no control needed.
    let alarm = LineCommand::Acknowledge(Entity::PLACEHOLDER);
    assert_eq!(check(&omar, &free, &alarm), Ok(()));
}
```

### The authority

The networking crates only carry messages. What the authority does with them is in
`AuthorityPlugin`, which knows neither Replicon nor lightyear:

```rust
/// A command as the server received it: the adapters write one per request,
/// with the server-side entity of the client that sent it.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReceivedCommand {
    pub client: Entity,
    pub request: CommandRequest,
}

/// The reply the server owes a client; the adapters deliver it.
#[derive(Message, Clone, Debug)]
pub struct ReplyTo {
    pub client: Entity,
    pub reply: CommandReply,
}

/// Every command the authority saw, applied or not.
#[derive(Resource, Default, Debug)]
pub struct CommandLog(pub Vec<LogEntry>);

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at_s: f64,
    pub who: String,
    pub role: Role,
    pub what: String,
    pub outcome: Outcome,
}
```

```rust
pub struct AuthorityPlugin;

impl Plugin for AuthorityPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ReceivedCommand>()
            .add_message::<ReplyTo>()
            .init_resource::<CommandLog>()
            .add_systems(Update, apply_commands)
            .add_observer(release_on_disconnect);
    }
}
```

`apply_commands` looks up the sender's identity on its entity, checks, applies:

```rust
for &ReceivedCommand { client, request } in received.read() {
    // A client without an identity cannot command anything. The
    // adapters attach one before replication starts, so this is a
    // second line of defense.
    let Ok(who) = operators.get(client) else {
        continue;
    };
    let mut outcome = match check(who, &control, &request.command) {
        Ok(()) => Outcome::Applied,
        Err(reason) => Outcome::Rejected(reason),
    };
```

Applying is a `match` that writes the line entity's components; then every command,
applied or not, is logged and answered:

```rust
log.0.push(LogEntry {
    at_s: clock.seconds,
    who: who.name.clone(),
    role: who.role,
    what: verb(&request.command),
    outcome: outcome.clone(),
});
replies.write(ReplyTo {
    client,
    reply: CommandReply {
        id: request.id,
        outcome,
    },
});
```

One more rule: control must not stay with someone who has left. When a client
disconnects, the backend despawns its entity, the `Operator` component goes with it,
and an observer of its removal releases control:

```rust
/// An operator who disconnects gives up control: the line must not stay
/// controlled by someone who is no longer there.
fn release_on_disconnect(
    remove: On<Remove<Operator>>,
    operators: Query<&Operator>,
    mut control: Single<&mut LineControl>,
) {
    if let Ok(who) = operators.get(remove.entity)
        && control.holder.as_deref() == Some(who.name.as_str())
    {
        control.holder = None;
    }
}
```

The Replicon adapter routes requests in and replies out. A client message arrives as
`FromClient`, with the sender's `ClientId`, which for a remote client is its entity on
the server; a reply goes to that one client with `ToClients`:

```rust
fn receive_commands(
    mut from_clients: MessageReader<FromClient<CommandRequest>>,
    mut received: MessageWriter<ReceivedCommand>,
) {
    for from in from_clients.read() {
        // `ClientId::Server` would be a command from the server's own user
        // (a listen server); this authority has none.
        if let ClientId::Client(client) = from.client_id {
            received.write(ReceivedCommand {
                client,
                request: from.message,
            });
        }
    }
}

fn send_replies(
    mut replies: MessageReader<ReplyTo>,
    mut to_clients: MessageWriter<ToClients<CommandReply>>,
) {
    for ReplyTo { client, reply } in replies.read() {
        to_clients.write(ToClients {
            targets: SendTargets::Single(ClientId::Client(*client)),
            message: reply.clone(),
        });
    }
}
```

### The desk

On the client, a command is pending until the server answers. The desk in `src/desk.rs`
gives each request an id, keeps it, and settles it when the reply comes:

```rust
/// A command the local user wants to send.
#[derive(Message, Clone, Copy, Debug)]
pub struct Issue(pub LineCommand);

#[derive(Resource, Default, Debug)]
pub struct Desk {
    next_id: u32,
    pub entries: Vec<DeskEntry>,
}

#[derive(Clone, Debug)]
pub struct DeskEntry {
    pub id: u32,
    pub what: String,
    /// Wall time when the request left, for the round trip.
    pub sent: Duration,
    pub state: DeskState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeskState {
    Pending,
    Applied { after: Duration },
    Rejected { reason: String },
}

impl Desk {
    pub fn pending(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state == DeskState::Pending)
            .count()
    }
}

pub struct DeskPlugin;

impl Plugin for DeskPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Issue>()
            .init_resource::<Desk>()
            .add_systems(PostUpdate, send_issued)
            .add_systems(PreUpdate, settle_replies);
    }
}

fn send_issued(
    time: Res<Time<Real>>,
    mut issued: MessageReader<Issue>,
    mut desk: ResMut<Desk>,
    mut requests: MessageWriter<CommandRequest>,
) {
    for Issue(command) in issued.read() {
        desk.next_id += 1;
        let id = desk.next_id;
        desk.entries.push(DeskEntry {
            id,
            what: verb(command),
            sent: time.elapsed(),
            state: DeskState::Pending,
        });
        requests.write(CommandRequest {
            id,
            command: *command,
        });
    }
}

fn settle_replies(
    time: Res<Time<Real>>,
    mut replies: MessageReader<CommandReply>,
    mut desk: ResMut<Desk>,
) {
    for reply in replies.read() {
        let Some(entry) = desk.entries.iter_mut().find(|entry| entry.id == reply.id)
        else {
            continue;
        };
        entry.state = match &reply.outcome {
            Outcome::Applied => DeskState::Applied {
                after: time.elapsed() - entry.sent,
            },
            Outcome::Rejected(reason) => DeskState::Rejected {
                reason: reason.clone(),
            },
        };
    }
}
```

Nothing in the client's world changes when a command is applied. The change arrives
through replication, like any other change, and the desk only says that the server
accepted it. That is the panel an operator needs: it shows what the plant did, never
what the operator hoped. Replicon keeps the two together. A server message is not sent
at once: it leaves with the replication of the tick on which it was written, and the
client holds it until that tick's spawns, inserts, removals and despawns are applied.
A changed value, such as the line's `RunState`, is outside that guarantee (changes
travel on an unreliable channel and may be resent later), but it leaves in the same
send, and in the trial below no reply ever arrived before its change.
(`make_message_independent` would send a message at once; for a chat message that is
right, for a confirmation it is not.)

### A session

`ch15_line_server` is the authority. With `--demo` it also runs three scripted clients
in the same process, a viewer, an operator and an engineer, each a complete client app
connecting with its own token:

```rust
/// A viewer, an operator and an engineer, each a complete client app.
fn script(server: &mut App) -> Result<()> {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), PORT);
    let people = [
        ("Vera", Role::Viewer),
        ("Omar", Role::Operator),
        ("Erin", Role::Engineer),
    ];
    let mut clients = Vec::new();
    for (id, (name, role)) in people.into_iter().enumerate() {
        let mut client = stack::client_app(Stack::Renet2, 10.0);
        let who = Operator {
            name: name.into(),
            role,
        };
        stack::connect(
            Stack::Renet2,
            &mut client,
            address,
            address,
            id as u64 + 1,
            &who,
        )?;
        clients.push(client);
    }
    let [vera, omar, erin] = &mut clients[..] else {
        unreachable!()
    };
    let mut apps = [server, vera, omar, erin];
    // Wait until every client mirrors the line.
    run_together(&mut apps, FPS, Duration::from_secs(10), |apps| {
        apps[1..].iter_mut().all(|app| {
            let world = app.world_mut();
            world.query::<&Station>().iter(world).count() == STATIONS.len()
        })
    });
    let mill = |app: &mut App| {
        let world = app.world_mut();
        let mut stations = world.query::<(Entity, &Station)>();
        stations
            .iter(world)
            .find(|(_, station)| station.name == "Mill")
            .map(|(entity, _)| entity)
            .expect("the Mill is mirrored")
    };
    let steps: [Step; 8] = [
        (1, |_| LineCommand::Pause),
        (2, |_| LineCommand::Pause),
        (2, |_| LineCommand::TakeControl),
        (3, |_| LineCommand::TakeControl),
        (2, |_| LineCommand::SetSpeed(4.0)),
        (2, |mill| LineCommand::SetCycleTime {
            station: mill,
            seconds: 5.0,
        }),
        (3, |_| LineCommand::TakeControl),
        (3, |mill| LineCommand::SetCycleTime {
            station: mill,
            seconds: 5.0,
        }),
    ];
    for (index, (client, command)) in steps.into_iter().enumerate() {
        // The operator leaves before the engineer's second attempt.
        if index == 6 {
            apps[2]
                .world_mut()
                .resource_mut::<RenetClient>()
                .disconnect();
            run_for(&mut apps, FPS, Duration::from_millis(500));
        }
        // Each client names the Mill by its own entity.
        let mill = mill(apps[client]);
        apps[client].world_mut().write_message(Issue(command(mill)));
        run_together(&mut apps, FPS, Duration::from_secs(3), |apps| {
            apps[client].world().resource::<Desk>().pending() == 0
        });
        run_for(&mut apps, FPS, Duration::from_millis(300));
    }
    // What the viewer sees at the end.
    let world = apps[1].world_mut();
    let (control, speed) = world
        .query::<(&LineControl, &SimSpeed)>()
        .iter(world)
        .map(|(c, s)| (c.holder.clone(), s.0))
        .next()
        .expect("the line is mirrored");
    let mill_cycle = world
        .query::<&Station>()
        .iter(world)
        .find(|s| s.name == "Mill")
        .map(|s| s.cycle_s);
    println!(
        "Vera sees: control {}, speed {speed}x, Mill cycle {:?} s",
        control.as_deref().unwrap_or("nobody"),
        mill_cycle.unwrap_or_default()
    );
    Ok(())
}
```

```sh
cargo run -p ch15-multi-user --example ch15_line_server -- --demo
```

```text
serving the line on 127.0.0.1:5714
00:00.0  Vera connected as Viewer
00:00.0  Omar connected as Operator
00:00.0  Erin connected as Engineer
00:00.1  Vera  pause                        rejected: Viewer may not pause
00:00.5  Omar  pause                        rejected: take control first
00:01.0  Omar  take control                 applied
00:01.3  Erin  take control                 rejected: Omar has control
00:01.7  Omar  set speed 4                  applied
00:03.3  Omar  set a cycle time to 5 s      rejected: Operator may not set a cycle time to 5 s
00:04.8  Omar disconnected; control: nobody
00:06.9  Erin  take control                 applied
00:08.5  Erin  set a cycle time to 5 s      applied
Vera sees: control Erin, speed 4x, Mill cycle 5.0 s
```

Every line is a decision of the server's: the viewer may not pause; the operator must
take control first; the engineer may not take control while the operator holds it; the
operator may not change a cycle time. When the operator's client disconnects, control
is released, and the engineer can take it. The viewer, at the end, sees all of it in its
mirror. `tests/session.rs` runs the same kind of session for both stacks with asserts.

> [!WARNING]
> Replication adds screens, not authority. A command from any client reaches a real
> actuator only through the server's checks and then the controller's own; emergency
> stops, interlocks and guards stay in hardware and in the controller (Volume 2,
> Chapter 6).

## The operator panel

`ch15_line_client` is a window on the mirrored line: Replicon and renet2, the desk, and
the view in `src/view.rs`. Without arguments it connects to the server at
`127.0.0.1:5714` as Omar, an operator; `--name` and `--role` change that, so several
clients can run side by side:

```sh
cargo run -p ch15-multi-user --example ch15_line_server
cargo run -p ch15-multi-user --example ch15_line_client -- --role viewer --name Vera
cargo run -p ch15-multi-user --example ch15_line_client
```

With `--demo` the client starts its own server, the same program run again with
`--serve` as a separate process, and plays a short script. The scene gives replicated
entities meshes when they arrive, as Volume 1's view did with entities it spawned:

```rust
/// A station arrived through replication: give it a body to draw.
fn dress_station(
    add: On<Add<Station>>,
    mut commands: Commands,
    stations: Query<&Station>,
    palette: Res<Palette>,
) {
    let station = stations.get(add.entity).expect("just added");
    commands.entity(add.entity).insert((
        Mesh3d(palette.station_mesh.clone()),
        MeshMaterial3d(palette.starved.clone()),
        Transform::from_translation(station_position(station.index)),
    ));
}
```

Parts are placed from the conveyor loads and a clock that the view keeps itself. The
replicated clock arrives ten times a second; between updates the view clock runs on at
the line's speed, and it closes the gap to each received value without ever jumping
back:

```rust
/// The line's clock as this client draws it. Replicated `SimClock` values
/// arrive ten times a second; between them the view clock runs on at the
/// line's speed, and it follows the received value without jumping back.
#[derive(Resource, Default)]
pub struct ViewClock {
    pub seconds: f64,
    last_received: f64,
}

fn follow_clock(
    time: Res<Time>,
    mut view: ResMut<ViewClock>,
    line: Single<(&SimClock, &RunState, &SimSpeed)>,
) {
    let (clock, run, speed) = line.into_inner();
    if *run == RunState::Running {
        view.seconds += time.delta_secs_f64() * speed.0 as f64;
    }
    if clock.seconds != view.last_received {
        view.last_received = clock.seconds;
        let gap = clock.seconds - view.seconds;
        // Far off (the first update, a pause): take the server's value.
        // Close: close a fifth of the gap, never going backwards.
        view.seconds = if gap.abs() > 0.5 {
            clock.seconds
        } else {
            view.seconds + (gap * 0.2).max(0.0)
        };
    }
}
```

```rust
/// Parts on conveyors are placed from the load and the clock; parts in a
/// station sit on it. The server never sends a part's position.
fn place_parts(
    view: Res<ViewClock>,
    conveyors: Query<(&Conveyor, &Load)>,
    stations: Query<(&Station, &WorkSlot)>,
    mut parts: Query<(&mut Transform, &mut Visibility), With<Part>>,
) {
    for (conveyor, load) in &conveyors {
        let (Ok((from, _)), Ok((to, _))) =
            (stations.get(conveyor.from), stations.get(conveyor.to))
        else {
            continue;
        };
        let (a, b) = (station_position(from.index), station_position(to.index));
        for (slot, carried) in load.parts.iter().enumerate() {
            let Ok((mut transform, mut visibility)) = parts.get_mut(carried.part)
            else {
                continue;
            };
            let along = progress(carried, conveyor, view.seconds);
            // Queued parts wait one behind the other at the end.
            let queued = 1.0 - 0.18 * slot as f32;
            let s = 0.2 + 0.6 * along.min(queued);
            transform.translation = a.lerp(b, s) - Vec3::Y * 0.05;
            *visibility = Visibility::Visible;
        }
    }
    for (station, slot) in &stations {
        if let Some(part) = slot.part
            && let Ok((mut transform, mut visibility)) = parts.get_mut(part)
        {
            transform.translation = station_position(station.index) + Vec3::Y * 0.75;
            *visibility = Visibility::Visible;
        }
    }
}
```

The panel turns clicks into `Issue` messages, greying out what the role may not do. It
does not grey out what the server would refuse for other reasons, such as pausing
without control: that answer comes from the server.

```rust
ui.label(format!(
    "Control: {}",
    control.holder.as_deref().unwrap_or("nobody")
));
ui.add_enabled_ui(can(Role::Operator), |ui| {
    ui.horizontal(|ui| {
        if ui.button("Take control").clicked() {
            issue.write(Issue(LineCommand::TakeControl));
        }
        if ui.button("Release").clicked() {
            issue.write(Issue(LineCommand::ReleaseControl));
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Pause").clicked() {
            issue.write(Issue(LineCommand::Pause));
        }
        if ui.button("Resume").clicked() {
            issue.write(Issue(LineCommand::Resume));
        }
        for value in [1.0, 2.0, 4.0, 8.0] {
            if ui.button(format!("{value}x")).clicked() {
                issue.write(Issue(LineCommand::SetSpeed(value)));
            }
        }
    });
});
```

```rust
ui.strong("Commands");
for entry in desk.entries.iter().rev().take(8) {
    let state = match &entry.state {
        DeskState::Pending => "pending".to_string(),
        DeskState::Applied { after } => {
            format!("applied after {:.0} ms", after.as_secs_f64() * 1000.0)
        }
        DeskState::Rejected { reason } => format!("rejected: {reason}"),
    };
    ui.label(format!("#{} {}: {state}", entry.id, entry.what));
}
```

![The operator panel after the demo's script. The pause before taking control and the cycle time the role may not set were rejected; taking control and speed 4x were applied after a round trip. The Mill has faulted, its alarm shows who acknowledged it, and the parts queue on the conveyor in front of it, placed from the replicated loads and the view's clock.](../images/screens/ch15_line_client.png)

## The same line over lightyear

The lightyear adapter, `src/net_lightyear.rs`, carries the same model, the same
authority and the same desk. Its protocol starts with a surprise:

```rust
/// The shared protocol. It must be added after lightyear's client or
/// server plugins and before any client or server entity is spawned.
pub struct LightyearProtocolPlugin {
    pub rules: fn(&mut App),
}

impl Plugin for LightyearProtocolPlugin {
    fn build(&self, app: &mut App) {
        // The same replication rules as with Replicon alone: lightyear
        // replicates through Replicon, so its rules are Replicon's.
        (self.rules)(app);
        app.add_channel::<CommandChannel>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.register_message::<CommandRequest>()
            .add_map_entities()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<CommandReply>()
            .add_direction(NetworkDirection::ServerToClient);
        // The desk and the authority speak in Bevy messages; the systems
        // below move them in and out of lightyear's senders and receivers.
        app.add_message::<CommandRequest>()
            .add_message::<CommandReply>();
    }
}
```

The replication rules are the very function the Replicon adapter uses. Lightyear
registers components through its own `app.component::<C>().replicate()`, which also
feeds its prediction and interpolation registries, but replication itself is Replicon's,
and Replicon's rules work unchanged. Messages are different: lightyear forwards only
Replicon's three replication channels, so commands travel as lightyear messages on a
lightyear channel.

In lightyear, the server is an entity with a netcode server, an address and a UDP
endpoint, started by triggering `Start`; each client that connects gets an entity of its
own on the server, with `LinkOf` and, once netcode accepts it, `ClientOf` and
`Connected`:

```rust
/// Spawns the server entity and starts listening on `port`.
pub fn start_server(world: &mut World, port: u16) -> Result<()> {
    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let server = world
        .spawn((
            NetcodeServer::new(ServerNetcode {
                protocol_id: PROTOCOL_ID,
                private_key: DEMO_KEY,
                ..default()
            }),
            LocalAddr(addr),
            ServerUdpIo,
        ))
        .id();
    world.trigger(Start { entity: server });
    world.flush();
    Ok(())
}

/// The token service, as lightyear builds tokens.
pub fn issue_token(
    servers: &[SocketAddr],
    client_id: u64,
    who: &Operator,
) -> ConnectToken {
    ConnectToken::build(servers, PROTOCOL_ID, client_id, DEMO_KEY)
        .user_data(encode_user_data(who))
        .expire_seconds(300)
        .timeout_seconds(15)
        .generate()
        .expect("a valid token")
}

/// Spawns the client entity and connects it to `server`.
pub fn connect(
    world: &mut World,
    server: SocketAddr,
    token: ConnectToken,
) -> Result<()> {
    let netcode =
        NetcodeClient::new(Authentication::Token(token), ClientNetcode::default())?;
    let client = world
        .spawn((
            Client,
            ReplicationReceiver,
            Link::default(),
            LocalAddr(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)),
            PeerAddr(server),
            netcode,
            UdpIo::default(),
        ))
        .id();
    world.trigger(Connect { entity: client });
    world.flush();
    Ok(())
}
```

The token carries the same user data, and lightyear puts it where it belongs, on the
client's entity, as `TokenUserData`:

```rust
/// netcode puts the token's user data on the client's entity when it
/// connects.
fn identify_client(
    add: On<Add<Connected>>,
    mut commands: Commands,
    clients: Query<&TokenUserData, With<ClientOf>>,
) {
    let Ok(user_data) = clients.get(add.entity) else {
        return;
    };
    match decode_user_data(&user_data.0) {
        Some(operator) => {
            commands.entity(add.entity).insert(operator);
        }
        None => {
            commands.entity(add.entity).despawn();
        }
    }
}
```

```rust
pub struct LightyearServerPlugin {
    /// Replication updates per second.
    pub rate_hz: f64,
    pub rules: fn(&mut App),
}

impl Plugin for LightyearServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ServerPlugins {
                tick_duration: TICK,
            },
            LightyearProtocolPlugin { rules: self.rules },
            AuthorityPlugin,
        ))
        // The send interval: lightyear replicates when this timer runs
        // out and a fixed tick ran in the frame.
        .insert_resource(ReplicationMetadata::new(Duration::from_secs_f64(
            1.0 / self.rate_hz,
        )))
        .add_observer(mark_replicated)
        .add_observer(accept_link)
        .add_observer(identify_client)
        // Read after lightyear has filled the receivers, and send before
        // it packs the senders: a receiver is cleared every frame.
        .add_systems(PreUpdate, receive_commands.after(MessageSystems::Receive))
        .add_systems(PostUpdate, send_replies.before(MessageSystems::Send));
    }
}

fn mark_replicated(add: On<Add<ModelEntity>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// Every new link may receive replication.
fn accept_link(add: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(add.entity).insert(ReplicationSender);
}
```

Messages are received and sent through components on the connection entities:

```rust
fn receive_commands(
    mut clients: Query<(Entity, &mut MessageReceiver<CommandRequest>), With<ClientOf>>,
    mut received: MessageWriter<ReceivedCommand>,
) {
    for (client, mut receiver) in &mut clients {
        for request in receiver.receive() {
            received.write(ReceivedCommand { client, request });
        }
    }
}

fn send_replies(
    mut replies: MessageReader<ReplyTo>,
    mut senders: Query<&mut MessageSender<CommandReply>, With<ClientOf>>,
) {
    for ReplyTo { client, reply } in replies.read() {
        if let Ok(mut sender) = senders.get_mut(*client) {
            sender.send::<CommandChannel>(reply.clone());
        }
    }
}
```

The adapter's first version received nothing. Its systems were in `PreUpdate` and
`PostUpdate`, unordered with lightyear's, and a `MessageReceiver` is cleared every frame:
a system that reads before lightyear has filled it, or after it has been cleared, finds
it empty, with no error. Ordering against `MessageSystems::Receive` and `::Send` fixed
it.

Two things in the plugin decide time. `ServerPlugins { tick_duration }` sets
lightyear's tick, and lightyear makes it `Time<Fixed>`'s step: the line's 64 Hz is
lightyear's tick here. And `ReplicationMetadata` sets the send interval, a timer that
lightyear advances with `Time`, which outside the fixed schedules is *virtual* time.
Both look harmless until the line runs faster than real time.

## The trial

`ch15_stack_trial` runs the line over three stacks, Replicon with renet2, Replicon with
quinnet, and lightyear, with the same seed, a viewer and an operator, and the same
commands. Each stack's viewer talks to its server through a small UDP relay
(`src/relay.rs`) that forwards datagrams unchanged and counts them, so every stack is
measured by what reaches the wire, headers included, whatever its own statistics count.
For each stack the trial measures two windows of five seconds, at the line's speed 1 and
10:

```rust
for (index, speed) in [1.0, 10.0].into_iter().enumerate() {
    set_speed(&mut server, speed);
    run_for(
        &mut [&mut server, &mut viewer, &mut operator],
        FPS,
        Duration::from_secs(1),
    );
    let traffic_before = relay.traffic();
    let updates_before = viewer.world().resource::<Probe>().clock_updates;
    let bytes_before = replication_bytes(&viewer);
    run_for(&mut [&mut server, &mut viewer, &mut operator], FPS, window);
    let seconds = window.as_secs_f64();
    let traffic: Traffic = relay.traffic().since(&traffic_before);
    let updates = viewer.world().resource::<Probe>().clock_updates - updates_before;
    results.updates_per_s[index] = updates as f64 / seconds;
    results.down_bytes_per_s[index] = traffic.down_wire() as f64 / seconds;
    results.up_bytes_per_s[index] = traffic.up_wire() as f64 / seconds;
    results.down_packets_per_s[index] = traffic.down_packets as f64 / seconds;
    results.up_packets_per_s[index] = traffic.up_packets as f64 / seconds;
    results.replication_bytes_per_s[index] =
        (replication_bytes(&viewer) - bytes_before) as f64 / seconds;
}
```

Then the viewer tries to pause, and the operator takes control and pauses and resumes
ten times, each time waiting for the reply. A probe on the client counts the updates
that reach it and the replies that arrive while its world does not yet show their
effect:

```rust
/// What a client measures about itself.
#[derive(Resource, Default, Debug)]
pub struct Probe {
    /// Frames in which a new clock value arrived: one per replication
    /// update that reached this client, up to one per frame.
    pub clock_updates: u32,
    /// Replies that arrived while the client's world did not yet show
    /// their effect.
    pub early_replies: u32,
}

pub fn probe(
    clock: Query<(), (Changed<SimClock>, With<Remote>)>,
    mut replies: MessageReader<CommandReply>,
    line: Query<&RunState, With<Remote>>,
    desk: Res<Desk>,
    mut probe: ResMut<Probe>,
) {
    if !clock.is_empty() {
        probe.clock_updates += 1;
    }
    for reply in replies.read() {
        // The trial's pauses and resumes: an applied pause should find the
        // line paused, an applied resume running.
        let Some(entry) = desk.entries.iter().find(|entry| entry.id == reply.id) else {
            continue;
        };
        let expected = match entry.what.as_str() {
            "pause" => RunState::Paused,
            "resume" => RunState::Running,
            _ => continue,
        };
        if reply.outcome == Outcome::Applied
            && line.iter().next().is_some_and(|state| *state != expected)
        {
            probe.early_replies += 1;
        }
    }
}
```

```sh
cargo run -p ch15-multi-user --example ch15_stack_trial
```

```text
                               replicon+renet2  replicon+quinnet         lightyear
connected after                         0.10 s            0.12 s            0.21 s
speed 1x
  updates/s                               10.0              10.0              10.0
  replicon bytes/s                         179               179               240
  bytes/s down (wire)                     3113              1419              2617
  packets/s down                            57                20                33
  bytes/s up (wire)                        662               740              1770
  packets/s up                              12                10                26
speed 10x
  updates/s                               10.0              10.0              56.6
  replicon bytes/s                         546               554              1937
  bytes/s down (wire)                     3816              1980              6342
  packets/s down                            62                23                60
  bytes/s up (wire)                        623               868              4058
  packets/s up                              11                13                57
entity mapping                     ok (9 refs)       ok (9 refs)       ok (9 refs)
viewer's pause                        rejected                 -          rejected
reply after (median)                     50 ms                 -             36 ms
replies before the change              0 of 10                 -           8 of 10
```

The numbers come from real sockets and real time and vary by a few percent from run to
run; the differences between the columns do not.

**Replication follows time, or the line.** With Replicon the twin chose the clock:
ten updates a second at both speeds. Lightyear replicated more than five times as often
at speed 10 (52 to 57 updates a second over several runs), because its send interval
runs in virtual time and the line's speed scales virtual time. Its replication payload
was three to four times Replicon's at that speed and its traffic on the wire 1.6 to 1.9
times as much, for updates no operator can read. A twin that runs
faster than real time on lightyear would have to speed up its model inside the tick
instead of speeding up time.

**A reply before its change.** With Replicon, no reply arrived before the client's world
showed the pause or the resume: the reply leaves with the replication of its tick. With
lightyear, eight of ten did in this run, and eight to ten in every run, because its
messages and Replicon's replication travel on separate channels with no order between
them. Its replies came sooner (a median round trip of 36 against 50 ms here; 35 to 36
against 38 to 53 ms over several runs, since a Replicon reply waits for the next
replication tick, at most 100 ms away), and for a moment the panel said *applied* while
the line still ran. The desk could wait for the change
itself, but that is code to write.

**Bytes.** Replication's own payload was small and almost the same in all three, about
180 bytes a second for this line at speed 1: Replicon sends a component only when it
changed, and the clock is the only thing that changes every tick. Most of what reaches
the wire is the transports' own: renet2 sends a packet in nearly every frame of the
server's (57 a second here, at 60 frames), quinnet's QUIC connection sends 20, and
lightyear's client sends nearly three times as much upstream as renet2's, among it a
ping every 100 ms for its time synchronization. On a plant network, three kilobytes a second per
screen is nothing; it matters for a hundred clients over a cellular link.

**Identity.** renet2 and lightyear both use netcode tokens, and both put the user data
where the server finds it: renet2 in its transport, by client id; lightyear on the
client's entity. Quinnet has encryption but no identity in the connection.

**Entity mapping** held in all three, as it must: it is Replicon's in all three.

## Replicating a physical simulation

The line above is discrete: its parts move by formula, and only their queue travels. In
Volume 2's physical mode there is no formula: the position *is* the state. The chapter's
second scene, in `src/chute.rs`, is a chute where parts slide into a tote, simulated by
Avian (Volume 2, Chapters 7 and 8) on the authority only. Clients add no physics plugin
and hold no bodies or colliders; each part reaches them as a `ChutePart` with a
`Transform`, which is all a view needs:

```rust
/// The authority's physics: Avian with the chute, the tote and a part
/// released every 0.7 s.
pub struct ChutePhysicsPlugin;

impl Plugin for ChutePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .init_resource::<NextPart>()
            .add_systems(Startup, spawn_chute)
            .add_systems(
                FixedUpdate,
                (release_part.run_if(on_timer(RELEASE_EVERY)), retire_parts),
            );
    }
}
```

Avian steps at 64 Hz; replication still sends ten updates a second. A client that writes
each update as it arrives draws a part that stands still for six frames and then jumps.
The fix is old: draw the past. A client that plays the received states back a little
behind the newest one always has two states around the moment it draws, and can blend
them, as Volume 1, Chapter 27 drew parts between two simulation steps.

### Interpolation by hand

Replicon has no interpolation of its own, but it lets a client decide how a received
value is written. `set_receive_fns` replaces the default write for `Transform`: the
value goes into a short buffer of snapshots on the entity, keyed by the replication tick
of the message it came in, and only the first one is written as the `Transform`:

```rust
/// The transforms received for one entity, oldest first, by tick.
#[derive(Component, Default, Debug)]
pub struct Snapshots(VecDeque<(u32, Transform)>);

impl Snapshots {
    /// The newest transform received: where a client without interpolation
    /// would draw the entity.
    pub fn newest(&self) -> Option<&Transform> {
        self.0.back().map(|(_, transform)| transform)
    }
}

/// Writes a received transform into the entity's snapshots instead of its
/// `Transform`. The first one also becomes the `Transform`, so the entity
/// appears where it is.
fn write_snapshot(
    ctx: &mut WriteCtx,
    rule_fns: &RuleFns<Transform>,
    entity: &mut DeferredEntity,
    message: &mut Bytes,
) -> Result<()> {
    let transform: Transform = rule_fns.deserialize(ctx, message)?;
    let tick = ctx.message_tick.get();
    match entity.get_mut::<Snapshots>() {
        Some(mut snapshots) => {
            // A resent update can arrive after a newer one: keep the order.
            if snapshots.0.back().is_none_or(|(last, _)| *last < tick) {
                snapshots.0.push_back((tick, transform));
            }
        }
        None => {
            entity
                .insert(transform)
                .insert(Snapshots([(tick, transform)].into()));
        }
    }
    Ok(())
}
```

The client keeps its own estimate of the server's replication clock, in ticks. It runs
on in real time and moves a tenth of the way toward each new tick that arrives; every
frame, the client plays the buffers back `delay` ticks behind it:

```rust
/// The client's estimate of the server's replication clock, in ticks.
#[derive(Resource, Debug)]
pub struct Playback {
    /// Seconds between two replication ticks, as the server sends them.
    pub period: f64,
    /// How far behind the server's clock to play, in ticks.
    pub delay: f64,
    clock: Option<f64>,
    newest: u32,
}

impl Playback {
    pub fn new(rate_hz: f64, delay: f64) -> Self {
        Self {
            period: 1.0 / rate_hz,
            delay,
            clock: None,
            newest: 0,
        }
    }
}

pub struct SmoothPlugin {
    pub rate_hz: f64,
    /// Ticks of delay: one tick plus a margin for jitter.
    pub delay: f64,
}

impl Plugin for SmoothPlugin {
    fn build(&self, app: &mut App) {
        app.set_receive_fns::<Transform>(
            write_snapshot,
            receive_fns::default_remove::<Transform>,
        )
        .insert_resource(Playback::new(self.rate_hz, self.delay))
        .add_systems(PreUpdate, play_back.after(ClientSystems::Receive));
    }
}

fn play_back(
    time: Res<Time<Real>>,
    mut playback: ResMut<Playback>,
    mut parts: Query<(&mut Snapshots, &mut Transform)>,
) {
    // The newest tick any entity has received.
    let newest = parts
        .iter()
        .filter_map(|(snapshots, _)| snapshots.0.back().map(|(tick, _)| *tick))
        .max();
    // The clock runs on in real time between updates. A new update says
    // where the server was when it sent it; the clock moves a tenth of the
    // way there, so that one update arriving late or early does not jerk
    // the picture. Far off (the first update), it jumps.
    let mut clock = match playback.clock {
        Some(clock) => clock + time.delta_secs_f64() / playback.period,
        None => match newest {
            Some(tick) => tick as f64,
            None => return,
        },
    };
    if let Some(tick) = newest
        && tick > playback.newest
    {
        let error = tick as f64 - clock;
        clock += if error.abs() > 2.0 {
            error
        } else {
            error * 0.1
        };
        playback.newest = tick;
    }
    playback.clock = Some(clock);
    let render = clock - playback.delay;
    for (mut snapshots, mut transform) in &mut parts {
        // Drop snapshots that playback has passed, keeping one before.
        while snapshots.0.len() > 2 && (snapshots.0[1].0 as f64) <= render {
            snapshots.0.pop_front();
        }
        let blended = match (snapshots.0.front(), snapshots.0.get(1)) {
            (Some((t0, a)), Some((t1, b))) if (*t0 as f64) <= render => {
                let s = ((render - *t0 as f64) / (*t1 - *t0) as f64).clamp(0.0, 1.0);
                Transform {
                    translation: a.translation.lerp(b.translation, s as f32),
                    rotation: a.rotation.slerp(b.rotation, s as f32),
                    scale: a.scale,
                }
            }
            // Nothing newer: hold the last value (a resting part sends no
            // updates).
            (Some((_, a)), _) => *a,
            _ => continue,
        };
        transform.set_if_neq(blended);
    }
}
```

A part that rests in the tote sends no more updates: Avian writes `Transform` only when
a body's `Position` or `Rotation` changed, and Replicon sends a component only when it
changed. The buffer then holds the last value, which is where the part is.

### Interpolation built in

Lightyear's interpolation is a rule registered next to the replication rules, and a
target on the server's entities:

```rust
/// The chute's replication rules.
pub fn chute_rules(app: &mut App) {
    app.replicate::<ChutePart>().replicate::<Transform>();
}

/// The same rules, and lightyear's interpolation of `Transform`. Bevy has no
/// `Ease` for `Transform`, so the blend is spelled out.
pub fn chute_rules_lightyear(app: &mut App) {
    chute_rules(app);
    app.interpolate_with::<Transform>(InterpolationFns::interpolate(blend));
}

pub fn blend(a: Transform, b: Transform, t: f32) -> Transform {
    Transform {
        translation: a.translation.lerp(b.translation, t),
        rotation: a.rotation.slerp(b.rotation, t),
        scale: a.scale,
    }
}

/// On a lightyear server: every part is interpolated on every client.
fn interpolate_parts(add: On<Add<ChutePart>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert(InterpolationTarget::to_clients(NetworkTarget::All));
}
```

Bevy 0.20 has no `Ease` implementation for `Transform`, so lightyear's
`linear_interpolate` does not apply, and `blend` spells it out. Lightyear keeps the
received values in a `ConfirmedHistory`, samples it on an interpolation timeline that
it keeps synchronized with the server's ticks, and writes the result to the
`Transform` of entities marked `Interpolated`. Its delay is 1.2 send intervals by
default (`InterpolationConfig`); the hand-written buffer uses the same 1.2 ticks, so
that the comparison is fair.

### Measuring a picture

`ch15_chute_trial` runs the chute three times: with each update written as it arrives
("snap"), with the buffer, and with lightyear. The server records where every part
really is in each frame; the client records where it draws it. The trial then finds the
delay at which the client's picture fits the server's truth best, and measures at that
delay:

```rust
/// Compares the client's track with the server's, for parts in motion.
pub fn fidelity(server: &Track, client: &Track) -> Fidelity {
    let mut truth: HashMap<Entity, Vec<(f64, Vec3)>> = HashMap::default();
    for (t, entity, position) in &server.samples {
        truth.entry(*entity).or_default().push((*t, *position));
    }
    let at = |entity: Entity, t: f64| -> Option<Vec3> {
        let track = truth.get(&entity)?;
        let i = track.partition_point(|(ts, _)| *ts <= t);
        if i == 0 || i >= track.len() {
            return None;
        }
        let ((t0, p0), (t1, p1)) = (track[i - 1], track[i]);
        let s = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        Some(p0.lerp(p1, s as f32))
    };
    let mut drawn: HashMap<Entity, Vec<(f64, Vec3)>> = HashMap::default();
    for (t, entity, position) in &client.samples {
        drawn.entry(*entity).or_default().push((*t, *position));
    }
    // Errors at a given delay, over every sample whose truth is known.
    let errors = |delay: f64| -> Vec<f32> {
        drawn
            .iter()
            .flat_map(|(entity, track)| {
                track.iter().filter_map(move |(t, p)| {
                    at(*entity, t - delay).map(|q| p.distance(q))
                })
            })
            .collect()
    };
    let mean = |values: &[f32]| values.iter().sum::<f32>() / values.len().max(1) as f32;
    let best = (0..=60)
        .map(|step| step as f64 * 0.005)
        .min_by(|a, b| mean(&errors(*a)).total_cmp(&mean(&errors(*b))))
        .unwrap_or(0.0);
    let mut at_best = errors(best);
    at_best.sort_by(f32::total_cmp);
    let mut result = Fidelity {
        delay: Duration::from_secs_f64(best),
        mean_error: mean(&at_best),
        p95_error: at_best
            .get(at_best.len() * 95 / 100)
            .copied()
            .unwrap_or_default(),
        ..default()
    };
    let (mut moving, mut frozen) = (0u32, 0u32);
    for (entity, track) in &drawn {
        for pair in track.windows(2) {
            let ((t0, p0), (t1, p1)) = (pair[0], pair[1]);
            let (Some(q0), Some(q1)) = (at(*entity, t0 - best), at(*entity, t1 - best))
            else {
                continue;
            };
            if q0.distance(q1) > 0.001 {
                moving += 1;
                if p0.distance(p1) < 1e-5 {
                    frozen += 1;
                }
            }
        }
    }
    result.frozen = frozen as f32 / moving.max(1) as f32;
    result
}
```

```sh
cargo run -p ch15-multi-user --example ch15_chute_trial
```

```text
method                   delay   mean error   95 % below    frozen
snap                     45 ms      19.4 mm     103.6 mm      84 %
buffer (replicon)       120 ms       4.1 mm      21.4 mm       2 %
lightyear               140 ms       5.0 mm      24.2 mm       0 %
```

Snapping is the shortest delay and the worst picture: the part stands still in 83
percent of the frames in which it really moves, and a twentieth of the samples are more
than ten centimeters off. Both interpolations draw the part 120 to 140 ms behind the
server and on average a few millimeters from where it was then, and a part stands still
in almost no frame. The few frames the buffer holds are updates that came late: a delay
of 1.2 ticks leaves 20 ms for jitter, and 1.5 ticks halved them in a trial run, at the
price of 30 ms more delay. Over several runs on a quiet machine the buffer's mean error
went from 4 to 7.5 mm and lightyear's from 4.5 to 6 mm (on a busy one, both grew, to
about 12 and 10 mm); the hand-written buffer, about a hundred lines, does what
lightyear's interpolation does here.

The buffer's first version did worse, and the reason is worth knowing. It set its clock
from the newest tick each time one arrived, so every update that came early or late
moved the whole picture, and its error swung between 4 and 18 mm from run to run. A
clock that runs on in real time and moves only a tenth of the way toward each new tick
smooths that jitter out, which is what lightyear's synchronized timeline does with its
pings.

`ch15_chute_view` draws the difference. Each part appears twice: solid where the buffer
puts it, pale where the newest update puts it, with a trail of positions every 1/60 s.

```sh
cargo run -p ch15-multi-user --example ch15_chute_view -- --demo
```

![The chute on a client. Solid parts are interpolated, 120 ms behind the newest update; the pale ones stand where the newest update put them. The interpolated trails are even; the other ones jump ten times a second and stand still in between, the stutter of a client without interpolation.](../images/screens/ch15_chute_view.png)

No client predicts anything here, and none should. A networked game predicts the local
player's own actions so that the screen responds before the server confirms. An
operator panel does the opposite: a command stays pending until the authority confirms
it. A twin's client predicts only its own things, such as the camera, the selection and
a dialog, and those never leave it.

## The verdict

The trial chose **`bevy_replicon` with `bevy_replicon_renet2`** for this volume's tools
and for the twin (decision 4):

- **The twin owns the clock.** Replication runs on a tick the application drives, here
  ten times a second of wall time, independent of the line's speed and of its fixed
  step. Lightyear owns `Time<Fixed>` and sends in virtual time.
- **Replies arrive with their change.** A server message leaves with its tick's
  replication, so the desk's *applied* and the client's world agreed in every run. With
  lightyear the reply came first eight to ten times in ten.
- **Identity comes with the connection.** renet2's netcode tokens carry the role, as
  lightyear's do; quinnet's TLS carries no user.
- **The missing piece is small.** Replicon has no interpolation; the buffer that fills
  the gap is about a hundred lines and came within a few millimeters of lightyear's.
- **Less to depend on.** Beyond Bevy, Replicon with renet2 adds 33 crates to the build,
  lightyear 58 with this chapter's features, among them a release candidate of
  `aeronet_io`. The adapters came to 270 lines of code for Replicon with both
  transports and 190 for lightyear.

Lightyear remains the better fit where its other half matters: predicting the user's own
actions with rollback, networking inputs rather than commands, or a client that must
share a timeline with the server. None of these is a twin's operator panel. A browser
client is no reason to switch: renet2 has WebTransport and WebSocket sockets behind
features (`wt_client_transport`, `ws_client_transport` and their server
counterparts), as lightyear has; this chapter builds native clients only.

Lightyear followed Bevy 0.19 within three days and 0.20 within thirteen, having waited
for Avian; Replicon followed 0.20 within three. Between the two Bevy releases,
lightyear's 0.30 replaced its whole replication with Replicon's, which is the kind of
change a book's code has to follow. Quinnet stays the alternative transport where a
plant's IT asks for TLS and its certificates, with an application login on top.

## The twin, version 2

The pieces above are `twin2-net`, the networking crate of the twin's engineering tool:

- the protocol: Volume 2's model types with their replication rules, registered by one
  function on both sides, and the command messages;
- a server plugin: identities from connect tokens, the commands handed to the authority
  of `twin2-commands`, which checks roles and the control token, and replication on a
  timer of real time, ten times a second;
- a client plugin: connection, the desk, the view clock, and the snapshot buffer for the
  physical mode.

One thing was new. Volume 2's model types derive `Reflect`, not serde's traits, and its
crates stay as released, so they cannot travel as this chapter's model does. Replicon
lets a rule bring its own functions: a typed reflection serializer writes a component
with postcard, and the client builds it back from its type registry and maps the
entities it names, which refactoring 5 marked with `#[entities]`.

```rust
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
```

Volume 3's own components, `LineControl` and `StationAlarm`, and Bevy's `Name` derive serde
and travel as here. The view clock is this chapter's, fed by a receive function that keeps
the server's `SimClock` aside, so that the client's clock runs on smoothly between updates;
in the physical mode, a part's transform travels and is played back from snapshots. A
client has the model's types, never its simulation: its state turns `Ready` once the line
arrives, and its views wait for that as they wait for a plant to load.

The server is `twin2-studio-headless --serve`, which serves BRP too; a window joins it with
`twin2-studio --connect 127.0.0.1:5720 --name Omar --role operator`, and its workbench
offers what the role allows. A test runs a server and two clients in one process over
localhost: the viewer's pause is refused, the operator takes control and pauses, and the
viewer's line stops. Two things wait: the command log does not join Volume 2, Chapter
17's recording yet, and the signals stay on the server, where its protocols serve them.

## When not to use replication

**One dashboard, a script, a test harness.** BRP (Volume 1, Chapter 17; Chapter 6) is
simpler and speaks to any language.

**Clients that are not Bevy applications.** SCADA systems, historians and web pages want
a standard protocol served by the twin, such as OPC UA or MQTT (Volume 2, Chapter 13).

**Users outside the plant network.** A web front end with real authentication, or a
VPN; a game networking stack is not a remote access solution.

**A second copy for safety.** Replication gives clients a picture, not a backup of the
authority: if the server stops, the clients stop with it.

## Common pitfalls

- **Rules registered differently on the two sides.** Components are identified by their
  place in the rules. Put the rules in one function that both sides call, and with
  custom authorization, change the token's protocol id when they change: Replicon's own
  hash check runs only with its default `AuthMethod::ProtocolCheck`.
- **A component that names an entity without `#[entities]`.** It arrives with the
  server's id, which on the client is another entity or none. Collections need
  `MapEntities` for their items.
- **Replication on the simulation's clock.** Ten times the line's speed means ten times
  the updates. Give Replicon its own tick.
- **Trusting the client.** Check every command on the server: role, control, ranges.
  Greying out a button is a convenience.
- **Identity from a message.** A client that says it is an engineer may not be; take the
  role from the connection's credentials.
- **A reply before its change.** With messages that are independent of replication, the
  panel can say *applied* while the world still shows the old state.
- **A lightyear receiver read at the wrong time.** Order systems that read
  `MessageReceiver` after `MessageSystems::Receive`; it is cleared every frame.
- **Features turned on by a direct dependency.** `bevy_quinnet` with its default features
  switches on `recv_channels` for the backend as well, and the client then drops every
  message on channels it did not configure. Match the backend's features.
- **Counters that stay at zero.** Insert `ClientReplicationStats` yourself.

## Summary

- Replication gives each client a mirrored world: the server marks entities with
  `Replicated` and registers rules per component; clients spawn their own entities and
  map every reference through `ServerEntityMap`.
- Clients add the model's types and the protocol, never the simulation. Their world
  changes only when an update arrives; between updates, views compute what moves.
- Send what a client cannot compute: conveyor loads and the clock, not part positions;
  counts, not rates.
- The replication tick is the application's: ten updates a second of wall time, not the
  fixed step and not virtual time.
- Identity comes from the connection: netcode connect tokens carry the user's role in
  data the client cannot read or change.
- The authority checks every command against the sender's role and the control token,
  applies or rejects it, logs it and answers; the change itself arrives through
  replication, and Replicon sends the answer with it.
- A physical simulation runs only on the server. Clients play its states back a little
  in the past and blend them; a buffer of about a hundred lines over Replicon came close to
  lightyear's interpolation.
- Lightyear 0.31 replicates through Replicon and adds prediction, synchronized timelines
  and its own transports. The trial chose Replicon with renet2 for the twin.

## Exercises

1. **A second line.** Run two lines in one authority and let each client choose which
   one it sees.
   *Hint:* Replicon's visibility filters (`AppVisibilityExt`) work per client entity,
   like collision layers; give lines and clients matching filters.

2. **Control per station.** Replace the line's control token with one per station, so
   that two operators can run different stations.
   *Hint:* move `LineControl` onto stations; `check` needs the station a command names,
   and `release_on_disconnect` releases every token the user holds.

3. **Quantized transforms.** Send the chute's transforms as millimeters and a compressed
   rotation, and measure the bytes with the relay.
   *Hint:* `AppRuleExt::replicate_as` serializes a component through another type;
   compare `replicon bytes/s` before and after.

4. **Wait for the change.** Make the lightyear desk show *applied* only when the
   client's world shows the change.
   *Hint:* keep the reply pending until a `Changed<RunState>` with the expected value; a
   timeout keeps a lost update from hanging the desk.

5. **A login service.** Move token issuing out of the client: a small HTTP service that
   checks a password and returns a token.
   *Hint:* the token serializes to 2048 bytes (`ConnectToken::write`); the client reads
   it and connects with `ClientAuthentication::Secure`.
