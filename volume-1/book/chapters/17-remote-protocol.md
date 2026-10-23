# Chapter 17 · The Bevy Remote Protocol

A running simulation is a black box unless you can look inside it. While developing,
you add `println!` calls; in production, you want something better: an operator
dashboard showing the state of every station, a script that changes a parameter
without restarting a twenty-hour run, a test harness that drives the application and
checks its state, an inspector that lists every entity and component. Each of these
needs the same thing: a way for *another program* to read and modify the world.

Bevy ships one. The **Bevy Remote Protocol** (BRP) exposes the ECS of a running app
over JSON-RPC 2.0, by default on an HTTP endpoint on localhost. Any language that can
send an HTTP POST with a JSON body can query entities, read and write components and
resources, write messages, trigger events, and stream changes as they happen. You can
also add your own methods, which turns BRP into a small, typed-on-your-side API server
for your application. If you have worked with a database, think of BRP as the wire
protocol of your `World`: `world.query` is its `SELECT`, and custom methods are its
stored procedures.

**In this chapter you will learn:**
- what BRP is: JSON-RPC 2.0 over HTTP, `RemotePlugin` and `RemoteHttpPlugin`, and
  when requests are processed
- why BRP depends on reflection, and how to make your own types visible with stable
  names
- the built-in methods, their request and response formats, and their error codes
- how to stream changes with `+watch` methods and server-sent events
- how to add custom methods, including deterministic stepping for tests and automation
- how to write a client in Rust with `ureq`, and the equivalent `curl` commands
- the security model (there is none beyond "localhost"), and how to restrict what
  clients can do

## What BRP is

BRP is built on **JSON-RPC 2.0**, a deliberately small protocol. A request is a JSON
object with a method name, optional parameters and an id; the response echoes the id
and carries either a `result` or an `error`:

```json
{ "jsonrpc": "2.0", "id": 5, "method": "world.get_resources",
  "params": { "resource": "production_line::LineKpis" } }
```

```json
{"jsonrpc":"2.0","id":5,"result":{"value":{"finished_parts":98,"tick":600}}}
```

The `id` can be any JSON value; the server never interprets it and copies it back, so
a client can match responses to requests. `params` may be omitted for methods that
take none. Several requests can be sent at once as a JSON array (a *batch*), and the
answer is an array of responses.

Two plugins provide BRP, and they are separate on purpose:

- **`RemotePlugin`** (in `bevy::remote`) is the protocol: it registers the methods,
  owns a channel through which requests arrive, and adds the systems that process
  them. By itself it opens no port.
- **`RemoteHttpPlugin`** (in `bevy::remote::http`) is a transport: an HTTP server that
  accepts `POST` requests on the root URL and feeds them into that channel. By default
  it binds to `127.0.0.1` (`DEFAULT_ADDR`) on port 15702 (`DEFAULT_PORT`). Use
  `with_port` and `with_address` to change that, and `with_header` or `with_headers`
  to add HTTP headers to every response (for example CORS headers for a browser
  dashboard).

BRP is behind the `bevy_remote` cargo feature, which is not enabled by default. The
course workspace enables it in `code/Cargo.toml`. When the `bevy_render` feature is
on and the app has a render sub-app (a windowed app with `DefaultPlugins`), the same
methods are also served for the render world on a second port, 15703
(`DEFAULT_RENDER_PORT`). `with_port` changes only the main port, and the render
port has no setter. Headless apps built on `MinimalPlugins` have no render
world, so only the main port exists.

### When requests run

Understanding *when* a request touches the world explains most of BRP's behavior.
The HTTP server runs as an async task on the `IoTaskPool` (Chapter 13). For each
request it sends a message into a bounded channel (16 entries) and waits for the
answer on a per-request reply channel. The world is never touched from the I/O
thread. Instead, `RemotePlugin` adds a schedule called `RemoteLast`, which runs after
`Last` in every update, and in it the exclusive system `process_remote_requests`
drains the channel. For each request it looks up the method name in the
`RemoteMethods` resource and runs the corresponding handler, which is just a
registered system, with exclusive access to the world.

![A BRP request travels from the client through the HTTP task and a channel into the RemoteLast schedule, where a handler system reads or writes the world through reflection.](../images/ch17-brp-architecture.svg)

Three consequences follow, and all of them matter in practice:

- **Requests are answered once per frame.** If your app updates 60 times per second,
  a request waits up to about 16 ms. If the app does not update at all (a paused
  runner, or a desktop app in a low-power mode that sleeps until input arrives),
  requests wait until it does. A headless server therefore needs a runner that
  loops at a sensible rate. A batch is no exception: the HTTP task sends its
  requests into the channel one at a time and waits for each answer before sending
  the next, so a batch of three requests normally takes three frames, and the app's
  systems run between them.
- **Every request sees a consistent world.** Handlers run between frames, with
  exclusive access, so nothing changes under them. A request never observes half of
  a simulation step, and a custom method that changes several things does so
  atomically from the point of view of every system.
- **Handlers cost frame time.** A slow handler, such as a query that serializes ten
  thousand entities, delays the next frame by exactly that long.

## Reflection: what BRP can see

A client says `"production_line::Station"` and expects a JSON object back. The server
has to find a type from a string at runtime, read its value from an entity it knows
only by id, and turn it into JSON, all without any of this being known when BRP was
compiled. That is precisely what Bevy's reflection system provides (Chapter 15 covers
it in depth). For BRP you need two things on each type you want to expose:

```rust
#[derive(Component, Reflect)] // runtime type information: fields, names, values
#[reflect(Component)]         // "this type can be read and written as a component"
struct Station { order: u32, cycle_ticks: u32 }
```

`#[derive(Reflect)]` generates the type information. The `#[reflect(Component)]`
attribute registers *type data* that knows how to get, insert and remove the type
on an entity. Without it the type is reflectable, but BRP cannot find it on
entities. The same rule applies to the other kinds of data:

| To use it with | The type needs |
| --- | --- |
| component methods (`world.query`, ...) | `#[reflect(Component)]` |
| resource methods (`world.get_resources`, ...) | `#[reflect(Resource)]` |
| `world.write_message` | `#[reflect(Message)]` |
| `world.trigger_event`, `world.observe+watch` | `#[reflect(Event)]` |

Since resources are stored as components on singleton entities (Chapter 5),
`#[reflect(Resource)]` registers the component type data as well; you do not need
both attributes. Types must also be registered in the app's type registry. With
Bevy's default features this happens automatically for every type that derives
`Reflect` (the `reflect_auto_register` feature), so the explicit
`app.register_type::<Station>()` calls you will see in older code are no longer
needed, although they still work.

Anything not reflected is invisible. The example keeps its internal bookkeeping in a
`LineLayout` resource that does not derive `Reflect`; no client can see or corrupt it.
Asking for it fails as if the type did not exist:

```json
{
  "jsonrpc": "2.0",
  "id": 10,
  "error": {
    "code": -23501,
    "message": "Unknown resource type: `production_line::LineLayout`"
  }
}
```

Choosing what to reflect is choosing your remote API surface. Note the opposite
effect of automatic registration as well: `world.list_resources` lists every
reflectable resource type *registered* in the app, which includes dozens of Bevy
types (audio volume, picking settings, gizmo configuration, ...) whether or not such
a resource exists in this headless world.

### Type paths are your API

BRP addresses types by their full *type path* (`TypePath::type_path`), not by their
short name: Bevy's transform is `bevy_transform::components::transform::Transform`
and the name component is `bevy_ecs::name::Name`. For your own types the path starts
with the crate name. In an example binary called `ch17_remote_server`, a `Station`
struct would be `ch17_remote_server::Station`; move it into a module and it becomes
`ch17_remote_server::line::Station`. Every client that used the old string breaks.

Reflection lets you choose the path explicitly with the `#[type_path]` attribute, and
the server example (`code/examples/examples/ch17_remote_server.rs`) does that for all
its domain types:

```rust
/// A machine on the line. `#[reflect(Component)]` lets BRP find, read and
/// write it by name; `#[type_path]` gives it a stable name for remote clients.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Station {
    /// Position on the line, starting at 0.
    pub order: u32,
    /// Ticks needed to process one part.
    pub cycle_ticks: u32,
}

#[derive(Reflect, Default, Debug, Clone, Copy, PartialEq)]
#[type_path = "production_line"]
pub enum MachineState {
    /// Waiting for a part from upstream.
    #[default]
    Starved,
    Working,
    /// Finished a part but the downstream conveyor is full.
    Blocked,
}

#[derive(Component, Reflect, Default, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct StationStatus {
    pub state: MachineState,
    pub progress: u32,
}

#[derive(Component, Reflect, Default, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Counters {
    pub parts_done: u64,
    pub working_ticks: u64,
    pub blocked_ticks: u64,
    pub starved_ticks: u64,
}

/// A buffer between two stations.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[type_path = "production_line"]
pub struct Conveyor {
    pub parts: u32,
    pub capacity: u32,
}

/// Line-level KPIs. `#[reflect(Resource)]` makes it reachable with
/// `world.get_resources`.
#[derive(Resource, Reflect, Default, Debug)]
#[reflect(Resource)]
#[type_path = "production_line"]
pub struct LineKpis {
    pub tick: u64,
    pub finished_parts: u64,
}

/// Remote clients can start and stop the line with `world.mutate_resources`.
#[derive(Resource, Reflect, Debug)]
#[reflect(Resource)]
#[type_path = "production_line"]
pub struct LineControl {
    pub running: bool,
    pub ticks_per_frame: u32,
}
```

Now the types are `production_line::Station`, `production_line::LineKpis` and so on,
whatever crate or module they live in. That stability is what allowed the client
example of this chapter to compile the server into its own binary as a module without
changing a single type name. Treat these strings like the column names of a database
table that other teams depend on.

One method does not follow the rule. `world.list_components` with an `entity`
parameter reports the names that the ECS stores for each component, which are Rust
type names, not reflection type paths. For the Welding station it returns:

```json
{
  "jsonrpc": "2.0",
  "id": 13,
  "result": [
    "bevy_ecs::name::Name",
    "ch17_remote_server::Counters",
    "ch17_remote_server::Station",
    "ch17_remote_server::StationStatus"
  ]
}
```

Only `production_line::Counters` works in other requests. Without parameters,
`world.list_components` lists the registered type paths, which are the names to use.

## A server: the production line with BRP

The server example, `code/examples/examples/ch17_remote_server.rs`, simulates a line
of three stations, Cutting, Welding and Painting, connected by two conveyors that hold
up to three parts each. Each station needs a fixed number of *ticks* per part (4, 6
and 5). The simulation logic in `tick_line` is ordinary ECS code and not the topic of
this chapter; what matters is how the app is assembled:

```rust
pub fn build_app(options: ServerOptions) -> App {
    let mut app = App::new();
    app.add_plugins(
        // 60 updates per second: BRP requests are answered once per update.
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / 60.0,
        ))),
    )
    .add_plugins(remote_plugin(options.read_only))
    .add_plugins(RemoteHttpPlugin::default().with_port(options.port))
    .init_resource::<LineKpis>()
    .init_resource::<LineLayout>()
    .insert_resource(LineControl {
        running: !options.start_paused,
        ticks_per_frame: 10,
    })
    .add_systems(Startup, spawn_line)
    .add_systems(LineTick, tick_line)
    .add_systems(Update, run_line_in_real_time);

    if options.log_status {
        app.add_systems(
            Update,
            log_status.run_if(on_real_timer(Duration::from_secs(2))),
        );
    }
    if let Some(after) = options.exit_after {
        app.insert_resource(ExitAfter(after))
            .add_systems(Update, exit_after_deadline);
    }
    app
}
```

A few choices deserve a comment:

- `MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(...))` makes the headless app
  update 60 times per second. The default runner of `MinimalPlugins` loops as fast as
  it can, which would burn a core for nothing; and without a loop, BRP requests would
  never be answered.
- The simulation step is a custom schedule, `LineTick`. In real time, the exclusive
  system `run_line_in_real_time` runs it ten times per frame while
  `LineControl::running` is true. The custom method `line.step` runs it on demand.
- `remote_plugin(...)` returns a `RemotePlugin::default()`, which contains all built-in
  methods, extended with the custom methods described later in this chapter.

The `main` function parses a few options, checks that the port is free, and runs the
app. By default it stops after 10 seconds, so that the course tooling can run it
unattended; for experiments, start it with `--exit-after 0`:

```sh
cargo run --example ch17_remote_server -- --exit-after 0 --paused
```

```text
BRP listening on http://127.0.0.1:15702/
(running until stopped)
```

The port check is there for a reason you should know about: `RemoteHttpPlugin` starts
its server in a detached task, and if binding the port fails (because another BRP app
is already running, for example), the error is silently dropped: nothing is logged.
Your app runs, and every request goes to the *other* app. Binding a
`std::net::TcpListener` to the port first, and dropping it, turns that into a clear
error message (this is macOS's wording):

```text
cannot listen on 127.0.0.1:15702: Address already in use (os error 48)
```

Started without arguments, the server runs the line in real time and reports its
progress every two seconds until the ten seconds are over:

```text
BRP listening on http://127.0.0.1:15702/
(stopping after 10 s)
[server] line running: tick 910, 149 parts finished
[server] line running: tick 1810, 299 parts finished
[server] line running: tick 2720, 451 parts finished
[server] line running: tick 3660, 608 parts finished
[server] line running: tick 4570, 759 parts finished
[server] 10 s elapsed, shutting down
```

At ten ticks per frame and 60 frames per second you would expect 1,200 ticks every
two seconds; the run above, on a heavily loaded machine, managed about 900. The
runner's wait only stretches each frame to a minimum duration; it does not guarantee
the frame rate, which is one more reason why `line.step` exists.

## Talking to it with curl

With the server running, any HTTP client can talk to it. `curl` is the quickest way to
explore; `-s` hides the progress bar and `-d` sends a POST body. The responses arrive
on a single line; where they are long, the commands below pipe them through `jq` to
format them:

```sh
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":1,"method":"rpc.discover"}' | jq
```

```text
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "info": {
      "title": "Bevy Remote Protocol",
      "version": "0.20.0"
    },
    "methods": [
      {
        "name": "world.trigger_event",
        "params": []
      },
      ...
      {
        "name": "registry.schema",
        "params": []
      }
    ],
    "openrpc": "1.3.2",
    "servers": [
      {
        "name": "Server",
        "url": "127.0.0.1:15702"
      }
    ]
  }
}
```

`rpc.discover` follows the OpenRPC service-discovery convention and lists every
method the server knows, built-in and custom, 25 in this case, in no particular
order. Now look at the stations. A `world.query` names the components to fetch, and
optionally filters:

```sh
curl -s http://127.0.0.1:15702/ -d '{
  "jsonrpc": "2.0", "id": 2, "method": "world.query",
  "params": {
    "data": { "components": ["production_line::Station", "bevy_ecs::name::Name"] },
    "filter": { "with": ["production_line::Counters"] }
  }
}' | jq
```

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": [
    {
      "components": {
        "bevy_ecs::name::Name": "Cutting",
        "production_line::Station": {
          "cycle_ticks": 4,
          "order": 0
        }
      },
      "entity": 4294967242
    },
    {
      "components": {
        "bevy_ecs::name::Name": "Welding",
        "production_line::Station": {
          "cycle_ticks": 6,
          "order": 1
        }
      },
      "entity": 4294967240
    },
    {
      "components": {
        "bevy_ecs::name::Name": "Painting",
        "production_line::Station": {
          "cycle_ticks": 5,
          "order": 2
        }
      },
      "entity": 4294967238
    }
  ]
}
```

Each row has the `entity` (the `Entity` serialized as an opaque 64-bit number) and a
`components` map from type path to value. Structs become JSON objects with their
field names, the `Name` component is a plain string. The two conveyors are not in the
result: they have a `Name` but no `Station`, and every component listed under `data`
must be present (the `with` filter would exclude them too, since they have no
`Counters`). Entity numbers are only valid within one run of the app: look entities
up by a name or a marker component each time, never hard-code them.

The line was started with `--paused`, so nothing has happened yet. The custom method
`line.step` advances it by an exact number of ticks, and `line.status` summarizes it:

```sh
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":3,"method":"line.step","params":{"ticks":600}}'
```

```json
{"jsonrpc":"2.0","id":3,"result":{"tick":600}}
```

```sh
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":4,"method":"line.status"}' | jq
```

```json
{
  "jsonrpc": "2.0",
  "id": 4,
  "result": {
    "bottleneck": "Welding",
    "finished_parts": 98,
    "parts_per_100_ticks": 16.33,
    "stations": [
      {
        "cycle_ticks": 4,
        "name": "Cutting",
        "parts_done": 103,
        "state": "Working",
        "utilization": 0.69
      },
      {
        "cycle_ticks": 6,
        "name": "Welding",
        "parts_done": 99,
        "state": "Working",
        "utilization": 0.99
      },
      {
        "cycle_ticks": 5,
        "name": "Painting",
        "parts_done": 98,
        "state": "Starved",
        "utilization": 0.82
      }
    ],
    "tick": 600
  }
}
```

Welding, with the longest cycle time, works 99% of the time and sets the pace: one
part every 6 ticks, or 16.7 parts per 100 ticks once the line has filled. Cutting,
which could go faster, spends almost a third of its time blocked because the conveyor
in front of Welding is full, and Painting is starved for parts about a fifth of the
time. Resources work like components, addressed by type path:

```sh
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":5,"method":"world.get_resources",
  "params":{"resource":"production_line::LineKpis"}}'
```

```json
{"jsonrpc":"2.0","id":5,"result":{"value":{"finished_parts":98,"tick":600}}}
```

To change data, `world.mutate_components` and `world.mutate_resources` set a single
field addressed by a *reflection path* (the `GetPath` syntax from Chapter 15: field
names, `.0` for tuple fields, `[3]` for list elements). Starting the line in real
time is one field of `LineControl`:

```sh
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":6,"method":"world.mutate_resources",
  "params":{"resource":"production_line::LineControl","path":"running","value":true}}'
```

```json
{"jsonrpc":"2.0","id":6,"result":null}
```

A `null` result is how BRP says "done" for methods that return nothing; the line is
now running at ten ticks per frame. Errors use the `error` member instead. A typo in
the method name, for example:

```sh
curl -s http://127.0.0.1:15702/ -d '{"jsonrpc":"2.0","id":11,"method":"line.stepp"}'
```

```json
{
  "jsonrpc": "2.0",
  "id": 11,
  "error": {
    "code": -32601,
    "message": "Method `line.stepp` not found"
  }
}
```

## The built-in methods

`RemotePlugin::default()` registers 23 methods. Methods whose name ends in `+watch`
stream results (see the next section).

| Method | What it does |
| --- | --- |
| `world.query` | entities matching a component query, with values |
| `world.get_components` | selected components of one entity |
| `world.list_components` | all registered components, or those on one entity |
| `world.spawn_entity` | spawn an entity from a component map |
| `world.despawn_entity` | despawn an entity |
| `world.insert_components` | insert components into an entity |
| `world.remove_components` | remove components from an entity |
| `world.mutate_components` | set one field of a component by path |
| `world.reparent_entities` | set or clear the parent of entities |
| `world.get_resources` | value of a resource |
| `world.list_resources` | all reflectable resource types |
| `world.insert_resources` | insert or replace a resource |
| `world.remove_resources` | remove a resource |
| `world.mutate_resources` | set one field of a resource by path |
| `world.write_message` | write a message (`#[reflect(Message)]`) |
| `world.trigger_event` | trigger an event (`#[reflect(Event)]`) |
| `world.get_components+watch` | stream changes of components on an entity |
| `world.list_components+watch` | stream components added to / removed from an entity |
| `world.observe+watch` | stream occurrences of an event |
| `registry.schema` | JSON schemas of registered types |
| `schedule.list` | labels of the app's schedules |
| `schedule.graph` | systems, sets and ordering of one schedule |
| `rpc.discover` | OpenRPC description of all methods |

The parameters follow a few consistent conventions. Components, resources, messages
and events are always identified by type path. Entities are the numbers you got from a
previous response. Values are JSON in the shape reflection produces, which is the
shape you see in query results, so the easiest way to learn the format of a type is
to read one first. The crate documentation of `bevy_remote` lists every parameter;
the most useful ones are:

- `world.query`: `data.components` (must be present, values returned), `data.option`
  (returned if present; the string `"all"` returns every reflectable component),
  `data.has` (reported as booleans), `filter.with` and `filter.without`, and `strict`.
- `world.get_components`: `entity`, `components`, `strict`. In the default lenient
  mode the result has a `components` map and an `errors` map, so one bad type name
  does not fail the whole request; with `"strict": true` it does. Asking the
  Welding station for its `StationStatus` and for a `Conveyor` it does not have
  returns:

  ```json
  {
    "jsonrpc": "2.0",
    "id": 12,
    "result": {
      "components": {
        "production_line::StationStatus": {
          "progress": 0,
          "state": "Starved"
        }
      },
      "errors": {
        "production_line::Conveyor": {
          "code": -23403,
          "message": "Component `production_line::Conveyor` not present in Entity 55v0"
        }
      }
    }
  }
  ```

  Note that error messages print entities in their human-readable form (`55v0`:
  index 55, generation 0), while parameters and results use the 64-bit number.
- `world.spawn_entity` and `world.insert_components`: `components`, a map from type
  path to value (plus `entity` for insertion). The values must be complete, since
  they are deserialized into new component instances.
- `world.write_message`: `message` (type path) and `value`. This is how the client
  example stops the server: it writes `bevy_app::app::AppExit` with the value
  `"Success"`.

> [!NOTE]
> **Changed in 0.17:** the built-in methods were renamed from the `bevy/` namespace
> to `world.`, `registry.` and `schedule.` names. Code and tutorials written for Bevy
> 0.15 or 0.16 use `bevy/get`, `bevy/query`, `bevy/insert`, `bevy/spawn` and so on;
> those names no longer exist.

### Errors

Errors carry a numeric `code`, a `message` and sometimes `data`. The codes from
-32700 to -32600 are the standard JSON-RPC ones; Bevy adds its own for ECS-specific
failures (all in `bevy::remote::error_codes`):

| Code | Constant | Meaning |
| --- | --- | --- |
| -32700 | `PARSE_ERROR` | the body is not JSON |
| -32600 | `INVALID_REQUEST` | not a valid JSON-RPC request |
| -32601 | `METHOD_NOT_FOUND` | unknown method name |
| -32602 | `INVALID_PARAMS` | missing or malformed `params` |
| -32603 | `INTERNAL_ERROR` | the handler failed |
| -23401 | `ENTITY_NOT_FOUND` | no such entity |
| -23402 | `COMPONENT_ERROR` | unknown or unreflectable component |
| -23403 | `COMPONENT_NOT_PRESENT` | entity lacks the component |
| -23404 | `SELF_REPARENT` | entity cannot be its own parent |
| -23501 | `RESOURCE_ERROR` | unknown or unreflectable resource |
| -23502 | `RESOURCE_NOT_PRESENT` | resource not in the world |

One behavior surprises everybody once: in non-strict mode, `world.query` with an
*unknown* type path in `data.components` or `filter.with` does not report an error.
It returns an empty list, because no entity can have a component that does not exist.
A typo in a type path therefore looks exactly like "no matching entities":

```sh
curl -s http://127.0.0.1:15702/ -d '{"jsonrpc":"2.0","id":8,"method":"world.query",
  "params":{"data":{"components":["production_line::Statoin"]}}}'
```

```json
{"jsonrpc":"2.0","id":8,"result":[]}
```

While developing a client, add `"strict": true` to the params to turn such mistakes
into errors:

```json
{
  "jsonrpc": "2.0",
  "id": 8,
  "error": {
    "code": -23402,
    "message": "Component `production_line::Statoin` isn't registered or used in the world"
  }
}
```

## Watching: streaming changes

Polling a dashboard every second is fine for KPIs, but sometimes you want to be told
when something changes. Methods whose name contains `+watch` do that. The server
keeps a watching request alive and re-runs its handler every frame; whenever the
handler finds something new (using the same change ticks as `Changed<T>`, Chapter 5),
it sends a result. Over HTTP the response becomes a stream of **server-sent events**:
the content type is `text/event-stream`, and each result arrives as one line starting
with `data: `, followed by a blank line.

With the line now running in real time, `curl -N` (no output buffering) shows the
stream. Watching the `Counters` of the Welding station (entity 4294967240 in the query
above) prints one event per frame, because a working station's counters change every
tick. Press Ctrl+C to stop:

```sh
curl -s -N http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":7,"method":"world.get_components+watch",
  "params":{"entity":4294967240,"components":["production_line::Counters"]}}'
```

```text
data: {"jsonrpc":"2.0","id":7,"result":{"components":{"production_line::Counters":{"blocked_ticks":0,"parts_done":100,"starved_ticks":5,"working_ticks":605}},"errors":{},"removed":[]}}

data: {"jsonrpc":"2.0","id":7,"result":{"components":{"production_line::Counters":{"blocked_ticks":0,"parts_done":102,"starved_ticks":5,"working_ticks":615}},"errors":{},"removed":[]}}

data: {"jsonrpc":"2.0","id":7,"result":{"components":{"production_line::Counters":{"blocked_ticks":0,"parts_done":104,"starved_ticks":5,"working_ticks":625}},"errors":{},"removed":[]}}
...
```

Each event is a complete JSON-RPC response with the id of the watching request. The
`working_ticks` grow by 10 per event: ten simulation ticks per frame, one event per
frame.

The stream ends when the client closes the connection: the server notices that the
reply channel is closed and drops the watch. Three built-in methods watch:
`world.get_components+watch` (changed and removed components of one entity),
`world.list_components+watch` (components added to or removed from an entity) and
`world.observe+watch`, which registers an observer for a reflected event type and
streams each occurrence, optionally limited to one entity. Watching requests cannot
be part of a batch.

## Custom methods

The built-in methods give clients raw access to components. That is ideal for
inspectors and debugging, and often the wrong level for an integration. A dashboard
should not need to know that utilization is `working_ticks / tick`, and a test should
not have to toggle a resource, sleep, and hope the right number of ticks happened.
Custom methods let the application offer a domain-level API next to the raw one.

A method handler is a system that takes `In<Option<Value>>` (the request's `params`,
if any, as `serde_json::Value`) and returns a `BrpResult`, which is
`Result<Value, BrpError>`. Because it is a system, it can use any system parameters,
and it is registered with `RemotePlugin::with_method_main(name, handler)`:

```rust
/// `line.status`: a domain-level view that no single component provides.
/// Handlers are systems: besides the `In` parameters they can use any system
/// parameter, and they always run with exclusive access to the world.
fn line_status(
    In(_params): In<Option<Value>>,
    stations: Query<(&Name, &Station, &StationStatus, &Counters)>,
    kpis: Res<LineKpis>,
) -> BrpResult {
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(_, station, _, _)| station.order);
    let ticks = kpis.tick.max(1) as f64;
    // In a serial line the busiest station limits the throughput.
    let bottleneck = rows
        .iter()
        .max_by_key(|(_, _, _, counters)| counters.working_ticks)
        .map(|(name, ..)| name.as_str().to_owned());
    let stations: Vec<Value> = rows
        .iter()
        .map(|(name, station, status, counters)| {
            json!({
                "name": name.as_str(),
                "cycle_ticks": station.cycle_ticks,
                "state": format!("{:?}", status.state),
                "utilization": round2(counters.working_ticks as f64 / ticks),
                "parts_done": counters.parts_done,
            })
        })
        .collect();
    Ok(json!({
        "tick": kpis.tick,
        "finished_parts": kpis.finished_parts,
        "parts_per_100_ticks": round2(kpis.finished_parts as f64 * 100.0 / ticks),
        "bottleneck": bottleneck,
        "stations": stations,
    }))
}

#[derive(Deserialize)]
struct StepParams {
    ticks: u32,
}

/// `line.step`: advance the simulation by an exact number of ticks, no matter
/// whether the line is running. Ideal for deterministic tests and automation.
fn line_step(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // `parse_some` turns missing or malformed params into a JSON-RPC error.
    let StepParams { ticks } = parse_some(params)?;
    if ticks > 1_000_000 {
        return Err(BrpError {
            code: error_codes::INVALID_PARAMS,
            message: format!("ticks must be at most 1000000, got {ticks}"),
            data: None,
        });
    }
    for _ in 0..ticks {
        world.run_schedule(LineTick);
    }
    Ok(json!({ "tick": world.resource::<LineKpis>().tick }))
}
```

`line.status` uses an ordinary `Query` and `Res`, sorts the stations, computes derived
values and returns a JSON object built with `serde_json::json!`. Nothing about it is
specific to BRP except its signature. `line.step` takes `&mut World` because it runs
another schedule. It parses its parameters into a typed struct with
`bevy::remote::builtin_methods::parse_some`, which returns an `INVALID_PARAMS` error
if the params are missing or do not match, and it validates the tick count itself.
Since a handler runs between frames with exclusive access, `line.step` with 600 ticks
is atomic: no system and no other request sees the line after 300 of them.

That atomic, exact stepping is what makes BRP useful for automation. A test harness
can start the app paused, apply a scenario, step exactly 10,000 ticks, and compare
the KPIs with expected values, with no sleeping and no timing dependence at all.

> [!NOTE]
> **Changed in 0.19:** `RemotePlugin::with_method` became
> `with_method_main` (methods on the main world) and `with_method_render` (methods on
> the render world, served on the render port). Likewise `with_watching_method` became
> `with_watching_method_main` and `with_watching_method_render`.

A method registered with the same name as a built-in one replaces it, because the
plugin inserts its methods into the `RemoteMethods` map in order. The server example
uses that to offer a read-only mode (the `--read-only` flag), which is shown in the
security section below.

Two more ways to extend BRP are worth knowing:

- **Custom watching methods** are registered with `with_watching_method_main`. Their
  handler returns `BrpResult<Option<Value>>`: `Ok(None)` means "nothing new this frame",
  `Ok(Some(value))` sends an event. The HTTP transport decides whether to stream by
  looking for `+watch` in the method name, so the name of a watching method must
  contain it, for example `line.alarms+watch`.
- **Methods added at runtime** go directly into the `RemoteMethods` resource:
  register the handler with `world.register_system(handler)` and insert the
  resulting `SystemId` with `RemoteMethods::insert(name,
  RemoteMethodSystemId::Instant(id))`.

## A Rust client: `ch17_remote_client`

A client needs nothing from Bevy. The example in
`code/examples/examples/ch17_remote_client.rs` uses `ureq` (a small blocking HTTP
client) and `serde_json`. Its core is short:

```rust
/// A minimal JSON-RPC 2.0 client for BRP: one HTTP POST per request.
struct BrpClient {
    url: String,
    agent: ureq::Agent,
}

impl BrpClient {
    fn new(url: String) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .build();
        BrpClient {
            url,
            agent: config.into(),
        }
    }

    fn request(method: &str, params: Value) -> Value {
        let mut request = json!({ "jsonrpc": "2.0", "id": 1, "method": method });
        if !params.is_null() {
            request["params"] = params;
        }
        request
    }

    /// Sends a request and returns its `result`, or turns its `error` into an Err.
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let response: Value = self
            .agent
            .post(&self.url)
            .send_json(Self::request(method, params))?
            .body_mut()
            .read_json()?;
        if let Some(error) = response.get("error") {
            bail!("{method} failed: {error}");
        }
        Ok(response["result"].clone())
    }
}
```

Every call builds a JSON-RPC request, posts it, and turns an `error` member into an
`anyhow` error. The agent has a global timeout, so a hung server cannot hang the
client forever. If your client is itself a Rust program that links Bevy, you can use
the typed request structures in `bevy::remote` (`BrpRequest`, and
`builtin_methods::BrpQueryParams` and friends), as Bevy's own `client` example does.
Plain JSON keeps the example close to what a client in Python, JavaScript or C# would
send.

To be runnable unattended, the client starts the server itself. It includes the
server's source file as a module with `#[path = "ch17_remote_server.rs"] mod server;`,
picks a free port by binding to port 0, and runs the server app on a background
thread with the line paused:

```rust
// Ask the OS for a free port so we never collide with another BRP app.
let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
let server_thread = thread::spawn(move || {
    server::build_app(server::ServerOptions {
        port,
        // A safety net: the server stops by itself if we never tell it to.
        exit_after: Some(Duration::from_secs(30)),
        start_paused: true,
        read_only: false,
        log_status: false,
    })
    .run()
});
let brp = BrpClient::new(format!("http://127.0.0.1:{port}/"));
brp.wait_until_ready()?;
println!("server is up on a free local port\n");
```

A Bevy app can run on any thread as long as it does not need a window: with
`MinimalPlugins` there is no event loop that insists on the main thread. The client
then polls `rpc.discover` until the HTTP server answers, and from there on it is an
ordinary remote client. It finds the stations with a query and remembers the entity
of the Welding station:

```rust
let params = json!({
    "data": {
        "components": ["production_line::Station", "bevy_ecs::name::Name"]
    },
    "filter": { "with": ["production_line::Counters"] }
});
let stations = brp.call("world.query", params)?;
println!("\n== world.query: stations");
let mut welding = None;
for row in stations.as_array().context("query rows")? {
    let name = row["components"]["bevy_ecs::name::Name"]
        .as_str()
        .unwrap_or("?");
    let station = &row["components"]["production_line::Station"];
    println!("   entity {:<12} {name:<9} {station}", row["entity"]);
    if name == "Welding" {
        welding = Some(row["entity"].clone());
    }
}
let welding = welding.context("no Welding station")?;
```

It steps the line, changes the cycle time of the bottleneck with
`world.mutate_components`, and then watches the counters of the Welding station
while stepping again. Reading the stream needs only a line reader on the response
body:

```rust
println!("\n== world.get_components+watch on Welding's Counters");
let mut stream = brp.watch(
    "world.get_components+watch",
    json!({ "entity": welding, "components": ["production_line::Counters"] }),
)?;
for _ in 0..3 {
    brp.call("line.step", json!({ "ticks": 400 }))?;
    let update = stream.next_event()?;
    println!(
        "   update: {}",
        update["components"]["production_line::Counters"]
    );
}
drop(stream); // Closing the connection ends the watch on the server.
```

```rust
impl BrpClient {
    /// Starts a watching request. The HTTP response stays open and delivers
    /// server-sent events: one `data: {...}` line per update.
    fn watch(&self, method: &str, params: Value) -> Result<EventStream> {
        let response = self
            .agent
            .post(&self.url)
            .send_json(Self::request(method, params))?;
        let reader = BufReader::new(response.into_body().into_reader());
        Ok(EventStream {
            lines: Box::new(reader.lines()),
        })
    }
}

struct EventStream {
    lines: Box<dyn Iterator<Item = std::io::Result<String>>>,
}

impl EventStream {
    fn next_event(&mut self) -> Result<Value> {
        for line in self.lines.by_ref() {
            if let Some(data) = line?.strip_prefix("data: ") {
                let response: Value = serde_json::from_str(data)?;
                return Ok(response["result"].clone());
            }
        }
        bail!("event stream closed")
    }
}
```

Because the line is paused, nothing changes between the steps, and each `line.step`
produces exactly one event: the step runs in the `RemoteLast` schedule of some frame,
and the watch handler, which runs right after the requests in the same schedule, sees
the changed counters. Finally the client stops the server by writing an `AppExit`
message and joins its thread. The complete output:

```text
server is up on a free local port

== rpc.discover: 25 methods
   line.status, line.step, registry.schema
   rpc.discover, schedule.graph, schedule.list
   world.despawn_entity, world.get_components, world.get_components+watch
   world.get_resources, world.insert_components, world.insert_resources
   world.list_components, world.list_components+watch, world.list_resources
   world.mutate_components, world.mutate_resources, world.observe+watch
   world.query, world.remove_components, world.remove_resources
   world.reparent_entities, world.spawn_entity, world.trigger_event
   world.write_message

== world.query: stations
   entity 4294967242 Cutting   {"cycle_ticks":4,"order":0}
   entity 4294967240 Welding   {"cycle_ticks":6,"order":1}
   entity 4294967238 Painting  {"cycle_ticks":5,"order":2}

== line.step {"ticks": 600}
   {"tick":600}

== line.status
   tick 600, 98 parts finished, 16.33 parts/100 ticks, bottleneck: Welding
   Cutting   cycle 4 ticks  utilization 0.69   103 parts  Working
   Welding   cycle 6 ticks  utilization 0.99    99 parts  Working
   Painting  cycle 5 ticks  utilization 0.82    98 parts  Starved

== world.mutate_components: Welding cycle_ticks 6 -> 4

== world.get_components+watch on Welding's Counters
   update: {"blocked_ticks":69,"parts_done":181,"starved_ticks":5,"working_ticks":926}
   update: {"blocked_ticks":149,"parts_done":261,"starved_ticks":5,"working_ticks":1246}
   update: {"blocked_ticks":229,"parts_done":341,"starved_ticks":5,"working_ticks":1566}

== line.status
   tick 1800, 337 parts finished, 18.72 parts/100 ticks, bottleneck: Painting
   Cutting   cycle 4 ticks  utilization 0.77   345 parts  Blocked
   Welding   cycle 4 ticks  utilization 0.87   341 parts  Blocked
   Painting  cycle 5 ticks  utilization 0.94   337 parts  Working

== world.get_resources production_line::LineKpis
   {"value":{"finished_parts":337,"tick":1800}}

== an invalid request: line.step without params
   line.step failed: {"code":-32602,"message":"Params not provided"}

== world.write_message bevy_app::app::AppExit
   server app returned Success
```

The output is identical on every run, entity numbers included, which is the point of
driving the simulation with `line.step` instead of letting it run in real time. The
"what-if" is easy to read: speeding up Welding from 6 to 4 ticks per part moved the
bottleneck to Painting (5 ticks per part). In the 1,200 ticks after the change the
line finished 239 parts, almost exactly one every 5 ticks, against one every 6 before
(the cumulative figure of 18.72 per 100 ticks still includes the slower first 600
ticks). The watch events tell the same story from Welding's point of view: per 400
ticks it finishes 80 parts and is blocked for 80 ticks, one tick per part, waiting for
Painting. The error case at the end shows what `parse_some` reports when the params
are missing.

## Security

BRP has no authentication, no authorization, and no encryption. Whoever can open a
TCP connection to the port can read every reflected component, change any field,
despawn entities, and stop the app. That is reasonable for a development tool and
for a process that is only reachable from inside a trusted machine, and it is the
reason for the defaults:

- **The server binds to `127.0.0.1`.** Only processes on the same machine can connect.
  `with_address` can bind to another interface, for example `0.0.0.0` for all of
  them. Do not do that on a network you do not control. If you need remote access,
  keep BRP on localhost and put something that authenticates in front of it: an SSH
  tunnel (`ssh -L 15702:127.0.0.1:15702 host`), or a reverse proxy with TLS and
  credentials.
- **"Localhost" is still a crowd.** Every user and every process on the machine can
  connect. The server does not check the `Origin` or `Host` headers either, so a web
  page in a local browser can, in principle, send requests to it; it just cannot read
  the responses unless you added CORS headers. Modern browsers increasingly restrict
  such requests from public sites to local addresses, but do not rely on that.
- **Enable it deliberately.** Make BRP a cargo feature or a command-line option of
  your application rather than always on, and leave it off in builds you hand to
  customers unless the remote API is part of the product.
- **Expose less.** Reflect only what clients need, and disable what they must not do.

The last point is easy to implement with the replacement rule from the previous
section. With `--read-only`, the server example replaces every built-in method that
changes the world with a handler that refuses, and does not register `line.step`:

```rust
fn remote_plugin(read_only: bool) -> RemotePlugin {
    // `default()` registers all built-in methods; we add our own on top.
    let plugin = RemotePlugin::default().with_method_main("line.status", line_status);
    if !read_only {
        return plugin.with_method_main("line.step", line_step);
    }
    // A method registered later replaces a built-in one with the same name.
    MUTATING_METHODS.into_iter().fold(plugin, |plugin, name| {
        plugin.with_method_main(name, refuse_write)
    })
}

/// The built-in methods that change the world.
const MUTATING_METHODS: [&str; 11] = [
    "world.spawn_entity",
    "world.despawn_entity",
    "world.insert_components",
    "world.remove_components",
    "world.mutate_components",
    "world.reparent_entities",
    "world.insert_resources",
    "world.remove_resources",
    "world.mutate_resources",
    "world.trigger_event",
    "world.write_message",
];

fn refuse_write(In(_params): In<Option<Value>>) -> BrpResult {
    Err(BrpError {
        code: error_codes::INVALID_REQUEST,
        message: "this server is read-only".into(),
        data: None,
    })
}
```

```sh
cargo run --example ch17_remote_server -- --exit-after 0 --read-only
curl -s http://127.0.0.1:15702/ \
  -d '{"jsonrpc":"2.0","id":8,"method":"world.despawn_entity",
  "params":{"entity":4294967240}}'
```

```json
{
  "jsonrpc": "2.0",
  "id": 8,
  "error": {
    "code": -32600,
    "message": "this server is read-only"
  }
}
```

Calling `line.step` on the read-only server gives `-32601`, "Method `line.step` not
found", because it was never registered.

Queries, `line.status` and the watching methods keep working, so the server can feed
a dashboard while no client can change the simulation.

## Use cases beyond games

- **SCADA-style monitoring.** A production twin exposes its stations, alarms and KPIs;
  an HMI or a historian polls `line.status` (or a watching method) and displays or
  stores the values. A custom method is the right level here, because it gives the
  monitoring side a stable contract that survives refactorings of your components.
  Real plant equipment speaks industrial protocols instead, such as OPC UA, Modbus
  and MQTT; Volume 2, Chapter 13 makes the twin a client and a server of those.
- **External dashboards.** A Grafana data source plugin that can POST JSON, a small
  web page served by your own proxy, a notebook that plots KPIs while a long
  simulation runs: anything that can POST JSON can read the world.
- **Automation and integration tests.** Start the application under test, drive it
  through BRP and assert on its state. Bevy's own `app_under_test` and
  `integration_test` examples go as far as finding a button with `world.query` and
  clicking it by writing `WindowEvent` messages with `world.write_message`. For
  simulations, exact stepping with a custom method makes such tests deterministic.
- **Editors and inspectors.** `registry.schema` describes every registered type as a
  JSON schema, enough to generate forms for editing components. `world.query` with
  `"option": "all"` lists everything on every entity, and `schedule.list` and
  `schedule.graph` describe the systems and their ordering. In 0.20, `schedule.graph`
  also reports which components and resources each system reads and writes, so an
  external tool can draw a data-flow view of your app. Volume 3's developer tooling
  builds on these methods.
- **Parameter changes during long runs.** Adjust a setpoint, a feed rate or a
  tolerance with `world.mutate_resources` without restarting a run that has been going
  for hours.

## Common pitfalls

- **Missing `#[reflect(Component)]` or `#[reflect(Resource)]`.** Deriving `Reflect`
  alone is not enough; BRP reports the type as not reflectable, or simply does not
  find it.
- **Wrong type paths.** Paths include the crate (and module) name. Use `#[type_path]`
  for anything a client depends on, and `"strict": true` while developing, so that
  typos are errors rather than empty results. Do not copy names from
  `world.list_components` with an entity: those are Rust type names.
- **The port is taken.** The HTTP server fails silently; check the port yourself, or
  choose a free one, as the client example does. A windowed app also binds the render
  world's port, 15703, which you cannot change: a second windowed BRP app on the same
  machine loses it, again without an error.
- **A batch as a transaction.** A batch's requests run in turn, normally one per frame,
  with the app's systems in between. For several changes at once, write a custom
  method.
- **The app is not updating.** Requests are processed once per update. A headless app
  needs a looping runner; an app in a low-power mode answers only when it wakes up.
- **Hard-coded entity ids.** They change between runs. Look entities up by `Name` or by
  a marker component.
- **Old method names.** `bevy/get` and friends are gone since 0.17, and
  `RemotePlugin::with_method` since 0.19.
- **A custom watching method without `+watch` in its name.** It is answered once
  instead of streaming.
- **Heavy handlers.** A handler runs inside the frame with exclusive world access.
  Paginate large queries, or prepare expensive answers in a background task
  (Chapter 13) and let the handler return the latest cached result.

## Summary

- BRP exposes the ECS of a running app over JSON-RPC 2.0. `RemotePlugin` provides the
  protocol and methods; `RemoteHttpPlugin` serves it over HTTP on `127.0.0.1:15702` by
  default.
- Requests are processed once per frame in the `RemoteLast` schedule, after `Last`,
  by handler systems with exclusive world access: consistent, atomic, and part of the
  frame time.
- BRP sees only reflected types, addressed by full type path. Use
  `#[reflect(Component)]`, `#[reflect(Resource)]`, `#[reflect(Message)]` or
  `#[reflect(Event)]`, and `#[type_path = "..."]` for stable names.
- There are 23 built-in methods for querying, reading and writing components and
  resources, writing messages, triggering events, introspecting types and schedules,
  and discovery (`rpc.discover`).
- `+watch` methods stream results as server-sent events while the connection stays
  open.
- Custom methods are systems with `In<Option<Value>>` input and a `BrpResult` output,
  registered with `with_method_main`. Use them for domain-level APIs and deterministic
  stepping; a method with a built-in name replaces the built-in.
- There is no authentication. Keep BRP on localhost, enable it deliberately, reflect
  only what clients need, and disable mutating methods when clients should only read.

## Exercises

1. **A KPI history.** Add a custom method `line.history` that returns the number of
   finished parts at the end of each of the last 20 steps of 100 ticks.
   *Hint:* store a ring buffer in a resource that a system in `LineTick` updates, and
   read it in the handler.
2. **Alarms over BRP.** Add an `#[derive(Event, Reflect)] #[reflect(Event)]` event
   `StationBlocked { station: Entity }` triggered when a station becomes blocked, and
   stream it to a client with `world.observe+watch`.
   *Hint:* trigger it in `tick_line` through `Commands`; the params of
   `world.observe+watch` are `event` and an optional `entity`.
3. **Spawn a station remotely.** Use `world.spawn_entity` from `curl` to add an
   inspection station. Why does the simulation ignore it, and what would you change so
   that it takes part in the line?
   *Hint:* look at how `tick_line` finds its stations (`LineLayout`).
4. **A custom watching method.** Implement `line.status+watch`, which sends the
   status only when `LineKpis` changed since the previous frame.
   *Hint:* use `with_watching_method_main` and return `Ok(None)` when nothing changed.
   One handler system serves all watchers, so do not rely on its own change ticks
   (`Res::is_changed`); take `world: &World` and check
   `world.resource_ref::<LineKpis>().is_changed()`, which compares against the world's
   ticks, as the built-in watching methods do.
5. **A regression test.** Turn the client into a test: start the server paused, step
   10,000 ticks, and assert that the throughput is within 1% of the value implied by
   the bottleneck's cycle time.
   *Hint:* with a bottleneck of 6 ticks per part, the line cannot finish more than
   one part every 6 ticks.
