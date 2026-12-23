# Chapter 13 · Industrial Protocols: MQTT, OPC UA and Modbus

Volume 1, Chapter 17 gave your application a remote protocol of its own. BRP exposes
the `World` to any program that can send JSON, and for your own tools it is the right
choice. A plant, however, already has its languages, older and slower to change than
any application. A PLC, a drive, an energy meter, a SCADA system or a historian does
not speak BRP. It speaks MQTT, OPC UA or Modbus, and it will still speak them in
twenty years.

This chapter teaches the three from the point of view of Chapter 6's signal model.
Each protocol becomes a *source*: a client on a tokio task that reads values from the
plant, hands them to sensor entities, and sends actuator commands back. Each can also
run the other way round, with the application as the *server*: the plant's software,
and in Chapter 19 a PLC, then reads the twin as if it were a machine.

Why three? Because they answer different questions. MQTT moves messages from whoever
has them to whoever wants them, through a broker. OPC UA describes a machine as a
typed, browsable model whose values carry timestamps and a quality. Modbus reads and
writes numbered registers, and nothing more. You will meet all three on the same
shop floor, often in the same control cabinet. None of the crates that implement them
depends on Bevy: they run on tokio, behind the I/O boundary of Chapters 5 and 6, and
the chapter's work is the boundary, not the plumbing.

**In this chapter you will learn:**

- what MQTT, OPC UA and Modbus each model, and which one fits a given device
- how each protocol becomes a source behind Chapter 6's sensor and actuator entities,
  and how the tag map connects a signal to a topic, a node or a register
- how a broker, retained messages and the last will tell a subscriber that a
  publisher is gone, and what Sparkplug B adds to MQTT
- how to serve the application's signals over all three from one consistent process
  image, so that other software reads it as a machine
- where the protocols carry timestamps and quality, and what to do where they do not
- how to let clients write to actuators without giving them the plant

## Three protocols, three questions

| Protocol | Model | Who starts an exchange | Time and quality | Typical peers |
|---|---|---|---|---|
| MQTT | topics through a broker | the publisher | whatever the payload carries | gateways, ESP32 nodes, cloud services |
| OPC UA | a typed address space of nodes | the client (reads, or subscriptions) | status code and timestamps on every value | PLCs, machines, SCADA, historians |
| Modbus | four tables of numbered bits and registers | the client, by polling | none | drives, meters, remote I/O, small PLCs |

For this book the fourth column matters most. OPC UA carries a timestamp and a
quality on every value, as Chapter 6's readings do; MQTT carries whatever you put in
the payload; Modbus carries neither, and the client must supply them. That difference
shapes the code below more than any API does, and the chapter's last example shows
what it means on screen: one fault, seen through three protocols, three different
ways.

The code is in two crates. `code/crates/twin2-protocols` is part of the twin's
version 2, generic like the layers it builds on: it depends on `twin2-io` (Chapter 5)
and `twin2-signals` (Chapter 6), never on the twin's model. `code/crates/ch13-protocols`
holds the chapter's programs and what they share:

```toml
# The I/O and signal layers of Chapters 5 and 6, and the protocols of this
# chapter, as a crate of the twin.
twin2-io = { path = "../twin2-io" }
twin2-signals = { path = "../twin2-signals" }
twin2-protocols = { path = "../twin2-protocols", features = ["rtu"] }
# The protocol stacks, used directly by the machine and the examples.
rumqttd = { workspace = true }
async-opcua = { workspace = true, features = ["client"] }

[dev-dependencies]
rumqttc = { workspace = true }
tokio-modbus = { workspace = true, default-features = false, features = ["tcp"] }
# Sparkplug B payloads and topic names (not in the workspace: only this
# chapter uses it).
sparkplug-rs = "0.5.1"
```

The versions are those of the workspace: `rumqttc` 0.25.1 and `rumqttd` 0.20.0 for
MQTT, `async-opcua` 0.20.1 for OPC UA, `tokio-modbus` 0.17.0 for Modbus, and
`sparkplug-rs` 0.5.1.

## A machine on the network

Every program in this chapter needs a machine to talk to. No real one is attached to
the machine this book was written on, so `src/machine.rs` builds one: Chapter 6's
cell, a belt that carries parts through a curing oven, as a headless Bevy app on a
thread of its own, serving its signals over the protocols. The other programs reach
it only through the network, exactly as they would reach a machine in a plant. Its
tag map is Chapter 6's, with a stack light added, the one actuator that clients will
be allowed to write:

```text
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
cell.entry_barrier,Cell,sensor,bool,di:0,,,,,,,
cell.exit_barrier,Cell,sensor,bool,di:1,,,,,,,
cell.belt_encoder,Cell,sensor,count,ir:0:u32,,,0.1,,,,
cell.oven_temp,Cell,sensor,degC,ir:2:f32,,,1,,1,,200
cell.belt_drive,Cell,actuator,m/s,hr:0,0.001,,0.1,3,0.02,,
cell.heater,Cell,actuator,bool,coil:0,,,0.5,2,,,
cell.stack_light,Cell,actuator,bool,coil:1,,,0.5,2,,,
```

The `address` column, which Chapter 6 left to each source, now holds Modbus
addresses (the section "Modbus" explains them). The other two protocols need no
column of their own, because their names are derived from the tag, one convention for
the whole crate:

| | derived from the tag | for `cell.oven_temp` |
|---|---|---|
| MQTT topic | root + tag, `.` as `/` | `plant/cell/oven_temp` |
| OPC UA node | the tag as a string identifier | `ns=2;s=cell.oven_temp` |
| Modbus | the tag map's `address` column | `ir:2:f32` |

The tag map is therefore the whole contract between the application and the plant's
software, and that is the deeper point. BRP names things by type path, so its clients
see your internal structure and a renamed field breaks them; Volume 1, Chapter 17
recommended custom methods to give clients a stable contract. An industrial protocol
takes that idea to its end: the contract is a namespace of tags, decoupled from the
ECS. BRP stays for your own tools; the protocols of this chapter are for the plant's.

Two more helpers stand in for the plant's network. `src/cable.rs` is a TCP proxy, a
cable you can pull: *cut*, it closes every connection, as a device that loses power
does; *stalled*, it keeps connections open but lets no byte through, which only
timeouts notice. `src/monitor.rs` builds the other side, a headless app that follows
the machine through one protocol with Chapter 6's device source (its signal sets run
in `Update`, `SignalsPlugin::in_schedule(Update)`) and prints what happens to its link
and signals.

## Two roles: source and server

A protocol client that feeds signals is a `twin2-io` driver (Chapter 5) that speaks
Chapter 6's device contract: `DeviceUpdate`s in, `DeviceCommand`s out. Scaling, clock
mapping, link quality, acknowledgments, rate limits and resends are the layer's job,
the same for every protocol, so the three sources of `twin2-protocols`, `MqttSource`,
`OpcUaSource` and `ModbusSource`, are mostly protocol.

A server is a driver too, with the roles of its two channels reversed. Its session
runs the server, and what it sends to the application are the requests of its
clients:

```rust
/// A server over the process image: a `twin2-io` driver whose session runs
/// the server, and whose values are the requests of its clients.
pub trait ProtocolServer: Driver<In = ClientRequest, Out = ()> {
    /// Which actuators its clients may write.
    fn writes(&self) -> Writes;
    /// The watchdog of [`ServerWrites`], if any.
    fn watchdog_s(&self) -> Option<f64> {
        None
    }
    /// The actuators that keep their last command when it trips.
    fn watchdog_holds(&self) -> HashSet<String> {
        HashSet::new()
    }
}

/// Spawns servers from `Commands`.
pub trait SpawnServerExt {
    /// Spawns the server's link, as `spawn_link` does, with the
    /// [`ServerWrites`] that let its clients' writes into the world.
    fn spawn_server<S: ProtocolServer>(
        &mut self,
        name: impl Into<String>,
        server: S,
        config: LinkConfig,
    ) -> EntityCommands<'_>;
}

impl SpawnServerExt for Commands<'_, '_> {
    fn spawn_server<S: ProtocolServer>(
        &mut self,
        name: impl Into<String>,
        server: S,
        config: LinkConfig,
    ) -> EntityCommands<'_> {
        let writes = ServerWrites::new(server.writes(), server.watchdog_s())
            .holding(server.watchdog_holds());
        let mut link = self.spawn_link(name, server, config);
        link.insert(writes);
        link
    }
}
```

`spawn_server` is `spawn_link` with one component more, `ServerWrites`, which says
what the server's clients may write. A server is a link like any other: it has a
`LinkState`, it is restarted with backoff when it fails, and it stops cleanly with the
app. What it serves is the subject of the next section.

## The process image

A server answers requests whenever they arrive, from tasks that run on tokio's
threads, at any moment of a frame. If it read the `World` directly, it would have to
lock it, and a client could see the oven's temperature from this step next to the
heater's state from the previous one. A PLC solves the same problem with its *process
image*: at the start of each scan it copies all inputs into memory, runs its program
against that copy, and writes all outputs at the end. A value that changes during the
scan waits for the next one.

`twin2-protocols` does the same. Once per step, in Chapter 6's `Publish` set, when
every reading and command of the step is final, a system copies the signal layer into
a `Snapshot`:

```rust
/// One served signal: what the tag map says about it, and where it is
/// mounted.
#[derive(Clone, Debug, PartialEq)]
pub struct ServedSignal {
    pub tag: String,
    /// The `Name` of the equipment it is mounted on ("" if none).
    pub equipment: String,
    pub kind: SignalKind,
    pub value: ValueKind,
    pub unit: String,
    pub address: String,
    pub scale: f64,
    pub offset: f64,
}

/// The signals of a snapshot, in a fixed order (by tag). A new layout
/// means signals were added, removed or redescribed.
#[derive(Debug, PartialEq)]
pub struct Layout {
    pub version: u64,
    pub signals: Vec<ServedSignal>,
}

/// One signal at the instant of the snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// The reading: a sensor's value, an actuator's feedback.
    pub value: Value,
    /// When the value was true, on the application's timeline.
    pub at_s: f64,
    pub quality: Quality,
    /// For an actuator: the commanded value, if any.
    pub command: Option<Value>,
}

/// The process image: every served signal at the end of one step.
#[derive(Debug)]
pub struct Snapshot {
    pub layout: Arc<Layout>,
    /// One point per signal of the layout, in the same order.
    pub points: Vec<Point>,
    /// The signal clock at the end of the step.
    pub now_s: f64,
    /// Counts the snapshots published.
    pub step: u64,
    /// Wall-clock time at signal time 0: source timestamps are
    /// `epoch + at_s`.
    pub epoch: SystemTime,
}
```

The layout, which says what each signal is, changes rarely, so it is shared through
an `Arc` and rebuilt only when signals are added, removed or redescribed; the points,
one small `Copy` value per signal, are new every step. The snapshot travels to the
servers through a `tokio::sync::watch` channel, which keeps only the latest value: a
server that is busy for a few steps never reads a backlog, only the newest picture.

```rust
/// `Publish`: copies the signal layer into a new snapshot, once per step,
/// while any server listens.
pub(crate) fn publish_image(
    clock: Res<SignalClock>,
    mut image: ResMut<ProcessImage>,
    signals: Query<SignalRow>,
    changed: Query<(), Changed<Signal>>,
    names: Query<&Name>,
) {
    if image.sender.receiver_count() == 0 {
        return;
    }
    let now = clock.now_s;
    let epoch = *image.epoch.get_or_insert_with(|| {
        SystemTime::now() - Duration::from_secs_f64(now.max(0.0))
    });
    let mut rows: Vec<_> = signals.iter().collect();
    rows.sort_by(|a, b| a.1.tag.cmp(&b.1.tag));
    let previous = image.latest();
    let entities: Vec<Entity> = rows.iter().map(|row| row.0).collect();
    let layout = if entities == image.entities && changed.is_empty() {
        previous.layout.clone()
    } else {
        let signals = rows
            .iter()
            .map(|(_, signal, _, _, mounted)| ServedSignal {
                tag: signal.tag.clone(),
                equipment: mounted
                    .and_then(|m| names.get(m.0).ok())
                    .map_or(String::new(), ToString::to_string),
                kind: signal.kind,
                value: signal.value,
                unit: signal.unit.clone(),
                address: signal.address.clone(),
                scale: signal.scale,
                offset: signal.offset,
            })
            .collect();
        image.entities = entities;
        Arc::new(Layout {
            version: previous.layout.version + 1,
            signals,
        })
    };
    let mut points: Vec<Point> = rows
        .iter()
        .map(|(_, _, reading, command, _)| Point {
            value: reading.value,
            at_s: reading.at_s,
            quality: reading.quality,
            command: command.and_then(|c| c.value),
        })
        .collect();
    let new_layout = !Arc::ptr_eq(&layout, &previous.layout);
    image.hold_points(&mut points, now, new_layout);
    image.sender.send_replace(Arc::new(Snapshot {
        layout,
        points,
        now_s: now,
        step: previous.step + 1,
        epoch,
    }));
}
```

The system does nothing while no server listens (`receiver_count() == 0`), so an
application pays for the image only when it serves. The `epoch` ties the signal clock
to the wall clock: OPC UA and MQTT carry wall-clock timestamps, and the image computes
them as `epoch + at_s`, the time the value was true on the application's timeline.
That is right while the application runs at real-time pace; a simulation running at
twenty times real time would stamp its values far in the future, which is why the
servers suit live runs, and why the chapter's panel resets the epoch with
`set_epoch` when its machine ends a fast warm-up.

Writes travel the other way, never into the `World` directly. A server task hands
each write to its link's inbox as a `ClientRequest`:

```rust
/// What a server task hands to the world.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientRequest {
    /// A client wrote `value` (engineering units) to the actuator `tag`.
    Write {
        tag: String,
        value: Value,
        /// Who wrote it, for the log: an address or a client id.
        client: String,
    },
    /// A writing client showed a sign of life without writing (a
    /// heartbeat register, a heartbeat topic).
    Alive,
}

/// Which actuators clients may write. A server is read-only unless told
/// otherwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Writes {
    #[default]
    None,
    /// Only these tags.
    Tags(HashSet<String>),
    /// Every actuator: the client controls everything the server serves.
    AllActuators,
}
```

and in the `Control` set of a later step, a system turns the requests into commands,
as if the client were one more controller of the application:

```rust
/// `Control`: turns the writes the servers received into commands, as if
/// the client were a controller of this application, and runs the
/// servers' watchdogs.
pub(crate) fn apply_client_writes(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut servers: Query<(Entity, &mut Inbox<ClientRequest>, &mut ServerWrites)>,
    mut actuators: Query<(&Signal, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (server, mut inbox, mut state) in &mut servers {
        for request in inbox.drain(1024) {
            state.last_alive_s = Some(now);
            state.tripped = false;
            let ClientRequest::Write { tag, value, client } = request else {
                continue;
            };
            let found = index
                .tag(&tag)
                .and_then(|e| Some((e, actuators.get_mut(e).ok()?)));
            let Some((entity, (signal, mut command))) = found else {
                continue;
            };
            // The server checked both; a layout that changed meanwhile
            // must not let a write through.
            if !state.writes.allows(&signal.tag, signal.kind)
                || value.kind() != signal.value
            {
                continue;
            }
            command.set(value);
            state.written.insert(entity);
            commands.trigger(ClientWrote {
                entity,
                server,
                value,
                client,
            });
        }
        let silent_s = state.last_alive_s.map_or(0.0, |t| now - t);
        if let Some(limit) = state.watchdog_s
            && silent_s > limit
            && !state.tripped
        {
            state.tripped = true;
            let mut set = 0;
            for &entity in &state.written {
                if let Ok((signal, mut command)) = actuators.get_mut(entity)
                    && !state.holding.contains(&signal.tag)
                {
                    command.set(signal.value.zero());
                    set += 1;
                }
            }
            commands.trigger(WatchdogTripped {
                entity: server,
                silent_s,
                actuators: set,
            });
        }
    }
}
```

A write becomes `ActuatorCommand::set`, so everything Chapter 6 built for commands
applies: the command is dispatched by the actuator's source, confirmed by its
feedback, and announced with an event, here `ClientWrote`, so that the application can
log who wrote what. The check is repeated in the world because a server's view of the
layout may be one step old. The second half of the function is a *watchdog*, which the
section "Writing to the plant" returns to.

![The process image: in Publish, publish_image copies the signals into the latest Snapshot of a watch channel; the server tasks answer their clients from it and hand writes back through their link's inbox, which apply_client_writes turns into commands in the Control set of a later step.](../images/ch13-process-image.svg)

A client therefore never sees half a step, and a write never changes the model in the
middle of one. Every server keeps something derived from the layout: the OPC UA
namespace, the Modbus register map, the MQTT publisher's topics. When the layout's
version changes, because signals were added or removed, the OPC UA and Modbus servers
end their session; the link reconnects, the next session builds them again, and their
clients reconnect once. The MQTT publisher follows the new layout on the same connection
instead, because a reconnect would make the broker announce its last will, `offline`, to
every subscriber. `ProtocolsPlugin` adds the two systems to the signal schedule, after
`SignalsPlugin` and `TwinIoPlugin`:

```rust
/// The server side of the protocols: the process image and the path of
/// client writes. Add it after `SignalsPlugin` and `TwinIoPlugin`. The
/// sources need no plugin of their own: they are drivers for Chapter 6's
/// `DeviceSourcePlugin`.
pub struct ProtocolsPlugin;

impl Plugin for ProtocolsPlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world().contains_resource::<IoRuntime>(),
            "add twin2_io::TwinIoPlugin before ProtocolsPlugin"
        );
        let schedule = app
            .world()
            .get_resource::<SignalSchedule>()
            .expect("add twin2_signals::SignalsPlugin before ProtocolsPlugin")
            .0;
        app.init_resource::<ProcessImage>().add_systems(
            schedule,
            (
                image::apply_client_writes.in_set(SignalSystems::Control),
                image::publish_image.in_set(SignalSystems::Publish),
            ),
        );
    }
}
```

The machine of this chapter uses all of it. Its app is Chapter 6's cell with
`ProtocolsPlugin`, and its servers are bound before the app runs, so that the programs
learn the ports at once:

```rust
fn run(config: MachineConfig, controls: Controls, bound: mpsc::Sender<Bound>) {
    let mut app = App::new();
    app.add_plugins(headless_plugins())
        .add_plugins((AssetPlugin::default(), TagMapPlugin))
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((SignalsPlugin::default(), SimulationSourcePlugin, CellPlugin))
        .add_plugins(ProtocolsPlugin)
        .insert_resource(controls)
        .insert_resource(SilentAt(
            config.transmitter_silent_at_s.unwrap_or(f64::INFINITY),
        ))
        .add_systems(
            FixedUpdate,
            follow_stack_light
                .before(SignalSystems::Acquire)
                .run_if(resource_exists::<CellSignals>),
        )
        .add_systems(FixedUpdate, apply_controls.before(SignalSystems::Acquire))
        .add_systems(Update, stop_when_asked);
    if let Some(seconds) = config.warm_up_s {
        app.insert_resource(WarmUp(seconds))
            .add_systems(Startup, |mut time: ResMut<Time<Virtual>>| {
                time.set_relative_speed(20.0);
            })
            .add_systems(Update, end_warm_up.run_if(resource_exists::<WarmUp>));
    }
    if config.verbose {
        app.add_observer(print_watchdog);
    }

    // The servers, bound before the app runs.
    let image = app.world().resource::<ProcessImage>();
    let writes = Writes::tags([STACK_LIGHT]);
    let mut opcua = None;
    if let Some(addr) = config.opcua {
        let server = OpcUaServer::bind(addr, image.subscribe()).expect("bind OPC UA");
        opcua = Some((server.endpoint_url().ok(), server.writes(writes.clone())));
    }
    let mut modbus = None;
    if let Some(addr) = config.modbus {
        let server = ModbusServer::bind(addr, image.subscribe()).expect("bind Modbus");
        let mut server = server.writes(writes.clone()).heartbeat_register(100);
        if let Some(seconds) = config.modbus_watchdog_s {
            server = server.watchdog(seconds);
        }
        modbus = Some((server.local_addr().ok(), server));
    }
    let mqtt = config.mqtt.map(|broker| {
        let options =
            MqttOptions::new(MQTT_NODE, broker.ip().to_string(), broker.port());
        MqttPublisher::new(options, Topics::default(), image.subscribe()).writes(writes)
    });
    let link = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_millis(400),
            factor: 2.0,
        },
        ..default()
    };
    let addresses = (
        opcua.as_ref().and_then(|(url, _)| url.clone()),
        modbus.as_ref().and_then(|(addr, _)| *addr),
    );
    let world = app.world_mut();
    let mut commands = world.commands();
    if let Some((_, server)) = opcua {
        commands.spawn_server("opcua-server", server, link.clone());
    }
    if let Some((_, server)) = modbus {
        commands.spawn_server("modbus-server", server, link.clone());
    }
    if let Some(publisher) = mqtt {
        commands.spawn_server("mqtt-publisher", publisher, link);
    }
    world.flush();
    let _ = bound.send(addresses);
    app.run();
}
```

Every server receives its own receiver of the same image (`image.subscribe()`), and
every server lets clients write the stack light and nothing else
(`Writes::tags([STACK_LIGHT])`). The stack light's model is one line in
`follow_stack_light`: it shows what it was told, at once.

## MQTT

MQTT is publish and subscribe through a broker. A client publishes a message to a
*topic*, a slash-separated name such as `plant/cell/oven_temp`, and the broker
forwards it to every client subscribed to a matching *filter*: `plant/cell/+` matches
one level, `plant/#` everything below `plant`. Publishers and subscribers never meet;
they only know the broker and the topic names, which makes MQTT the protocol of choice
for many small devices, for gateways, and for anything that crosses into the cloud.

Three features of MQTT matter for signals:

- **Quality of service** per message: at most once (QoS 0, fire and forget), at least
  once (QoS 1, acknowledged and resent, so possibly duplicated) or exactly once
  (QoS 2, a four-step handshake). The acknowledgment is the broker's, not the final
  receiver's.
- **Retained messages.** The broker keeps the last retained message of each topic and
  hands it to every new subscriber at once, so a dashboard that starts now sees the
  current values instead of waiting for the next change.
- **The last will.** A client registers a message when it connects, and the broker
  publishes it on the client's behalf when the client disappears without saying
  goodbye: when its TCP connection breaks, or when it has been silent for one and a
  half keepalive periods. A DISCONNECT, the goodbye, discards the will.

The payload is a byte string, and its meaning is the publisher's business. That is
MQTT's freedom and its weakness: time and quality exist only if the payload carries
them.

### Topics and payloads

`twin2-protocols` fixes one layout for a plant:

```rust
/// The topic layout of one plant: every topic is derived from a tag or a
/// node name under one root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Topics {
    pub root: String,
}

impl Default for Topics {
    fn default() -> Self {
        Self::new("plant")
    }
}

impl Topics {
    pub fn new(root: impl Into<String>) -> Self {
        Self { root: root.into() }
    }

    /// Where a signal's value is published: `plant/cell/oven_temp`.
    pub fn value(&self, tag: &str) -> String {
        format!("{}/{}", self.root, tag.replace('.', "/"))
    }

    /// Where an actuator's commands are published: `plant/cell/heater/set`.
    pub fn command(&self, tag: &str) -> String {
        format!("{}/set", self.value(tag))
    }

    /// A node's availability, retained, and its last will.
    pub fn status(&self, node: &str) -> String {
        format!("{}/status/{node}", self.root)
    }

    /// A writing node's sign of life.
    pub fn heartbeat(&self, node: &str) -> String {
        format!("{}/heartbeat/{node}", self.root)
    }
}
```

| Topic | Payload | Retained | Published by |
|---|---|---|---|
| `plant/cell/oven_temp` | a value message (JSON) | yes | the owner of the signal |
| `plant/cell/stack_light/set` | a command message (JSON) | never | whoever commands it |
| `plant/status/<node>` | `online` or `offline` | yes, and the last will | every participant |
| `plant/heartbeat/<node>` | a counter, as text | no | a participant that writes |

Values are retained, so a late subscriber gets the current picture, and they can be
retained safely because each carries the time it was true: a retained value from an
hour ago says so. Commands are never retained, because a retained command would be
delivered again to a machine that restarts hours later. `status` and `heartbeat` are
reserved as the first level below the root. Chapter 14's ESP32 nodes follow the same
layout, with the same status, last will and heartbeat; their value payloads are
`postcard` messages rather than JSON, compact enough for a microcontroller and encoded
without an allocator, so the twin reads them with a driver of their own. The topic
layout is the plant's convention; the payload is a contract between a publisher and its
subscribers. For this chapter's publishers it is JSON:

```rust
/// The value of a signal, as published: engineering units, the time the
/// value was true (milliseconds since the Unix epoch, UTC) and its quality
/// as text (`good`, `uncertain (stale)`, `bad (link lost)`).
///
/// `{"value":182.3,"time":1760531234512,"quality":"good"}`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueMessage {
    pub value: Json,
    pub time: i64,
    pub quality: String,
}

/// A command: `{"value":true}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandMessage {
    pub value: Json,
}

/// A value as JSON writes it: `true` or `182.3`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Json {
    Bool(bool),
    Number(f64),
}
```

`time` is in milliseconds since the Unix epoch, the convention of most MQTT tools,
and `quality` is Chapter 6's `Quality` as text, which parses back. Any MQTT client can
read these messages, and so can a person with `mosquitto_sub`.

### Publishing the process image

`MqttPublisher` is a server over the process image: it publishes each signal on its
topic when its value, time or quality changes, and turns messages on the `set` topics
of writable actuators into client writes. Its driver is where the last will lives:

```rust
impl Driver for MqttPublisher {
    type In = ClientRequest;
    type Out = ();
    type Connection = (AsyncClient, EventLoop);

    /// Waits for the first snapshot, connects with a last will of
    /// `offline` on the status topic, subscribes to the commands it
    /// accepts, and announces `online`. A new layout later is followed on
    /// the same connection.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        let snapshot = self.image.wait_for(|s| s.step > 0).await?.clone();
        let mut options = self.options.clone();
        let will =
            LastWill::new(self.status_topic(), "offline", QoS::AtLeastOnce, true, None);
        options.set_clean_start(true).set_last_will(will);
        let (client, mut events) = AsyncClient::new(options, 1024);
        loop {
            if let Event::Incoming(Packet::ConnAck(_)) = events.poll().await? {
                break;
            }
        }
        self.commands.clear();
        self.follow_layout(&client, &snapshot.layout)?;
        client.try_publish(self.status_topic(), QoS::AtLeastOnce, true, "online")?;
        Ok((client, events))
    }

    async fn run(
        &mut self,
        (client, mut events): Self::Connection,
        session: &mut Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        // The signals may have changed since `connect`.
        let snapshot = self.image.borrow().clone();
        if snapshot.layout.version != self.layout {
            self.follow_layout(&client, &snapshot.layout)?;
        }
        self.publish_changes(&client, &snapshot);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    if let Event::Incoming(Packet::Publish(publish)) = event? {
                        self.on_publish(publish, session).await?;
                    }
                }
                changed = self.image.changed() => {
                    changed?;
                    let snapshot = self.image.borrow().clone();
                    if snapshot.layout.version != self.layout {
                        self.follow_layout(&client, &snapshot.layout)?;
                    }
                    self.publish_changes(&client, &snapshot);
                }
                _ = &mut stopping => {
                    // A clean goodbye: `offline` by hand, since a DISCONNECT
                    // makes the broker discard the last will.
                    let topic = self.status_topic();
                    client.try_publish(topic, QoS::AtLeastOnce, true, "offline")?;
                    client.try_disconnect()?;
                    let drain = async { while events.poll().await.is_ok() {} };
                    let _ = tokio::time::timeout(Duration::from_millis(200), drain).await;
                    return Ok(());
                }
            }
        }
    }
}
```

`connect` waits for the first snapshot, because the topics to subscribe come from the
layout. It registers the will, `offline` on the node's status topic, retained, and
publishes `online` on the same topic once connected. From then on the status topic
always tells the truth: `online` while the connection lives, `offline` as soon as the
broker notices it is gone. Leaving cleanly is the one case the will does not cover,
since a DISCONNECT discards it, so the stopping branch publishes `offline` itself
before disconnecting.

`rumqttc` splits a connection into an `AsyncClient`, a cheap handle that queues
requests, and an `EventLoop`, which owns the socket. Nothing moves until someone
polls the event loop: polling sends the queued requests, reads incoming packets,
answers pings and reconnects. That is why `run` is a `select!` over three things, the
event loop, the image's `changed()` and the stop signal, and why `publish_changes`
uses `try_publish`:

```rust
/// Publishes the points whose value, time or quality changed since they
/// were last published. Signals without a value yet stay unpublished.
fn publish_changes(&mut self, client: &AsyncClient, snapshot: &Snapshot) {
    let signals = &snapshot.layout.signals;
    for (i, (signal, point)) in signals.iter().zip(&snapshot.points).enumerate() {
        let state = (point.value, point.at_s, point.quality);
        if point.quality == Quality::Bad(Cause::NoValue)
            || self.published[i] == Some(state)
        {
            continue;
        }
        let time = crate::unix_seconds(snapshot.wall_clock(point.at_s));
        let message = ValueMessage {
            value: Json::from(point.value),
            time: (time * 1000.0).round() as i64,
            quality: point.quality.to_string(),
        };
        let Ok(payload) = serde_json::to_vec(&message) else {
            continue;
        };
        let topic = self.topics.value(&signal.tag);
        // Never wait here: this task also polls the event loop that
        // empties the client's queue.
        if client.try_publish(topic, self.qos, true, payload).is_ok() {
            self.published[i] = Some(state);
        }
    }
}
```

`publish(...).await` waits until the client's queue has room, and only polling the
event loop makes room. Awaited inside the task that polls, it can wait forever. A full
queue simply leaves the point unpublished, and the next change publishes it again.
Values are published with QoS 0 by default: a value that is lost is replaced by the
next one, and the retained copy on the broker is always the latest. `MqttPublisher::qos`
raises it where losses matter more: a broker that bridges to another one (Chapter 16)
queues QoS 1 and 2 messages while its uplink is down, but not QoS 0.

When signals are added or removed, the publisher subscribes to the new commands and
publishes everything again, without leaving:

```rust
/// Takes a new layout on the same connection: subscribes to the
/// commands of the actuators it may write now, and publishes every
/// signal again. Signals were added or removed (a shadow comparison's
/// residual, a rebuilt line); the participant did not go away, so its
/// status stays `online`.
fn follow_layout(
    &mut self,
    client: &AsyncClient,
    layout: &Layout,
) -> Result<(), DriverError> {
    let mut commands = HashMap::new();
    for signal in &layout.signals {
        if self.writes.allows(&signal.tag, signal.kind) {
            let topic = self.topics.command(&signal.tag);
            if !self.commands.contains_key(&topic) {
                client.try_subscribe(topic.clone(), QoS::AtLeastOnce)?;
            }
            commands.insert(topic, signal.tag.clone());
        }
    }
    for topic in self.commands.keys() {
        if !commands.contains_key(topic) {
            client.try_unsubscribe(topic.clone())?;
        }
    }
    self.commands = commands;
    self.published = vec![None; layout.signals.len()];
    self.layout = layout.version;
    Ok(())
}
```

### Following a node

The other side, `MqttSource`, feeds signals from the value topics of one publishing
node. The interesting decision is what "connected" means. The source's own connection
to the broker says nothing about the publisher behind it, which may have been gone for
an hour while the broker happily serves its retained values. The source therefore
treats the publisher's status topic as the link: the session starts when the status
says `online` and ends when it says anything else.

```rust
impl Driver for MqttSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = (AsyncClient, EventLoop, Vec<DeviceUpdate>);

    /// Connects, subscribes, and waits for the publisher's retained status:
    /// `online` opens the session, anything else is a failed attempt.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        // Like every participant, the source has a status with a last will.
        let mut options = self.options.clone();
        let will =
            LastWill::new(self.own_status(), "offline", QoS::AtLeastOnce, true, None);
        options.set_clean_start(true).set_last_will(will);
        let (client, mut events) = AsyncClient::new(options, 256);
        loop {
            if let Event::Incoming(Packet::ConnAck(_)) = events.poll().await? {
                break;
            }
        }
        let status = self.topics.status(&self.publisher);
        client.try_subscribe(status, QoS::AtLeastOnce)?;
        for point in &self.points {
            client.try_subscribe(self.topics.value(&point.tag), QoS::AtMostOnce)?;
        }
        // Retained values may arrive before the status: keep them.
        let mut early = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let event = timeout_at(deadline, events.poll())
                .await
                .map_err(|_| format!("no status from `{}`", self.publisher))??;
            let Event::Incoming(Packet::Publish(publish)) = event else {
                continue;
            };
            match self.decode(&publish) {
                Message::Status(status) if status == "online" => {
                    let own = self.own_status();
                    client.try_publish(own, QoS::AtLeastOnce, true, "online")?;
                    break;
                }
                Message::Status(status) => {
                    return Err(format!("`{}` is {status}", self.publisher).into());
                }
                Message::Update(update) => early.push(update),
                Message::Other => {}
            }
        }
        Ok((client, events, early))
    }

    async fn run(
        &mut self,
        (client, mut events, early): Self::Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        for update in early {
            session.send(update).await?;
        }
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    let Event::Incoming(Packet::Publish(publish)) = event? else {
                        continue;
                    };
                    match self.decode(&publish) {
                        Message::Update(update) => session.send(update).await?,
                        Message::Status(status) if status != "online" => {
                            return Err(format!("`{}` went {status}", self.publisher).into());
                        }
                        _ => {}
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { address, raw, .. }) => {
                        let Some(point) = self.points.iter().find(|p| p.address == address)
                        else {
                            continue;
                        };
                        let message = CommandMessage {
                            value: Json::from(point.engineering(raw)),
                        };
                        let topic = self.topics.command(&point.tag);
                        let payload = serde_json::to_vec(&message)?;
                        client.try_publish(topic, QoS::AtLeastOnce, false, payload)?;
                    }
                    Some(DeviceCommand::Heartbeat { seq }) => {
                        let topic = self.topics.heartbeat(&self.options.client_id());
                        client.try_publish(topic, QoS::AtMostOnce, false, seq.to_string())?;
                    }
                    None => return Ok(()),
                },
                _ = &mut stopping => {
                    // A clean goodbye: a DISCONNECT discards the last will.
                    client.try_publish(self.own_status(), QoS::AtLeastOnce, true, "offline")?;
                    client.try_disconnect()?;
                    let drain = async { while events.poll().await.is_ok() {} };
                    let _ = tokio::time::timeout(Duration::from_millis(200), drain).await;
                    return Ok(());
                }
            }
        }
    }
}
```

After subscribing, `connect` waits for the publisher's retained status; values that
arrive first are kept and delivered once the session starts. A status of `offline`
fails the attempt, so the link stays down, and `twin2-io`'s supervisor keeps trying
with backoff until the publisher is back. During a session, the last will arriving on
the status topic ends it, and Chapter 6's layer does the rest: the signals turn
uncertain while the link reconnects and bad once it is lost.

The source is a participant too, so it has a status and a last will of its own, and,
when the application writes, a heartbeat on `plant/heartbeat/<client id>`, which a
node with a watchdog can watch. Decoding a message is the only protocol-specific step:

```rust
fn decode(&self, publish: &Publish) -> Message {
    let topic = String::from_utf8_lossy(&publish.topic);
    if topic == self.topics.status(&self.publisher) {
        return Message::Status(String::from_utf8_lossy(&publish.payload).into());
    }
    let Some(point) = self.by_topic.get(topic.as_ref()).map(|&i| &self.points[i])
    else {
        return Message::Other;
    };
    let message: ValueMessage = match serde_json::from_slice(&publish.payload) {
        Ok(message) => message,
        Err(error) => {
            warn!("{topic}: not a value: {error}");
            return Message::Other;
        }
    };
    let quality = message
        .quality
        .parse()
        .unwrap_or(Quality::Bad(Cause::Device));
    Message::Update(DeviceUpdate::Value {
        address: point.address.clone(),
        // MQTT carries engineering values; the device source scales
        // raw ones with the tag map.
        raw: point.raw(Value::from(message.value)),
        device_time_s: Some(message.time as f64 / 1000.0),
        quality,
    })
}
```

MQTT carries engineering values, the device source expects raw ones and scales them
with the tag map, so `point.raw` applies the scaling backwards; the publisher's time
becomes the device time, which the layer maps onto the application's timeline; and
the publisher's own verdict on quality is passed on, so a value that was already
stale at its source arrives stale.

![The status topic as the link: the machine connects with a last will of offline on plant/status/cell and publishes online and its values, retained; the monitor's source is connected only while that status says online, and writes commands and heartbeats on topics of its own.](../images/ch13-mqtt-status.svg)

### Brokers

A broker is infrastructure: in a plant it runs on a server or, in Chapter 16, on the
Raspberry Pi next to the line. The examples need one that starts with them, and
`rumqttd`, a broker written in Rust by the authors of `rumqttc`, can run inside the
program's own process:

```rust
/// Starts a broker with an MQTT 5 listener on a free port of 127.0.0.1 and
/// returns its address once it accepts connections. The broker runs on
/// threads of its own until the process ends: `rumqttd` 0.20 has no way to
/// stop it.
pub fn start_broker() -> std::io::Result<SocketAddr> {
    // rumqttd cannot report the port it bound, so pick a free one first.
    let addr = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let listener = ServerSettings {
        name: "mqtt5".into(),
        listen: addr,
        tls: None,
        next_connection_delay_ms: 1,
        connections: ConnectionSettings {
            connection_timeout_ms: 5_000,
            max_payload_size: 64 * 1024,
            max_inflight_count: 100,
            auth: None,
            external_auth: None,
            dynamic_filters: true,
        },
    };
    let config = Config {
        id: 0,
        // The defaults are all zero, and a zero segment size panics the
        // router at the first subscription.
        router: RouterConfig {
            max_connections: 100,
            max_outgoing_packet_count: 200,
            max_segment_size: 1024 * 1024,
            max_segment_count: 10,
            ..Default::default()
        },
        v5: Some(HashMap::from([("mqtt5".to_string(), listener)])),
        ..Default::default()
    };
    let mut broker = Broker::new(config);
    std::thread::Builder::new()
        .name("broker".into())
        .spawn(move || {
            // Blocks for as long as the listener runs.
            let _ = broker.start();
        })?;
    wait_until_listening(addr)?;
    Ok(addr)
}
```

Embedding it took some care. `rumqttd`'s configuration types are meant to be read
from its configuration file, and their defaults are zero, including a segment size
that panics the router at the first subscription, so the router's limits are set
explicitly. The broker cannot report the port it bound, so the function picks a free
port first, and `wait_until_listening` connects to learn when the listener is up. The
`v5` map declares an MQTT 5 listener. Both ends of every connection in this chapter
speak MQTT 5 (`rumqttc::v5`; the crate's top level is MQTT 3.1.1), because Chapter
14's ESP32 clients speak MQTT 5 and one broker serves them all.

For anything beyond an example, use a broker that is built to be run: Mosquitto, the
Eclipse project's broker, is small, packaged everywhere and speaks MQTT 3.1 to 5. The
MQTT example takes one from the environment instead of starting its own:

```sh
docker run -d --rm --name mosquitto -p 127.0.0.1:1883:1883 eclipse-mosquitto:2 \
    mosquitto -c /mosquitto-no-auth.conf
CH13_MQTT_BROKER=127.0.0.1:1883 cargo run -p ch13-protocols --example ch13_mqtt
```

Against Mosquitto 2.1.2 it prints the same as the run below, without the broker's
line. A broker outlives the programs that use it, and so do retained messages. Ask
Mosquitto what it holds after the run:

```sh
docker exec mosquitto mosquitto_sub -v -t 'plant/#' -W 1
```

```text
plant/status/cell offline
plant/status/monitor offline
plant/cell/belt_drive {"value":0.501,"time":1792120305385,"quality":"good"}
plant/cell/belt_encoder {"value":2425.0,"time":1792120305385,"quality":"good"}
...
plant/cell/oven_temp {"value":79.0,"time":1792120304885,"quality":"good"}
Timed out
```

Both participants left cleanly and said so. The values still say `good`, because a
retained message cannot change once its publisher is gone; their times tell how old
they are, and the status tells that nobody is measuring any more. That is why the
source treats the status as the link. A second run starts from these leftovers: its spy
sees `offline` and the old values first, and its monitor waits for the new machine's
`online`. `docker stop mosquitto` ends the broker, and its retained messages with it.

The configuration file in that command allows anonymous clients and is meant for a
laptop; a plant's broker needs users, access control lists (which client may publish
to which `set` topic) and TLS, which `rumqttc` supports through `rustls`, its default.

### Running `ch13_mqtt`

`examples/ch13_mqtt.rs` starts the broker, the machine with an MQTT publisher behind a
cable, a spy that subscribes to `plant/#` and prints the status messages and the first
value it sees, and the monitor:

```rust
/// The monitor's link: an MQTT source for the machine's node, writable
/// (for the stack light), with heartbeats on its own topic.
fn spawn_monitor(mut commands: Commands, setup: Res<Setup>) {
    let (host, port) = (setup.broker.ip().to_string(), setup.broker.port());
    let mut options = MqttOptions::new("monitor", host, port);
    options.set_keep_alive(std::time::Duration::from_secs(5));
    let map = cell_tag_map();
    let source = MqttSource::new(options, Topics::default(), MQTT_NODE, &map.signals);
    let link = commands
        .spawn_link("mqtt", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.2))
        .id();
    spawn_cell_signals(&mut commands, link);
}
```

The link is writable, with a heartbeat every half second and at most one write per
actuator per 200 ms. A script switches the stack light on at 1 s, cuts the machine's
cable at 2 s and restores it at 3.5 s:

```sh
cargo run -p ch13-protocols --example ch13_mqtt
```

```text
broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)
spy: plant/status/cell online
link mqtt: Connecting -> Connected
  6 signals: bad (no value) -> good
spy: plant/cell/oven_temp {"value":20.1,"time":1792120223808,"quality":"good"}
  1 signal: bad (no value) -> good
monitor: stack light on
  cell.stack_light command 1: pending -> sent
  cell.stack_light command 1: sent -> confirmed
monitor: cell.oven_temp = 27.4 degC, good
cable: cut
spy: plant/status/cell offline
link mqtt: Connected -> Reconnecting: `cell` went offline
  7 signals: good -> uncertain (link down)
  2 signals: uncertain (link down) -> bad (stale)
link mqtt: Reconnecting -> Lost: `cell` is offline
  5 signals: uncertain (link down) -> bad (link lost)
cable: restored
spy: plant/status/cell online
link mqtt: Lost -> Connected
  cell.stack_light command 2: pending -> sent
  5 signals: bad (link lost) -> good
  2 signals: bad (stale) -> good
  cell.stack_light command 2: sent -> confirmed
monitor: cell.oven_temp = 67.1 degC, good
```

Read it from the top. The link comes up when the machine's status says `online`, and
six signals turn good at once from their retained values; the oven follows later,
because its transmitter reports half a second late, as in Chapter 6. The stack light's
command goes from `sent` straight to `confirmed`: MQTT has no acknowledgment from the
receiver, only the broker's, so the only confirmation is the feedback, the machine's
next published value of the light. When the cable is cut, the machine's connection
drops, the broker publishes its will, and the spy sees `offline` within milliseconds.
The monitor's link reconnects, finds the retained `offline`, and after half a second
(`lost_after` in `quick_link`) counts as lost. Depending on timing, the two signals
with a period of 0.1 s may go bad as stale a moment before the link counts as lost;
both happen half a second after the cut. When the cable is back, the machine's
publisher reconnects, announces itself, publishes every value again, and the monitor
sends its intent once more (command 2), as Chapter 6's device source does after every
reconnect.

## Sparkplug B

Plain MQTT leaves three questions open: what is in a payload, whether a publisher is
still alive, and whether you missed a message. The layout above answers the first two
for this book's programs. Sparkplug B, an Eclipse specification (version 3.0.0),
answers all three for industrial use, in a way SCADA systems from several vendors
understand.

- **A fixed topic namespace**: `spBv1.0/<group>/<message type>/<edge node>`, for
  example `spBv1.0/Line1/NDATA/cell`. The message types are the node's birth, death,
  data and commands (`NBIRTH`, `NDEATH`, `NDATA`, `NCMD`), the same for devices behind
  the node (`DBIRTH` and so on), and `STATE` for host applications, on a topic of its
  own that names the host instead of a group and a node.
- **A protobuf payload** of *metrics*: named, typed and timestamped values. A birth
  declares every metric with its name, type, current value and an optional numeric
  *alias*; data messages may then send only aliases, which keeps them short.
- **Births and deaths.** The node registers an `NDEATH` as its last will, and
  publishes its `NBIRTH` once connected. Both carry a *bdSeq* metric, which counts the
  node's MQTT sessions, so that a host can tell the death of the current session from
  a late will of an earlier one.
- **Sequence numbers.** Every birth and data message carries `seq`, 0 for the birth,
  then counting up to 255 and wrapping. A gap means a lost message; the host does not
  guess what it carried but asks the node to be born again, by writing `true` to its
  `Node Control/Rebirth` metric in an `NCMD`.

The specification allows MQTT 3.1.1 and MQTT 5.0, so Sparkplug fits next to
Chapter 14's MQTT 5 nodes on one broker. `sparkplug-rs` provides the payload types
(generated from the specification's protobuf file) and topic names, and nothing more:
births, deaths, sequence numbers and rebirths are the application's job. The example,
`examples/ch13_sparkplug/`, has both sides: an edge node with the oven and the entry
barrier as metrics, and the twin as a host. Their shared file builds topics and
metrics:

```rust
/// `spBv1.0/Line1/NBIRTH/cell` and its siblings.
pub fn topic(kind: NodeMessageType) -> String {
    let name = TopicName::new_node_message(
        TopicNamespace::SPBV1_0,
        GROUP.to_string(),
        kind,
        NODE.to_string(),
    );
    name.to_string() // `ToString`, not `Display`, in sparkplug-rs 0.5
}
```

```rust
/// A metric with a name (births) or only an alias (data).
pub fn metric(
    name: Option<&str>,
    alias: Option<u64>,
    value: MetricValue,
    ms: u64,
) -> Metric {
    let datatype = match value {
        MetricValue::DoubleValue(_) => DataType::Double,
        MetricValue::BooleanValue(_) => DataType::Boolean,
        MetricValue::LongValue(_) => DataType::Int64,
        _ => DataType::Unknown,
    };
    let mut metric = Metric::new();
    metric.name = name.map(str::to_string);
    metric.alias = alias;
    metric.timestamp = Some(ms);
    metric.datatype = Some(datatype as u32);
    metric.value = Some(value);
    metric
}

pub fn payload(seq: Option<u64>, metrics: Vec<Metric>, ms: u64) -> Vec<u8> {
    let mut payload = Payload::new();
    payload.timestamp = Some(ms);
    payload.seq = seq;
    payload.metrics = metrics;
    payload.write_to_bytes().expect("a payload encodes")
}
```

The node, in `node.rs`, connects with its death certificate as the will and is born:

```rust
/// NBIRTH: sequence number 0, the session's bdSeq, the rebirth control,
/// and every metric with its name, alias, type and current value.
async fn birth(client: &AsyncClient, bd_seq: u64, process: &Process) {
    let ms = now_ms();
    let mut metrics = vec![
        metric(Some(BD_SEQ), None, MetricValue::LongValue(bd_seq), ms),
        metric(Some(REBIRTH), None, MetricValue::BooleanValue(false), ms),
    ];
    for (name, alias, value) in process.values() {
        metrics.push(metric(Some(name), Some(alias), value, ms));
    }
    let birth = payload(Some(0), metrics, ms);
    let _ = client
        .publish(topic(NBIRTH), QoS::AtMostOnce, false, birth)
        .await;
    println!("node: NBIRTH, bdSeq {bd_seq}, seq 0");
}
```

The host is a `twin2-io` driver behind the device source, like the MQTT source, with
the session's rules as its state:

```rust
/// Feeds the signals whose tags match the node's metric names
/// (`cell/oven_temp` is `cell.oven_temp`).
pub struct SparkplugSource {
    broker: SocketAddr,
    /// Metric name -> the signal's address.
    addresses: HashMap<String, String>,
    /// What the last birth declared: alias -> metric name.
    aliases: HashMap<u64, String>,
    /// The session the last birth belongs to.
    bd_seq: Option<u64>,
    next_seq: u64,
    rebirth_requested: bool,
}
```

A birth starts the picture afresh, and data is accepted only in sequence:

```rust
/// A birth starts the data afresh: it declares every metric, its alias
/// and its current value, and the session (bdSeq) it belongs to.
fn birth(&mut self, birth: &Payload) -> Vec<DeviceUpdate> {
    self.aliases.clear();
    let mut updates = Vec::new();
    for m in &birth.metrics {
        match m.name() {
            BD_SEQ => self.bd_seq = Some(m.long_value()),
            REBIRTH => {}
            name => {
                self.aliases.insert(m.alias(), name.to_string());
                updates.extend(self.update(name, &m.value, m.timestamp()));
            }
        }
    }
    self.next_seq = 1;
    self.rebirth_requested = false;
    println!(
        "host: NBIRTH, bdSeq {}, {} metrics",
        self.bd_seq.unwrap_or_default(),
        self.aliases.len()
    );
    updates
}
```

```rust
/// Data counts 0..=255 and wraps. A gap means a lost message: whatever
/// it carried is missing from the picture. `None` asks for a new birth;
/// data is ignored until it comes.
fn data(&mut self, data: &Payload) -> Option<Vec<DeviceUpdate>> {
    if self.rebirth_requested {
        return Some(Vec::new());
    }
    let seq = data.seq();
    if seq != self.next_seq {
        println!("host: NDATA seq {seq}, expected {}", self.next_seq);
        return None;
    }
    self.next_seq = (seq + 1) % 256;
    let named =
        |m: &sparkplug_rs::payload::Metric| self.aliases.get(&m.alias()).cloned();
    let updates = data.metrics.iter();
    Some(
        updates
            .filter_map(|m| self.update(&named(m)?, &m.value, m.timestamp()))
            .collect(),
    )
}
```

Where the MQTT source's link followed a status topic, this one follows births and
deaths: `connect` succeeds with a birth, and `run` returns, ending the session, at the
death of the current bdSeq. A node that was born before the host subscribed sends data
without a birth the host has seen, so `connect` asks for a rebirth:

```rust
/// Subscribes to the node's messages and waits for a birth. A node that
/// was born before the host subscribed sends data without one: ask it
/// to be born again.
async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
    self.rebirth_requested = false;
    let host = self.broker.ip().to_string();
    let mut options = MqttOptions::new("twin-host", host, self.broker.port());
    options.set_clean_start(true);
    let (client, mut events) = AsyncClient::new(options, 64);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let event = timeout_at(deadline, events.poll())
            .await
            .map_err(|_| format!("no birth from `{NODE}`"))??;
        match event {
            Event::Incoming(Packet::ConnAck(_)) => {
                let filter = format!("spBv1.0/{GROUP}/+/{NODE}");
                client.subscribe(filter, QoS::AtLeastOnce).await?;
            }
            Event::Incoming(Packet::Publish(message)) => {
                let topic = String::from_utf8_lossy(&message.topic).into_owned();
                let Some(payload) = decode(&message.payload) else {
                    continue;
                };
                match kind(&topic) {
                    Some(NBIRTH) => {
                        let updates = self.birth(&payload);
                        return Ok((client, events, updates));
                    }
                    Some(NDATA) if !self.rebirth_requested => {
                        println!("host: NDATA before any NBIRTH");
                        self.request_rebirth(&client).await?;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
```

The scenario starts the node before the host, loses one data message at 1.5 s and
crashes the node at 3 s; the node comes back two seconds later:

```sh
cargo run -p ch13-protocols --example ch13_sparkplug
```

```text
broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)
node: NBIRTH, bdSeq 0, seq 0
host: NDATA before any NBIRTH
host: rebirth requested
node: rebirth requested
node: NBIRTH, bdSeq 0, seq 0
host: NBIRTH, bdSeq 0, 2 metrics
link sparkplug: Connecting -> Connected
  2 signals: bad (no value) -> good
node: NDATA seq 6 lost on its way
host: NDATA seq 7, expected 6
host: rebirth requested
node: rebirth requested
node: NBIRTH, bdSeq 0, seq 0
host: NBIRTH, bdSeq 0, 2 metrics
node: crashes
host: NDEATH, bdSeq 0
link sparkplug: Connected -> Reconnecting: `cell` died
  2 signals: good -> uncertain (link down)
link sparkplug: Reconnecting -> Lost: no birth from `cell`
  2 signals: uncertain (link down) -> bad (link lost)
node: NBIRTH, bdSeq 1, seq 0
host: NBIRTH, bdSeq 1, 2 metrics
link sparkplug: Lost -> Connected
  2 signals: bad (link lost) -> good
```

Every rule of the session appears once: the rebirth for a host that came late, the
rebirth after a gap, the death delivered by the broker when the node's socket closed
without a DISCONNECT, and a new session with the next bdSeq.

> [!NOTE]
> Over MQTT 5, Sparkplug 3.0 asks a node that leaves cleanly to send a DISCONNECT
> with reason code 0x04, "Disconnect with Will Message", so that the broker delivers
> the death certificate itself. `rumqttc` 0.25's `disconnect` always sends reason code
> 0x00, a normal disconnection, which discards the will, so the example's node follows
> the specification's MQTT 3.1.1 rule instead: it publishes its `NDEATH` itself, then
> disconnects.

The example leaves out what a production host adds: the `STATE` messages with which a
*primary host* tells edge nodes that it is online (nodes may hold their data until it
is), devices behind a node, commands to metrics, and the many data types and
properties of the payload. Use Sparkplug when the plant's SCADA expects it, and the
plain layout of this chapter when the consumers are your own programs, which then read
the payloads with any MQTT tool.

## OPC UA

OPC UA is the protocol of the modern machine. A server publishes an *address space*:
nodes connected by references, organized into folders and objects, each identified by
a *node id*, a namespace index and an identifier, such as `ns=2;s=cell.oven_temp`. A
namespace is identified globally by its URI; the index is a short number the server
assigns, which may differ after the server restarts. The node of a variable carries
attributes, among them its data type, its access level and its value, and a client can
*browse* the space to discover what a server offers, which no Modbus client can.

A variable's value arrives as a *data value*: the value, a status code, a source
timestamp (when the value was true) and a server timestamp (when the server last knew
it). That is Chapter 6's reading almost field for field, which is no accident, since
Chapter 6 took its quality model from OPC UA's status codes. The mapping is short:

```rust
/// A quality as the OPC UA status code Chapter 6 modeled it on.
pub fn status_code(quality: Quality) -> StatusCode {
    match quality {
        Quality::Good => StatusCode::Good,
        Quality::Uncertain(Cause::Stale) => StatusCode::UncertainLastUsableValue,
        Quality::Uncertain(Cause::LinkDown) => {
            StatusCode::UncertainNoCommunicationLastUsableValue
        }
        Quality::Uncertain(_) => StatusCode::Uncertain,
        Quality::Bad(Cause::NoValue) => StatusCode::BadWaitingForInitialData,
        Quality::Bad(Cause::LinkLost) => StatusCode::BadCommunicationError,
        Quality::Bad(Cause::Device) => StatusCode::BadSensorFailure,
        Quality::Bad(_) => StatusCode::Bad,
    }
}

/// The inverse of [`status_code`]; codes it does not produce map to the
/// device as the cause.
pub fn quality(code: StatusCode) -> Quality {
    if code.is_good() {
        Quality::Good
    } else if code.is_uncertain() {
        let cause = if code.bits() == StatusCode::UncertainLastUsableValue.bits() {
            Cause::Stale
        } else if code.bits()
            == StatusCode::UncertainNoCommunicationLastUsableValue.bits()
        {
            Cause::LinkDown
        } else {
            Cause::Device
        };
        Quality::Uncertain(cause)
    } else {
        let cause = if code.bits() == StatusCode::BadWaitingForInitialData.bits() {
            Cause::NoValue
        } else if code.bits() == StatusCode::BadCommunicationError.bits() {
            Cause::LinkLost
        } else {
            Cause::Device
        };
        Quality::Bad(cause)
    }
}
```

A client reads a value once, or creates a *subscription* with *monitored items*. The
server then samples each item at the interval the client asked for, queues the
changes, and sends them in one notification per *publishing interval*. Data flows
from server to client without polling, with the timestamps of the source.

`async-opcua` 0.20 implements both sides in Rust. It continues the `opcua` crate,
whose last release was in January 2024; `open62541` 0.12 is the alternative, safe
bindings to the widely used C library of the same name, for a feature `async-opcua`
lacks or a stack the plant's vendor has already certified, at the cost of a C build.

### The twin as an OPC UA server

`OpcUaServer` builds an `async-opcua` server whose namespace comes from the snapshot's
layout:

```rust
/// Builds the server and its namespace from the snapshot's layout.
fn build(
    &self,
    snapshot: &Snapshot,
) -> Result<(opcua::server::Server, Namespace), DriverError> {
    let addr = self.local_addr()?;
    let url = format!("opc.tcp://{addr}/");
    // Trusting a client means moving its certificate here from
    // `rejected/`; the stack reads the directory but does not create it.
    std::fs::create_dir_all(self.pki_dir.join("trusted"))?;
    let mut builder = ServerBuilder::new()
        .application_name("Bevy twin")
        .application_uri("urn:bevy-beyond-games:twin:server")
        .product_uri("urn:bevy-beyond-games:twin2-protocols")
        .host(addr.ip().to_string())
        .port(addr.port())
        .pki_dir(&self.pki_dir)
        // A self-signed certificate, made once in the PKI directory:
        // without one the stack logs errors even for security `None`.
        .create_sample_keypair(true)
        .discovery_urls(vec![url])
        .add_endpoint(
            "none",
            ServerEndpoint::new_none("/", &[ANONYMOUS_USER_TOKEN_ID.to_string()]),
        )
        .with_node_manager(simple_node_manager(
            NamespaceMetadata {
                namespace_uri: self.namespace_uri.clone(),
                ..Default::default()
            },
            "twin",
        ));
    // async-opcua holds back a change that comes sooner than a monitored
    // item's sampling interval after the previous one until the next
    // sampling instant, and a further change in that time replaces it.
    // The image already is the sampling: a client that asks for 0 gets
    // every change.
    builder.limits_mut().subscriptions.min_sampling_interval_ms = 0.0;
    if self.encrypted {
        let users = [ANONYMOUS_USER_TOKEN_ID.to_string()];
        builder = builder
            .add_endpoint(
                "basic256sha256",
                ServerEndpoint::new_basic256sha256_sign_encrypt("/", &users),
            )
            .add_endpoint(
                "aes256sha256rsapss",
                ServerEndpoint::new_aes256_sha256_rsapss_sign_encrypt("/", &users),
            );
    }
    let (server, handle) = builder.build()?;
    let nodes = handle
        .node_managers()
        .get_of_type::<SimpleNodeManager>()
        .ok_or("no node manager for the twin's namespace")?;
    let ns = handle
        .get_namespace_index(&self.namespace_uri)
        .ok_or("the twin's namespace is not registered")?;
    let variables = self.add_nodes(&nodes, ns, &snapshot.layout);

    // Writes arrive in a callback that runs under the address space's
    // lock: hand them over, never touch the node manager from there.
    let (sender, written) = mpsc::channel(256);
    for (signal, id) in snapshot.layout.signals.iter().zip(&variables) {
        if !self.writes.allows(&signal.tag, signal.kind) {
            continue;
        }
        let (sender, tag) = (sender.clone(), signal.tag.clone());
        let accept = move |value: DataValue, _: &NumericRange| match sender
            .try_send((tag.clone(), value))
        {
            Ok(()) => StatusCode::Good,
            Err(_) => StatusCode::BadResourceUnavailable,
        };
        nodes.inner().add_write_callback(id.clone(), accept);
    }
    let namespace = Namespace {
        handle,
        nodes,
        variables,
        layout: snapshot.layout.version,
        written,
    };
    Ok((server, namespace))
}
```

The builder takes the application's identity (OPC UA applications are identified by
a URI, and the stack wants a certificate even when security is off, so it creates a
self-signed one), one endpoint with security mode `None` and anonymous users, and a
node manager for the twin's namespace.
`simple_node_manager` is `async-opcua`'s in-memory node manager: an address space
that the application fills, and values it sets. Two lines deserve a comment.
`min_sampling_interval_ms` is set to 0 because `async-opcua` otherwise holds back a
change that follows the previous one sooner than the sampling interval until the next
sampling instant, and a further change in that time replaces it; the process image
already *is* the sampling, once per step, so clients get every change when it happens. And the
write callback runs while the node manager holds its address space's lock, so it only
hands the write to a channel; touching the node manager from inside would deadlock.

The namespace has one folder under the standard `Objects` folder, one object per piece
of equipment (the `Name` of the entity a signal is `MountedOn`), and one variable per
signal:

```rust
/// The namespace: a root folder, an object per piece of equipment, a
/// variable per signal. Returns the variables in the layout's order.
fn add_nodes(
    &self,
    nodes: &SimpleNodeManager,
    ns: u16,
    layout: &Layout,
) -> Vec<NodeId> {
    let mut space = nodes.address_space().write();
    let root = NodeId::new(ns, self.root.clone());
    space.add_folder(&root, &self.root, &self.root, &NodeId::objects_folder_id());
    let equipment: BTreeSet<&str> = layout
        .signals
        .iter()
        .map(|s| s.equipment.as_str())
        .collect();
    for &name in equipment.iter().filter(|name| !name.is_empty()) {
        ObjectBuilder::new(&NodeId::new(ns, name), name, name)
            .has_type_definition(ObjectTypeId::BaseObjectType)
            .organized_by(root.clone())
            .insert(&mut *space);
    }
    let mut variables = Vec::new();
    for signal in &layout.signals {
        let id = NodeId::new(ns, signal.tag.clone());
        let name = signal.tag.rsplit('.').next().unwrap_or(&signal.tag);
        let (data_type, initial) = match signal.value {
            ValueKind::Bool => (DataTypeId::Boolean, variant(Value::Bool(false))),
            ValueKind::Number => (DataTypeId::Double, variant(Value::Number(0.0))),
        };
        let mut variable = VariableBuilder::new(&id, name, name)
            .data_type(data_type)
            .value(initial)
            .description(format!("{} ({})", signal.tag, signal.unit))
            .has_type_definition(VariableTypeId::BaseDataVariableType);
        variable = if signal.equipment.is_empty() {
            variable.organized_by(root.clone())
        } else {
            variable.component_of(NodeId::new(ns, signal.equipment.clone()))
        };
        if self.writes.allows(&signal.tag, signal.kind) {
            variable = variable.writable();
        }
        variable.insert(&mut *space);
        variables.push(id);
    }
    variables
}
```

Binary signals are `Boolean` variables, numbers `Double`, in engineering units, and
only writable actuators get a writable access level. In each session, the server's
task copies changed points into their variables:

```rust
/// Copies the points that changed into their variables: the value, the
/// quality as a status code, the time the value was true as the source
/// timestamp, and the time of the snapshot as the server timestamp, both on
/// the twin's clock. Subscribed clients are notified by the node manager.
fn push_values(
    running: &Namespace,
    snapshot: &Snapshot,
    pushed: &mut [Option<Point>],
) -> Result<(), StatusCode> {
    let server_time = date_time(snapshot.wall_clock(snapshot.now_s));
    let mut values = Vec::new();
    for (i, point) in snapshot.points.iter().enumerate() {
        if pushed[i] == Some(*point) {
            continue;
        }
        pushed[i] = Some(*point);
        // A value must come with its status: a variable without a value
        // reports Good, whatever status it carries.
        let value = DataValue {
            value: Some(variant(point.value)),
            status: Some(status_code(point.quality)),
            source_timestamp: Some(date_time(snapshot.wall_clock(point.at_s))),
            source_picoseconds: None,
            server_timestamp: Some(server_time),
            server_picoseconds: None,
        };
        values.push((&running.variables[i], None, value));
    }
    let subscriptions = running.handle.subscriptions();
    running.nodes.set_values(subscriptions, values.into_iter())
}
```

The node manager notifies subscribed clients itself. Note the comment: a data value
without a value reports `Good`, whatever status it carries, so even a signal that has
no value yet gets one, with the status `BadWaitingForInitialData`.

### A plain client

To see what a client sees, `examples/ch13_opcua.rs` uses `async-opcua`'s client
directly, without the signal layer. Connecting means choosing an endpoint, a
security policy and mode, and an identity:

```rust
async fn connect(url: &str) -> Result<Arc<Session>, Box<dyn std::error::Error>> {
    let mut client = ClientBuilder::new()
        .application_name("ch13_opcua client")
        .application_uri("urn:bevy-beyond-games:ch13:client")
        .pki_dir(std::env::temp_dir().join("ch13-opcua-client-pki"))
        .session_retry_limit(3)
        .client()
        .map_err(|errors| errors.join("; "))?;
    let endpoint = (
        url,
        "None",
        MessageSecurityMode::None,
        UserTokenPolicy::anonymous(),
    );
    let (session, event_loop) =
        client.connect_to_endpoint_directly(endpoint, IdentityToken::Anonymous)?;
    event_loop.spawn();
    session.wait_for_connection().await;
    Ok(session)
}
```

As with `rumqttc`, the session needs its event loop polled, here by a task of its
own (`event_loop.spawn()`). Node ids are built from the namespace's URI, looked up
once per session:

```rust
let ns = session.get_namespace_index(NAMESPACE_URI).await?;
println!("client: {NAMESPACE_URI} is namespace {ns}");
let nodes: Vec<NodeId> = WATCHED.iter().map(|tag| NodeId::new(ns, *tag)).collect();
```

The example reads three attributes of the oven's and the stack light's variables (data
type, access level, value), subscribes to both with a filter that reports changes of
value or status, writes `true` to the stack light and to the heater at 2.8 s, and
silences the oven's transmitter at 4.2 s:

```rust
for tag in ["cell.stack_light", "cell.heater"] {
    let write =
        WriteValue::value_attr(NodeId::new(ns, tag), Variant::Boolean(true));
    let status = session.write(&[write]).await?;
    println!("client: write {tag} := true -> {}", status[0]);
}
```

```sh
cargo run -p ch13-protocols --example ch13_opcua
```

```text
machine: OPC UA server on 127.0.0.1 (OS-assigned port)
client: urn:bevy-beyond-games:twin is namespace 2
client: ns=2;s=cell.oven_temp  Double, read only, BadWaitingForInitialData
client: ns=2;s=cell.stack_light  Boolean, read/write, Good
  ns=2;s=cell.oven_temp = 20.1  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 27.4  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 41.5  Good  source 0.5 s before server
client: write cell.stack_light := true -> Good
client: write cell.heater := true -> BadNotWritable
  ns=2;s=cell.stack_light = true  Good  source 0.0 s before server
  ns=2;s=cell.oven_temp = 54.6  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 67.1  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 67.1  UncertainLastUsableValue  source 2.6 s before server
  ns=2;s=cell.oven_temp = 67.1  Bad  source 5.6 s before server
```

Everything Chapter 6 modeled is visible on the wire. The oven had no value yet when
the client read it, and said so. Each temperature arrives with a source timestamp half
a second older than its server timestamp: the transmitter's delay, preserved from the
simulated device through the signal layer and the process image to a client in another
program. The stack light, which follows its command at once, has no such delay. The
write to the heater is refused with a status code, because the heater belongs to the
cell's own controller. And when the transmitter falls silent, the value stays 67.1 while
its status follows the reading's quality, uncertain after two periods and bad after
five, with a source timestamp that shows how old the value is. A client that displays
the status cannot mistake the frozen value for a live one.

To explore the server by hand, run the protocol panel at the end of the chapter, which
keeps its machine on the standard port 4840 when it is free, and connect a desktop
client to `opc.tcp://127.0.0.1:4840/`: UaExpert (free of charge from Unified
Automation, after registration, for Windows and Linux) is the usual choice, and
`opcua-commander`, built on Node.js, runs in a terminal anywhere. Browse to
`Objects/Twin/Cell` and the cell's variables are there.

### The OPC UA source

`OpcUaSource` feeds signals from a server's variables: one subscription, one monitored
item per signal. The monitored item is where OPC UA's model pays off:

```rust
/// A monitored item that reports changes of status as well as of value,
/// and queues up to ten changes between two publishes (a light barrier can
/// switch twice within one publishing interval).
fn monitor(node: NodeId, handle: u32) -> MonitoredItemCreateRequest {
    let filter = DataChangeFilter {
        trigger: DataChangeTrigger::StatusValueTimestamp,
        deadband_type: DeadbandType::None as u32,
        deadband_value: 0.0,
    };
    MonitoredItemCreateRequest::new(
        ReadValueId::from(node),
        MonitoringMode::Reporting,
        MonitoringParameters {
            client_handle: handle,
            sampling_interval: 0.0,
            filter: ExtensionObject::from_message(filter),
            queue_size: 10,
            discard_oldest: true,
        },
    )
}
```

The trigger `StatusValueTimestamp` reports a new timestamp even when the value is
unchanged, so the layer sees that a steady temperature is still being measured, and
staleness works as Chapter 6 defined it. The queue of ten keeps both edges of a light
barrier that switches twice within one publishing interval. A sampling interval of 0
asks for the fastest sampling the server offers, which for this chapter's server is
every change. The handle, the point's index plus one, comes back with every
notification, so the callback needs no lookup.

`connect` builds a client (with `session_retry_limit(0)`: the link's supervisor
retries, and the link's state tells the layer), connects to the endpoint, looks up the
namespace index by URI, because a server may number its namespaces differently after a
restart, and creates the subscription. The callback that receives data changes is
called by the session's event loop while it holds the subscription state's lock, so
it only forwards each change through a channel to `run`, which turns each data value
into a `DeviceUpdate`: the value, the source timestamp as device time, the status code
as quality. Commands become writes to the same variables, and the
write's status code becomes the acknowledgment. A write must match the variable's data
type, since servers refuse a `Double` for a `Float`, so the source writes in the type
of the last value it received (`variant_like`).

### Security

The examples use security mode `None`: no signatures, no encryption, anonymous users.
That is fine on a lab bench and nowhere else. OPC UA's security is built on X.509
certificates for both applications: each side presents its certificate, each side
decides whether it trusts the other, and the session is then signed, or signed and
encrypted, with a *security policy* such as `Basic256Sha256` or
`Aes256Sha256RsaPss`. `OpcUaServer::encrypted` adds both, in mode sign and encrypt,
next to `None`. Trust is a file operation: a client whose certificate the server does
not know is rejected, and its certificate lands in the server's `rejected/`
directory; someone who decides to trust it moves the file to `trusted/`. The test
`an_encrypted_endpoint_trusts_a_client_once_its_certificate_is_moved` in
`twin2-protocols/tests/opcua.rs` does exactly that and connects twice: refused, then
accepted. User authentication (user names and passwords, or user certificates) comes
on top and is not covered here. On a plant network, drop the `None` endpoint
altogether.

## Modbus

Modbus is older than most of the people who use it (Modicon published it in 1979), and
simpler than either of the others. A client asks a server for a range of numbered
items and gets them back. There are four tables:

```rust
/// The four tables of a Modbus device: two of bits, two of 16-bit words;
/// in each pair, one the client may only read, one it may also write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Table {
    /// Bits a client reads and writes (outputs).
    Coil,
    /// Bits a client only reads (inputs).
    DiscreteInput,
    /// Words a client only reads (measurements).
    InputRegister,
    /// Words a client reads and writes (setpoints, parameters).
    HoldingRegister,
}
```

There are no names, no types, no timestamps and no quality. A request names a
function (read coils, read input registers, write a single coil, and so on), a start
number and a count; a reply carries the bits or 16-bit words, or an *exception code*
when the device refuses: `IllegalFunction` (0x01), `IllegalDataAddress` (0x02),
`IllegalDataValue` (0x03), `ServerDeviceBusy` (0x06). One request reads at most 125
registers or 2000 bits. Modbus TCP wraps requests in a small header and runs on port
502; Modbus RTU sends them over a serial line, usually RS-485, where several devices
share one pair of wires and each answers to its own *unit identifier*, 1 to 247.

### Addresses in the tag map

Everything else is convention, documented, with luck, in the device's manual: which
register holds which value, in which type, in which units. The tag map's `address`
column writes that down in a short grammar of its own, `<table>:<number>[:<type>[:<word
order>]]`: `di:0` is discrete input 0, `ir:2:f32` a 32-bit float in input registers 2
and 3, `hr:0` holding register 0 as an unsigned 16-bit integer. The numbers are the
protocol's, counted from 0. Many manuals use another notation, in which "40001" means
holding register 0: the first digit names the table and the rest counts from 1, an
off-by-one that every Modbus integrator meets once.

A 32-bit value spans two registers, and which comes first is the device's choice:

```rust
/// How a value is stored: one bit, or one or two 16-bit registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    Bit,
    U16,
    I16,
    U32(WordOrder),
    I32(WordOrder),
    F32(WordOrder),
}

/// Which half of a 32-bit value comes first. Each register is big-endian
/// (bytes A B in register 1, C D in register 2, A most significant); the
/// order of the two registers is the device's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WordOrder {
    /// `abcd`: the high word in the first register (Modbus' own byte order
    /// carried over to words; the default).
    #[default]
    HighFirst,
    /// `cdab`: the low word in the first register ("word swapped").
    LowFirst,
}
```

```rust
/// A raw value (the engineering value before scaling, see the tag
/// map's `scale` and `offset`) as register contents. Integers are
/// rounded and saturate at the limits of their type.
pub fn encode(&self, raw: f64) -> Vec<u16> {
    let pair = |bits: u32, order: WordOrder| {
        let (high, low) = ((bits >> 16) as u16, bits as u16);
        match order {
            WordOrder::HighFirst => vec![high, low],
            WordOrder::LowFirst => vec![low, high],
        }
    };
    match self.encoding {
        Encoding::Bit => vec![u16::from(raw != 0.0)],
        Encoding::U16 => vec![raw.round() as u16],
        Encoding::I16 => vec![raw.round() as i16 as u16],
        Encoding::U32(order) => pair(raw.round() as u32, order),
        Encoding::I32(order) => pair(raw.round() as i32 as u32, order),
        Encoding::F32(order) => pair((raw as f32).to_bits(), order),
    }
}

/// Register contents as a raw value: the inverse of [`encode`].
///
/// [`encode`]: Self::encode
pub fn decode(&self, words: &[u16]) -> f64 {
    let pair = |order: WordOrder| -> u32 {
        let (high, low) = match order {
            WordOrder::HighFirst => (words[0], words[1]),
            WordOrder::LowFirst => (words[1], words[0]),
        };
        (u32::from(high) << 16) | u32::from(low)
    };
    match self.encoding {
        Encoding::Bit => f64::from(u8::from(words[0] != 0)),
        Encoding::U16 => f64::from(words[0]),
        Encoding::I16 => f64::from(words[0] as i16),
        Encoding::U32(order) => f64::from(pair(order)),
        Encoding::I32(order) => f64::from(pair(order) as i32),
        Encoding::F32(order) => f64::from(f32::from_bits(pair(order))),
    }
}
```

Scaling is the tag map's, as for every source: the belt drive is `hr:0` with a
scale of 0.001, so a speed of 0.5 m/s travels as the integer 500. Integers keep
Modbus' sixteen bits useful, which is why so many devices publish tenths of a degree
in a `u16` rather than a float in two registers.

### The register map as a server

`ModbusServer` derives a *register map* from the snapshot's layout, and checks it:

```rust
/// The register map of a process image, generated from the tag map's
/// addresses: which signal answers for each bit and register.
#[derive(Clone, Debug, Default)]
pub struct RegisterMap {
    pub version: u64,
    pub points: Vec<MapPoint>,
    /// Signals whose address is another protocol's: not served over Modbus.
    pub unmapped: Vec<String>,
    /// (table, first register) -> index into `points`.
    starts: BTreeMap<(Table, u16), usize>,
}

impl RegisterMap {
    /// Builds the map, or lists every problem: Modbus addresses that do not
    /// parse, points that overlap, numbers in bit tables, actuators in
    /// tables a client cannot write. A signal whose address names no Modbus
    /// table belongs to another protocol and is left out.
    pub fn new(layout: &Layout, writes: &Writes) -> Result<RegisterMap, Vec<String>> {
        let mut problems = Vec::new();
        let mut map = RegisterMap {
            version: layout.version,
            ..Default::default()
        };
        for (index, signal) in layout.signals.iter().enumerate() {
            if !address::is_modbus(&signal.address) {
                map.unmapped.push(signal.tag.clone());
                continue;
            }
            let address: ModbusAddress = match signal.address.parse() {
                Ok(address) => address,
                Err(problem) => {
                    problems.push(format!("{}: {problem}", signal.tag));
                    continue;
                }
            };
            if address.table.holds_bits() && signal.value == ValueKind::Number {
                problems.push(format!("{}: a number in a bit table", signal.tag));
            }
            let actuator = signal.kind == SignalKind::Actuator;
            if actuator && !address.table.is_writable() {
                problems
                    .push(format!("{}: an actuator in a read-only table", signal.tag));
            }
            map.points.push(MapPoint {
                address,
                index,
                tag: signal.tag.clone(),
                value: signal.value,
                unit: signal.unit.clone(),
                scale: signal.scale,
                offset: signal.offset,
                writable: writes.allows(&signal.tag, signal.kind),
            });
        }
        map.points
            .sort_by_key(|p| (p.address.table, p.address.number));
        for pair in map.points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.address.table == b.address.table
                && a.address.last() >= b.address.number
            {
                problems.push(format!("{} overlaps {}", b.tag, a.tag));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        for (i, point) in map.points.iter().enumerate() {
            map.starts
                .insert((point.address.table, point.address.number), i);
        }
        Ok(map)
    }
```

The map refuses what a device would never offer: overlapping points, numbers in a bit
table, actuators in a table a client cannot write. A signal whose address names no
Modbus table belongs to another protocol and is left out. A gap between points reads
as 0,
and a read past the last register is refused with `IllegalDataAddress`, as a real
device does. Writes are checked whole: a write must cover a writable point from its
first register to its last, because half of a 32-bit value merged with the old other
half is a value nobody wrote:

```rust
/// The writes that a write of holding registers from `start` stands
/// for. Every point it touches must be writable and written whole: half
/// of a 32-bit value is refused, not merged.
pub fn write_words(
    &self,
    start: u16,
    words: &[u16],
) -> Result<Vec<(String, Value)>, ExceptionCode> {
    let mut writes = Vec::new();
    let mut from = 0;
    while from < words.len() {
        // Past register 65535 there is nothing to write.
        let register = u16::try_from(usize::from(start) + from)
            .map_err(|_| ExceptionCode::IllegalDataAddress)?;
        let point = match self.find(Table::HoldingRegister, register) {
            Some(point) if point.writable && point.address.number == register => {
                point
            }
            _ => return Err(ExceptionCode::IllegalDataAddress),
        };
        let to = from + usize::from(point.address.width());
        let Some(whole) = words.get(from..to) else {
            return Err(ExceptionCode::IllegalDataAddress);
        };
        let raw = point.address.decode(whole);
        writes.push((point.tag.clone(), point.engineering(raw)));
        from = to;
    }
    Ok(writes)
}
```

`tokio-modbus` 0.17 runs the TCP server; the application supplies a `Service`, one
per connection, that answers each request:

```rust
/// Answers one client's requests from the latest snapshot. Never waits:
/// a read is a lookup, and a write is handed to the world through a
/// channel and acknowledged at once.
#[derive(Clone)]
struct ModbusService {
    image: watch::Receiver<Arc<Snapshot>>,
    map: Arc<RegisterMap>,
    requests: mpsc::Sender<ClientRequest>,
    heartbeat: Option<u16>,
    peer: String,
}

impl tokio_modbus::server::Service for ModbusService {
    type Request = Request<'static>;
    type Response = Response;
    type Exception = ExceptionCode;
    type Future = std::future::Ready<Result<Response, ExceptionCode>>;

    fn call(&self, request: Request<'static>) -> Self::Future {
        std::future::ready(self.answer(request))
    }
}

impl ModbusService {
    fn answer(&self, request: Request<'static>) -> Result<Response, ExceptionCode> {
        let snapshot = self.image.borrow().clone();
        let map = &self.map;
        // Signals were added or removed: until the session has built the
        // new map, an address may name another signal. Ask to come back.
        if snapshot.layout.version != map.version {
            return Err(ExceptionCode::ServerDeviceBusy);
        }
        match request {
            Request::ReadCoils(start, count) => map
                .read_bits(Table::Coil, start, count, &snapshot)
                .map(Response::ReadCoils),
            Request::ReadDiscreteInputs(start, count) => map
                .read_bits(Table::DiscreteInput, start, count, &snapshot)
                .map(Response::ReadDiscreteInputs),
            Request::ReadInputRegisters(start, count) => map
                .read_words(Table::InputRegister, start, count, &snapshot)
                .map(Response::ReadInputRegisters),
            Request::ReadHoldingRegisters(start, count) => map
                .read_words(Table::HoldingRegister, start, count, &snapshot)
                .map(Response::ReadHoldingRegisters),
            Request::WriteSingleCoil(coil, on) => {
                self.send(map.write_bits(coil, &[on])?)?;
                Ok(Response::WriteSingleCoil(coil, on))
            }
            Request::WriteMultipleCoils(start, bits) => {
                self.send(map.write_bits(start, &bits)?)?;
                Ok(Response::WriteMultipleCoils(start, bits.len() as u16))
            }
            Request::WriteSingleRegister(register, word) => {
                if self.heartbeat == Some(register) {
                    self.alive()?;
                } else {
                    self.send(map.write_words(register, &[word])?)?;
                }
                Ok(Response::WriteSingleRegister(register, word))
            }
            Request::WriteMultipleRegisters(start, words) => {
                self.send(map.write_words(start, &words)?)?;
                Ok(Response::WriteMultipleRegisters(start, words.len() as u16))
            }
            _ => Err(ExceptionCode::IllegalFunction),
        }
    }
```

The service never waits. A read is a lookup in the latest snapshot, and a write is
handed to the world through a channel and acknowledged at once; a full channel answers
`ServerDeviceBusy`, which tells the client to try again. So does a snapshot whose
layout is newer than the map: until the session has built a new map, a register
number might name another signal. The write reaches the
actuator's command a step later, which is how remote I/O behaves too: the
acknowledgment says the request was received, the feedback says it happened.

### The Modbus source: a poll loop

A Modbus client learns nothing unless it asks, so `ModbusSource` polls. Each poll
reads the points the tag map names, and adjacent points of one table share a request:

```rust
/// Groups the points into requests: per table, adjacent points (no gap)
/// in one request, up to the most one request may carry. A gap starts a
/// new request, because many devices refuse to read registers they do not
/// have.
fn plan(points: &[Point]) -> Vec<Block> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by_key(|&i| (points[i].modbus.table, points[i].modbus.number));
    let mut blocks: Vec<Block> = Vec::new();
    for i in order {
        let address = points[i].modbus;
        let max = if address.table.holds_bits() {
            2000
        } else {
            125
        };
        if let Some(block) = blocks.last_mut()
            && block.table == address.table
            && u32::from(block.start) + u32::from(block.count)
                == u32::from(address.number)
            && block.count + address.width() <= max
        {
            block.count += address.width();
            block.points.push(i);
            continue;
        }
        blocks.push(Block {
            table: address.table,
            start: address.number,
            count: address.width(),
            points: vec![i],
        });
    }
    blocks
}
```

The cell's seven points need four requests: one for the two coils, one for the two
discrete inputs, one for the four input registers of the encoder and the oven, one for
the holding register. A gap starts a new request rather than reading registers in
between, because many devices answer a read of a register they do not have with an
exception, and the whole request fails.

```rust
impl Driver for ModbusSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Context;

    async fn connect(&mut self) -> Result<Context, DriverError> {
        let slave = Slave(self.unit);
        let mut context = match &self.transport {
            Transport::Tcp(addr) => tcp::connect_slave(*addr, slave)
                .await
                .map_err(|error| format!("connect: {}", error.kind()))?,
            #[cfg(feature = "rtu")]
            Transport::Rtu { path, baud_rate } => rtu_context(path, *baud_rate, slave)?,
        };
        // An open connection proves nothing about the device behind it (a
        // gateway, a hung device): the link is up once the device answers.
        if let Some(block) = self.blocks.first() {
            // An exception is an answer too.
            let _answer = self.read(&mut context, block).await?;
        }
        Ok(context)
    }

    async fn run(
        &mut self,
        mut context: Context,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let mut ticks = interval(self.poll);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                _ = ticks.tick() => {
                    for block in &self.blocks {
                        // A timeout or a broken connection ends the session:
                        // a late answer would be taken for the next one.
                        let answer = self.read(&mut context, block).await?;
                        let (raw, quality) = match &answer {
                            Ok(raw) => (raw.clone(), Quality::Good),
                            Err(_) => (vec![0; usize::from(block.count)],
                                       Quality::Bad(Cause::Device)),
                        };
                        for (address, value) in self.values(block, &raw) {
                            let raw = if block.table.holds_bits() {
                                Value::Bool(value != 0.0)
                            } else {
                                Value::Number(value)
                            };
                            let update = DeviceUpdate::Value {
                                address,
                                raw,
                                device_time_s: None, // no clock: stamped on arrival
                                quality,
                            };
                            session.send(update).await?;
                        }
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { seq, address, raw }) => {
                        let ok = self.write(&mut context, &address, raw).await?;
                        session.send(DeviceUpdate::Ack { seq, ok }).await?;
                    }
                    Some(DeviceCommand::Heartbeat { seq }) => {
                        if let Some(register) = self.heartbeat {
                            let beat = context.write_single_register(register, seq as u16);
                            let answer = timeout(self.timeout, beat)
                                .await
                                .map_err(|_| no_answer(self.timeout))??;
                            // An exception: the device has no such register.
                            let _ = answer;
                        }
                    }
                    None => return Ok(()),
                },
                _ = &mut stopping => {
                    let _ = context.disconnect().await;
                    return Ok(());
                }
            }
        }
    }
}
```

Three decisions are in this driver. First, `connect` succeeds only when the device has
answered a read. A TCP connection proves nothing: a Modbus TCP gateway accepts
connections while the RTU device behind it is unplugged, and a hung device's network
stack may still accept them. Second, a timeout ends the session. A reply that
arrives after its timeout is still on its way, and the next request would read it.
Over TCP, `tokio-modbus` compares the reply's transaction id with the request's and
reports a mismatch as an error; over RTU there is no transaction id, and the late
reply would be taken for the answer to the next request, with the wrong registers
decoded into the wrong signals. A new connection starts clean. Third, the values are
stamped on arrival (`device_time_s: None`) and good unless the device answered with an
exception, because Modbus has nothing else to offer. Heartbeats, if the device has a
communication watchdog, are writes to a register.

Over a serial line, only the transport changes. With the feature `rtu`,
`ModbusSource::rtu` opens a port with `tokio-serial` and puts RTU framing on it, and
from there on the `Context` is the same as over TCP:

```rust
/// Opens a serial port and puts Modbus RTU framing on it: from here on, the
/// `Context` is the same as over TCP.
#[cfg(feature = "rtu")]
fn rtu_context(
    path: &str,
    baud_rate: u32,
    slave: Slave,
) -> Result<Context, DriverError> {
    let builder = tokio_serial::new(path, baud_rate);
    let port = tokio_serial::SerialStream::open(&builder)?;
    Ok(tokio_modbus::client::rtu::attach_slave(port, slave))
}
```

> [!NOTE]
> **Not yet run on hardware:** `ModbusSource::rtu` has not been run against a real
> RS-485 device for this book. To try it, connect one (an energy meter or a remote I/O
> module behind a USB-to-RS-485 adapter), set its baud rate and unit identifier, and
> run a small program like `ch13_modbus`'s part 2 with the device's register map.

For the other direction, a Modbus device on an ESP32, `rmodbus` 0.13 is a Modbus
server framework whose default `std` feature can be turned off, with fixed-size
storage from `heapless` or `fixedvec`; Chapter 14's nodes speak MQTT instead, and
Chapter 19 returns to Modbus devices in the loop.

### Running `ch13_modbus`

`examples/ch13_modbus.rs` has two parts. The first is a plain `tokio-modbus` client,
to see what any Modbus client sees:

```rust
/// Part 1: what a Modbus client sees: numbered bits and words.
async fn read_registers(addr: SocketAddr) -> Result<(), Box<dyn std::error::Error>> {
    let mut modbus = tcp::connect_slave(addr, Slave(1)).await?;
    let barriers = modbus.read_discrete_inputs(0, 2).await??;
    println!("client: discrete inputs 0-1 = {barriers:?}");
    let words = modbus.read_input_registers(2, 2).await??;
    println!(
        "client: input registers 2-3 = [{:#06x}, {:#06x}]",
        words[0], words[1]
    );
    // The tag map says `ir:2:f32`: high word first. A device with the
    // other word order would be `ir:2:f32:cdab`.
    for text in ["ir:2:f32", "ir:2:f32:cdab"] {
        let oven: ModbusAddress = text.parse()?;
        println!("  decoded as {oven}: {}", oven.decode(&words) as f32);
    }
    // Writes the register map refuses: the heater (an actuator of the
    // cell's own controller), the belt drive, a register nobody has.
    let heater = modbus.write_single_coil(0, true).await?;
    println!("client: write coil 0 (heater) -> {}", outcome(heater));
    let belt = modbus.write_single_register(0, 500).await?;
    println!(
        "client: write holding register 0 (belt drive) -> {}",
        outcome(belt)
    );
    let missing = modbus.read_input_registers(40, 1).await?;
    println!("client: read input register 40 -> {}", outcome(missing));
    Ok(())
}

fn outcome<T>(answer: Result<T, ExceptionCode>) -> String {
    match answer {
        Ok(_) => "ok".into(),
        Err(exception) => {
            format!("exception {exception:?} ({:#04x})", u8::from(exception))
        }
    }
}
```

The second follows the machine through a `ModbusSource` behind a cable, polled every
100 ms with a 500 ms timeout, writable, with heartbeats to the machine's heartbeat
register; the machine's server has a watchdog of 1.5 s. The script switches the stack
light on, stalls the cable at 1.5 s and restores it at 4.5 s:

```sh
cargo run -p ch13-protocols --example ch13_modbus
```

```text
machine: Modbus TCP server on 127.0.0.1 (OS-assigned port)
client: discrete inputs 0-1 = [false, false]
client: input registers 2-3 = [0x41a0, 0xcccd]
  decoded as ir:2:f32: 20.1
  decoded as ir:2:f32:cdab: -107613440
client: write coil 0 (heater) -> exception IllegalDataAddress (0x02)
client: write holding register 0 (belt drive) -> exception IllegalDataAddress (0x02)
client: read input register 40 -> exception IllegalDataAddress (0x02)
link modbus: Connecting -> Connected
  7 signals: bad (no value) -> good
monitor: stack light on
  cell.stack_light command 1: pending -> sent
  cell.stack_light command 1: sent -> acknowledged
  cell.stack_light command 1: acknowledged -> confirmed
cable: stalled (connected, but no byte passes)
  2 signals: good -> uncertain (stale)
  2 signals: uncertain (stale) -> bad (stale)
link modbus: Connected -> Reconnecting: no answer within 500 ms
  5 signals: good -> uncertain (link down)
link modbus: Reconnecting -> Lost: no answer within 500 ms
  5 signals: uncertain (link down) -> bad (link lost)
machine: watchdog: no client heard from, 1 actuator(s) to their defined state
cable: restored
link modbus: Lost -> Connected
  cell.stack_light command 2: pending -> sent
  cell.stack_light command 2: sent -> acknowledged
  5 signals: bad (link lost) -> good
  2 signals: bad (stale) -> good
  cell.stack_light command 2: acknowledged -> confirmed
```

The two registers of the oven's temperature, 0x41a0 and 0xcccd, are the float 20.1
with the high word first; read with the other word order, the same registers give
-107,613,440, a value no oven reaches but many dashboards have shown. The writes the
register map refuses come back as exceptions, the protocol's only way to say no.

The second part shows a failure TCP cannot see. While the cable is stalled the
connection stays open, and the first sign of trouble is silence: the belt's two
signals with a period of 0.1 s go stale before the request's 500 ms timeout ends the
session. The reconnects succeed at the TCP level, since the proxy still accepts
connections, and fail at the first read, which is why `connect` reads. Unlike MQTT's
command, this one is acknowledged: a Modbus write has a reply. Meanwhile the machine
hears nothing from its client for 1.5 s, and its watchdog puts the stack light, the
one actuator written through it, back to its defined state, off. When the cable is
back, the source resends its intent (command 2), and the light comes on again with
the monitor's consent rather than by chance.

## Writing to the plant

Every write in this chapter can reach a real actuator, so Chapter 6's rules apply, and
the servers add rules of their own, because now the application is the device and
someone else is writing.

> [!CAUTION]
> **Writing to real actuators, as a client and as a server.**
>
> - **Read-only by default.** A server's clients may write nothing until `Writes`
>   says otherwise, and then only the tags it lists (Chapter 19's controller writes
>   the robot cell's three actuators); `Writes::AllActuators` is for a client that
>   controls everything the server serves. OPC UA shows the decision in
>   each variable's access level, Modbus answers `IllegalDataAddress`, MQTT simply
>   does not subscribe.
> - **A watchdog on every write path.** A server with a watchdog puts the actuators
>   written through it into their defined state (off, zero) when no writing client
>   has shown a sign of life for a while, as a remote I/O module does when its
>   controller stops talking. A client that writes sends heartbeats. Off is not
>   always safe: Chapter 19 lets chosen actuators keep their last command instead.
> - **The controller keeps the last word.** Write a setpoint to a PLC that checks it,
>   not an output directly, and never let a protocol bypass an interlock.
> - **Separate networks.** Anyone who can reach a Modbus server can write its coils,
>   and an OPC UA endpoint with security `None` is no better. A write-capable server
>   belongs on a separated network segment, behind a firewall, never on the office
>   network; MQTT brokers need access control per topic.

The watchdog is the second half of `apply_client_writes`: every request, a write or
a heartbeat (`ClientRequest::Alive`), is a sign of life, and after `watchdog_s` of
silence the actuators written through that server, and only those, are set to zero
once, with a `WatchdogTripped` event.

## Putting it together: the protocol panel

`examples/ch13_protocol_panel.rs` is Chapter 6's signal panel with one change: the
source of the cell's signals can be switched between the local simulation and the
machine on the network, reached over MQTT, OPC UA or Modbus. The machine runs the same
cell and warms up for a minute of simulated time at twenty times real time before it
serves, so it is hot when the panel starts cold. The panel holds one read-only link
per protocol, all connected all the time:

```rust
/// One read-only device link per protocol, all connected all the time.
/// Signals fed by another source ignore their values.
fn setup(mut commands: Commands, mut network: ResMut<Network>) -> Result {
    commands.spawn(Camera2d);
    let signals = cell_tag_map().signals;
    let (host, port) = (network.broker.ip().to_string(), network.broker.port());
    let mqtt = MqttSource::new(
        MqttOptions::new("panel", host, port),
        Topics::default(),
        MQTT_NODE,
        &signals,
    );
    let url = network
        .machine
        .opcua_url
        .clone()
        .ok_or("no OPC UA server")?;
    let opcua = OpcUaSource::new(url, &signals);
    let modbus_addr = network.machine.modbus.ok_or("no Modbus server")?;
    let modbus = ModbusSource::new(modbus_addr, &signals)?;
    let read_only = DeviceSource::read_only;
    network.links = vec![
        (
            Source::Mqtt,
            commands
                .spawn_link("mqtt", mqtt, quick_link())
                .insert(read_only())
                .id(),
        ),
        (
            Source::OpcUa,
            commands
                .spawn_link("opcua", opcua, quick_link())
                .insert(read_only())
                .id(),
        ),
        (
            Source::Modbus,
            commands
                .spawn_link("modbus", modbus, quick_link())
                .insert(read_only())
                .id(),
        ),
    ];
    Ok(())
}
```

Each link receives values for all seven signals, but a device source applies a value
only to signals it feeds (Chapter 6), so the others are counted in
`DeviceSource::unknown` and ignored. Switching the source is one insert per signal:

```rust
/// Points every signal of the cell at the source, and gives the new source
/// the current commands, as after a reconnect.
fn switch(
    commands: &mut Commands,
    network: &mut Network,
    signals: &CellSignals,
    index: &SignalIndex,
    actuators: &mut Query<&mut ActuatorCommand>,
    to: Source,
) {
    let entity = match to {
        Source::Simulation => Some(signals.simulation),
        _ => network
            .links
            .iter()
            .find(|(s, _)| *s == to)
            .map(|(_, e)| *e),
    };
    let Some(source) = entity else { return };
    for signal in all_signals(signals, index) {
        commands.entity(signal).insert(FedBy(source));
        if let Ok(mut command) = actuators.get_mut(signal) {
            command.resend();
        }
    }
    network.source = to;
}
```

A tour switches every four seconds, simulation, MQTT, OPC UA, Modbus, and at 3 s it
silences the machine's temperature transmitter. The screenshot is taken at 14 s:

```sh
cargo run -p ch13-protocols --example ch13_protocol_panel
```

![The protocol panel at 14 s, fed over Modbus: the oven plot shows the local simulation, then its last value dashed as uncertain over MQTT and shaded as bad over OPC UA, because the machine's frozen readings are older, and the machine's frozen temperature solid as good over Modbus; the belt speed is the same through every source.](../images/screens/ch13_protocol_panel.png)

The plot of the oven tells the chapter's story. Until 4 s the panel shows its own
simulated oven, warming up from cold. Over MQTT the line does not jump to the machine's
oven, near 170 °C: the machine's transmitter fell silent at 3 s, and the publisher
sends only changes, so no new temperature comes. When the machine's reading turns
uncertain, two periods after its last sample, the publisher does forward it with that
verdict, but the value keeps its source timestamp, from before 3 s, and the panel
already holds a newer reading, its own simulation's. A sample older than the current
reading never replaces it (Chapter 6), so the panel keeps its value and judges it by
the same rules: dashed, uncertain, from about 5.5 s, and over OPC UA, whose frozen
value is just as old, shaded red, bad, from about 8.5 s. Neither protocol's verdict
was needed; the timestamps alone were enough. Over Modbus the line is solid and green,
at the machine's frozen value near 170 °C. Nothing got better: Modbus has no quality
and no timestamps, the server keeps answering with the last value it has, and the
client, which can only judge whether its requests succeed, stamps every answer good,
at the time it arrives. A dead transmitter behind Modbus looks like a very stable one.

That is the most important practical lesson about Modbus, and it has a standard
remedy: devices that care publish a status word or a "value valid" bit next to their
values, and the client's tag map reads it (Exercise 1). The signal table shows a
second detail: the cell's own controller still commands the belt drive and the
heater, and the read-only links refuse those commands, `failed (ReadOnly)`, exactly
as Chapter 6's write rules intend.

## The twin, version 2

Since Chapter 6, every station and belt of the twin has its sensors and actuators as
signals, named in the twin's tag map, each with a default Modbus address. This
chapter makes them reachable: `twin2-headless --serve` serves them with the servers of
`twin2-protocols`, so that a SCADA client, a historian or a PLC reads the simulated
line as it would read the real one. The code is in `twin2-app/src/protocols.rs`, and
the options are three, one per protocol:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-plc --serve --speed 60 \
    --hours 0.5 --report --opcua 127.0.0.1:4840 --modbus 127.0.0.1:5020 \
    --mqtt 127.0.0.1:1883
```

`--opcua ADDR` and `--modbus ADDR` bind a server, `--modbus-watchdog S` gives the Modbus
server a watchdog, `--mqtt HOST:PORT` publishes through a broker, `--mqtt-root ROOT`
changes the first level of the twin's topics, and `--mqtt-qos 1` publishes the values
with QoS 1, for a broker that bridges them onward (Chapter 16). Serving is the headless
binary's job: the twin that runs next to a PLC or on the Raspberry Pi of Chapter 16 has
no window, and a batch run, thousands of times faster than real time, refuses these
options, because no client could follow it. The binary passes them to one function:

```rust
/// Sets up what the options ask for: binds the servers now, so that a port
/// in use fails before anything runs, and spawns them once the plant is
/// loaded. Adds nothing at all when no protocol is asked for, so a run
/// without these options is the same run as before.
pub fn add_protocols(
    app: &mut App,
    options: &ProtocolOptions,
    node: &str,
) -> Result<(), String> {
    if !options.any() {
        return Ok(());
    }
    if !app.is_plugin_added::<TwinIoPlugin>() {
        app.add_plugins(TwinIoPlugin::default());
    }
    app.add_plugins(ProtocolsPlugin);
    if let Some(seconds) = options.hold_s {
        app.world_mut().resource_mut::<ProcessImage>().hold(seconds);
    }
    let image = app.world().resource::<ProcessImage>();
    let mut endpoints = TwinEndpoints::default();
    let mut pending = PendingServers::default();
    if let Some(addr) = options.opcua {
        let server = OpcUaServer::bind(addr, image.subscribe())
            .map_err(|e| format!("--opcua {addr}: {e}"))?;
        endpoints.opcua = server.endpoint_url().ok();
        pending.opcua = Some(server);
    }
    if let Some(addr) = options.modbus {
        let mut server = ModbusServer::bind(addr, image.subscribe())
            .map_err(|e| format!("--modbus {addr}: {e}"))?;
        if let Some(seconds) = options.modbus_watchdog_s {
            server = server
                .watchdog(seconds)
                .holding_on_watchdog(options.watchdog_hold.clone());
        }
        endpoints.modbus = server.local_addr().ok();
        pending.modbus = Some(server);
    }
    if let Some(broker) = &options.mqtt {
        let (host, port) = broker
            .rsplit_once(':')
            .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)))
            .ok_or_else(|| format!("--mqtt {broker}: expected HOST:PORT"))?;
        let topics = Topics::new(options.mqtt_root.clone());
        endpoints.mqtt = Some((broker.clone(), topics.status(node)));
        let qos = match options.mqtt_qos {
            0 => QoS::AtMostOnce,
            1 => QoS::AtLeastOnce,
            _ => QoS::ExactlyOnce,
        };
        let client = MqttOptions::new(node, host, port);
        let publisher = MqttPublisher::new(client, topics, image.subscribe());
        pending.mqtt = Some(publisher.qos(qos));
    }
    app.insert_resource(endpoints)
        .insert_resource(pending)
        .init_resource::<ServedLog>()
        .add_observer(log_writes)
        .add_observer(log_watchdog)
        .add_systems(OnEnter(AppState::Ready), spawn_servers.after(TwinStartup))
        .add_systems(
            RunFixedMainLoop,
            anchor_timestamps
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(in_state(AppState::Ready))
                .run_if(run_once),
        );
    Ok(())
}
```

Without any of these options the function returns at once and adds nothing, not even
the process image, so every run of the twin that does not serve is the run it was
before: `twin2-headless --hours 8 --seed 42 --report` prints the same report, byte for
byte. With them, the servers are bound before anything runs, so that a port already in
use stops the program with a message instead of a link that retries forever, and they
are spawned once the plant is loaded, because what their clients may write depends on
the line file.

### Who may write

A client of the twin is a controller of the line, and the line file already says
which decisions a controller outside the twin takes. Chapter 6 gave every station a
`load` and a `service` actuator, and made them decide for a station whose rules are
`external`. The plant `line1-plc` is line 1 with such a drill:

```toml
[[stations]]
name = "Drill"
dispatch = "external"
service = "external"
mean_cycle_s = 45.0
cycle_cv = 0.20
mtbf_h = 3.0
mttr_min = 5.0
scrap_rate = 0.005
```

The servers let clients write exactly those actuators:

```rust
/// The actuators a client may write: those the line file hands to a
/// controller outside the twin, and none of the stations' while the twin
/// runs its own program over the signals.
pub fn twin_writes(config: &LineConfig) -> Writes {
    let mut tags = HashSet::new();
    let stations = match config.signal_program {
        SignalProgram::None => config.stations.as_slice(),
        SignalProgram::Builtin => &[],
    };
    for station in stations {
        let prefix = station_prefix(&station.name);
        if station.rules.dispatch.trim() == "external" {
            tags.insert(format!("{prefix}.load"));
        }
        if station.rules.service.trim() == "external" {
            tags.insert(format!("{prefix}.service"));
        }
    }
    // The robot cell of the physical mode, under outside control (Chapter 19).
    if config.cell_control == CellControl::External {
        tags.extend(["cell.arm", "cell.quill", "cell.vacuum_valve"].map(String::from));
    }
    if tags.is_empty() {
        Writes::None
    } else {
        Writes::Tags(tags)
    }
}
```

On `line1`, whose stations follow their built-in rules, the twin is read-only; on
`line1-signals`, whose `signal_program` writes the actuators itself, too, because two
controllers writing one actuator is a fault, not a feature. A write that arrives
becomes `ActuatorCommand::set` in the `Control` set, where Chapter 6's built-in
program would have written, and the station's own interlocks still decide the moment:
`load` permits the drill to take a part, the drill takes it when one has arrived and
the drill is free. The run above wrote once, over MQTT:

```sh
docker exec mosquitto mosquitto_pub -t twin/drill/load/set -m '{"value":true}'
```

```text
Serving OPC UA at opc.tcp://127.0.0.1:4840/
Serving Modbus TCP at 127.0.0.1:5020
Publishing over MQTT through 127.0.0.1:1883, status twin/status/line1-plc
Line KPIs after 0.5 h
  output        30 good, 1 scrapped, 1 failures
...
Drill    100.0%  65.2% 100.0%  65.2%  75.1%   24.9%    0.0%     0
...
Client writes: drill.load 1
```

Without that write, the drill of `line1-plc` never loads a part, and everything after
it starves.

### Names, addresses and topics

Each protocol names the twin's signals by the conventions of this chapter:

- **OPC UA**: under `Objects/Twin`, one object per station (`Saw` to `Inspect`) with
  its station signals, and one per belt (`Conveyor 0 -> 1` and so on, the names of the
  twin's conveyor entities) with the `infeed_*` signals of the station it feeds. A
  variable's node id is its tag, `ns=2;s=drill.busy`; `drill.load` is writable on
  `line1-plc`, `saw.load` answers `BadNotWritable`.
- **Modbus**: the tag map's addresses, which Chapter 6 laid out in blocks per station:
  station *i* has discrete inputs `8i` to `8i+6`, coils `2i` (load) and `2i+1`
  (service), and input registers `4i` and `4i+1` (its good parts, a 32-bit counter)
  and `4i+2` (parts on its infeed belt). The plant's process values follow at input
  register 100. A signal whose address belongs to another protocol is left out of the
  register map.
- **MQTT**: `twin/<tag>`, `.` as `/`, with the status `twin/status/<plant>`. The twin
  publishes under a root of its own so that its simulated values are never mistaken
  for the plant's measurements, which share a broker with them in shadow mode
  (Chapters 14 and 16); `--mqtt-root plant` makes it stand in for the plant, as in
  virtual commissioning. Commands arrive on `twin/<tag>/set`.

A PLC programmer needs the register map in writing, and gets it from the twin itself:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-plc --print-register-map
```

```text
Modbus register map of line1-plc (Line 1 - pump housings): 55 signals, unit 1
Clients may write: drill.load, drill.service

table address  type     access     tag                    unit   scale
coil  0        bit      read       saw.load               bool
...
coil  4        bit      read/write drill.load             bool
coil  5        bit      read/write drill.service          bool
...
di    16       bit      read       drill.part_present     bool
di    17       bit      read       drill.busy             bool
...
di    22       bit      read       drill.infeed_full      bool
...
ir    8-9      u32      read       drill.good_count       count
ir    10       u16      read       drill.infeed_count     count
...
ir    100      u16      read       mill.spindle_temp      degC   x 0.1
ir    101      u16      read       mill.spindle_speed     rpm
ir    102      u16      read       wash.tank_temp         degC   x 0.1
```

The table comes from the same `RegisterMap` the server builds from its first process
image, through `RegisterMap::describe` in `twin2-protocols`, so the paper and the
server cannot disagree.

### Timestamps on the twin's clock

The twin's signals live on simulated time: Chapter 6 made the signal clock follow the
line's `SimClock`, the seconds since the start of the run. OPC UA and MQTT carry
wall-clock timestamps, so the twin decides once how one maps onto the other:

```rust
/// Source timestamps are the twin's simulated time on a wall-clock axis:
/// at the first step after the plant is ready, the twin's clock reads
/// "now", and from then on a simulated second is a second of the
/// timestamps. At `--speed 1` they are wall-clock times; at `--speed 60`
/// they run an hour ahead per minute, and say so.
fn anchor_timestamps(
    lines: Query<&SimClock, With<ProductionLine>>,
    mut image: ResMut<ProcessImage>,
) {
    let now_s = lines.iter().next().map_or(0.0, |clock| clock.now_s);
    image.set_epoch(SystemTime::now() - Duration::from_secs_f64(now_s.max(0.0)));
}
```

The system runs once, before the first fixed step after the plant is ready. From then
on, a client sees the twin's present as its own present at `--speed 1`, which is the
speed for a real controller; a scenario loaded later over BRP moves the twin's clock,
and its timestamps with it. At `--speed 60` the timestamps run ahead of the client's
clock, one simulated hour per minute: they are honest about the simulation, and a
client that judges staleness against its own clock must be told. The watchdog of
`--modbus-watchdog` counts simulated seconds too, and stands still while the line is
paused.

### A PLC against the twin

`examples/ch13_twin_plc.rs` in this chapter's crate puts the pieces together, as
Chapter 19 will with a real soft PLC. It runs `line1-plc` on a thread, at 60 times
real time, with the Modbus server and a watchdog of 30 simulated seconds, through the
same `add_protocols` as the binary:

```rust
/// The twin on a thread of its own, serving Modbus on a free port, with a
/// watchdog of 30 simulated seconds. Returns where it serves.
fn start_twin(stop: Arc<AtomicBool>) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let (bound, address) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let mut app = App::new();
        app.add_plugins((
            headless_plugins(),
            AssetPlugin {
                file_path: TWIN_ASSETS.to_string(),
                watch_for_changes_override: Some(false),
                ..default()
            },
            StatesPlugin,
            TwinCorePlugin::default().with_speed(SPEED),
            TwinScenariosPlugin {
                plant: "line1-plc".to_string(),
                seed: Some(42),
            },
            TwinControlPlugin,
        ));
        let options = ProtocolOptions {
            modbus: Some("127.0.0.1:0".parse().expect("an address")),
            modbus_watchdog_s: Some(30.0),
            ..default()
        };
        add_protocols(&mut app, &options, "line1-plc").expect("the server binds");
        let addr = app.world().resource::<TwinEndpoints>().modbus;
        let _ = bound.send(addr.expect("a Modbus server"));
        app.add_observer(|tripped: On<WatchdogTripped>| {
            println!(
                "twin: watchdog, {:.0} s without a client: {} actuator(s) off",
                tripped.silent_s, tripped.actuators
            );
        })
        .add_systems(Last, move |mut exit: MessageWriter<AppExit>| {
            if stop.load(Ordering::SeqCst) {
                exit.write(AppExit::Success);
            }
        });
        run_until_exit(&mut app, Duration::from_secs_f64(1.0 / 60.0));
        report(app.world_mut());
    });
    (address.recv().expect("the twin's address"), thread)
}
```

The PLC is a plain `tokio-modbus` client that knows nothing of Bevy, only the register
map:

```rust
/// The drill's points, from `twin2-headless --plant line1-plc
/// --print-register-map`: what a PLC programmer types into the PLC.
const DRILL_LOAD: u16 = 4; // coil 4, read/write
const DRILL_INPUTS: u16 = 16; // discrete inputs 16-22
const DRILL_COUNTS: u16 = 8; // input registers 8-9 (good, u32), 10 (infeed)
```

```rust
/// The PLC's program: one scan every 100 ms. While it runs, it writes the
/// drill's permission on every scan; every 1.5 s it shows what it reads.
async fn plc(addr: SocketAddr) -> Result<(), Box<dyn std::error::Error>> {
    let mut modbus = tcp::connect_slave(addr, Slave(1)).await?;
    let start = Instant::now();
    let mut scan = tokio::time::interval(Duration::from_millis(100));
    let mut next_report = 0.0;
    let mut running = true;
    loop {
        scan.tick().await;
        let t = start.elapsed().as_secs_f64();
        if t >= END_S {
            return Ok(());
        }
        if running && t >= RUN_S {
            running = false;
            println!("plc: STOP, no more writes");
        }
        if running {
            modbus.write_single_coil(DRILL_LOAD, true).await??;
        }
        if t >= next_report {
            next_report += 1.5;
            let load = modbus.read_coils(DRILL_LOAD, 1).await??[0];
            let bits = modbus.read_discrete_inputs(DRILL_INPUTS, 7).await??;
            let counts = modbus.read_input_registers(DRILL_COUNTS, 3).await??;
            let good = (u32::from(counts[0]) << 16) | u32::from(counts[1]);
            let full = if bits[6] { ", full" } else { "" };
            println!(
                "plc {t:4.1} s: drill load {load:<5}  busy {:<5}  \
                 infeed {}{full}  good {good}",
                bits[1], counts[2],
            );
        }
    }
}
```

It writes the drill's permission on every scan, as a PLC writes its outputs, for six
seconds, six simulated minutes, and then stops writing, as a PLC in STOP does:

```sh
cargo run -p ch13-protocols --example ch13_twin_plc
```

```text
twin: line1-plc at 60x real time, Modbus TCP on 127.0.0.1 (OS-assigned port), watchdog 30 s
plc  0.0 s: drill load false  busy false  infeed 2  good 0
plc  1.5 s: drill load true   busy false  infeed 1  good 2
plc  3.0 s: drill load true   busy true   infeed 1  good 3
plc  4.5 s: drill load true   busy true   infeed 1  good 5
plc: STOP, no more writes
plc  6.0 s: drill load true   busy true   infeed 0  good 7
twin: watchdog, 30 s without a client: 1 actuator(s) off
plc  7.5 s: drill load false  busy false  infeed 1  good 8
plc  9.0 s: drill load false  busy false  infeed 3  good 8
twin: after 9.4 simulated min, the drill made 8 good parts
twin: Client writes: drill.load 60
twin: Watchdog trips: 1
```

The first scan reads the drill before its first write has reached the twin. Then the
drill works as fast as its parts arrive, the infeed belt running nearly empty. Half a
second after the PLC stops, thirty simulated seconds, the twin's watchdog takes the
permission back; the drill finishes the part it holds and takes no other, and its belt
fills. Sixty writes in six seconds are the PLC's sixty scans: `set` ignores a value
that is already commanded, so they cost the twin nothing, and each one tells the
watchdog that the controller is alive. The exact numbers change a little from run to
run, because the PLC samples a twin that runs in real time.

The twin's other tests are in `twin2-app/tests/protocols.rs`: which plants are
writable, that every plant's tag map is a register map, a Modbus client that drives
the drill, and an OPC UA client that browses `Objects/Twin`, writes the drill's
permission and is refused the saw's.

## When not to use these protocols

- **Your own tools.** For a panel, an inspector or a script that talks to your own
  application, BRP (Volume 1, Chapter 17) gives you the whole `World` with no
  translation, and Volume 3 shares the twin between operators with a replication
  crate. The protocols are for software you do not control.
- **A plant with an aggregation server or a historian.** If an OPC UA aggregation
  server or a historian already collects every signal, connect once, to it, instead
  of to fifty devices, and let it own the connections, the buffering and the access
  rights.
- **Many devices, many protocols.** Converting between them is a gateway's job
  (Chapter 16), next to the devices, not the job of the Bevy application on an
  operator's desk.
- **Modbus when the device also offers OPC UA.** You get names, types, timestamps and
  quality for free, and a subscription instead of a poll loop.
- **MQTT without a broker you can run.** MQTT needs one, highly available if the
  plant depends on it; robots that talk peer to peer use Zenoh or DDS instead
  (Chapter 18).
- **An MQTT plugin for Bevy.** `bevy_mqtt` 0.11, released a day after Bevy 0.20,
  wraps `rumqttc` 0.25 for an application that only exchanges a few messages with a
  broker. Its user base is small, and a signal source needs link states, quality and
  the device contract, which a `twin2-io` driver gives every protocol alike.

## Common pitfalls

- **Taking a connection for a device.** An open TCP connection, or a connection to a
  broker, says nothing about the device behind it. Count a link as up when the device
  has answered (Modbus) or announced itself (an MQTT status, a Sparkplug birth).
- **A DISCONNECT that hides a departure.** A clean disconnect discards the last will;
  publish `offline` yourself before leaving.
- **Awaiting a publish inside the task that polls `rumqttc`'s event loop.** It waits for
  room that only polling makes. Use `try_publish`, or publish from another task.
- **Retained commands.** A retained `set` message is delivered again to a machine that
  restarts tomorrow. Retain values, which carry their time, never commands.
- **A fixed namespace index.** `ns=2` is the server's numbering of the moment. Look the
  index up by namespace URI on every connect.
- **Word order and the 40001 notation.** A float read with the wrong word order is a
  plausible-looking number some of the time; "40001" is holding register 0. Test each
  new device against a known value.
- **Answers after a timeout.** Over Modbus RTU, a late reply is taken for the next
  request's. End the session and reconnect.
- **Edges shorter than a poll.** A part that interrupts a barrier between two polls is
  invisible to a Modbus client. Expose a counter, or hold the edge for two poll
  periods (Chapter 19).

## Summary

- MQTT moves messages through a broker, OPC UA serves a typed address space with a
  status code and timestamps on every value, Modbus serves numbered bits and
  registers and nothing else. Who carries time and quality shapes the code more than
  any API.
- Each protocol client is a `twin2-io` driver that speaks Chapter 6's device contract,
  so scaling, clock mapping, link quality, acknowledgments, heartbeats and resends are
  the layer's job, the same for every protocol.
- The tag map is the contract with the plant: MQTT topics and OPC UA node ids derive
  from the tag, Modbus addresses come from its `address` column.
- As a server, the application publishes a process image once per step, in `Publish`;
  server tasks answer from the latest snapshot through a `watch` channel, and client
  writes return as `ActuatorCommand::set` in `Control`. No client sees half a step.
- Over MQTT, a publisher's retained status with a last will is its link; values are
  retained with their time and quality, commands never. Sparkplug B standardizes
  topics, payloads, births, deaths and sequence numbers; the session logic is yours.
- OPC UA's data value is Chapter 6's reading; a subscription delivers changes with
  their source timestamps, and security is certificates and trust lists.
- Modbus needs a register map, a word order and a poll loop; values are stamped on
  arrival, and a frozen value looks good unless the device publishes a status.
- Servers are read-only unless told otherwise, and every write path has a watchdog.
- The twin serves its signals with `twin2-headless --serve --opcua --modbus --mqtt`;
  clients may write only the actuators of `external` stations, and the twin prints its
  register map for the PLC programmer.

## Exercises

1. **Quality over Modbus.** Give the cell's Modbus server a status register: one bit
   per signal, set while the signal's reading is good, at an address of your choice in
   the input registers. Then teach the source to read it and pass the quality on. Run
   the protocol panel again: does the Modbus stretch now show the silent transmitter?
   *Hint:* the status word is one more point in the register map, computed from the
   snapshot's qualities in `read_words`; on the source side, a tag map column that
   names the status bit of each signal keeps `ModbusAddress` unchanged.
2. **Acknowledged MQTT commands.** Chapter 14's nodes acknowledge writes on
   `plant/<node>/ack`. Add a sequence number to `CommandMessage`, let `MqttPublisher`
   answer every command it receives on its node's `ack` topic, and let `MqttSource`
   turn the answer into `DeviceUpdate::Ack`. What does an acknowledgment mean here
   that the broker's PUBACK does not?
   *Hint:* `DeviceCommand::Write` already carries `seq`; the publisher can answer as
   soon as it has handed the write to the world, and refuse a tag its `Writes` does
   not allow.
3. **A deadband.** Subscribe to the oven with an absolute deadband of 0.5 °C in
   `OpcUaSource` and compare the number of values received (`LinkStatus::received`)
   over a minute with and without it. What happens to staleness when the oven holds
   its temperature?
   *Hint:* `DataChangeFilter` takes `DeadbandType::Absolute` and a `deadband_value`.
   The trigger decides what counts as a change: try `StatusValue` as well as
   `StatusValueTimestamp`, and watch what Chapter 6's staleness check makes of a
   steady oven.
4. **A Sparkplug command.** Make the Sparkplug host writable: an actuator command
   becomes an `NCMD` with the metric's name and value, and the node applies it and
   reports the new value in its next `NDATA`.
   *Hint:* the host already builds an `NCMD` for rebirths in `request_rebirth`; the
   command's confirmation comes from the data, as over plain MQTT.
5. **Two servers, one actuator.** Start the machine with both an OPC UA and a Modbus
   server that may write the stack light, write it from two clients at once, one
   switching it on and one off every second. What does the application see, and how
   would you give one client priority?
   *Hint:* both requests become `set` on the same `ActuatorCommand`; the last one
   applied in `Control` wins. Priority belongs in `Writes`, or in a system that runs
   before `apply_client_writes`.
