# Chapter 18 · Robots: Zenoh, Copper and ROS 2

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, sixth chapter. Builds on Volume 1,
> Chapters 8 (relationships and hierarchies) and 17 (BRP), and on Chapters 6
> (signals), 9 (the robot cell), 12 (vehicles) and 17 (replay). Crates: `zenoh`, Copper
> (`cu29`, with `cu-bevymon`), `ros2-client`; `r2r` and `rclrs` as pointers. Bevy
> 0.20 status: `zenoh` and `ros2-client` do not depend on Bevy; Copper 1.3.0
> (15 October) is on Bevy 0.19 and Avian 0.7, with no 0.20 work yet. Fallback: Zenoh
> with the ROS 2 section, without Copper's simulation. Plan: Section 2 (decision 16),
> Sections 8.7 and 10, Appendix A.3.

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

This chapter uses two Rust-native tools and reaches a third world. Zenoh is a
protocol for publishing, subscribing and querying data, written in Rust. Copper is a
Rust runtime for robots that runs one task graph on hardware, in a Bevy simulation,
or as a deterministic replay of its own logs: Chapter 6's three sources, applied to
a whole robot. ROS 2, the common middleware of the robotics world, you reach through
Zenoh or `ros2-client`, without installing it.

**In this chapter you will learn:**
- how robot data differs from plant signals: rates, coordinate frames, many small
  messages
- what Zenoh offers (publish, subscribe, query, no mandatory broker) and how to bring
  it into the ECS
- how a robot's state maps onto entities, with its links as a hierarchy
- what Copper is, and how its demo robot runs on a Raspberry Pi, in a Bevy and Avian
  simulation, or from its logs
- enough of ROS 2 to work with a ROS 2 system: nodes, topics, services, actions,
  message types, transports
- how to exchange messages with ROS 2 through Zenoh or `ros2-client`, without a ROS 2
  installation
- when a team should build on ROS 2 instead, with `r2r` or `rclrs`

## Robots as devices

To Chapter 6's signal model, a robot is a device with a lot of state and a few
kinds of command. Its state is joint positions, a pose, a mode, a battery level. Its
commands are goals: a pose to reach, a route to drive, a program to start. New is
the geometry: a pose means nothing without the coordinate frame it is expressed in,
and a robot arm is a chain of frames, one per link. Bevy already has the right
structure for that chain. The hierarchy of Volume 1, Chapter 8, with transforms
that propagate down it (Volume 1, Chapter 18), makes each link an entity whose
transform is relative to its parent, so a joint reading updates one local transform
and the rest of the arm follows.

Robots also make Chapter 6's rule more pressing than any other device, because they
move. Bevy supervises; protective stops, speed limits near people and every other
safety function stay in the robot's controller and its safety hardware. The
application sends goals that the robot's own software is free to refuse.

## Zenoh

Zenoh names data with *key expressions*, slash-separated paths such as
`lab/arm1/joints/state`, where `*` and `**` match one or several segments. A program
can publish to a key, subscribe to a key expression, or send a *query* that
*queryables* answer, which gives request and response, and stored data, in the same
protocol. Programs find each other peer to peer on a local network or connect
through Zenoh routers across networks. Compared with MQTT, there is no broker to
run, and queries are part of the protocol rather than a convention on top of it.

| | MQTT (Chapter 13) | Zenoh | DDS (under ROS 2) |
|---|---|---|---|
| Broker | required | optional (routers) | none |
| Request and response | by convention | queries and queryables | services, built on topics |
| Typical traffic | plant signals, telemetry | robots, devices, edge to cloud | robot internals |

Plan:
- A Zenoh session (`zenoh::open`) on a tokio task (Chapter 5); `declare_subscriber`,
  `declare_publisher`, `declare_queryable` and `get`; channels to the ECS as in
  Chapter 6.
- Key expressions from the plant's hierarchy; wildcards to follow a fleet.
- Payloads: the `postcard` messages of Chapter 14 between the book's programs, CDR
  when the other side is ROS 2.
- A Zenoh source for the signal layer: the tag map gains key expressions.
- How Zenoh's own runtime coexists with Chapter 5's tokio runtime (check).

## Copper

Copper treats a robot the way Chapter 6 treats signals. A robot's software is a
fixed *task graph*, declared in a configuration file: sources that read sensors,
tasks that compute, sinks that drive actuators. Copper wires the graph at compile
time, runs it, and records every message and its timing into one log. Because the
graph is fixed and the log complete, a run can be replayed deterministically.

Its demo robot, a self-balancing robot (`cu_rp_balancebot`), shows all three
sources. On hardware, the graph runs on a Raspberry Pi with its drivers. In
simulation, the same graph runs against a Bevy application, where simulated sensors
and motors replace the drivers. In *resimulation*, the log of an earlier run feeds
the graph again and reproduces it. That is exactly the twin's promise, on a smaller
scale and with a stricter guarantee.

Plan:
- Running the balance bot's simulation; `cu-bevymon` shows Copper's monitor next to
  the Bevy view.
- How the simulation connects to Bevy: who owns the clock and the schedule (read the
  example's source); the example depends on `avian3d` in its `Cargo.toml`, though
  its README mentions only Bevy.
- Resimulation compared with Chapter 17's replay and Chapter 11's reproducible
  physics.
- Copper and ROS 2: Copper connects to ROS 2 through Zenoh (check how).
- The chapter walks through Copper's own example rather than a copy.

## ROS 2 in one section

ROS 2 (Robot Operating System 2) is not an operating system but middleware with a
large ecosystem around it. A ROS 2 system is a graph of *nodes*, units of
computation inside one or more processes. Nodes communicate through *topics*
(publish and subscribe with typed messages), *services* (request and response) and
*actions* (long-running goals with feedback and cancellation, such as "drive to
this pose"). Message types are defined in interface files and generated for each
language; standard packages define the common ones, such as `sensor_msgs/JointState`
for joint positions or `geometry_msgs/Twist` for a velocity. Underneath, a middleware
layer carries the messages: DDS implementations by default, and Zenoh through
`rmw_zenoh` (check its status in the current distribution).

Around that core sits what makes ROS 2 attractive: visualization (RViz), navigation
(Nav2), motion planning (MoveIt), hardware abstraction (`ros2_control`), simulation
(Gazebo), and recording (rosbag2, which writes the MCAP files of Chapter 17). For
this book, ROS 2 is the system on the other side of the cable. You need to exchange
messages with it, not build on it.

## Talking to ROS 2 without installing it

Plan:
- Through Zenoh: a ROS 2 system on `rmw_zenoh` exposes its topics as Zenoh key
  expressions (built from domain, topic, type and a type hash; check the format),
  with CDR payloads (check a Rust CDR crate). A system on DDS needs a Zenoh bridge on
  its side (check `zenoh-bridge-ros2dds`).
- Through `ros2-client`: a pure-Rust ROS 2 client on RustDDS, with topics, services,
  actions and parameters; message types are `serde` structs; its Zenoh backend is
  experimental; its default distribution is Jazzy (check against the current one).
- The messages of the examples: `sensor_msgs/JointState` to animate the robot cell
  of Chapter 9; `geometry_msgs/Twist` for a vehicle of Chapter 12.
- Domains, discovery and mismatched quality-of-service settings, the usual reasons
  why no message arrives.
- Interoperability is tested by the author against a ROS 2 container; readers run
  two Rust programs (decision 16).
- For teams that build on ROS 2: `r2r` and `rclrs` bind to ROS 2's client libraries
  and need an installation; the Bevy application then becomes a ROS 2 node.

## The example

Plan:
- `ch18_zenoh` (headless): a simulated two-axis arm publishes joint states on Zenoh
  at 100 Hz; the Bevy application subscribes, writes signals, and answers a query
  for the arm's last state.
- `ch18_robot_view` (window): joint states drive an arm model as an entity
  hierarchy; quality shown when the stream stops.
- `ch18_ros2` (headless): exchanges `JointState` and `Twist` messages through
  `ros2-client`, with a Zenoh variant for `rmw_zenoh`.
- Copper's `cu_rp_balancebot`, run from Copper's repository once it supports Bevy
  0.20.

## The twin, version 2

Plan:
- No required piece. Optionally, the robot cell of Chapter 9 takes its joint states
  from outside over Zenoh or ROS 2 instead of its simulated motors, and publishes the
  cell's light barriers back.

## When not to use these

Plan:
- Your team builds on ROS 2: become a ROS 2 node with `r2r` or `rclrs`, and use RViz
  for standard views; Bevy only where its own strengths matter.
- Plant signals, not robots: MQTT and OPC UA (Chapter 13) are what the plant speaks.
- Robot simulation for controller development, with detailed sensors and contacts:
  an established robot simulator; Avian in this book serves twins.
- Copper when you need ROS 2's packages more than determinism.

> [!IMPORTANT]
> **Open questions.** Copper must release for Bevy 0.20 (and the matching Avian)
> before the cutoff, or the chapter takes its fallback; check how its simulation is
> tied to Bevy and to Avian. Check `rmw_zenoh`'s key-expression format,
> including the type hash, and a CDR crate. Check `ros2-client` against the current
> ROS 2 distribution, and how Zenoh's runtime shares a process with tokio. Decide
> whether to load the arm model from a robot description file (check a URDF crate)
> or build it in code. Risk: ROS 2 is a large world; one section must be enough to
> exchange messages and no more.
