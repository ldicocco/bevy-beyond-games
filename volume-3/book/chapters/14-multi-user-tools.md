# Chapter 14 · Multi-User Tools

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, first chapter. Builds on Volume 1, Chapters
> 7 (messages and observers), 8 (relationships), 15 (reflection), 17 (the remote
> protocol) and 27 (the twin), and on Volume 2, Chapters 3 (saving), 6 (signals), 7
> and 8 (physics) and 20 (the twin's refactorings). Crates: `bevy_replicon` with a
> transport, or `lightyear`; the choice is open (decision 4). Bevy 0.20 status:
> `bevy_replicon` 0.45.1 is released, but none of its production transports is;
> `lightyear` is on Bevy 0.19 with a draft port; the physics section waits for Avian
> (promised for 17–18 October). Plan: Sections 5.1, 7.2, 9.3 (items 1, 5, 7 and 10),
> 10 and 13.

A twin rarely has one user. A shift supervisor keeps the line on the control room's
large screen, a maintenance engineer stands at the mill with a tablet, a planner checks
whether tonight's order fits, an automation engineer changes a belt speed from a
laptop. They all need *the same* running twin: four copies, each with its own random
draws, would drift apart within minutes, and nobody could say which one was right.

So one process runs the twin and decides what happens: the **authority**. Everyone
else is a client that shows the authority's state and asks it to do things. Volume 1,
Chapter 17 let other programs into a running twin through the Bevy Remote Protocol,
and for one dashboard or one script that is often enough. This chapter goes further:
clients that hold a mirrored copy of the world, keep it current from a stream of
changes, and run their own Bevy views on it as if the model were local.

**In this chapter you will learn:**
- where the Bevy Remote Protocol stops serving several users, and what replication adds
- how `bevy_replicon` and `lightyear` differ, and where their transports stand
- why clients need the model's types but must not run its simulation
- how entity references survive the trip from server to client
- what to replicate, what to interpolate, and why a twin predicts almost nothing
- how to show a physics simulation on several screens while only one process runs it
- how to give operators roles, and why every command is checked on the authority

## What BRP already gives you

Volume 1, Chapter 17 exposed the twin's world over JSON-RPC: several programs, in any
language, can query entities, call the custom `twin/kpis` method and watch changes.
For a Grafana panel, a notebook or a test harness, that is the right tool.

It stops where an operator tool begins. A BRP client receives JSON, not entities, and
must rebuild and resynchronize a world to draw the line in 3D. BRP does not know who
is asking, so Volume 1's read-only mode is all or nothing. And nothing helps with
motion between two updates. Replication crates solve these problems.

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
confirmed. The client spawns its own entities for them, and its 3D view, inspector and
panels run on those entities with ordinary queries.

Replication flows one way. A client that wants something changed, such as pausing the
line or raising a belt speed, sends a message; the server decides whether to apply
it, and the result comes back through replication like any other change. For a twin
this *server authority* is a requirement, not an option: the model's state is a record
of what happened, and only one process may write it.

## Two crates and their transports

| | `bevy_replicon` | `lightyear` |
|---|---|---|
| Scope | replication and messages | a full stack, from transport to interpolation |
| Transport | a separate messaging backend | its own: UDP, WebTransport, WebSocket, in-process |
| Interpolation | hooks only; you write it | built in, per component |
| Bevy 0.20, 15 October | 0.45.1 released | 0.30.1 on 0.19; draft PR #1779 |

Plan:
- Replicon (names from 0.45.1): entities with `Replicated` travel, components only
  through registered rules; client messages arrive on the server as `FromClient` with
  the sender's id; server messages go to chosen clients with `ToClients`.
- Lightyear (names from 0.30.1, to recheck): connections are entities; a `Replicate`
  component chooses receivers; entities marked `Interpolated` are interpolated.
- Operators send commands, not per-tick inputs: lightyear's input networking and
  rollback matter little here, its interpolation and Avian support more.
- Replicon's backends on 15 October: `bevy_replicon_renet` waits for a `bevy_renet`
  release (still on 0.19); `aeronet_replicon` requires `bevy_replicon` 0.44;
  `bevy_replicon_example_backend` supports 0.20 but is "intended only for examples".
  It is the fallback at the cutoff, for a local-network chapter (plan Section 10).

## Clients that do not simulate

A client needs to know what a `Station` or a `Conveyor` is, to deserialize them and
let its view query them, but it must not run the tick: its own random draws and
transfers would fight every update from the server. In Volume 1's twin you cannot
have one without the other, because `TwinCorePlugin` registers the types and adds the
systems together. Version 2 of the twin already split it (Volume 2, Chapter 20,
refactoring 1) into a model plugin (types, reflection, relationships, messages) and a
simulation plugin (the tick). The server adds both; a client adds the model plugin and
the replication protocol.

Plan:
- The protocol (replicated components and messages) is one registration function in
  `twin2-net`, called identically on both sides; the view split (refactoring 7) gives
  a client the scene and the workbench (Chapter 2) without the systems that write to
  the model.
- Volume 1 keeps KPIs, alarms and `SimSpeed` in resources. Replicon replicates
  entities, not resources, which is one reason Volume 2's twin moved this state onto
  the line entity (refactoring 10); here the line entity is simply replicated.
- Without a network, replicon delivers client messages locally, so the standalone twin
  takes the same path, and the same permission checks, as a remote operator.

## Entity mapping

Plan:
- The server's mill and the client's mill have different `Entity` ids; replication
  keeps a map between them (replicon's `ServerEntityMap`).
- Relationships (`StationOf`, `FromStation`, `ToStation`): replicate the relationship
  component, and Bevy rebuilds the target side on the client.
- `WorkSlot::part` and `Carried::part` are plain `Entity` fields; Volume 2's twin gave
  them entity mapping (refactoring 5). `Carried` sits in a `VecDeque` inside
  `Conveyor`: check that replicon's mapping reaches through it.
- The same mapping already serves saving with `moonshine-save` (Volume 2, Chapter 3).

## What to replicate, and what to predict

What to send depends on what the client can compute. In the discrete mode, a part's
position on a belt follows from the time it got on and the clock (Volume 1, Chapter
27, "Smooth motion from a stepped simulation"), so conveyor loads and the clock are
enough. In the physical mode there is no formula: the position *is* the state.

Prediction is the other half. Networked games predict the local user's actions so the
screen responds before the server confirms. An operator panel does the opposite: it
shows what the plant did, never what the operator hoped. A command stays visibly
pending until the authority confirms it, in the states Volume 2, Chapter 6 gave every
actuator command. A client predicts only its own things: the camera, the selection, a
dialog.

Plan:
- Replicate station status and statistics, conveyor loads or part transforms, the line
  entity, alarms, sensor readings with quality, command states. Not random streams,
  timers or render data: clients add meshes through observers, as `twin-viz` does.
- The replication rate is not the simulation step: ten updates a second, whatever
  `SimSpeed` says. Replicon ties its tick to the fixed schedule by default, and the
  twin owns `Time<Fixed>`; decouple them. Then per-client visibility and priorities.

## Replicating a physics simulation

Plan:
- One authority runs Avian (Volume 2, Chapters 7 and 8). Clients add no physics
  plugins and hold no bodies or colliders, only replicated transforms (or Avian's
  position and rotation, with its `serialize` feature; decide which).
- Physics steps 64 times a second (decision 18), replication perhaps 10. Clients draw slightly
  in the past and interpolate between the last two states: built into lightyear, a
  small per-part buffer with replicon, like Volume 1's smooth motion.
- No physics and no rollback on clients. Jams reach operators as server messages, not
  as contact data. Sleeping bodies cost nothing on the wire; quantized transforms
  cost less (measured in the example).

## Operator commands and permissions

Every command is a request, checked in one place: the authority. A client may be
outdated or modified, so the server cannot assume that a disabled button was never
pressed. It knows who is connected and in which role, and checks each command before
it touches the model, let alone a device.

| Role | May do |
|---|---|
| Viewer | nothing; sees the replicated state, or part of it |
| Operator | run control, acknowledging alarms, station commands within limits |
| Engineer | as operator, plus configuration, scenarios and write mode |

Plan:
- Typed client messages (pause, speed, maintenance, setpoint, acknowledge); one server
  system checks the sender's role and applies or rejects them.
- Identity: the twin attaches a role to the server's entity for each client after a
  login message; by default, replicon's authorization only checks that protocols match.
- A control token per station, held by one operator, released on disconnect. Rejected
  commands return with a reason; accepted ones are logged and recorded (Volume 2,
  Chapter 17).
- Volume 2, Chapter 6's rules per operator: write mode for engineers only,
  confirmation in the client and a check on the server, rate limits, the twin's
  heartbeat to the controller independent of clients, a defined state when an
  operator disconnects.
- Security is the transport's: a trusted network or a VPN (Volume 1, Chapter 17).

> [!WARNING]
> Replication adds screens, not authority. A command from any client reaches a real
> actuator only through the server's checks and then the controller's own; emergency
> stops, interlocks and guards stay in hardware and in the controller (Volume 2,
> Chapter 6).

## The example

Plan:
- `ch14_line_server` (headless): the line of Volume 1's `ch17_remote_server` as the
  authority, with roles and a command log, and BRP on localhost for comparison.
- `ch14_line_client` (window): `--role viewer`, `operator` or `engineer`; the line,
  KPIs and alarms, commands enabled by role, pending commands. Run several at once.
- `ch14_belt_server` (headless) and `ch14_belt_client` (window): an Avian belt; the
  client toggles interpolation and shows update rate, frame rate and bytes per second.
- A test with both in one process: a viewer's pause is rejected, an operator's applied.

## The twin, version 2

Plan:
- `twin2-net`: the protocol, a server plugin (roles, control tokens, command log) and a
  client plugin (connection, interpolation, pending commands); the capstone
  (Chapter 15) puts several operators on the twin with it.
- Built on refactorings Volume 2 already made (Volume 2, Chapter 20): the model split
  (1), entity mapping (5), the view split (7) and line-wide state on the line entity
  (10). `twin2-net` adds no refactoring of its own.

## When not to use replication

Plan:
- One dashboard, script or test harness: BRP (Volume 1, Chapter 17; Chapter 6).
- Clients that are not Bevy applications (SCADA, HMI, historian, web page): a standard
  protocol served by the twin (Volume 2, Chapter 13).
- Users outside the plant network: a web front end with real authentication, or a VPN.

> [!IMPORTANT]
> **Open questions.** Decision 4 is still open, and the chapter waits for it. Physics
> replication favors lightyear (interpolation and Avian support built in); release
> status and size favor replicon, which has no released production transport. Survey the
> backends replicon's README lists and the plan missed (`bevy_replicon_renet2`,
> `bevy_replicon_quinnet`, `bevy_replicon_matchbox`). Check how each crate's tick
> relates to `Time<Fixed>`, `SimSpeed` and Avian's schedule; entity mapping through
> `VecDeque<Carried>`; what each transport encrypts. Line-wide state is already on the
> line entity, and discrete positions come from conveyor loads (decision 20, built in
> Volume 2). Risks: both APIs will change with their 0.20 releases; with no transport by
> Volume 3's cutoff in spring 2027 (decision 29), the chapter runs on the example
> backend.
