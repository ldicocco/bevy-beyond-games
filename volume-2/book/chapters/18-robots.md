# Chapter 18 · Robots: Zenoh, Copper and ROS 2

> [!NOTE]
> **Written, 23 October and 29 November 2026.** Part III, sixth chapter: robots as
> devices; Zenoh as a source of the signal layer, with liveliness as the link and
> queries as commands; the robot as an entity hierarchy; ROS 2 in one section; and
> exchanging messages with ROS 2 through `ros2-client` on DDS and through Zenoh by
> hand, tested against ROS 2 Lyrical (23 October). The Copper section (29 November)
> runs Copper's default branch at commit `838db1d2`, which supports Bevy 0.20 since 25
> November; no release has the port yet. The section moves to the first release that
> does; if none comes by Volume 2's cutoff in mid-January 2027, it stays on that commit
> (plan, decision 45). Builds on Volume 1, Chapters 8 (relationships and hierarchies)
> and 18 (transforms), and on Chapters 5 (the I/O layer), 6 (signals), 7 (the physics
> step), 9 (the robot cell), 12 (vehicles), 13 (protocols) and 17 (recording and
> replay).

Robots bring their own software. A robot arm in a cell comes with its controller,
an automated guided vehicle with its navigation stack, and a research robot in a
laboratory often runs ROS 2. A Bevy application meets them the way it meets every
other device in Part III: it reads their state, shows it, simulates them when they
are not there, and sends them goals. It never sends them motor currents.

What differs is the plumbing. Robot software is a graph of processes that exchange
many small, frequent messages: joint states at hundreds of hertz, laser scans,
camera images, transforms between coordinate frames. The protocols built for that
traffic, DDS under ROS 2 and more and more often Zenoh, are publish and subscribe
systems that need no central broker, unlike the MQTT of Chapter 13.

This chapter uses Zenoh, a protocol for publishing, subscribing and querying data,
written in Rust, to make a robot a source of Chapter 6's signal layer. It draws the
robot from those signals as a hierarchy of entities. And it reaches ROS 2, the common
middleware of the robotics world, without installing it: through `ros2-client`, a ROS
2 client in pure Rust, and through Zenoh, by writing ROS 2's wire format by hand.
Copper, a Rust runtime for robots that runs one task graph on hardware, in a Bevy
simulation or as a replay of its own logs, gets a section of its own, walked through on
its demo robot. The programs are in `code/crates/ch18-robots`; Copper's own programs run in
a checkout of its repository.

**In this chapter you will learn:**

- how robot data differs from plant signals: rates, coordinate frames, and values that
  belong to one instant
- what Zenoh offers (key expressions, publish, subscribe, query, liveliness) and how its
  peers, clients and routers find each other
- how a robot on Zenoh becomes a source of Chapter 6's signal layer, with liveliness as
  its link and queries as its commands
- how a robot's state maps onto entities, with its links as a hierarchy
- how Copper declares a robot's software as one task graph, runs it in a Bevy simulation
  that owns its clock, and replays its log, and what such a replay can and cannot show
- enough of ROS 2 to work with a ROS 2 system: nodes, topics, message types, middleware
- how to exchange messages with ROS 2 without installing it, through `ros2-client` on
  DDS or through Zenoh by hand, and why messages sometimes do not arrive

## Robots as devices

To Chapter 6's signal model, a robot is a device with a lot of state and a few
kinds of command. Its state is joint positions, a pose, a mode, a battery level. Its
commands are goals: a pose to reach, a route to drive, a program to start, a speed
to run it at.

Three things set robot data apart from the plant signals of Chapters 13 to 16. The
first is rate: a temperature changes in seconds, a joint in milliseconds, and a robot
reports its joints 100 to 1,000 times a second. The second is that its values belong
together. The six joint angles of an arm describe one pose only if they were all true at
the same instant, so a robot sends them as one message with one timestamp, not as six
signals that each arrive when they arrive. The third is geometry: a pose means nothing
without the coordinate frame it is expressed in, and a robot arm is a chain of frames,
one per link. Bevy already has the right structure for that chain. The hierarchy of
Volume 1, Chapter 8, with transforms that propagate down it (Volume 1, Chapter 18),
makes each link an entity whose transform is relative to its parent, so a joint reading
updates one local transform and the rest of the arm follows.

Robots also make Chapter 6's rule more pressing than any other device, because they
move. Bevy supervises; protective stops, speed limits near people and every other
safety function stay in the robot's controller and its safety hardware. The
application sends goals that the robot's own software is free to refuse, and this
chapter's robot does refuse some.

## Zenoh

Zenoh names data with *key expressions*, slash-separated paths such as
`lab/arm1/state`. A program can publish to a key, subscribe to a key expression, or
send a *query* that *queryables* answer, which gives request and response, and stored
data, in the same protocol. On top of that, *liveliness tokens* tell everyone
interested whether a participant is still there. Programs connect to each other
directly, or through Zenoh routers across networks. Compared with MQTT, there is no
broker to run, and queries are part of the protocol rather than a convention on top of
it.

| | MQTT (Chapter 13) | Zenoh | DDS (under ROS 2) |
|---|---|---|---|
| Broker | required | optional (routers) | none |
| Request and response | by convention | queries and queryables | services, built on topics |
| "Is it still there?" | the last will | liveliness tokens | discovery, with leases |
| Typical traffic | plant signals, telemetry | robots, devices, edge to cloud | robot internals |

The crate is `zenoh` 1.10.2, of the Eclipse Zenoh project, and it does not depend on
Bevy. The chapter's crate takes it with TCP as its only transport, the one a ROS 2
router listens on; the default features add QUIC, TLS, UDP, WebSocket and Unix
sockets:

```toml
# Zenoh 1.x, with TCP only: the transport a ROS 2 router (`rmw_zenohd`)
# listens on. The default features add QUIC, TLS, UDP, WebSocket and Unix
# sockets.
zenoh = { version = "1.10.2", default-features = false, features = ["transport_tcp"] }
# CDR, the encoding of ROS 2 messages, for the messages written by hand on
# Zenoh (the version RustDDS, below, uses).
cdr-encoding = "0.11.0"
byteorder = "1.5"

[dev-dependencies]
# A ROS 2 client in pure Rust, on RustDDS: the middleware a ROS 2 system
# uses by default. The feature names the distribution it is compiled for.
ros2-client = { version = "0.11.1", default-features = false, features = ["dds", "lyrical"] }
```

### Keys, sessions and modes

A key expression is a path of *chunks* separated by `/`. In a subscription or a
query, `*` matches exactly one chunk and `**` any number of them, so
`lab/*/state` follows every robot's state and `lab/arm1/**` everything about one arm.
Two characters are reserved, `#` and `?`, which a key may not contain; the second
separates a key from the parameters of a query. Keys are where a plant's hierarchy
lives, as topics are in MQTT: this chapter's arm is `lab/arm1`, and the application
answers questions about it under `twin/arm1`.

A program talks to Zenoh through a *session*, opened with `zenoh::open` and a
configuration. The configuration's most important setting is the session's *mode*:

- A **peer** listens for connections (by default on every interface, at a port the
  operating system picks), connects to the peers it finds, and talks to them directly.
- A **client** connects to one router or peer and leaves the routing to it. It listens
  nowhere.
- A **router** listens on port 7447 and routes between everyone connected to it. It is
  what joins networks, and what ROS 2's Zenoh middleware runs on every computer.

By default, peers and clients also find each other by *scouting*: they announce
themselves on the multicast group 224.0.0.224, port 7446, and connect to whatever
answers. That is convenient on a laptop and surprising on a plant network, where a
program can join a Zenoh network it happens to share a LAN with. The chapter's programs
switch it off and name their endpoints:

```rust
/// A Zenoh peer that listens on `endpoint` and finds no one by itself:
/// multicast scouting is off, so a program never joins a Zenoh network it
/// happens to share a LAN with.
pub fn listening_peer(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    set(&mut config, "mode", r#""peer""#);
    set(
        &mut config,
        "listen/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}

/// A Zenoh peer that connects to `endpoint` and listens nowhere: the
/// application's side of a link to a robot. A peer notices at once when the
/// robot's session ends, and its liveliness token with it.
pub fn connecting_peer(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    set(&mut config, "mode", r#""peer""#);
    set(
        &mut config,
        "connect/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "listen/endpoints", "[]");
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}

/// A Zenoh client that connects to `endpoint`: a router, or a peer that
/// serves queries. Opening the session fails at once if no one answers
/// there. A client learns what leaves the network from its router, so it is
/// the wrong mode for a link straight to a robot.
pub fn client_of(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    set(&mut config, "mode", r#""client""#);
    set(
        &mut config,
        "connect/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}

/// Sets one entry of a Zenoh configuration, as JSON5.
fn set(config: &mut zenoh::Config, key: &str, value: &str) {
    config
        .insert_json5(key, value)
        .unwrap_or_else(|e| panic!("{key}: {e}"));
}
```

The robot listens, the application connects to it as a peer, and a tool that only asks
a question connects as a client. The section on the source explains why the
application is a peer and not a client.

Zenoh brings its own runtime. A session's network work runs on Zenoh's own tokio
runtimes, five small thread pools (for the application, accepting connections,
sending, receiving and the network), six threads by default. Your code only awaits
futures that hand values to and from those pools, so a session can be opened and used
from a task on Chapter 5's runtime, from a thread of its own, or from a Bevy system
with Zenoh's synchronous `.wait()`. There is one restriction. Some of Zenoh's calls
block in place while they wait for its runtime, which tokio allows only on its
multithreaded scheduler; on the current-thread one, Zenoh panics: "Zenoh runtime doesn't
support Tokio's current thread scheduler". A program that gives Zenoh a runtime of its
own makes it a multithreaded one, even with one worker.

### The robot on the network

The robot of this chapter is Chapter 9's SCARA arm: an upper arm of 40 cm and a
forearm of 35 cm turning about vertical axes, and a quill with an 11 cm stroke. Its
controller, in `src/arm.rs`, runs a pick-and-place program between two spots a quarter
turn apart, with the same trapezoidal profiles and axis limits as in Chapter 9, and
accepts two goals: a speed override from 10 to 100 percent, which scales the program's
time, and holding still. It is the other side of the cable, so it knows nothing of Bevy.
What it says and what it accepts are three types, encoded with `postcard`, the format of
Chapter 14's messages:

```rust
/// What the controller publishes, 100 times a second.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmState {
    /// Counts every message: a gap shows a lost one.
    pub seq: u32,
    /// The controller's clock: seconds since it started.
    pub time_s: f64,
    /// Shoulder and elbow in radians, the quill in meters, as in [`JOINTS`].
    pub positions: [f32; 3],
    pub velocities: [f32; 3],
    /// The speed override, in percent of programmed speed.
    pub speed_percent: u8,
    /// Whether the program runs (`false`: holding still where it is).
    pub running: bool,
    /// Whether the cup holds a part.
    pub gripping: bool,
}

/// A goal the application sends. The controller may refuse it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ArmCommand {
    /// Scale the program's speed: 10 to 100 percent.
    SetSpeed(u8),
    /// Hold still where the arm is (`false`), or go on (`true`).
    Run(bool),
}

/// The controller's answer to a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CommandReply {
    Accepted,
    Refused(String),
}
```

`src/robot.rs` puts the controller on the network, on a thread of its own, as a
robot's computer would run it. Under its root, `lab/arm1`, it offers three keys: its
state on `lab/arm1/state`, published every 10 ms; a queryable on `lab/arm1/command`
that answers each command with a reply; and a liveliness token on `lab/arm1/alive`:

```rust
async fn run_robot(
    config: zenoh::Config,
    keys: RobotKeys,
    publishing: Arc<AtomicBool>,
    mut stopped: tokio::sync::oneshot::Receiver<()>,
    ready: std::sync::mpsc::Sender<Result<(), zenoh::Error>>,
) {
    let declared = async {
        let session = zenoh::open(config).await?;
        let token = session.liveliness().declare_token(keys.alive()).await?;
        let publisher = session.declare_publisher(keys.state()).await?;
        let queryable = session.declare_queryable(keys.command()).await?;
        Ok::<_, zenoh::Error>((session, token, publisher, queryable))
    };
    let (session, _token, publisher, queryable) = match declared.await {
        Ok(declared) => {
            let _ = ready.send(Ok(()));
            declared
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let mut arm = ArmController::new();
    let period = Duration::from_millis(10);
    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                arm.step(period.as_secs_f32());
                let state: ArmState = arm.state();
                if publishing.load(Ordering::Relaxed) {
                    let bytes = postcard::to_allocvec(&state).expect("a state encodes");
                    if publisher.put(bytes).await.is_err() {
                        break;
                    }
                }
            }
            Ok(query) = queryable.recv_async() => {
                let reply = match query.payload().map(|p| p.to_bytes()) {
                    Some(bytes) => match postcard::from_bytes::<ArmCommand>(&bytes) {
                        Ok(command) => arm.command(&command),
                        Err(e) => CommandReply::Refused(format!("not a command: {e}")),
                    },
                    None => CommandReply::Refused("no command".into()),
                };
                let bytes = postcard::to_allocvec(&reply).expect("a reply encodes");
                let _ = query.reply(query.key_expr().clone(), bytes).await;
            }
            _ = &mut stopped => break,
        }
    }
    let _ = session.close().await;
}
```

The three declarations are the whole protocol. A publisher is declared once for a
key, which lets Zenoh prepare the route to its subscribers; a queryable hands each
query over with its payload, and `query.reply` answers it; and the token exists for as
long as the session that declared it. When the session closes, or the process dies and
its connections drop, Zenoh withdraws the token, and everyone who subscribed to it
learns that the robot is gone. That is MQTT's last will, built into the protocol, and
the application's link to the robot is built on it.

### A source for the signal layer

Chapter 13 made each protocol a *source*: a `twin2-io` driver whose values are
`DeviceUpdate`s and whose commands are `DeviceCommand`s, so that Chapter 6's device
source does the scaling, the clocks, the quality and the acknowledgments the same for
every protocol. Zenoh joins them. The tag map's address column names a key expression
and the field of the message published there, separated by `#`, the character a key
expression may not contain:

```text
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
arm1.shoulder,Arm1,sensor,rad,lab/arm1/state#shoulder,,,0.05,,,,
arm1.elbow,Arm1,sensor,rad,lab/arm1/state#elbow,,,0.05,,,,
arm1.quill,Arm1,sensor,m,lab/arm1/state#quill,,,0.05,,,,
arm1.gripping,Arm1,sensor,bool,lab/arm1/state#gripping,,,0.05,,,,
arm1.speed_percent,Arm1,actuator,%,lab/arm1/state#speed_percent,,,0.05,1,,,
arm1.running,Arm1,actuator,bool,lab/arm1/state#running,,,0.05,1,,,
```

The joints and the grip are sensors. The speed override and the run flag are
actuators whose feedback is in the same message: a command is confirmed when the
robot reports the new value. The period of 50 ms is not the robot's rate, which is
100 Hz, but what the application accepts between messages; after two periods without
one, the readings turn uncertain, after five bad, as in Chapter 6. Two small functions
are all the source knows about the arm's messages:

```rust
/// The values of one state message, by field name: the names after `#` in
/// the tag map's addresses.
pub fn fields(state: &ArmState) -> [(&'static str, Value); 6] {
    let joint = |i: usize| (JOINTS[i], Value::Number(f64::from(state.positions[i])));
    [
        joint(0),
        joint(1),
        joint(2),
        (
            "speed_percent",
            Value::Number(f64::from(state.speed_percent)),
        ),
        ("running", Value::Bool(state.running)),
        ("gripping", Value::Bool(state.gripping)),
    ]
}

/// The command that writes a field, for the actuators: `None` if the field
/// cannot be written.
pub fn command_for(field: &str, raw: Value) -> Option<ArmCommand> {
    match (field, raw) {
        ("speed_percent", Value::Number(x)) => {
            Some(ArmCommand::SetSpeed(x.round() as u8))
        }
        ("running", Value::Bool(run)) => Some(ArmCommand::Run(run)),
        _ => None,
    }
}
```

The driver itself, `ZenohSource`, holds a configuration and the robot's keys:

```rust
/// Feeds signals from one robot's state messages, and sends their
/// commands as queries the robot answers.
///
/// The link is up while the robot's liveliness token exists: when the
/// robot leaves the network, Zenoh withdraws the token, the session ends,
/// and the device source marks the signals uncertain, then bad.
pub struct ZenohSource {
    config: zenoh::Config,
    keys: RobotKeys,
    /// How long the robot may take to answer a command.
    pub reply_timeout: Duration,
}

impl ZenohSource {
    /// A source for the robot under `keys`, reached with `config`.
    pub fn new(config: zenoh::Config, keys: RobotKeys) -> Self {
        Self {
            config,
            keys,
            reply_timeout: Duration::from_millis(500),
        }
    }

    /// The address of a field of the robot's state: `lab/arm1/state#elbow`.
    pub fn address(&self, field: &str) -> String {
        format!("{}#{field}", self.keys.state())
    }
}
```

```rust
impl Driver for ZenohSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Connection;

    /// Opens a session and asks whether the robot is alive: a robot that
    /// is not is a failed attempt, as an unreachable one is.
    async fn connect(&mut self) -> Result<Connection, DriverError> {
        let session = zenoh::open(self.config.clone()).await?;
        // Subscribe first, so that a robot that leaves between the question
        // and the subscription is still noticed.
        let alive = session
            .liveliness()
            .declare_subscriber(self.keys.alive())
            .await?;
        let tokens = session.liveliness().get(self.keys.alive()).await?;
        if tokens.recv_async().await.is_err() {
            let _ = session.close().await;
            return Err(format!("no robot alive at `{}`", self.keys.alive()).into());
        }
        let states = session.declare_subscriber(self.keys.state()).await?;
        Ok(Connection {
            session,
            states,
            alive,
        })
    }

    async fn run(
        &mut self,
        connection: Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let Connection {
            session: zenoh,
            states,
            alive,
        } = connection;
        // Replies arrive on tasks of their own, so that a slow answer never
        // holds up the state messages; they come back through this channel.
        let (acks, mut acked) = mpsc::channel::<(u64, bool)>(16);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        let ended = loop {
            tokio::select! {
                sample = states.recv_async() => {
                    let sample = sample?;
                    let state: ArmState = postcard::from_bytes(&sample.payload().to_bytes())?;
                    for (field, raw) in fields(&state) {
                        let update = DeviceUpdate::Value {
                            address: self.address(field),
                            raw,
                            device_time_s: Some(state.time_s),
                            quality: Quality::Good,
                        };
                        session.send(update).await?;
                    }
                }
                token = alive.recv_async() => {
                    if token?.kind() == SampleKind::Delete {
                        break Err("the robot left the network".into());
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { seq, address, raw }) => {
                        self.send_command(&zenoh, seq, &address, raw, acks.clone()).await?;
                    }
                    // The robot does not watch the application's heartbeat.
                    Some(DeviceCommand::Heartbeat { .. }) => {}
                    None => break Ok(()),
                },
                Some((seq, ok)) = acked.recv() => {
                    session.send(DeviceUpdate::Ack { seq, ok }).await?;
                }
                _ = &mut stopping => break Ok(()),
            }
        };
        let _ = zenoh.close().await;
        ended
    }
}
```

`connect` opens a session, subscribes to the robot's token, and then asks whether the
token exists: a liveliness query returns the tokens that match, and none means no
robot. Subscribing first closes the gap in which a robot could leave between the
question and the subscription. A robot that is not there fails the attempt, exactly as
an unreachable one does, and `twin2-io`'s supervisor retries with its backoff. During
the session, `run` waits for four things at once: a state message, which becomes one
`DeviceUpdate` per field with the robot's clock as device time, so all six signals carry
the same instant; a liveliness sample, where a `Delete` ends the session; a command from
the signal layer; and the acknowledgment of an earlier command.

Commands travel as queries, which is what makes them more than MQTT's commands. The
robot answers each one, so the application learns whether the robot accepted a goal,
not only that it was delivered:

```rust
/// Sends a write as a query to the robot's command key. The robot's
/// reply, or its absence, becomes the write's acknowledgment.
async fn send_command(
    &self,
    zenoh: &zenoh::Session,
    seq: u64,
    address: &str,
    raw: Value,
    acks: mpsc::Sender<(u64, bool)>,
) -> Result<(), DriverError> {
    let field = address.rsplit_once('#').map_or("", |(_, field)| field);
    let Some(command) = command_for(field, raw) else {
        let _ = acks.send((seq, false)).await;
        return Ok(());
    };
    let replies = zenoh
        .get(self.keys.command())
        .payload(postcard::to_allocvec(&command)?)
        .timeout(self.reply_timeout)
        .await?;
    tokio::spawn(async move {
        let accepted = match replies.recv_async().await {
            Ok(reply) => match reply.result() {
                Ok(sample) => matches!(
                    postcard::from_bytes(&sample.payload().to_bytes()),
                    Ok(CommandReply::Accepted)
                ),
                Err(_) => false,
            },
            // No reply before the timeout.
            Err(_) => false,
        };
        let _ = acks.send((seq, accepted)).await;
    });
    Ok(())
}
```

`get` sends the query with the command as its payload and a timeout, and returns at
once with a channel for the replies. Waiting for the reply on the driver's own loop
would hold up the state messages for as long as the robot takes to decide, so a task of
its own waits for it and sends the verdict back through a channel; a refusal, a reply
that is not a reply, or no reply within half a second all count as not accepted. The
device source turns the verdict into the command's state: `acknowledged`, then
`confirmed` once the feedback shows the new value, or `failed (Rejected)`.

The application's session is a peer, although it only connects, because a client
would never notice the robot leaving. A client learns what leaves the network from the
router or peer it is connected to, and connected straight to the robot, that is the
robot itself, which is gone and tells no one. A test with two sessions in one process
measured it: when a peer closes with its token still declared, a peer subscriber
receives the `Delete` within 2 ms, and a client subscriber connected straight to it
receives nothing in five seconds, so a link built on it would never drop. Behind a
router, as in the ROS 2 section, the router reports the loss, and a client is the right
mode.

### The application answers questions

Queries go both ways. A tool on the network, an operator's laptop or a maintenance
script, may ask the application what it knows about the arm, rather than asking the
robot: the application's readings carry their quality, and the application may be the
only participant the tool can reach. `src/server.rs` declares a queryable on
`twin/arm1/**` and answers it from a snapshot of the signal layer, taken in
`SignalSystems::Publish` like Chapter 13's process image:

```rust
/// The latest snapshot of the signals under one tag prefix.
#[derive(Resource)]
pub struct StateServer {
    root: String,
    prefix: String,
    latest: watch::Sender<Snapshot>,
}

impl StateServer {
    /// Serves the signals whose tags start with `prefix` under the key
    /// `root`, from a session opened with `config`, on the I/O layer's
    /// runtime.
    pub fn start(
        runtime: &IoRuntime,
        config: zenoh::Config,
        root: &str,
        prefix: &str,
    ) -> Self {
        let (latest, snapshots) = watch::channel(Snapshot::default());
        let all = format!("{root}/**");
        runtime.0.spawn(async move {
            if let Err(error) = answer(config, &all, snapshots).await {
                warn!("state server on `{all}`: {error}");
            }
        });
        Self {
            root: root.to_string(),
            prefix: prefix.to_string(),
            latest,
        }
    }
}

async fn answer(
    config: zenoh::Config,
    all: &str,
    snapshots: watch::Receiver<Snapshot>,
) -> Result<(), zenoh::Error> {
    let session = zenoh::open(config).await?;
    let queryable = session.declare_queryable(all).await?;
    while let Ok(query) = queryable.recv_async().await {
        let snapshot = snapshots.borrow().clone();
        for (key, reading) in snapshot.iter() {
            if query.key_expr().intersects(key) {
                query.reply(key.clone(), reading.as_str()).await?;
            }
        }
    }
    Ok(())
}
```

```rust
/// `Publish`: the step is complete; replace the snapshot.
pub fn take_snapshot(server: Res<StateServer>, signals: Query<(&Signal, &Reading)>) {
    let mut snapshot = Vec::new();
    for (signal, reading) in &signals {
        let Some(name) = signal.tag.strip_prefix(&server.prefix) else {
            continue;
        };
        if !reading.has_value() {
            continue;
        }
        let value = match reading.value {
            Value::Bool(b) => json!(b),
            Value::Number(x) => json!((x * 1000.0).round() / 1000.0),
        };
        let reading = json!({
            "value": value,
            "unit": signal.unit,
            "quality": reading.quality.to_string(),
        });
        let Ok(key) = KeyExpr::try_from(format!("{}/{name}", server.root)) else {
            continue;
        };
        snapshot.push((key, reading.to_string()));
    }
    snapshot.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    server.latest.send_replace(Arc::new(snapshot));
}
```

Every signal gets a key of its own, `arm1.elbow` under `twin/arm1/elbow`, and a query
receives one reply per key that matches it: `twin/arm1/**` gets all six,
`twin/arm1/shoulder` one. The replies are separate messages and arrive in no particular
order, so a tool that prints them sorts them first.

![Who talks to whom in `ch18_zenoh`. The robot listens and publishes its state; the application connects to it as a peer, sends commands as queries, and treats the robot's liveliness token as its link; a tool asks the application, which listens on an endpoint of its own.](../images/ch18-zenoh-roles.svg)

### Running `ch18_zenoh`

`examples/ch18_zenoh.rs` starts the robot on a free port of 127.0.0.1 and an
application with the I/O layer, the signal layer and the device source, in `Update` as
in Chapter 13's monitor. Its link to the robot is writable, with a heartbeat the robot
ignores and at most one write per actuator every 200 ms:

```rust
/// The application's side: a Zenoh peer connected to the robot, as a
/// writable device source, and the arm's signals fed by it.
fn spawn_robot_link(
    mut commands: Commands,
    setup: Res<Setup>,
    runtime: Res<IoRuntime>,
) {
    let keys = RobotKeys::new("lab/arm1");
    let source = ZenohSource::new(connecting_peer(&setup.robot_endpoint), keys);
    let link = commands
        .spawn_link("arm1", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.2))
        .id();
    spawn_arm_signals(&mut commands, link);
    // The application's own view of the arm, for tools that ask.
    let config = listening_peer(&setup.twin_endpoint);
    commands.insert_resource(StateServer::start(
        &runtime,
        config,
        "twin/arm1",
        "arm1.",
    ));
}
```

A script asks for 150 percent at 1 s and for 50 percent at 1.4 s, has a tool ask the
application at 2 s, stalls the robot's messages from 2.5 to 3 s, and takes the robot
off the network at 3.5 s and back at 4.5 s:

```sh
cargo run -p ch18-robots --example ch18_zenoh
```

```text
 0.00 s  robot: lab/arm1 on tcp/127.0.0.1:50601
 0.00 s  link arm1: Connecting -> Connected
 0.01 s  6 signals: bad (no value) -> good
 1.00 s  application: arm1.speed_percent := 150
 1.00 s  arm1.speed_percent command 1: pending -> sent
 1.01 s  arm1.speed_percent command 1: sent -> failed (Rejected)
 1.40 s  application: arm1.speed_percent := 50
 1.40 s  arm1.speed_percent command 2: pending -> sent
 1.41 s  arm1.speed_percent command 2: sent -> acknowledged
 1.41 s  arm1.speed_percent command 2: acknowledged -> confirmed
 2.01 s  tool: twin/arm1/elbow {"quality":"good","unit":"rad","value":1.499}
 2.01 s  tool: twin/arm1/gripping {"quality":"good","unit":"bool","value":true}
 2.01 s  tool: twin/arm1/quill {"quality":"good","unit":"m","value":0.11}
 2.01 s  tool: twin/arm1/running {"quality":"good","unit":"bool","value":true}
 2.01 s  tool: twin/arm1/shoulder {"quality":"good","unit":"rad","value":-1.473}
 2.01 s  tool: twin/arm1/speed_percent {"quality":"good","unit":"%","value":50.0}
 2.50 s  robot: state messages stop
 2.60 s  6 signals: good -> uncertain (stale)
 2.75 s  6 signals: uncertain (stale) -> bad (stale)
 3.00 s  robot: state messages resume
 3.01 s  6 signals: bad (stale) -> good
 3.50 s  robot: leaves the network
 3.50 s  link arm1: Connected -> Reconnecting: the robot left the network
 3.51 s  6 signals: good -> uncertain (link down)
 3.75 s  6 signals: uncertain (link down) -> bad (stale)
 4.10 s  link arm1: Reconnecting -> Lost: no robot alive at `lab/arm1/alive`
 4.50 s  robot: back on the network
 5.21 s  link arm1: Lost -> Connected
 5.22 s  arm1.speed_percent command 3: pending -> sent
 5.22 s  arm1.speed_percent command 3: sent -> acknowledged
 5.23 s  arm1.speed_percent command 3: acknowledged -> confirmed
 5.23 s  6 signals: bad (stale) -> good
 5.50 s  readings:
  arm1.elbow = 1.499 rad (good)
  arm1.gripping = true bool (good)
  arm1.quill = 0.000 m (good)
  arm1.running = true bool (good)
  arm1.shoulder = -0.167 rad (good)
  arm1.speed_percent = 50.000 % (good)
```

The port differs from run to run. The six signals turn good within 10 ms of the
connection: the robot publishes every 10 ms, and each message feeds all six. The
robot refuses 150 percent, and the command fails as `Rejected` 10 ms after it was
sent, the round trip of a query. It accepts 50 percent, and the command goes through
both of Chapter 6's steps: acknowledged by the reply, confirmed by the next state
message, which reports the new speed. The tool's six replies show the twin's view at
2 s, quality included.

The two outages that follow look alike on a screen and are not. When the messages
stop, the robot is still alive, the link stays connected, and only staleness speaks:
uncertain after two periods, bad after five. When the robot leaves, its token goes with
it, and the link reports it at once, with its reason. The six signals turn uncertain for
the lost link, then bad as stale a moment before the link counts as lost, because five
periods (0.25 s) are shorter than `lost_after` (0.5 s). The source then fails each
reconnection with "no robot alive" until the robot is back. The robot comes back as a
new controller, at 100 percent; the device source sends the confirmed 50 percent again
after the reconnection (command 3), as it does after every reconnection, and the final
readings show it. The refused 150 percent is not repeated: a refused command is not the
application's current intent.

## A robot as a hierarchy

A robot's joint readings are not a picture of it. To draw the arm, each reading has to
move a link, and each link carries everything beyond it. Chapter 9 built the same arm as
four Avian bodies held together by joints, because it simulated the arm: the motors
pushed, the joints constrained, and the pose was the outcome. Here the robot does the
moving, and the application only shows the pose it reports, so the arm is a hierarchy
of transforms. A link is an entity whose transform is relative to its parent, and a
joint is a link with a component that names its signal:

```rust
/// A link that moves with a joint signal: about the parent's `y` axis for a
/// revolute joint, down along it for the quill. `rest` is the link's
/// transform at a reading of zero.
#[derive(Component, Debug, Clone)]
pub struct DrivenJoint {
    pub tag: String,
    pub axis: JointAxis,
    pub rest: Transform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointAxis {
    /// Counterclockwise seen from above, in radians (Chapter 9's angles).
    Revolute,
    /// Downward, in meters.
    Prismatic,
}
```

`spawn_arm` builds the chain: the arm's root at its base, the column, the upper arm
turning about the shoulder, the forearm hanging 10 cm lower at the elbow, the quill at
the forearm's tip, and a part under the quill that is shown while the robot reports a
grip:

```rust
/// Spawns the arm at `base`, facing `+x`, with its joints driven by the
/// signals `<prefix>.shoulder`, `<prefix>.elbow` and `<prefix>.quill`.
pub fn spawn_arm(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    look: &ArmLook,
    base: Vec3,
    prefix: &str,
) -> Entity {
    let mut link = |size: Vec3, offset: Vec3| {
        (
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(look.links.clone()),
            Transform::from_translation(offset),
        )
    };
    let column = link(
        Vec3::new(0.14, SHOULDER_HEIGHT, 0.14),
        Vec3::Y * SHOULDER_HEIGHT / 2.0,
    );
    let upper = link(Vec3::new(UPPER_M, 0.06, 0.09), Vec3::X * UPPER_M / 2.0);
    let fore = link(Vec3::new(FORE_M, 0.05, 0.07), Vec3::X * FORE_M / 2.0);
    let quill = link(
        Vec3::new(0.03, QUILL_LENGTH, 0.03),
        Vec3::Y * (FORE_DROP_M / 2.0 - QUILL_LENGTH / 2.0),
    );
    let joint = |tag: &str, axis, rest: Transform| {
        let driven = DrivenJoint {
            tag: format!("{prefix}.{tag}"),
            axis,
            rest,
        };
        (driven, rest)
    };
    let shoulder = Transform::from_xyz(0.0, SHOULDER_HEIGHT, 0.0);
    let elbow = Transform::from_xyz(UPPER_M, -FORE_DROP_M, 0.0);
    let quill_rest = Transform::from_xyz(FORE_M, 0.0, 0.0);
    let part = (
        Mesh3d(meshes.add(Cuboid::new(0.08, 0.06, 0.08))),
        MeshMaterial3d(look.part.clone()),
        Transform::from_xyz(0.0, FORE_DROP_M / 2.0 - QUILL_LENGTH - 0.03, 0.0),
        Visibility::Hidden,
        HeldPart {
            tag: format!("{prefix}.gripping"),
        },
    );
    commands
        .spawn((
            Name::new("Arm"),
            Transform::from_translation(base),
            Visibility::default(),
            ArmSignals(
                ["shoulder", "elbow", "quill"]
                    .map(|j| format!("{prefix}.{j}"))
                    .to_vec(),
            ),
            children![
                column,
                (
                    Name::new("Upper arm"),
                    joint("shoulder", JointAxis::Revolute, shoulder),
                    Visibility::default(),
                    children![
                        upper,
                        (
                            Name::new("Forearm"),
                            joint("elbow", JointAxis::Revolute, elbow),
                            Visibility::default(),
                            children![
                                fore,
                                (
                                    Name::new("Quill"),
                                    joint("quill", JointAxis::Prismatic, quill_rest),
                                    Visibility::default(),
                                    children![quill, part],
                                ),
                            ],
                        ),
                    ],
                ),
            ],
        ))
        .id()
}
```

Each joint entity sits at its axis and has its link's box as a child, shifted by half
the link's length, so turning the joint entity turns the box about the axis. The
`rest` transform is where the joint is at a reading of zero. One system then copies
readings into local transforms:

```rust
/// Copies each joint's reading into its link's local transform. Nothing
/// else moves: transform propagation carries the change down the chain.
pub fn drive_joints(
    index: Res<SignalIndex>,
    readings: Query<&Reading>,
    mut joints: Query<(&DrivenJoint, &mut Transform)>,
) {
    for (joint, mut transform) in &mut joints {
        let Some(reading) = index.tag(&joint.tag).and_then(|e| readings.get(e).ok())
        else {
            continue;
        };
        if !reading.has_value() {
            continue;
        }
        let value = reading.value.to_f64() as f32;
        *transform = match joint.axis {
            JointAxis::Revolute => {
                joint.rest.with_rotation(Quat::from_rotation_y(value))
            }
            JointAxis::Prismatic => joint.rest.with_translation(
                joint.rest.translation - Vec3::Y * value.min(STROKE_M),
            ),
        };
    }
}
```

It writes three local transforms and nothing else. Bevy's transform propagation, in
`PostUpdate`, carries the shoulder's turn to the forearm, the quill and the part, as in
Volume 1, Chapter 18. The angles are Chapter 9's: counterclockwise seen from above,
which is a rotation about Bevy's `y` axis.

A view of a robot has one duty beyond drawing it: it must never show an old pose as
the robot's current one. A frozen arm on a screen looks exactly like an arm standing
still. The arm is therefore tinted by the worst quality of its joints:

```rust
/// Tints the arm by the worst quality of its joints: as it should be while
/// they are good, amber while uncertain, gray once bad. A view must never
/// show an old pose as if it were the robot's current one.
pub fn show_quality(
    index: Res<SignalIndex>,
    readings: Query<&Reading>,
    arms: Query<&ArmSignals>,
    look: Res<ArmLook>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for signals in &arms {
        let worst = signals
            .0
            .iter()
            .filter_map(|tag| index.tag(tag).and_then(|e| readings.get(e).ok()))
            .fold(Quality::Good, |worst, r| worst.worst(r.quality));
        let color = match worst {
            Quality::Good => Color::srgb(0.85, 0.55, 0.15),
            Quality::Uncertain(_) => Color::srgb(0.95, 0.8, 0.2),
            Quality::Bad(_) => Color::srgb(0.45, 0.45, 0.48),
        };
        if let Some(mut material) = materials.get_mut(&look.links)
            && material.base_color != color
        {
            material.base_color = color;
        }
    }
}
```

`examples/ch18_robot_view.rs` puts the robot, its link and the arm together, with two
stands where the arm picks and places, and a panel with the link and the readings.
Space stops and resumes the robot's messages, and S sets the speed to 50 or 100
percent through the actuator, as the script of `ch18_zenoh` did:

```sh
cargo run -p ch18-robots --example ch18_robot_view
```

![The arm drawn from its joint readings, its quill down over the pick stand. The panel shows the link and the six signals, all good; with the robot's messages stopped, the arm freezes and turns amber, then gray.](../images/screens/ch18_robot_view.png)

Building the arm in code suits a robot of three joints. A real robot comes with a
description of its links and joints in URDF (the Unified Robot Description Format, an
XML file), which ROS 2's tools and simulators read. `urdf-rs` parses it in Rust; turning
its links into this chapter's hierarchy, with the meshes it names, is the fourth
exercise.

## Copper

> [!NOTE]
> **On Copper's default branch.** Copper's releases, up to `cu29` 1.3.3 of 19 November
> 2026, are built on Bevy 0.19. Its default branch moved to Bevy 0.20.1 and Avian 0.8.0
> on 25 November (pull request #1711), and this section runs that branch at commit
> `838db1d2` of 29 November. Nothing in the chapter's crate depends on Copper: the
> commands run in a checkout of Copper's repository. They move to the first release that
> has the port, or stay on this commit if none comes before this volume is published.

Copper (`cu29`, Apache-2.0) is a runtime for robot software, written in Rust. It treats
a robot the way Chapter 6 treats signals. A robot's software is a fixed *task graph*,
declared in a configuration file: sources that read sensors, tasks that compute, sinks
that drive actuators. Copper wires the graph at compile time, runs it, and records every
message and its timing into one log. Because the graph is fixed and the log complete, a
run can be replayed deterministically.

Its demo robot, `cu_rp_balancebot`, shows all three ways to run the same graph. On
hardware, the graph runs on a Raspberry Pi with its drivers. In simulation, it runs
against a Bevy application, where simulated sensors and motors replace the drivers. In
*resimulation*, the log of an earlier run feeds the graph again and reproduces it. That
is the twin's promise, on a smaller scale and with a stricter guarantee. The chapter
walks through Copper's own example rather than a copy of it.

### A graph, declared and generated

The robot is a cart on a rail that balances a rod standing on it, an inverted pendulum.
A potentiometer at the rod's pivot gives its angle, a quadrature encoder the cart's
place on the rail, and a motor moves the cart. The whole program is described by this
file, the example's `copperconfig.ron`, abridged in one place, the rail controller's
configuration:

```ron
(
    tasks: [
        (id: "balpos", type: "cu_ads7883_new::ADS7883"),
        (id: "railpos", type: "cu_rp_encoder::Encoder", config: {"clk_pin": 26, "dat_pin": 20}),
        (
            id: "balpos_pid",
            type: "tasks::BalPID",
            config: {"kp": 0.015, "kd": 0.01, "ki": 0.0, "setpoint": 3072.0, "cutoff": 170.0},
        ),
        (id: "railpos_pid", type: "tasks::PosPID", config: { /* kp, kd, ..., "sampling_ms": 100 */ }),
        (id: "merge_pids", type: "tasks::PIDMerger"),
        (
            id: "motor",
            type: "cu_rp_sn754410_new::SN754410",
            config: {"deadzone": 0.3, "dryrun": false},
        ),
    ],
    cnx: [
        (src: "balpos", dst: "balpos_pid", msg: "cu_ads7883_new::ADSReadingPayload"),
        (src: "railpos", dst: "railpos_pid", msg: "cu_rp_encoder::EncoderPayload"),
        (src: "balpos_pid", dst: "merge_pids", msg: "cu_pid::PIDControlOutputPayload"),
        (src: "railpos_pid", dst: "merge_pids", msg: "cu_pid::PIDControlOutputPayload"),
        (src: "merge_pids", dst: "motor", msg: "cu_rp_sn754410_new::MotorPayload"),
    ],
    monitor: (type: "tasks::monitor::AppMonitor"),
)
```

Six tasks, each a Rust type with an optional configuration. `balpos` reads the
potentiometer through an ADS7883, a 12-bit converter, so a full turn is 4,096 counts.
`railpos` counts the encoder's pulses on two GPIO pins. Two PID controllers follow, one
holding the rod at 3,072 counts, upright, and one pulling the cart back to the middle of
the rail, at most every 100 ms. `merge_pids`, the example's own task, combines them into
one motor power, and `motor` drives the H-bridge (an SN754410) that powers the motor.
The connections name the message type on each edge. The `cutoff` is a limit on the
controller's input: once the rod has fallen more than 170 counts (15°) from upright, the
controller returns an error instead of an output, and the motor gets no power.

A macro on an empty struct turns the file into a program:

```rust
#[copper_runtime(config = "copperconfig.ron")]
struct BalanceBot {}
```

`copper_runtime` reads the file at compile time and generates the runtime around it: the
tasks, each of its own type, a fixed order of execution (sources first, then
every task after the tasks it reads from, sinks last), and a *CopperList*, a struct with
one slot for each task's output. `main` builds it with a log file and calls
`run_until_shutdown`. A misspelled task type or a connection between mismatched message
types is a compile error, not a surprise on the robot.

A task implements one of three traits: `CuSrcTask` (an output only), `CuTask` (inputs and
an output) or `CuSinkTask` (inputs only). Each has a lifecycle, `new` from the
configuration, then `start`, and for every iteration `preprocess`, `process` and
`postprocess`, until `stop`. This is `merge_pids`' `process`, from the example's
`src/tasks.rs`:

```rust
fn process(
    &mut self,
    _ctx: &CuContext,
    input: &Self::Input<'_>,
    output: &mut Self::Output<'_>,
) -> CuResult<()> {
    let (bal_pid_msg, pos_pid_msg) = *input;
    let bal_pid = match bal_pid_msg.payload() {
        Some(payload) => payload,
        None => return Err(CuError::from("Safety mode [balance].")),
    };
    let pos_pid = match pos_pid_msg.payload() {
        Some(payload) => payload,
        None => return Err(CuError::from("Safety mode [rail].")),
    };
    output.tov = merge_tov(bal_pid_msg.tov, pos_pid_msg.tov);
    let composite_output = (bal_pid.output - pos_pid.output).clamp(-1.0, 1.0);
    output.set_payload(MotorPayload {
        power: Ratio::new::<ratio>(composite_output),
    });
    output
        .metadata
        .set_status(format!("Comp:{composite_output:.2}"));

    Ok(())
}
```

Two details carry this chapter's themes. A message's payload is an `Option`: a task that
had nothing to say leaves it empty, and this one turns a missing input into an error
rather than guess. And every message has a `tov`, its *time of validity*, the instant its
value was true, which this task derives from its inputs' (here a range spanning both):
the one-timestamp-per-instant rule of the chapter's first section, built into the
message type.

At the end of each iteration the CopperList, every task's output with its time of
validity and the time the task took, goes into the log, a `.copper` file. Every 100
CopperLists, the log also gets a *keyframe*: the state of every task, which a task
serializes by implementing `Freezable` (a PID controller's last error and integral, for
instance). Text logging goes into the same file, in a compact form: the `debug!` macro
stores an index and the values, and the format strings are collected at compile time
into a `cu29_log_index` folder in the build's target directory, which reading the text
back needs. A *monitor* sees every task's result and decides what an error means: go on
with an empty message, abandon the CopperList, or shut the program down.

Tasks also derive `Reflect`, from `bevy_reflect`, which Copper uses to show their state
while debugging. That is why a robot runtime with no screen at all follows Bevy's
releases: `cu29` 1.3.3 depends on `bevy_reflect` 0.19, and only the default branch on
0.20.

### The balance bot in Bevy

The simulation is a binary of the same example. In a terminal:

```sh
git clone https://github.com/copper-project/copper-rs
cd copper-rs
git checkout 838db1d2
cd examples/cu_rp_balancebot
cargo run --release --no-default-features --features bevymon --bin balancebot-bevymon
```

The first run downloads the scene from Copper's server into `assets/`: the robot as a
glTF model (23 MB), a sky box and a diffuse map (67 and 50 MB). The window shows the
robot on the left and Copper's monitor on the right, in tabs: the graph, the tasks'
latencies, the last CopperList, the log, the robot's clock. In the simulation, Space
pauses and resumes, R resets, F shows the forces, WASD and QE move the camera, and
dragging with the mouse pushes the cart or the rod.

The monitor is the example's choice of `AppMonitor`, made with a Cargo feature. Without
`bevymon`, the README's plain `cargo run` gets `cu_consolemon`, the same monitor as a
Ratatui interface in the terminal, which needs an interactive terminal; started from a
script, it recorded nothing in this chapter's runs. `cu_bevymon` draws that Ratatui
interface into a Bevy texture through a software backend: the Ratatui of Chapter 15,
with a texture where the terminal was.

`--release` matters more here than in this book's workspaces. Copper's workspace does
not optimize dependencies in debug builds, as Volume 1, Appendix A taught this book's
workspaces to, so a debug build runs Bevy and Avian unoptimized. On an Apple M4 Pro, a
debug build's first iteration came 7.4 simulated seconds after the start, while the scene
loaded, against half a second for the release build, which then ran in real time: 1,863
iterations in 30 seconds.

### Who owns the clock and the schedule

The simulation binary declares the same graph with one more argument:

```rust
#[copper_runtime(config = "copperconfig.ron", sim_mode = true)]
struct BalanceBotSim {}
```

In simulation mode the macro also generates a `SimStep` enum with a variant per task
(`Balpos`, `Railpos`, `BalposPid`, …, `Motor`), each carrying the step of the task's
lifecycle that is about to run: `New`, `Start`, `Process(input, output)` and so on.
Before each step of each task, the runtime calls a callback with it, and the callback's
answer decides: `SimOverride::ExecutedBySim` (the callback did the task's work; skip the
task), `ExecuteByRuntime` (run the task's own code), or `Errored(message)`. The
example's default answer, from `src/sim_driver.rs`:

```rust
pub fn default_callback(step: crate::default::SimStep) -> SimOverride {
    match step {
        crate::default::SimStep::Balpos(_) => SimOverride::ExecutedBySim,
        crate::default::SimStep::Railpos(_) => SimOverride::ExecutedBySim,
        crate::default::SimStep::Motor(_) => SimOverride::ExecutedBySim,
        _ => SimOverride::ExecuteByRuntime,
    }
}
```

The drivers for the converter, the GPIO pins and the H-bridge never run on the Mac; the
two controllers and the merger are the robot's own code. What replaces the drivers is a
system in Bevy's `FixedUpdate`. Abridged to one sensor and the motor:

```rust
pub fn run_copper_callback(
    mut query_set: ParamSet<(
        Query<(&Transform, &mut ConstantForce, &mut AppliedForce), With<Cart>>,
        Query<&Transform, With<Rod>>,
    )>,
    physics_time: Res<Time<Physics>>,
    mut copper_ctx: ResMut<CopperSim>,
    // ...
) {
    let current_time = physics_time.elapsed().as_nanos() as u64;
    // ... (once per physics step)
    copper_ctx.clock_mock.set_value(current_time);

    let clock = copper_ctx.clock.clone();
    let mut sim_callback = move |step: crate::default::SimStep| -> SimOverride {
        match step {
            crate::default::SimStep::Railpos(CuTaskCallbackState::Process(_, output)) => {
                let mut bindings = query_set.p0();
                let (cart_transform, _, _) =
                    bindings.single_mut().expect("Failed to get cart transform");
                let ticks = (cart_transform.translation.x * 2000.0) as i32;
                output.set_payload(EncoderPayload { ticks });
                set_msg_timing(&clock, output);
                SimOverride::ExecutedBySim
            }
            crate::default::SimStep::Motor(CuTaskCallbackState::Process(input, output)) => {
                // ... the input's power, in [-1, 1], times 10 g times the mass of
                // cart and rod, is the force on the cart:
                cart_force.0 = Vec3::new(force_magnitude, 0.0, 0.0);
                // ... (no power: zero force and an error, "Safety Mode.")
                SimOverride::ExecutedBySim
            }
            // ... Balpos: the rod's rotation as converter counts
            _ => SimOverride::ExecuteByRuntime,
        }
    };
    let Some(copper_app) = copper_ctx.copper_app.as_mut() else {
        return;
    };
    if let Err(err) = copper_app.run_one_iteration(&mut sim_callback) {
        error!("Simulation stopped: {err}");
        exit_writer.write(AppExit::Success);
    }
}
```

Bevy owns both. The robot's clock is a mock, `RobotClock::mock()`, which this system sets
to Avian's physics time before each iteration, so every message's time of validity is
simulated time, as a reading's timestamp in Chapter 6 is the device's time. And the graph
runs one iteration per fixed step, 64 times a simulated second, not in a loop of its
own: on the robot, `run_until_shutdown` loops with the real clock; here Bevy calls
`run_one_iteration`. Like the `FixedUpdate` systems of Chapter 7, an iteration reads what
the last physics step left and commands the next one, a scan cycle; a slow frame means
more fixed steps in the next update, and the controllers still see readings 1/64 s
apart. The sensors are plain conversions of the scene: the cart's `x` in meters times
2,000 is the encoder's count, the rod's rotation the converter's. The motor's power
becomes a `ConstantForce`, Avian's force that stays until it is changed.

The log of a run says what happened. Copper's log reader, another binary of the
example, checks a log and prints statistics (`balancebot-logreader logs/balance.copper
fsck`). The 30-second run of the release build, abridged:

```text
The log checked out OK.
        === Statistics ===
  Total time       -> 28.976 s
  # of CL          -> 1,863
  CL rate          -> 64.26 Hz
  # of Keyframes   -> 19
```

Release builds compile `debug!` out, so the text log is a debug build's. Read back with
`extract-text-log` and the index, it starts with the controllers' first iteration:

```text
7.375 s [Debug]: Component merge_pids: Error during process: {cause: None, message: Safety mode [balance].}
7.375 s [Debug]: Process: IGNORE decision from monitoring. Component 'merge_pids' errored out during process. The runtime will continue with a forced empty message.
7.375 s [Debug]: Component motor: Error during process: {cause: None, message: Safety Mode.}
```

A PID controller needs two samples for a time step, so its first iteration outputs
nothing, the merger refuses to guess, the monitor carries on with an empty message, and
the motor, with no power to apply, sets the force to zero and reports an error of its
own. From the second iteration on, the controllers have outputs and the motor moves the
cart. The times are simulated time: Avian's clock ran while the scene loaded, and the
system skips its work until the cart exists.

### Resimulation

The resimulation is a third binary, which needs no Bevy at all:

```sh
cargo run --profile debug-optimized --no-default-features --features sim-debug \
    --bin balancebot-resim
```

It reads `logs/balance.copper` and writes `logs/balanceresim.copper`. Inside, the same
graph runs in simulation mode with another callback. For the two sources, it copies the
recorded output into the CopperList (`*output = msgs.get_balpos_output().clone()`) and
answers `ExecutedBySim`; for the motor, it only notes the power; for the controllers and
the merger, it answers `ExecuteByRuntime`, so the code under test runs live. The mock
clock is set to the times at which the recorded tasks ran, and at each keyframe's
CopperList the tasks' state is restored from the keyframe.

If the controllers are deterministic, the new log must hold the same messages. The log
reader exports CopperLists as JSON lines, and `jq` can keep what must match, each task's
payload and time of validity, and leave the measured processing times out:

```sh
for log in balance balanceresim; do
    cargo run -q --profile debug-optimized --no-default-features --features sim-debug \
        --bin balancebot-logreader -- logs/$log.copper extract-copperlists -e jsonl \
        | jq -c '[.id, (.msgs[] | [.payload, .tov])]' > $log.jsonl
done
diff balance.jsonl balanceresim.jsonl && echo identical
```

For the release build's run, all 1,863 CopperLists were identical: every sensor
reading, controller output, merged power and time of validity. The processing times
differ in two thirds of the messages, as measurements of another run should.

The more useful question is what a change would have done. The runtime reads
`copperconfig.ron` from the working directory when there is one there, and uses the copy
compiled into the binary otherwise, so a task's configuration can change without a
rebuild (the graph cannot: its types are compiled in). With the balance controller's `kp`
doubled to 0.03, the resimulation of the same log gave different outputs from the
balance controller, and so from the merger, in 1,532 of the 1,863 CopperLists; the other
331 had the rod exactly at its setpoint, where a gain changes nothing (the first of them
is the iteration without an output). The sensor readings
did not change at all. They cannot: they come from the log. Resimulation is open loop.
It shows what the new controller would have commanded in the old situation, not how the
robot would have answered; for that, the simulation must run again, with Bevy and Avian
in the loop.

The three replays of this volume do different jobs:

| | Chapter 11 | Chapter 17 | Copper's resimulation |
|---|---|---|---|
| What is reproduced | the physical world | what the application saw | the robot's software |
| Recorded | nothing: the run itself repeats; snapshots for a restart | samples at the I/O boundary | every message inside the graph, and the tasks' state |
| A controller's state, starting mid-run | — | rebuilt by a warm-up | restored from a keyframe |
| A changed controller | changes the world (closed loop) | changes the commands only | changes the commands only |

Chapter 17's regression test fed the controller recorded inputs and expected the
recorded commands after a warm-up. Copper builds that test into the runtime, with two
differences: it records every edge of the graph, so each task can be checked by itself,
and its keyframes restore each task's state, so there is no warm-up.

### Copper on Zenoh, and on to ROS 2

Copper reaches other programs through *bridges*, components that carry some of the
graph's messages in or out. `cu-zenoh-bridge` carries typed channels over Zenoh in both
directions, to another Copper process or to anything else that speaks Zenoh, on the same
`zenoh` 1.10 this chapter uses. `cu-ros2-bridge` makes a graph a ROS 2 node on
`rmw_zenoh`, ROS 2's Zenoh middleware: it writes the four pieces that the section
*Through Zenoh, by hand* below writes by hand, a key with the type's name and hash in
the same shape, CDR, the attachment, and liveliness tokens for the node, its publishers
and its subscribers. Its hashes of `JointState` and
`Twist` are the ones this chapter uses. The bridge was not tested against ROS 2 here;
Copper's own continuous integration runs it against ROS 2 Lyrical with `rmw_zenoh_cpp`.

That makes Copper's place in a plant clear. Copper is how a robot's own software can be
written: one graph from the Raspberry Pi to a Bevy simulation to a replay of last
week's fault. The rest of this chapter is how a Bevy application follows a robot whose
software someone else wrote, which is what an application in a plant mostly meets.

## ROS 2 in one section

ROS 2 (Robot Operating System 2) is not an operating system but middleware with a
large ecosystem around it. A ROS 2 system is a graph of *nodes*, units of computation
inside one or more processes. Nodes communicate through *topics* (publish and subscribe
with typed messages), *services* (request and response) and *actions* (long-running
goals with feedback and cancellation, such as "drive to this pose"). Message types are
defined in interface files and generated for each language; standard packages define
the common ones, such as `sensor_msgs/msg/JointState` for joint positions or
`geometry_msgs/msg/Twist` for a velocity.

Underneath, a middleware layer, the RMW (ROS middleware) implementation, carries the
messages. The current distribution, Lyrical Luth, released in May 2026 with long-term
support, uses Fast DDS (`rmw_fastrtps_cpp`) by default, as `ros2 doctor --report`
shows in its Docker image, `ros:lyrical`. It also packages `rmw_zenoh_cpp` (0.10.6),
which carries the same messages over Zenoh, with a Zenoh router on every computer. A
system chooses with the environment variable `RMW_IMPLEMENTATION`, and every node of
the system must make the same choice.

Around that core sits what makes ROS 2 attractive: visualization (RViz), navigation
(Nav2), motion planning (MoveIt), hardware abstraction (`ros2_control`), simulation
(Gazebo), and recording (rosbag2, which writes the MCAP files of Chapter 17). For this
book, ROS 2 is the system on the other side of the cable. You need to exchange messages
with it, not build on it.

## Talking to ROS 2 without installing it

A Bevy application can join a ROS 2 system in two ways without a ROS 2 installation.
It can speak DDS, the default middleware, through `ros2-client`, a ROS 2 client written
in Rust on RustDDS, a DDS implementation in Rust, both by Atostek. Or it can speak to a
system on `rmw_zenoh` through Zenoh, writing ROS 2's wire format itself. The chapter does
both, with the same twin on top, and tests both against ROS 2 Lyrical.

![Two ways into a ROS 2 system. `ch18_ros2` speaks DDS through `ros2-client` and meets the nodes of the default middleware directly; `ch18_rmw_zenoh` writes ROS 2's wire format on a Zenoh session and reaches nodes on `rmw_zenoh` through their router.](../images/ch18-ros2-paths.svg)

### Messages as Rust types

ROS 2 encodes messages in CDR (Common Data Representation), the encoding of DDS: the
fields in the order of the interface file, each aligned to its size, strings and arrays
with a length in front, and no field names. A Rust struct with the same fields in the
same order serializes to the same bytes with `serde`, so no generated code and no crate
of standard messages is needed:

```rust
/// `builtin_interfaces/msg/Time`
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Time {
    pub sec: i32,
    pub nanosec: u32,
}

/// `std_msgs/msg/Header`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub stamp: Time,
    pub frame_id: String,
}

/// `sensor_msgs/msg/JointState`: one entry per joint in each array, in the
/// order of `name`; an array may be empty if the robot does not report it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JointState {
    pub header: Header,
    pub name: Vec<String>,
    pub position: Vec<f64>,
    pub velocity: Vec<f64>,
    pub effort: Vec<f64>,
}

/// `geometry_msgs/msg/Vector3`
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `geometry_msgs/msg/Twist`: a velocity, linear in m/s and angular in
/// rad/s, in the vehicle's own frame (`x` forward, `z` up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Twist {
    pub linear: Vector3,
    pub angular: Vector3,
}
```

The order is the contract. Swap `position` and `velocity`, and the bytes still decode,
into the wrong fields; a field of the wrong size shifts everything after it. The crate's
tests decode messages captured from ROS 2 Lyrical's own tools, a `Twist` and a
`JointState`, and encode them back.

### Through `ros2-client`

`ros2-client` 0.11.1 (16 October 2026) is a ROS 2 client that needs no ROS 2
installation, with topics, services, actions, parameters and discovery of the ROS 2
graph. Its Cargo features choose the middleware (`dds`, the default, and an
experimental `zenoh`) and the distribution, here `lyrical`. The distribution matters
because details of the wire format changed between them; a process whose
`ROS_DISTRO` names another distribution logs an error at start.

A `Context` is a DDS participant, usually one per process. A `Node` belongs to it,
and creates topics, publishers and subscriptions:

```rust
/// The twin's ROS 2 node, its publisher and its subscription. The node owns
/// the DDS entities behind them and must live as long as they do.
#[derive(Resource)]
struct Ros {
    _context: Context,
    _node: Node,
    joint_states: Publisher<JointState>,
    cmd_vel: Subscription<Twist>,
    /// Joint states published, and those the publisher could not send.
    sent: u32,
    dropped: u32,
}

fn open_twin_node() -> Result<Ros, AnyError> {
    let context = Context::new()?;
    let options = NodeOptions::new().enable_rosout(false);
    let mut node = context.new_node(NodeName::new("/", "twin")?, options)?;
    let joints = node.create_topic(
        &Name::new("/", "joint_states")?,
        MessageTypeName::new("sensor_msgs", "JointState"),
        &QosProfile::publisher_default(),
    )?;
    // Reliable, so that reliable subscribers match too; failing at once
    // when the send window is full, so that a slow subscriber never holds
    // up a frame.
    let reliable = QosProfile::publisher_default().reliability_reliable(WhenFull::Fail);
    let joint_states = node.create_publisher(&joints, Some(reliable))?;
    let commands = node.create_topic(
        &Name::new("/", "cmd_vel")?,
        MessageTypeName::new("geometry_msgs", "Twist"),
        &QosProfile::subscription_default(),
    )?;
    // Best effort, keeping only the newest command: a best-effort
    // subscriber matches every publisher, and an old velocity is worthless.
    let cmd_vel = node.create_subscription(&commands, None)?;
    Ok(Ros {
        _context: context,
        _node: node,
        joint_states,
        cmd_vel,
        sent: 0,
        dropped: 0,
    })
}
```

The quality-of-service settings decide whether the other side ever matches. DDS
connects a publisher to a subscriber only if their settings are compatible, and the
rule that bites most often is reliability: a reliable subscriber does not match a
best-effort publisher. The twin's publisher is therefore reliable, which every
subscriber accepts, and its subscription best effort, which accepts every publisher.
The subscription keeps only the newest message (a depth of one), because a velocity
command that was overtaken by a newer one is worthless. The publisher's `WhenFull::Fail`
answers a question that reliability raises: what to do when a slow reliable subscriber
has not acknowledged enough messages and the send window is full. The default waits
up to 100 ms, which would stall a frame; failing at once, and counting the failure,
keeps the application's loop its own.

`ros2-client` needs no driver of the kind Chapter 5 built. RustDDS runs its own threads
for the network, and `publish` and `take` return at once, so the systems call them
directly:

```rust
/// Before the step: every velocity command that arrived.
fn take_commands(ros: Res<Ros>, mut robots: ResMut<SimulatedRobots>, time: Res<Time>) {
    while let Ok(Some((twist, _info))) = ros.cmd_vel.take() {
        command_vehicle(&mut robots, &twist, time.elapsed_secs_f64());
    }
}

/// After the step: the arm's joints, to whoever subscribes.
fn publish_joints(mut ros: ResMut<Ros>, robots: Res<SimulatedRobots>) {
    ros.sent += 1;
    if ros.joint_states.publish(joint_state(&robots.arm)).is_err() {
        ros.dropped += 1;
    }
}
```

What it does not give is what the device source gave the Zenoh link: a link state. DDS
does not connect; it discovers. Participants announce themselves by multicast, learn
each other's publishers and subscriptions, and match them, and a publisher simply has
no subscribers until discovery has done its work. That takes time, about a second in
this chapter's runs, and the messages published before the match are not delivered to
anyone. The run in this chapter's last section shows it.

`ros2-client`'s Zenoh backend, new in 0.11 and marked experimental, receives from ROS 2
nodes on `rmw_zenoh`, and was tested to: a `Twist` from `ros2 topic pub` arrived. In
the other direction it fails for most types. A ROS 2 node on Zenoh subscribes to a key
that contains the hash of the message type (next section), and the backend knows the
correct hash only for a short list of types; for the others, `JointState` and `Twist`
among them, it publishes under a placeholder hash, `RIHS01_000…0`. ROS 2's subscriber
never sees those messages, and `ros2 topic info /joint_states` reports no publisher at
all. Until the backend computes hashes for every type, sending to ROS 2 over Zenoh is
done by hand.

### Through Zenoh, by hand

`rmw_zenoh` maps ROS 2 onto Zenoh in four pieces, documented in its design notes, and a
program that reproduces them is a ROS 2 node as far as the other nodes can tell. The
first is the key. A topic is published on a key made of the domain, the topic's name
without its outer slashes, the type's name in its DDS form, and a hash of the type's
definition:

```rust
/// The key expression of a topic under `rmw_zenoh`: the domain, the topic's
/// name without its outer slashes, the type and its hash.
/// `0/joint_states/sensor_msgs::msg::dds_::JointState_/RIHS01_a13e...`
pub fn topic_key(domain: u32, topic: &str, ros_type: &RosType) -> String {
    let name = topic.trim_matches('/');
    format!("{domain}/{name}/{}/{}", ros_type.wire_name(), ros_type.hash)
}

/// The same with a wildcard for the hash: what a subscriber listens on, so
/// that it hears a publisher whatever its version of the type's hash.
pub fn topic_key_any_hash(domain: u32, topic: &str, ros_type: &RosType) -> String {
    let name = topic.trim_matches('/');
    format!("{domain}/{name}/{}/*", ros_type.wire_name())
}
```

The hash is REP 2016's type hash, a SHA-256 over a canonical description of the type
and every type it contains. It exists so that two nodes with different definitions of
the "same" type never match. A subscriber listens with a wildcard in its place, which
hears every version of the type; a publisher must use the exact hash, which you read
from ROS 2 once (`ros2 topic info --verbose` prints it, and every installation has it
in `share/<package>/msg/<Type>.json`). The hashes of `JointState` and `Twist` are the
same in Jazzy, Kilted and Lyrical; a type's hash changes only when its definition, or a
type it contains, does:

```rust
/// A ROS 2 message type: its package and name, and the REP-2016 hash of
/// its definition, as ROS 2 reports it (`ros2 topic info --verbose`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosType {
    pub package: &'static str,
    pub name: &'static str,
    pub hash: &'static str,
}

impl RosType {
    /// The type's name on the wire: `sensor_msgs::msg::dds_::JointState_`.
    pub fn wire_name(&self) -> String {
        format!("{}::msg::dds_::{}_", self.package, self.name)
    }
}

/// The two types of this chapter, with their hashes in ROS 2 Lyrical.
pub const JOINT_STATE: RosType = RosType {
    package: "sensor_msgs",
    name: "JointState",
    hash: "RIHS01_a13ee3a330e346c9d87b5aa18d24e11690752bd33a0350f11c5882bc9179260e",
};
pub const TWIST: RosType = RosType {
    package: "geometry_msgs",
    name: "Twist",
    hash: "RIHS01_9c45bf16fe0983d80e3cfe750d6835843d265a9a6c46bd2e609fcddde6fb8d2a",
};
```

The second piece is the payload, CDR with its four-byte encapsulation header, which
says little-endian:

```rust
/// The encapsulation header of CDR, little-endian: the first four bytes of
/// every ROS 2 message on the wire.
pub const CDR_LE: [u8; 4] = [0x00, 0x01, 0x00, 0x00];

pub fn to_cdr<T: Serialize>(message: &T) -> Result<Vec<u8>, cdr_encoding::Error> {
    let mut bytes = CDR_LE.to_vec();
    bytes.extend(cdr_encoding::to_vec::<T, LittleEndian>(message)?);
    Ok(bytes)
}

pub fn from_cdr<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    match bytes {
        [0x00, 0x01, _, _, body @ ..] => {
            cdr_encoding::from_bytes::<T, LittleEndian>(body)
                .map(|(message, _)| message)
                .map_err(|e| e.to_string())
        }
        _ => Err("not little-endian CDR".to_string()),
    }
}
```

The third is an *attachment*, a few bytes of metadata that Zenoh carries next to every
payload. `rmw_zenoh` attaches a sequence number, the time of sending and the publisher's
16-byte id, its GID:

```rust
/// What `rmw_zenoh` attaches to every message: a sequence number, the
/// time it was sent, and the id of the publisher (its GID). A subscriber
/// on `rmw_zenoh` drops a message without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub seq: i64,
    pub time_ns: i64,
    pub gid: [u8; 16],
}

impl Attachment {
    /// 33 bytes: both numbers little-endian, the GID's length, the GID.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(&self.seq.to_le_bytes());
        bytes.extend_from_slice(&self.time_ns.to_le_bytes());
        bytes.push(16);
        bytes.extend_from_slice(&self.gid);
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (seq, rest) = bytes.split_first_chunk::<8>()?;
        let (time_ns, rest) = rest.split_first_chunk::<8>()?;
        let (&16, rest) = rest.split_first()? else {
            return None;
        };
        Some(Self {
            seq: i64::from_le_bytes(*seq),
            time_ns: i64::from_le_bytes(*time_ns),
            gid: *rest.first_chunk::<16>()?,
        })
    }
}
```

It is not optional. A test published a `std_msgs/msg/String` without it, on the right
key with the right payload, and `ros2 topic echo` printed "Unable to obtain attachment"
for each message and nothing else. With the 33 bytes attached, the same
messages appeared.

The fourth piece is discovery. Zenoh has no notion of a node, so `rmw_zenoh` describes
every node, publisher and subscription in the key of a liveliness token under
`@ros2_lv`, and builds ROS 2's graph from them:

```rust
/// The liveliness token that makes a node visible to ROS 2's tools
/// (`ros2 node list`). `session` is the Zenoh session's id; a `/` in a
/// name becomes `%`, and `%` alone stands for an empty enclave and the
/// root namespace.
pub fn node_token(domain: u32, session: &str, node: &str) -> String {
    format!("@ros2_lv/{domain}/{session}/0/0/NN/%/%/{node}")
}

/// What an entity of a node is, in its liveliness token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entity {
    Publisher,
    Subscription,
}

/// The token of a publisher or subscription of `node`, entity number `id`
/// within it. The last chunk is its quality of service, written as a
/// difference from ROS 2's defaults: a history of 10 messages, and every
/// other setting at its default.
pub fn topic_token(
    domain: u32,
    session: &str,
    node: &str,
    id: u32,
    entity: Entity,
    topic: &str,
    ros_type: &RosType,
) -> String {
    let kind = match entity {
        Entity::Publisher => "MP",
        Entity::Subscription => "MS",
    };
    let topic = topic.replace('/', "%");
    let (wire, hash) = (ros_type.wire_name(), ros_type.hash);
    format!(
        "@ros2_lv/{domain}/{session}/0/{id}/{kind}/%/%/{node}/{topic}/{wire}/{hash}/::,10:,:,:,,"
    )
}
```

Without the tokens, the messages still flow, because Zenoh routes by key, but the
node does not exist for ROS 2's tools: `ros2 node list` does not show it, and `ros2
topic echo /joint_states` cannot learn the topic's type from the graph and needs it on
its command line. With them, the twin is a node like any other. The last chunk of a
token is its quality of service, written as a difference from ROS 2's defaults:
`::,10:,:,:,,` states a history of ten messages and leaves every other setting at its
default. Quality of service does not decide matching in Zenoh, where any publisher
reaches any subscriber of its key; ROS 2 only reports it.

`examples/ch18_rmw_zenoh.rs` puts the four pieces into a resource:

```rust
/// The twin as a ROS 2 node, by hand: a publisher, a subscriber, and the
/// tokens that make both visible to ROS 2's tools.
#[derive(Resource)]
struct RosOverZenoh {
    joint_states: Publisher<'static>,
    cmd_vel: Subscriber<FifoChannelHandler<Sample>>,
    /// The publisher's id in the attachments, and its message counter.
    gid: [u8; 16],
    seq: i64,
    _tokens: Vec<LivelinessToken>,
    _session: zenoh::Session,
}

fn open_twin_node(config: zenoh::Config) -> Result<RosOverZenoh, zenoh::Error> {
    let session = zenoh::open(config).wait()?;
    let zid = session.zid();
    let id = zid.to_string();
    let live = |key: String| session.liveliness().declare_token(key).wait();
    let tokens = vec![
        live(node_token(DOMAIN, &id, "twin"))?,
        live(topic_token(
            DOMAIN,
            &id,
            "twin",
            1,
            RosEntity::Publisher,
            "/joint_states",
            &JOINT_STATE,
        ))?,
        live(topic_token(
            DOMAIN,
            &id,
            "twin",
            2,
            RosEntity::Subscription,
            "/cmd_vel",
            &TWIST,
        ))?,
    ];
    let joint_states = session
        .declare_publisher(topic_key(DOMAIN, "/joint_states", &JOINT_STATE))
        .wait()?;
    let cmd_vel = session
        .declare_subscriber(topic_key_any_hash(DOMAIN, "/cmd_vel", &TWIST))
        .wait()?;
    Ok(RosOverZenoh {
        joint_states,
        cmd_vel,
        gid: zid.to_le_bytes(),
        seq: 0,
        _tokens: tokens,
        _session: session,
    })
}
```

and its systems are those of `ch18_ros2`, with the encoding written out:

```rust
/// Before the step: every velocity command that arrived, decoded from CDR.
fn take_commands(
    ros: Res<RosOverZenoh>,
    mut robots: ResMut<SimulatedRobots>,
    time: Res<Time>,
) {
    while let Ok(Some(sample)) = ros.cmd_vel.try_recv() {
        match from_cdr::<Twist>(&sample.payload().to_bytes()) {
            Ok(twist) => command_vehicle(&mut robots, &twist, time.elapsed_secs_f64()),
            Err(error) => warn!("{}: {error}", sample.key_expr()),
        }
    }
}

/// After the step: the arm's joints in CDR, with the attachment that
/// `rmw_zenoh` requires.
fn publish_joints(
    mut ros: ResMut<RosOverZenoh>,
    robots: Res<SimulatedRobots>,
) -> Result {
    ros.seq += 1;
    let attachment = Attachment {
        seq: ros.seq,
        time_ns: now_ns(),
        gid: ros.gid,
    };
    let message = to_cdr(&joint_state(&robots.arm))?;
    ros.joint_states
        .put(message)
        .attachment(attachment.to_bytes())
        .wait()?;
    Ok(())
}
```

The session is opened in `main` with `.wait()`, and the systems publish with `.wait()`
and drain the subscriber with `try_recv`. A put only queues the message for Zenoh's
runtime, so neither blocks a frame.

### When nothing arrives

Most of the time spent with ROS 2 goes into messages that do not arrive. The usual
reasons, in the order to check them:

- **The domain.** ROS 2 separates systems by a domain ID, 0 by default, set with
  `ROS_DOMAIN_ID`. On DDS it selects the network ports, on Zenoh it is the first chunk
  of every key. Two nodes in different domains never see each other.
- **Discovery.** DDS discovers by multicast. A VPN, many Wi-Fi networks and Docker
  Desktop on macOS do not carry it: a program on a Mac and a ROS 2 container never
  discover each other over DDS, which is why this chapter's DDS test runs both in
  containers on one Docker network. `rmw_zenoh` discovers through its router, which must
  run (`ros2 run rmw_zenoh_cpp rmw_zenohd`). ROS 2's command-line tools add their own
  timing: `ros2 node list --no-daemon` starts a fresh participant and gives up before a
  slow participant is found, while the ROS 2 daemon, which runs between commands,
  collects the graph over time.
- **Quality of service.** On DDS, a reliable subscriber and a best-effort publisher
  do not match, and neither side reports an error. `ros2 topic info --verbose` shows
  both sides' settings.
- **The type.** A wrong type name matches nothing. A struct with fields in the wrong
  order decodes into garbage. On Zenoh, a publisher's hash must be the subscriber's,
  and its messages need the attachment.
- **Timing.** A publisher's first messages go nowhere until discovery has matched it:
  for commands, send them again until the robot answers; for state, publish
  periodically, as robots do.

### Building on ROS 2 instead

A team whose system is built on ROS 2 is better served by its client libraries than by
this chapter's routes. `r2r` and `rclrs` are Rust bindings to ROS 2's own client
library, `rcl`; they need a ROS 2 installation to build, generate Rust types from the
installed interface files, and make the Bevy application a full ROS 2 node, with every
middleware ROS 2 supports and every type its packages define. The price is the
installation, on every developer's computer and in every build, which is what this
volume set out to avoid for readers who only need to exchange messages (decision 16 of
the plan).

## Putting it together: the twin as a ROS 2 node

The two ROS 2 programs do the same job over the two routes: the twin simulates a robot
arm and a vehicle for a ROS 2 system. It publishes the arm's joint states on
`/joint_states`, which `robot_state_publisher` and RViz turn into a moving robot model,
and it drives the vehicle with the velocity commands on `/cmd_vel`, which is how ROS 2's
teleoperation tools and its navigation stack drive vehicles. `src/twin.rs` holds the two
robots, stepped at 50 Hz:

```rust
/// The robots the twin simulates for ROS 2.
#[derive(Resource)]
pub struct SimulatedRobots {
    pub arm: ArmController,
    pub vehicle: VelocityControlled,
    /// Velocity commands received, and when the vehicle last moved.
    pub commands: u32,
    moving: bool,
}

impl Default for SimulatedRobots {
    fn default() -> Self {
        Self {
            arm: ArmController::new(),
            // A tote carrier of Chapter 12, which stops when the commands
            // are half a second old.
            vehicle: VelocityControlled::new(DriveLimits::TOTE_CARRIER, 0.5),
            commands: 0,
            moving: false,
        }
    }
}

/// The arm's joints, as ROS 2's `sensor_msgs/JointState`.
pub fn joint_state(arm: &ArmController) -> JointState {
    JointState {
        header: Header {
            stamp: ros::Time::now(),
            frame_id: String::new(),
        },
        name: JOINTS.iter().map(ToString::to_string).collect(),
        position: arm.positions.iter().map(|&p| f64::from(p)).collect(),
        velocity: arm.velocities.iter().map(|&v| f64::from(v)).collect(),
        effort: Vec::new(),
    }
}
```

The vehicle is a tote carrier with Chapter 12's drive. A velocity command sets the
drive's commanded speed and turn rate; the drive approaches them within its limits; and
a watchdog stops it when the newest command is older than half a second:

```rust
/// A vehicle on the floor plan that follows velocity commands.
#[derive(Component, Debug, Clone)]
pub struct VelocityControlled {
    pub limits: DriveLimits,
    pub drive: Drive,
    /// Position on the floor plan, in meters, and heading, in radians
    /// counterclockwise from `x`.
    pub position: Vec2,
    pub heading: f32,
    /// A command older than this stops the vehicle.
    pub watchdog_s: f64,
    last_command_s: Option<f64>,
}

impl VelocityControlled {
    pub fn new(limits: DriveLimits, watchdog_s: f64) -> Self {
        Self {
            limits,
            drive: Drive::default(),
            position: Vec2::ZERO,
            heading: 0.0,
            watchdog_s,
            last_command_s: None,
        }
    }

    /// Takes a velocity command: forward speed and turn rate. The drive
    /// goes forward only, and within its limits.
    pub fn command(&mut self, twist: &Twist, now_s: f64) {
        self.drive.command_speed = twist.linear.x as f32;
        self.drive.command_turn = twist.angular.z as f32;
        self.last_command_s = Some(now_s);
    }

    /// Whether the last command is too old to act on.
    pub fn timed_out(&self, now_s: f64) -> bool {
        self.last_command_s
            .is_none_or(|t| now_s - t > self.watchdog_s)
    }

    /// One fixed step: the watchdog, the drive, the pose.
    pub fn step(&mut self, now_s: f64, dt: f32) {
        if self.timed_out(now_s) {
            self.drive.command_speed = 0.0;
            self.drive.command_turn = 0.0;
        }
        self.drive.step(&self.limits, dt);
        self.heading += self.drive.turn_rate * dt;
        self.position += Vec2::from_angle(self.heading) * self.drive.speed * dt;
    }
}
```

The watchdog is not decoration. A vehicle driven by velocity commands keeps its last
command for as long as nothing replaces it, so a sender that crashes, or a network that
stalls, would leave it driving. ROS 2's `diff_drive_controller` has the same timeout
(`cmd_vel_timeout`) for the same reason.

Without arguments, each program starts a second node in the same process that stands in
for the ROS 2 system: it sends 20 velocity commands, at 10 Hz from 0.5 to 2.5 s, and
counts the joint states it hears until 5 s. Both clocks start with the application:

```sh
cargo run -p ch18-robots --example ch18_ros2
```

```text
 1.12 s  operator: first joint state: shoulder -0.937, elbow 1.499, quill 0.000
 1.32 s  /cmd_vel: first command, 0.50 m/s and 0.30 rad/s
 1.32 s  vehicle starts at (0.00, 0.00) m, heading 0 deg
 3.94 s  vehicle stands at (0.75, 0.27) m, heading 28 deg
 5.00 s  operator: 20 commands sent, 194 joint states heard
 5.50 s  twin: 12 commands received, 275 joint states sent (0 dropped)
```

```sh
cargo run -p ch18-robots --example ch18_rmw_zenoh
```

```text
 0.03 s  operator: first joint state: shoulder 0.098, elbow 1.499, quill 0.008
 0.50 s  /cmd_vel: first command, 0.50 m/s and 0.30 rad/s
 0.50 s  vehicle starts at (0.00, 0.00) m, heading 0 deg
 3.94 s  vehicle stands at (1.06, 0.55) m, heading 42 deg
 5.01 s  operator: 20 commands sent, 249 joint states heard
 5.50 s  twin: 20 commands received, 275 joint states sent
```

The difference is discovery. Over DDS, the operator heard its first joint state
after 1.1 s, and the twin its first command after 1.3 s: the eight commands sent before
the two participants had matched were delivered to no one, and the vehicle drove 0.8 s
less. Over Zenoh, the operator connected to the twin's endpoint and both sides were
matched within milliseconds; every command arrived. Each stand-in stops listening at 5 s
while the twin publishes until 5.5 s, which accounts for 25 of the joint states it did
not hear. The vehicle runs for 0.5 s on its last command, then the watchdog stops it; it
needs about a second to brake from 0.5 m/s at Chapter 12's 0.5 m/s², and stands at
3.94 s in both runs.

### Against ROS 2 Lyrical

Both programs were tested against ROS 2 Lyrical in the `ros:lyrical` Docker image,
with `rmw_zenoh_cpp` and the demo packages added, on an Apple M4 Pro with Docker
Desktop. With `--external` (`ch18_ros2`) or `--router` (`ch18_rmw_zenoh`), a program
runs for 30 seconds without its stand-in, and ROS 2's own command-line tools took its
place. `ch18_rmw_zenoh` ran on the Mac and connected
to the router in the container, whose port 7447 was published to the Mac:

```sh
# in the container, with RMW_IMPLEMENTATION=rmw_zenoh_cpp
ros2 run rmw_zenoh_cpp rmw_zenohd
# on the Mac
cargo run -p ch18-robots --example ch18_rmw_zenoh -- --router tcp/127.0.0.1:7447
```

```text
$ ros2 node list
/twin
$ ros2 topic list -t
/cmd_vel [geometry_msgs/msg/Twist]
/joint_states [sensor_msgs/msg/JointState]
/parameter_events [rcl_interfaces/msg/ParameterEvent]
/rosout [rcl_interfaces/msg/Log]
$ ros2 topic echo --once /joint_states
header:
  stamp:
    sec: 1792756854
    nanosec: 710807000
  frame_id: ''
name:
- shoulder
- elbow
- quill
position:
- 0.09768138825893402
- 1.4993069171905518
- 0.0
velocity:
- -0.002355128526687622
- 0.0
- -0.34396350383758545
effort: []
---
$ ros2 topic pub -t 20 -r 10 /cmd_vel geometry_msgs/msg/Twist \
    "{linear: {x: 0.5}, angular: {z: 0.3}}"
publisher: beginning loop
publishing #1: geometry_msgs.msg.Twist(linear=geometry_msgs.msg.Vector3(x=0.5, ...
...
publishing #20: geometry_msgs.msg.Twist(linear=geometry_msgs.msg.Vector3(x=0.5, ...
```

and the twin printed:

```text
 4.20 s  /cmd_vel: first command, 0.50 m/s and 0.30 rad/s
 4.20 s  vehicle starts at (0.00, 0.00) m, heading 0 deg
 7.62 s  vehicle stands at (1.05, 0.54) m, heading 42 deg
30.00 s  twin: 20 commands received, 1500 joint states sent
```

The node, both topics and their types come from the twin's liveliness tokens; the
echoed message is the twin's arm at its pick spot, its quill just back up; and all 20
commands arrived. `ros2 topic hz /joint_states` measured 50.07 Hz, and `ros2 topic info
--verbose` listed the twin's publisher with the type hash it declared and the history of
ten its token claims.

`ch18_ros2` ran in a container next to a second ROS 2 container on one Docker network,
because DDS's multicast discovery does not reach the Mac from Docker Desktop's virtual
machine. It was built for Linux in a `rust:1.99.1-bookworm` container (seven minutes
from an empty target directory), and the ROS 2 side used the default middleware, Fast
DDS:

```text
$ ros2 node list
/twin
$ ros2 topic echo --once /joint_states
header:
...
position:
- 0.09772849082946777
- 1.4993069171905518
- 0.10999999940395355
velocity:
- 0.0
- 0.0
- 0.0
effort: []
---
$ ros2 topic pub -t 20 -r 10 /cmd_vel geometry_msgs/msg/Twist \
    "{linear: {x: 0.5}, angular: {z: 0.3}}"
...
```

```text
 9.70 s  /cmd_vel: first command, 0.50 m/s and 0.30 rad/s
 9.70 s  vehicle starts at (0.00, 0.00) m, heading 0 deg
13.12 s  vehicle stands at (1.05, 0.54) m, heading 42 deg
30.00 s  twin: 20 commands received, 1500 joint states sent (0 dropped)
```

Here too, all 20 commands arrived: `ros2 topic pub` waits for a matching subscription
before it publishes. The node appeared in `ros2 node list` once the ROS 2 daemon had run
for a few seconds; with `--no-daemon`, the list came back empty while the topic was
already there. `ros2 topic info --verbose` showed the twin's publisher as reliable, with
a history of one, and its type hash as `INVALID`: DDS carries no hash from RustDDS, and
ROS 2 does not need one on DDS.

## The twin, version 2

The robots chapter adds no piece to the twin (decision 27 of the plan). The twin's
robot cell is Chapter 9's arm, simulated with Avian, and its line has no robot on the
network to follow. What this chapter adds is a route for the day it has one: the robot
cell's joints are signals already (Chapter 9's ten), and a `ZenohSource` or a ROS 2
subscription can feed them instead of the simulation, as Chapter 13's protocols feed
the cell's other signals. The third exercise does it for one joint.

## When not to use these

- **Your team builds on ROS 2.** Make the application a ROS 2 node with `r2r` or
  `rclrs`, use RViz for the standard views, and use Bevy only where its own strengths
  matter: a twin of the plant around the robot, a custom operator interface.
- **Plant signals, not robots.** MQTT and OPC UA (Chapter 13) are what the plant speaks,
  and what its other software expects.
- **Robot simulation for controller development**, with detailed sensors and contacts:
  an established robot simulator. Avian in this book serves twins, not controllers.
- **Copper for a robot whose software is not yours.** Copper is a way to write a
  robot's software. An arm or a vehicle that comes with its own controller is followed
  over Zenoh or ROS 2, as in the rest of this chapter.
- **Copper's resimulation as a what-if of the robot's behavior.** It replays the
  recorded sensors, so it shows what changed code would have commanded, not what the
  robot would then have done; run the simulation for that.
- **A ROS 2 system on DDS, reached over Zenoh.** Writing `rmw_zenoh`'s format only helps
  with a system on `rmw_zenoh`. For a DDS system, use `ros2-client`, or run
  `zenoh-bridge-ros2dds` on the ROS 2 side, which carries DDS topics over Zenoh (not
  tested here).
- **Zenoh as a replacement for MQTT everywhere.** A broker's retained messages and the
  many MQTT clients a plant's other software has are reasons to keep MQTT where it
  serves.

## Common pitfalls

- **A Zenoh client connected straight to a device.** It does not notice the device
  leaving: no `Delete` for its liveliness token, so a link built on it never drops.
  Connect to devices as a peer; connect to routers as a client.
- **Default scouting on a shared network.** Without `scouting/multicast/enabled: false`,
  a session joins whatever Zenoh network answers on 224.0.0.224, and its keys meet
  someone else's.
- **Zenoh on tokio's current-thread scheduler.** Its blocking calls panic there; give
  Zenoh a multithreaded runtime, even with one worker.
- **A `#` or `?` in a key.** Both are reserved, and the key is refused; that is why the
  tag map uses `#` to separate a key from a field.
- **Splitting a robot's state into one key per joint.** The joints then arrive at
  different moments and no longer describe one pose. Publish them as one message.
- **Taking a Copper simulation's times for wall-clock times.** They are Avian's
  simulated time, which falls behind the wall clock when frames are slow: with other
  builds loading the machine, a 30-second run of the release build recorded 12
  simulated seconds.
- **Copper's console monitor without a terminal.** The default monitor is a terminal
  interface; started from a script, the balance bot recorded nothing. Run it in a
  terminal, or build the `bevymon` feature, which draws the monitor in the window.
- **Comparing Copper logs byte for byte.** The processing times are measurements and
  differ between a run and its resimulation; compare payloads and times of validity.
- **Sending raw Zenoh to `rmw_zenoh` without the attachment**, or with the wrong type
  hash: the subscriber drops the message, with an error in the first case and silently
  in the second.
- **Comparing CDR bytes with ROS 2's.** ROS 2's C++ serializer leaves whatever was in
  memory in the padding between fields, so equal messages can differ in their bytes.
  Compare decoded values.
- **The first commands over DDS.** They are lost until discovery matches the
  participants. Repeat commands until the robot's state confirms them.

## Summary

- A robot is a device with fast state, values that belong to one instant, and
  geometry. Publish its state as one message per instant, and treat its commands as goals
  it may refuse.
- Zenoh names data with key expressions and offers publishers, subscribers, queryables
  and liveliness tokens. Peers talk directly, clients through a router or peer, routers
  join networks; switch multicast scouting off and name endpoints.
- As a source of Chapter 6's signal layer, a robot's liveliness token is the link, its
  state message feeds every signal with the robot's timestamp, and commands are queries
  whose replies become acknowledgments.
- An application can answer queries too, from a snapshot of the signal layer, one reply
  per matching key.
- A robot's pose maps onto a hierarchy of entities: one local transform per joint,
  propagated by Bevy. A view must show when the pose it draws is no longer current.
- Copper declares a robot's software as a fixed task graph in RON, generates its runtime
  at compile time, and logs every message with its time of validity, plus keyframes of
  the tasks' state. In its simulation mode a callback stands in for chosen tasks: a Bevy
  system replaces the drivers, sets the robot's clock to physics time and runs one
  iteration per fixed step.
- Copper's resimulation feeds the recorded sensor readings back to the live controllers.
  It reproduced all 1,863 CopperLists of a 30-second run exactly; with a changed gain it
  shows the new commands, open loop, while the sensors stay as recorded.
- ROS 2 is middleware with a large ecosystem; its messages are CDR, whose field order a
  `serde` struct reproduces. Lyrical uses Fast DDS by default and offers `rmw_zenoh`.
- `ros2-client` makes the application a ROS 2 node on DDS without an installation. Its
  Zenoh backend receives but cannot yet send most types to ROS 2.
- Reaching `rmw_zenoh` by hand takes four pieces: the key with the type's hash, CDR, the
  attachment, and liveliness tokens for the graph.
- When nothing arrives, check the domain, discovery, quality of service, the type, and
  timing, in that order.

## Exercises

1. **Hold still on a lost link.** The robot keeps running when the application
   disappears. Give the source a liveliness token of its own, `lab/arm1/supervisor`, and
   make the robot hold still (`running = false`) when that token disappears and continue
   when it returns. Run `ch18_robot_view` and close it: the robot's program should stop.
   *Hint:* the robot subscribes to the token with `liveliness().declare_subscriber`, as
   the source does, and reacts to `Put` and `Delete`.
2. **One tool, every robot.** Start two robots, `lab/arm1` and `lab/arm2`, on two
   endpoints, and write a tool that asks `lab/*/command` nothing but follows
   `lab/*/state` and prints which arms are alive. *Hint:* a single subscriber on
   `lab/*/state` receives both; the key of each sample says whose it is, and a liveliness
   query on `lab/*/alive` lists the living ones.
3. **The robot cell from outside.** Feed the shoulder of the twin's robot cell (Chapter 9)
   from a `ZenohSource` instead of its simulated encoder, with the twin in its discrete
   mode. *Hint:* the cell's signals are spawned with a source entity; point the shoulder's
   `FedBy` at the Zenoh link, and give it the address of the robot's `shoulder` field.
4. **The arm from a URDF file.** Write the arm as a URDF file with three joints, parse it
   with `urdf-rs`, and spawn `spawn_arm`'s hierarchy from it: one entity per link, joints
   as `DrivenJoint`s with their axes and origins. *Hint:* a URDF joint's `origin` is the
   child link's transform at a reading of zero, which is `DrivenJoint::rest`.
5. **What the recording cannot tell.** In Copper's balance bot, set the rail
   controller's `kd` to 0 in `copperconfig.ron`. Resimulate an earlier run and count the
   CopperLists whose motor power changed; then run the simulation with the same file
   and watch the rod. Explain why the two answers differ. *Hint:* the runtime reads the
   file from the working directory, so neither run needs a rebuild; the merger's output
   is the fifth message, `.msgs[4].payload.power` in `jq`.
6. **Odometry back to ROS 2.** Navigation needs to know where the vehicle is. Publish
   its pose as `nav_msgs/msg/Odometry` on `/odom` from both programs, and check it with
   `ros2 topic echo`. *Hint:* the struct needs `geometry_msgs` types nested in their
   interface files' order; for `ch18_rmw_zenoh`, read the type's hash from `ros2 topic
   info --verbose` once something publishes it, or from `share/nav_msgs/msg/Odometry.json`.
