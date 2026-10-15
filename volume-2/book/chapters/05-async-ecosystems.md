# Chapter 5 · Async Ecosystems

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, fifth chapter. Builds on Volume 1, Chapters
> 13 (task pools, threads and channels, and the "Where tokio fits" sketch) and 17 (the
> `ureq` client), and is the foundation of Chapter 6 and of Parts III and IV. Crates:
> `bevy_tokio_tasks` 0.20, `bevy_defer` 0.19, `bevy_http_client` 0.12. Bevy 0.20
> status: all three released for 0.20 (9 October); can be written now. Plan: Sections
> 5.1, 6.1, 8.3 and 8.9.

Volume 1, Chapter 13 ended with a sketch. Many networking libraries in Rust are
written for tokio, and their futures fail when they run on Bevy's task pools, which
are not a tokio runtime. The answer was the architecture you had just built: a tokio
runtime on a thread of its own, connected to the ECS by channels. "You do not need
any special integration crate," the chapter said, and that is still true. This
chapter looks at what the crates add, and what they cost, before Part III builds its
device drivers on top of one of them.

The question behind all three crates is the same: where does asynchronous code run,
and how does it reach the world? `bevy_tokio_tasks` runs a tokio runtime that the app
manages, and lets a task send a closure to the main thread, where the closure gets the
whole `World`. `bevy_defer` runs futures on the main thread, inside the schedule, and
lets them read and write the world in short steps: async code as a way of writing a
procedure that spans many frames, not as a way of waiting for the network.
`bevy_http_client` hides the asynchrony altogether: a request is a message, and so is
its response.

These are three different tools, not three versions of one. By the end of the
chapter you will know which job each one fits, and you will have the shape that every
driver in Part III takes: a task that owns a connection, two bounded channels, and a
link state.

**In this chapter you will learn:**
- the three places async code can run in a Bevy application, and what each costs
- how `bevy_tokio_tasks` runs tokio next to the app and lets tasks reach the world
- when a channel is still better than a callback into the world
- how to stop tokio tasks cleanly when the app exits
- how `bevy_defer` turns a procedure that spans frames into one async function
- how `bevy_http_client` turns HTTP requests and responses into messages
- the driver shape that Part III reuses for MQTT, OPC UA, Modbus and serial devices

## Three places for async code

| Where | Runs on | Reaches the world through | Good for |
|---|---|---|---|
| Bevy's task pools (Volume 1) | `async-executor` threads | a polled `Task`, or a returned `CommandQueue` | CPU jobs, files, `smol`-family I/O |
| A tokio runtime | tokio's worker threads | channels, or closures run on the main thread | tokio-based clients and servers |
| An executor in the schedule | the main thread, between systems | short closures with world access | procedures that span frames |

The first row is Volume 1's. The second exists because of the tokio ecosystem: the
MQTT, OPC UA, Modbus and serial crates of Part III (`rumqttc`, `async-opcua`,
`tokio-modbus`, `tokio-serial`) all need tokio's reactor. The third is different in
kind. Nothing in it runs in parallel; a future suspends and resumes between systems,
and the async syntax is simply a convenient way to write a state machine.

## A tokio runtime as a resource

Plan:
- `TokioTasksPlugin` builds the runtime when it is added (its `make_runtime` field;
  by default a multi-threaded runtime with I/O and timers, and a current-thread
  runtime on wasm) and stores it in the `TokioTasksRuntime` resource.
- `spawn_background_task(|ctx| async move { ... })` spawns on tokio and returns
  tokio's `JoinHandle`.
- The task's `TaskContext` offers `run_on_main_thread`, which sends a closure that
  gets the world (through a `MainThreadContext`) and returns a value to the task;
  `sleep_updates` waits for a number of app updates; `current_tick` counts them.
- Under the hood: an exclusive system, `tick_runtime_update`, runs the queued closures
  once per update, in the schedule named by `schedule_label` (`Update` by default).
- Compared with Volume 1's bridge: the crate owns the runtime, its threads and its
  lifetime; your code shrinks to the tasks.

## Callbacks or channels

`run_on_main_thread` is the convenient part, and it is tempting to use it for
everything: a reading arrives, and the task sends a closure that writes it into a
component. For a handful of events, that is fine. For a stream of readings, it moves
three decisions to places where you cannot see them. Every closure is an exclusive
access to the world at one point in the schedule, `Update` unless you change it, and
not in the set before the simulation tick where Chapter 6 wants readings to enter.
Each call makes the task wait for the next update, so a fast device is throttled by
the frame rate in a way nobody chose. And how many closures may queue up while the app
is slow is not your decision either.

Volume 1's bounded channel makes all three explicit: a drain system in a named set, a
capacity, and a policy for a full channel (wait, drop the newest, or wait with a
deadline, as in Volume 1, Chapter 13). The rule this book follows: use the crate for
the runtime and for rare events, such as a connection coming up or a one-off query
finishing; use channels for data.

## Stopping cleanly

Plan:
- Volume 1, Chapter 13 shut its threads down in `Last`, on `AppExit`. With tokio: a
  cancellation signal per driver (a `tokio::sync::watch` channel or a cancellation
  token, to choose), awaited in each task's `select!`, then the join handles.
- Check what `TokioTasksPlugin` does with running tasks when the app exits, and
  whether the runtime is shut down with a timeout.
- Headless runs that stop after a fixed number of steps (Volume 1, Chapter 11) must
  not hang on a task waiting for a socket.

## Procedures that span frames

Some logic is naturally a sequence. Home a linear axis: drive it toward its end
switch; wait until the switch reports, or ten seconds pass; zero the encoder; report
the result. Written as systems, this becomes a state machine: a component that holds
the current step, a `match` over it, a timer, and transitions spread through the
code. Written with `bevy_defer`, it is one async function that reads from top to
bottom, with an `await` wherever the procedure waits for the world.

Plan:
- `AsyncPlugin::default_settings()`; `spawn_task` from `Commands`, `World` or `App`.
- World access through `AsyncWorld`: `AsyncWorld.entity(e).component::<T>()` with
  `get` and `get_mut`, the `fetch!` macro, `write_message`, `set_state`,
  `run_cached_system`.
- Waiting: `sleep` (seconds), `sleep_frames`, `yield_now`; timeouts by racing two
  futures (`futures::select!` or `futures_lite::or`).
- Under the hood: a single-threaded executor on the main thread, inside the main
  schedule (check where exactly, and whether it can follow the fixed timestep);
  blocking it blocks the frame; `AsyncWorld::unblock` moves CPU work to a pool.
- Whether its futures can await tokio-based I/O (check; otherwise through a channel
  fed by a tokio task).

## HTTP as messages

Plan:
- `HttpClientPlugin`; a request built with `HttpClient::new().get(url)`; typed
  requests with `try_with_type::<T>()` and `register_request_type::<T>()`; responses
  arrive as `TypedResponse<T>` messages and failures as `TypedResponseError<T>`;
  `HttpClientSetting` limits concurrent requests.
- Underneath: `ehttp`, so the same code runs natively and on the web, without tokio.
- Compared with Volume 1, Chapter 17's blocking `ureq` client on a thread (natively,
  `ehttp` itself runs `ureq` on a thread; check).
- The theme: a manufacturing execution system (MES) publishes the shift's orders over
  REST; the application polls it and shows the order list.
- Beyond its scope (streaming, websockets, elaborate authentication): `reqwest` on the
  tokio runtime.

## The shape of a driver

Part III connects the application to brokers, PLCs, ESP32 nodes and serial ports.
Every one of those connections will look the same, and this is the place to fix the
shape:

- a **driver task** on the tokio runtime owns the connection and nothing else, and
  reconnects with a backoff when the link drops;
- an **inbound channel**, bounded, carries readings with the device's timestamp
  (Chapter 6), drained by one system in the set before the simulation tick;
- an **outbound channel**, bounded, carries commands, sent by one system after the
  tick;
- a **link state** (connected, reconnecting, lost) reaches the world as a rare event,
  so that a lost link can mark its readings bad.

Plan:
- A diagram: driver task, channels, inbound and outbound systems, the tick.
- How much of the shape becomes a reusable plugin, decided together with Chapter 6's
  source API.
- Chapter 13 puts the MQTT, OPC UA and Modbus clients into this shape; Chapter 14
  shows Embassy's tasks and channels doing the same on the ESP32.

## The example

Plan:
- `ch05_tokio_bridge` (headless): a simulated device in the same process (a tokio TCP
  server that streams timestamped readings) and a driver task with reconnects.
  Readings enter through a bounded channel, the link state through
  `run_on_main_thread`. The device stops and restarts halfway: the output shows the
  link lost, the readings going stale, and the reconnect.
- `ch05_homing_sequence` (headless): homing a simulated linear axis with
  `bevy_defer`, once successfully and once with a timeout; next to it, the same
  procedure as a state-machine system, for comparison.
- `ch05_order_feed` (headless): `bevy_http_client` polls a small HTTP server that the
  example starts on localhost, so no network access is needed, and prints the orders.

## The twin, version 2

Plan:
- `twin2-io` starts here: the tokio runtime, the driver shape and the link state. The
  protocols arrive in Chapter 13, the devices in Chapters 14 and 16.
- To decide: an order feed that sets the release sequence of the first station, if it
  earns a place in the capstone.

## When not to use the crates

Plan:
- No tokio dependency: Bevy's `IoTaskPool` and `smol`-family libraries (Volume 1,
  Chapter 13).
- One blocking device or SDK: a thread and a channel (Volume 1, Chapter 13).
- One or two tokio tasks in a small tool: Volume 1's bridge is short, readable and
  needs no extra crate.
- A procedure whose progress must be saved (Chapter 3), inspected or replicated: a
  suspended future cannot be serialized, so keep that state in components.

> [!IMPORTANT]
> **Open questions.** Check whether the queue behind `run_on_main_thread` is bounded,
> and what `TokioTasksPlugin` does with running tasks at `AppExit`. Check where
> `bevy_defer`'s executor runs in the schedule, and whether its futures can await
> tokio-based I/O. Check `bevy_http_client` for request bodies and headers. Decide how
> generic the driver shape is, with Chapter 6. MQTT now belongs to Chapter 13; this
> chapter only points there. Risk: three small crates; compare their maintainers and
> download counts before committing to `bevy_defer` and `bevy_http_client`. Fallback:
> none needed (all three are released); Volume 1's thread-and-channel bridge needs no
> crate and stays the baseline.
