# Chapter 13 · Async Tasks and the Outside World

A simulation that only talks to itself is rare outside a textbook. A production-line
twin reads machine states from a PLC gateway, receives sensor telemetry over the
network, calls a vendor SDK for a barcode scanner, queries a database for the order
book, and writes reports to disk. It also does expensive computations that have
nothing to do with the next frame: statistics over a week of cycle times, an
optimization run, an export of a million rows.

Bevy's main loop is a frame loop. Each call to `app.update()` runs the schedules, and
the frame is over only when every system has returned. That design is what makes
Bevy fast and predictable, but it has a direct consequence: *anything that takes
longer than a frame must not run inside a system*, and anything that arrives on its
own schedule (a network packet, a serial-port byte, an SDK callback) must be handed
to the ECS in a way that fits the frame loop. This chapter shows the two tools Bevy
gives you for that: **task pools**, which run work in the background while the
world keeps ticking, and **channels**, which connect ordinary threads to systems.

**In this chapter you will learn:**
- why long work must leave the frame, and what Bevy's three task pools are for
- how to spawn a task, keep its `Task<T>` handle in a component and poll it each frame
- how a task can return a `CommandQueue` of world changes instead of plain data
- how cancellation by dropping a `Task` works, why it is cooperative, and when to
  `detach`
- how to bridge blocking threads (sockets, serial ports, SDKs) into the ECS with
  channels and messages
- how bounded channels create backpressure, and how to shut network threads down
  cleanly
- where async runtimes such as tokio fit into a Bevy application

## The frame budget

Picture a headless line simulation running at 100 updates per second. Every update
has a budget of 10 ms. Now a system computes the 99th percentile of eight million
cycle times, which means sorting them. With the course's development profile that
takes most of a second. During that time nothing else happens: no simulation step,
no network message is processed, no Bevy Remote Protocol request (Chapter 17) is
answered, and, in a windowed tool, the window stops repainting and the operating
system eventually marks it as "not responding".

Making the system parallel does not help. Chapter 12 showed
`ComputeTaskPool::get().scope(...)` and `par_iter`, which split work across cores.
Those are *fork-join* tools: the system that forks waits for all the pieces to join
before it returns. They make a frame shorter, but the result is still needed within
the frame. What you want here is different: start the work now, keep running frames,
and pick up the result whenever it is ready, possibly many frames later.

Slow work comes in two shapes, and they need different tools:

- **CPU-bound work** keeps a core busy until it is done: statistics, optimization,
  mesh generation, parsing a large file. It belongs on a pool of worker threads.
- **Wait-bound work** spends most of its time waiting for something outside the
  process: a socket, a disk, a serial port, a device driver. It needs a thread (or an
  async reactor) that can wait without blocking anybody else, and a way to deliver
  what arrives.

The first half of this chapter deals with CPU-bound work using Bevy's task pools.
The second half deals with wait-bound input using threads and channels.

## Bevy's three task pools

`TaskPoolPlugin`, which is part of both `MinimalPlugins` and `DefaultPlugins`, creates
three global thread pools when the app is built. They are process-wide statics: you
reach them from anywhere with `ComputeTaskPool::get()`, `AsyncComputeTaskPool::get()`
and `IoTaskPool::get()` (all in `bevy::tasks`, which is *not* part of
`bevy::prelude`).

| Pool | Default threads | Intended for |
| --- | --- | --- |
| `ComputeTaskPool` | all remaining cores | systems, `par_iter`, `scope` within a frame |
| `AsyncComputeTaskPool` | 25% of cores, 1 to 4 | CPU work that may span frames |
| `IoTaskPool` | 25% of cores, 1 to 4 | tasks that mostly wait on I/O |

The thread counts come from `TaskPoolOptions::default()`: the I/O pool gets a quarter
of the logical cores (at least one, at most four), the async compute pool gets the
same, and the compute pool gets whatever is left. On an eight-core machine that is
two, two and four threads.

The split exists for latency, not for throughput. The multithreaded schedule executor
runs your systems *on the `ComputeTaskPool`*, and `par_iter` uses it too. If you
spawned a two-second job there, it would occupy a thread the scheduler expects to be
free, and every frame would get slower in a way that is hard to diagnose. The
`AsyncComputeTaskPool` is a separate set of threads for exactly the kind of job this
chapter starts with. The `IoTaskPool` is meant for tasks that spend almost all their
time suspended at an `.await`, waiting for data; Bevy's asset loading uses it, and so
does the HTTP server of the Bevy Remote Protocol, which you will meet in Chapter 17.

You can change the split by configuring the plugin, for example to give background
jobs more threads in a headless batch tool:

```rust
use bevy::app::{TaskPoolOptions, TaskPoolPlugin, TaskPoolThreadAssignmentPolicy};

let mut options = TaskPoolOptions::default();
options.async_compute = TaskPoolThreadAssignmentPolicy {
    min_threads: 2,
    max_threads: 8,
    percent: 0.5,
    on_thread_spawn: None,
    on_thread_destroy: None,
};
app.add_plugins(MinimalPlugins.set(TaskPoolPlugin { task_pool_options: options }));
```

Because the pools are global and initialized once (`get_or_init`), the first app in
a process decides their sizes. That matters when a process runs several Bevy apps,
as the parameter sweep of Chapter 11 or the BRP client of Chapter 17 do.

### Tasks are futures

The pools are async executors (Bevy uses the `async-executor` crate under the hood).
What you hand them is a `Future`, usually an `async move { ... }` block:

```rust
let task: Task<f64> = AsyncComputeTaskPool::get().spawn(async move {
    expensive_statistics(&samples) // ordinary synchronous code is fine here
});
```

Writing `async` does not mean the code inside must be asynchronous. A block that
never awaits simply runs from start to finish the first time a worker thread polls
it. The `async` wrapper is how the pool receives a unit of work, and it becomes
useful once you want cancellation points, as you will see below.

Two properties of `spawn` shape everything that follows. First, the future must be
`Send + 'static`: it runs on another thread and can outlive the system that spawned
it, so it cannot borrow anything from the `World`. Clone, copy or move in what it
needs (an `Arc` for large read-only data). Second, the pool drives the future to
completion on its own threads; you do not need to poll it to make progress. The
returned `Task<T>` is a *handle*: you poll it only to collect the result.

`Task<T>` is the task type of the `async-task` crate, re-exported by `bevy_tasks`.
Besides being a `Future<Output = T>`, it has three methods you will use: `detach`,
`cancel` and `is_finished`. Dropping it has a meaning of its own, as the
cancellation section explains.

## Keeping a task in a component

Here is the first example of this chapter, `code/examples/examples/ch13_async_jobs/`
(the ECS code is in `main.rs`, the plain statistics functions in `stats.rs`).
Four stations of a line each have a long history of cycle times, from one million to
eight million samples. For each station we want the mean, the standard deviation and
the 50th, 95th and 99th percentiles. The components look like this:

```rust
/// Describes how a station behaves; also tells the job how to rebuild its history.
#[derive(Component, Clone)]
struct Station {
    nominal_s: f32,
    jitter_s: f32,
    stall_probability: f32,
    stall_s: f32,
    history_len: usize,
    seed: u64,
}

/// The result of a statistics job, stored on the station once it is ready.
#[derive(Component, Clone, Debug)]
struct CycleStats {
    samples: usize,
    mean: f64,
    std_dev: f64,
    p50: f32,
    p95: f32,
    p99: f32,
}

/// A statistics job that is still running. Dropping this component cancels it.
#[derive(Component)]
struct StatsJob(Task<CycleStats>);

/// A job whose result is not data but a list of changes to apply to the world.
#[derive(Component)]
struct ReportJob(Task<CommandQueue>);
```

The important one is `StatsJob`. It wraps the `Task` handle of a running job and lives
on the station entity the job belongs to. This is the ECS way of tracking work in
flight: instead of a side table of "pending jobs", the job *is* data on the entity.
"Which stations are still being analyzed?" becomes the query filter
`With<StatsJob>`. Despawning a station cleans up its job automatically, and when a
job finishes, its `StatsJob` is replaced by the `CycleStats` result.

The startup system creates the stations and their jobs:

```rust
fn spawn_stations(mut commands: Commands) {
    let stations = [
        ("Saw", 40.0, 4.0, 0.010, 30.0, 1_000_000, 1),
        ("Drill", 42.0, 6.0, 0.020, 25.0, 2_000_000, 2),
        ("Press", 38.0, 2.0, 0.005, 60.0, 4_000_000, 3),
        ("Paint", 44.0, 3.0, 0.010, 20.0, 8_000_000, 4),
    ];
    let pool = AsyncComputeTaskPool::get();
    for (name, nominal_s, jitter_s, stall_probability, stall_s, history_len, seed) in
        stations
    {
        let station = Station {
            nominal_s,
            jitter_s,
            stall_probability,
            stall_s,
            history_len,
            seed,
        };
        // The future owns everything it needs: a clone of the station profile.
        let profile = station.clone();
        let task = pool.spawn(async move {
            let history = generate_history(&profile, profile.history_len);
            compute_stats(history)
        });
        commands.spawn((Name::new(name), station, StatsJob(task)));
    }
    println!("[frame   0] spawned 4 statistics jobs on the AsyncComputeTaskPool");
}
```

Notice `let profile = station.clone();` before the `async move` block. The future
takes ownership of its own copy of the station's parameters, because it cannot
borrow from a component that lives in the `World`. The job regenerates the history
from a seeded random generator (in a real application it would read it from a file
or a database), computes the statistics, and returns a `CycleStats`. The startup
system returns immediately; the four jobs start running on the async compute threads
while the app moves on to its first frame.

![A task's life: a system spawns it on a pool, its handle lives in a component, another system polls it each frame until the result replaces the handle; dropping the handle cancels the task.](../images/ch13-task-lifecycle.svg)

## Polling with `check_ready`

Every frame, a system looks at the jobs that are still running and asks each one,
without waiting, whether it is done:

```rust
fn collect_station_stats(
    mut commands: Commands,
    mut jobs: Query<(Entity, &Name, &mut StatsJob)>,
    frame: Res<FrameCount>,
) {
    for (entity, name, mut job) in &mut jobs {
        // Poll the task once, without blocking. `None` means "not finished yet".
        let Some(stats) = check_ready(&mut job.0) else {
            continue;
        };
        println!(
            "[frame {:>3}] {name:<5} statistics ready ({} samples)",
            frame.0, stats.samples
        );
        // A finished Task must not be polled again: remove it with the result.
        commands.entity(entity).insert(stats).remove::<StatsJob>();
    }
}
```

`check_ready` lives in `bevy::tasks::futures`. It polls a future exactly once, with a
no-op waker, and returns `Some(output)` if the future is complete and `None`
otherwise. It needs `&mut` access to a future that is `Unpin`, which `Task` is, so
you can call it directly on the handle stored in the component. Polling a task that
is not finished costs a few atomic operations, so checking a handful of jobs every
frame is negligible.

Two details in this system matter. First, once a `Task` has delivered its output, it
must not be polled again: `async-task` panics with "Task polled after completion".
That is why the same command that inserts the result also removes `StatsJob`. Second,
the result is applied through `Commands`, so it becomes visible to other systems after
the next sync point, like any other deferred change (Chapter 5).

> [!NOTE]
> Older tutorials and examples poll tasks with
> `block_on(future::poll_once(&mut task))`. That still compiles in 0.20
> (`bevy::tasks::block_on` and `bevy::tasks::poll_once` exist), but `check_ready`
> says what you mean, does not need an executor, and is what Bevy's own
> `async_compute` example uses. If you only want to know whether a task is done,
> `task.is_finished()` answers without touching the output.

A related subtlety: if the future *panics*, the panic is stored and re-raised in the
thread that polls the handle. A bug inside a background job therefore surfaces in
your polling system, on the main thread, not silently in a worker. Chapter 14 shows
how systems turn panics into errors.

## Tasks that return commands

A task that returns data, like `Task<CycleStats>`, needs a polling system that knows
what to do with that data. Sometimes it is more natural for the job itself to decide
what should change in the world. Bevy supports this with `CommandQueue`, the same
type that backs `Commands`. A task can fill a queue with closures of type
`FnOnce(&mut World)` and return it; the polling system only has to append the queue
to its own command buffer.

In the example, once all four stations have statistics, a second job estimates the
throughput of the whole line. Its outcome is two world changes: a `Bottleneck` marker
on the slowest station and a new `ShiftReport` entity.

```rust
/// Once every station has statistics, estimate the throughput of the whole line.
fn start_line_report(
    mut commands: Commands,
    mut progress: ResMut<Progress>,
    pending: Query<(), With<StatsJob>>,
    stations: Query<(Entity, &Station, &CycleStats)>,
) {
    if progress.report_started || !pending.is_empty() || stations.is_empty() {
        return;
    }
    progress.report_started = true;

    // Copy what the task needs out of the world: tasks cannot borrow from it.
    let inputs: Vec<(Entity, Station, f64)> = stations
        .iter()
        .map(|(entity, station, stats)| (entity, station.clone(), stats.mean))
        .collect();

    let task = AsyncComputeTaskPool::get().spawn(async move {
        let (line_cycle_s, parts_per_hour) = monte_carlo_line_cycle(&inputs);
        let bottleneck = inputs
            .iter()
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(entity, _, _)| *entity)
            .expect("at least one station");

        // Instead of returning data, return the *changes* to make.
        let mut queue = CommandQueue::default();
        queue.push(move |world: &mut World| {
            // The entity may have been despawned while we were computing.
            if let Ok(mut station) = world.get_entity_mut(bottleneck) {
                station.insert(Bottleneck);
            }
            world.spawn(ShiftReport {
                line_cycle_s,
                parts_per_hour,
            });
        });
        queue
    });
    commands.spawn((Name::new("line report"), ReportJob(task)));
}

fn collect_line_report(
    mut commands: Commands,
    mut jobs: Query<(Entity, &mut ReportJob)>,
    frame: Res<FrameCount>,
) {
    for (entity, mut job) in &mut jobs {
        if let Some(mut queue) = check_ready(&mut job.0) {
            println!(
                "[frame {:>3}] line report ready, applying its commands",
                frame.0
            );
            // Move the task's commands into this system's command buffer.
            commands.append(&mut queue);
            commands.entity(entity).despawn();
        }
    }
}
```

`start_line_report` copies `(Entity, Station, mean)` triples out of the world before
spawning, for the same `'static` reason as before. Inside the task, the Monte Carlo
estimate runs for half a million simulated cycles, then the job builds its queue.
`collect_line_report` does not know anything about bottlenecks or reports: it moves
whatever commands the task produced into its own `Commands` with `append`, and
despawns the job entity. You could reuse this exact system for every kind of job
whose output is "changes to the world", which makes `Task<CommandQueue>` a good
building block for a generic job runner.

Two pitfalls come with this power. The closures run later, when the world may have
changed: the entity captured when the task started may have been despawned by then.
That is why the closure uses `world.get_entity_mut(...)`, which returns a `Result`,
instead of `world.entity_mut(...)`, which would panic. And a `CommandQueue` created
with `CommandQueue::default()` logs a warning if it is dropped while it still
contains commands, which can happen if the job is cancelled at the wrong moment;
`CommandQueue::silent()` creates one that does not warn.

## Cancellation: dropping a `Task`

Dropping a `Task` cancels the task. There is no `abort()` call to remember: remove the
component that holds the handle, despawn its entity, or overwrite the component with a
new job, and the old task is cancelled. This is RAII applied to background work, and
it fits the ECS well, because the lifetime of a job is tied to the lifetime of the
data that owns it.

What "cancelled" means is precise and worth understanding. The executor will never
poll the future again; the next time the task would have been scheduled, the future
is dropped instead, running the destructors of everything it owns. But a future can
only be stopped *between* polls, that is, at an `.await`. A long loop with no await
inside runs to its end even if nobody wants its result any more. Cancellation in
async Rust is **cooperative**.

The example demonstrates this with a deliberately slow "deep re-analysis" job that
would need ten thousand chunks of work and is allowed 300 ms:

```rust
/// Sets a flag when it is dropped, so we can observe the future being destroyed.
struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn start_reanalysis(mut commands: Commands) {
    let chunks_done = Arc::new(AtomicU32::new(0));
    let future_dropped = Arc::new(AtomicBool::new(false));
    let (chunks, dropped) = (chunks_done.clone(), future_dropped.clone());

    let task = AsyncComputeTaskPool::get().spawn(async move {
        let _flag = DropFlag(dropped);
        let mut rng = ChaCha8Rng::seed_from_u64(99);
        let mut total = 0.0;
        for chunk in 1..=10_000 {
            for _ in 0..100_000 {
                total += rng.random::<f64>();
            }
            chunks.store(chunk, Ordering::SeqCst);
            // An await point: the only place where this task can be cancelled.
            future::yield_now().await;
        }
        total
    });
    commands.spawn((
        Name::new("deep re-analysis"),
        Reanalysis(task),
        JobProbe {
            chunks_done,
            future_dropped,
            cancelled_after: None,
        },
    ));
}

fn enforce_time_budget(
    mut commands: Commands,
    mut jobs: Query<(Entity, &mut Reanalysis, &mut JobProbe)>,
    mut progress: ResMut<Progress>,
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
) {
    for (entity, mut job, mut probe) in &mut jobs {
        if let Some(total) = check_ready(&mut job.0) {
            println!("[frame {:>3}] re-analysis finished: {total:.1}", frame.0);
            commands.entity(entity).despawn();
            progress.reanalysis_settled = true;
            continue;
        }
        if time.elapsed() < REANALYSIS_BUDGET {
            continue;
        }
        let chunks = probe.chunks_done.load(Ordering::SeqCst);
        probe.cancelled_after = Some(chunks);
        println!(
            "[frame {:>3}] re-analysis over budget after {chunks} of 10000 chunks: \
             dropping its Task",
            frame.0
        );
        // Removing the component drops the Task, which cancels the task.
        commands.entity(entity).remove::<Reanalysis>();
    }
}
```

Three details make the cancellation observable and effective:

- `future::yield_now().await` (from `bevy::tasks::futures_lite`) after each chunk is a
  cancellation point. It returns `Pending` once, which hands the thread back to the
  executor; if the task was cancelled meanwhile, the executor drops the future
  instead of resuming it. Yielding also lets other tasks on the same pool make
  progress, which matters on the small async compute pool.
- The `DropFlag` guard lives inside the future. Its `Drop` implementation sets a
  flag, so the ECS can see the moment the executor actually destroyed the future.
- `enforce_time_budget` cancels by removing the `Reanalysis` component. The probe
  component with the shared counters stays on the entity, so a later system
  (`confirm_cancellation`) can report how many chunks finished after the drop:
  normally just the one that was already running when the handle was dropped.

The statistics jobs, by contrast, have no await inside. If you removed a `StatsJob`
halfway through, the sort would still run to completion on its worker thread, and
only its result would be thrown away. For jobs that call blocking or synchronous code
you cannot sprinkle with awaits, use an explicit cancellation flag instead: an
`Arc<AtomicBool>` the job checks periodically, which works for plain threads too.

If you are inside async code and want to cancel *and wait* until the task has really
stopped, `task.cancel().await` does that and returns `Some(output)` if the task
happened to finish just before. In a system you normally just drop the handle.

## Fire and forget: `detach`

Because dropping cancels, this innocent-looking line does nothing useful:

```rust
IoTaskPool::get().spawn(async move { write_report(&path, &csv) }); // cancelled at once
```

The returned `Task` is dropped at the end of the statement, so the task is cancelled
before it gets a chance to run. The compiler warns about it, because `Task` is
`#[must_use]` with the message "tasks get canceled when dropped, use `.detach()` to
run them in the background". `detach()` gives up the handle and lets the task run to
completion on its own. Since there is no handle left to poll, a detached task reports
back through a channel, like the archiving step of the example:

```rust
fn archive_new_reports(
    reports: Query<&ShiftReport, Added<ShiftReport>>,
    stations: Query<(&Name, &Station, &CycleStats)>,
    channel: Res<ArchiveChannel>,
) {
    for report in &reports {
        let mut rows: Vec<_> = stations.iter().collect();
        rows.sort_by_key(|(_, station, _)| station.seed);
        let mut csv = String::from("station,samples,mean_s,p95_s\n");
        for (name, _, stats) in rows {
            csv += &format!(
                "{name},{},{:.2},{:.2}\n",
                stats.samples, stats.mean, stats.p95
            );
        }
        csv += &format!("line,,{:.2},\n", report.line_cycle_s);

        let sender = channel.sender.clone();
        // Fire and forget: nobody keeps the Task, so we must detach it, or
        // dropping it right here would cancel it before it ever ran.
        IoTaskPool::get()
            .spawn(async move {
                let file = "ch13_shift_report.csv";
                let path = std::env::temp_dir().join(file);
                let result = std::fs::write(&path, &csv)
                    .map(|()| (file.to_string(), csv.len()))
                    .map_err(|error| error.to_string());
                // The receiver may be gone if the app already exited; ignore that.
                let _ = sender.send(result);
            })
            .detach();
    }
}

fn receive_archive_results(
    channel: Res<ArchiveChannel>,
    mut progress: ResMut<Progress>,
    frame: Res<FrameCount>,
) {
    for result in channel.receiver.try_iter() {
        match result {
            Ok((file, bytes)) => {
                println!("[frame {:>3}] archived {file} ({bytes} bytes)", frame.0);
            }
            Err(error) => println!("[frame {:>3}] archiving failed: {error}", frame.0),
        }
        progress.archived = true;
    }
}
```

The channel is a `crossbeam_channel` pair stored in a resource. Any number of detached
tasks can hold a clone of the `Sender`; one system drains the `Receiver` with
`try_iter()`, which never blocks. This is the same pattern as Bevy's
`async_channel_pattern` example, and it scales better than polling when you have
many short tasks: the ECS only does work when a result actually arrives.

Writing a file with `std::fs::write` blocks the thread that runs the task. For a few
kilobytes on the I/O pool that is acceptable. For anything that can block for long
(a slow network share, a device driver, a vendor SDK call), remember that the I/O pool
has at most four threads by default: a handful of blocked tasks can starve
everything else on it, including asset loading. Long blocking calls belong on a
dedicated thread, which is the subject of the second half of this chapter.

## Putting it together: `ch13_async_jobs`

The `main` function wires the systems into `Update` as one chain, so that the
printouts within a frame appear in a fixed order:

```rust
fn main() {
    App::new()
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(FRAME_TIME)))
        .init_resource::<Progress>()
        .insert_resource(archive_channel())
        .add_systems(Startup, (spawn_stations, start_reanalysis))
        .add_systems(
            Update,
            (
                collect_station_stats,
                start_line_report,
                collect_line_report,
                archive_new_reports,
                receive_archive_results,
                enforce_time_budget,
                confirm_cancellation,
                track_frame_times,
                finish_when_done,
            )
                .chain(),
        )
        .run();
}
```

The app runs at roughly 100 frames per second (`ScheduleRunnerPlugin::run_loop` with
a 10 ms wait) and exits once the report has been archived and the cancelled job has
been confirmed dead. A typical run printed:

```text
[frame   0] spawned 4 statistics jobs on the AsyncComputeTaskPool
[frame   3] Saw   statistics ready (1000000 samples)
[frame   6] Drill statistics ready (2000000 samples)
[frame  26] re-analysis over budget after 272 of 10000 chunks: dropping its Task
[frame  27] the executor dropped the future; chunks finished after the cancel: 1
[frame  47] Press statistics ready (4000000 samples)
[frame  74] Paint statistics ready (8000000 samples)
[frame  88] line report ready, applying its commands
[frame  89] archived ch13_shift_report.csv (144 bytes)

         samples    mean    sd    p50    p95    p99
Saw      1000000   40.30  3.39   40.0   42.9   43.9
Drill    2000000   42.50  4.28   42.1   46.5   67.0
Press    4000000   38.30  4.30   38.0   39.4   39.8
Paint    8000000   44.20  2.34   44.0   46.1   47.0  <- bottleneck
line cycle time 45.53 s -> 79.1 parts/hour
main loop: 89 frames, longest frame 17 ms
```

The frame numbers will differ on your machine, but the shape of the run will not.
The jobs finish in order of size while the main loop keeps ticking, and the last
line proves it: almost 90 frames went by while 15 million samples were generated
and sorted, and no frame took longer than 17 ms (10 ms of that is the runner's
deliberate pause). Had the same statistics been computed inside a system, the app
would have had one frame lasting most of a second.

The re-analysis job hit its 300 ms budget at frame 26 and was cancelled; one more
chunk finished, because it was already running when the handle was dropped, and then
the executor destroyed the future. In some runs that last step takes a few frames
instead of one. The async compute pool has only a few threads, and while all of them
are busy sorting (which never yields), nobody is free to process the cancelled
task. Cancellation is not just cooperative on the inside of a task; it also waits
for a thread.

The numbers in the table are deterministic, because every history comes from a seeded
generator. They also contain a small lesson in production engineering. The slowest
station by mean cycle time is Paint, at 44.2 s, so a naive estimate says the line
produces a part every 44.2 s, or 81.4 parts per hour. The Monte Carlo estimate says
45.5 s and 79.1 parts per hour. In a line without buffers every part waits for the
slowest station *of that particular cycle*, and with four noisy stations the maximum
is often above the bottleneck's mean. Variability costs throughput, which is why real
lines have buffers between stations, the conveyors of the Chapter 17 example.

## The outside world: threads and channels

Now for wait-bound input. Most data sources an engineering application talks to are
blocking APIs: `std::net` sockets, serial-port crates, database drivers, and above all
vendor SDKs, which are often C libraries that either block in a read call or invoke a
callback on a thread they own. None of these may run inside a system, because a
system that blocks blocks the frame. They should not run on the compute pools either,
because a blocked worker is a lost worker.

The robust architecture is old and simple: give each blocking source its own
thread, and connect the thread to the ECS with a channel. The thread owns the device
or the socket and does nothing but wait, read, parse, and send. The ECS owns the
world and drains the channel once per frame. Neither side ever waits for the other,
except in the one controlled way discussed under backpressure. If you know the actor
model, or have connected services through a message queue, this will feel familiar:
the channel is the mailbox.

Bevy's own `external_source_external_thread` example uses this pattern with a
crossbeam channel, and so do the examples in this chapter. Why crossbeam rather than
`std::sync::mpsc`? A resource must be `Send + Sync`, and the standard library's
`Receiver` is not `Sync`. `crossbeam_channel::Receiver` is, and it also offers bounded
channels, `try_iter`, timeouts and `select!`.

Channels work in both directions. *Inbound* channels carry readings and events from
threads into the ECS. *Outbound* channels carry commands from systems to threads, such
as a new setpoint for a PLC or a "start recording" request for a data logger: a
system calls `try_send`, the device thread receives and acts.

The second example, `code/examples/examples/ch13_tcp_telemetry/`, builds a complete
inbound pipeline. A TCP server runs on plain threads; three simulated sensors connect
to it and stream JSON lines; the ECS turns the lines into messages and keeps
per-sensor statistics. The threads live in `net.rs`, the ECS side in `main.rs`.

![Network threads hand events to the ECS through a bounded channel; when the channel is full, the reader threads block, which slows the senders down.](../images/ch13-telemetry.svg)

### The wire protocol

Each line on the socket is one JSON object. A sensor first introduces itself, then
streams readings; the reader thread remembers which sensor the connection belongs to.
`serde` describes the protocol in a few lines, and a second enum describes what the
network threads tell the ECS:

```rust
/// The line-based protocol: one JSON object per line.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireMessage {
    Hello {
        sensor: String,
        unit: String,
        limit: f64,
    },
    Reading {
        seq: u32,
        value: f64,
    },
}

/// What the network threads report to the ECS.
pub enum NetEvent {
    SensorOnline {
        sensor: String,
        unit: String,
        limit: f64,
    },
    Reading {
        sensor: String,
        seq: u32,
        value: f64,
    },
    Malformed {
        sensor: String,
        error: String,
    },
}
```

These are the first two lines the temperature sensor of the example sends:

```json
{"type":"hello","sensor":"press-1/temperature","unit":"degC","limit":76.0}
{"type":"reading","seq":0,"value":74.50890498511875}
```

Keeping `WireMessage` (the external format) separate from `NetEvent` (the internal
event) is deliberate. The wire format belongs to the devices and changes on their
schedule; `NetEvent` belongs to your application. The reader thread is the
translation layer, and it is also where malformed input is caught, before it gets
anywhere near the world.

### The server threads

The server binds to `127.0.0.1:0`. Port 0 asks the operating system for any free
port, and `listener.local_addr()` tells you which one it picked, which is exactly
what an example (or a test) that must never collide with another program needs.

```rust
/// Owns the network threads so that they can be shut down in order.
#[derive(Resource)]
pub struct TelemetryServer {
    stop: Arc<AtomicBool>,
    acceptor: Option<JoinHandle<()>>,
    readers: Arc<Mutex<Vec<JoinHandle<()>>>>,
    /// Clones of the open sockets, used to unblock their reader threads.
    connections: Arc<Mutex<Vec<TcpStream>>>,
    /// How often a reader found the channel full and had to wait.
    pub full_channel_waits: Arc<AtomicU64>,
}

impl TelemetryServer {
    /// Starts the accept loop; returns the server and the receiving end of the
    /// channel through which all connections deliver their events.
    pub fn start(listener: TcpListener) -> (Self, Receiver<NetEvent>) {
        let (sender, receiver) = crossbeam_channel::bounded(CHANNEL_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let readers: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let connections: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let waits: Arc<AtomicU64> = Arc::default();

        // A non-blocking listener lets the accept loop notice the stop flag.
        listener
            .set_nonblocking(true)
            .expect("non-blocking listener");
        let acceptor = thread::spawn({
            let (stop, readers, connections, waits) = (
                stop.clone(),
                readers.clone(),
                connections.clone(),
                waits.clone(),
            );
            move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            // Accepted sockets may inherit non-blocking mode.
                            stream.set_nonblocking(false).expect("blocking stream");
                            let clone = stream.try_clone().expect("clone stream");
                            connections.lock().unwrap().push(clone);
                            let (sender, waits) = (sender.clone(), waits.clone());
                            let reader = thread::spawn(move || {
                                read_lines(stream, sender, waits)
                            });
                            readers.lock().unwrap().push(reader);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(e) => {
                            eprintln!("accept failed: {e}");
                            break;
                        }
                    }
                }
            }
        });
        let server = TelemetryServer {
            stop,
            acceptor: Some(acceptor),
            readers,
            connections,
            full_channel_waits: waits,
        };
        (server, receiver)
    }
}
```

`TelemetryServer` owns everything that has to be shut down later: a stop flag, the
acceptor's `JoinHandle`, the reader threads' handles, and a clone of every open
socket. The acceptor sets the listener to non-blocking mode so that its loop can
check the stop flag every couple of milliseconds instead of sitting forever in
`accept()`. Accepted sockets are switched back to blocking mode explicitly, because on
some platforms (macOS among them) they inherit the listener's non-blocking flag.

Each connection gets its own reader thread:

```rust
/// One thread per connection: parse lines, forward events, respect backpressure.
fn read_lines(stream: TcpStream, sender: Sender<NetEvent>, full_waits: Arc<AtomicU64>) {
    let mut sensor = String::from("<unknown>");
    for line in BufReader::new(stream).lines() {
        // An error here means the socket was closed or shut down: stop reading.
        let Ok(line) = line else { break };
        let event = match serde_json::from_str::<WireMessage>(&line) {
            Ok(WireMessage::Hello {
                sensor: name,
                unit,
                limit,
            }) => {
                sensor = name.clone();
                NetEvent::SensorOnline {
                    sensor: name,
                    unit,
                    limit,
                }
            }
            Ok(WireMessage::Reading { seq, value }) => NetEvent::Reading {
                sensor: sensor.clone(),
                seq,
                value,
            },
            Err(error) => NetEvent::Malformed {
                sensor: sensor.clone(),
                error: error.to_string(),
            },
        };
        // Try first without blocking, only to count how often we had to wait.
        let event = match sender.try_send(event) {
            Ok(()) => continue,
            Err(TrySendError::Full(event)) => {
                full_waits.fetch_add(1, Ordering::Relaxed);
                event
            }
            Err(TrySendError::Disconnected(_)) => break,
        };
        // Block until the ECS has made room. This is the backpressure: while we
        // wait we stop reading, the socket buffer fills, and the sender slows down.
        if sender.send(event).is_err() {
            break; // The ECS side is gone: we are shutting down.
        }
    }
}
```

The loop ends in three situations: the peer closes the connection (end of stream),
the socket is shut down from our side (the read returns an error), or the channel's
receiving end is gone (the send returns an error). All three are part of the
shutdown story below. The `try_send` before the blocking `send` exists only to count
how often the channel was full; a production reader would simply call `send`.

## Turning external input into messages

On the ECS side, one system is responsible for the channel. It runs in `PreUpdate`,
so that everything it produces is available to the simulation systems in `Update`
of the same frame:

```rust
/// The ECS end of the channel.
#[derive(Resource)]
struct TelemetryInbox(Receiver<NetEvent>);

/// A reading that made it into the ECS, addressed to its sensor entity.
#[derive(Message)]
struct ReadingReceived {
    sensor: Entity,
    seq: u32,
    value: f64,
}

/// A line that could not be parsed, addressed to the sensor that sent it.
#[derive(Message)]
struct MalformedLine {
    sensor: Entity,
}

#[derive(Component)]
struct Sensor {
    unit: String,
    limit: f64,
}

/// Running statistics (Welford's algorithm: numerically stable, O(1) memory).
#[derive(Component, Default)]
struct SensorStats {
    count: u64,
    mean: f64,
    m2: f64,
    min: f64,
    max: f64,
    over_limit: u64,
    gaps: u64,
    next_seq: u32,
    malformed: u64,
}

/// Maps sensor names (from the wire) to entities.
#[derive(Resource, Default)]
struct SensorIndex(HashMap<String, Entity>);

#[derive(Resource, Default)]
struct TelemetryTotals {
    readings: u64,
}
```

```rust
/// Moves events from the channel into the ECS, at most a fixed number per frame.
fn drain_inbox(
    mut commands: Commands,
    inbox: Res<TelemetryInbox>,
    mut index: ResMut<SensorIndex>,
    mut readings: MessageWriter<ReadingReceived>,
    mut malformed: MessageWriter<MalformedLine>,
) {
    for event in inbox.0.try_iter().take(MAX_EVENTS_PER_FRAME) {
        match event {
            NetEvent::SensorOnline {
                sensor,
                unit,
                limit,
            } => {
                let entity = commands
                    .spawn((
                        Name::new(sensor.clone()),
                        Sensor { unit, limit },
                        SensorStats::default(),
                    ))
                    .id();
                // The entity id is valid right away, even though the entity
                // itself only appears when the commands are applied.
                index.0.insert(sensor, entity);
            }
            NetEvent::Reading { sensor, seq, value } => {
                if let Some(&entity) = index.0.get(&sensor) {
                    readings.write(ReadingReceived {
                        sensor: entity,
                        seq,
                        value,
                    });
                }
            }
            NetEvent::Malformed { sensor, error } => {
                println!("malformed line from {sensor}: {error}");
                if let Some(&entity) = index.0.get(&sensor) {
                    malformed.write(MalformedLine { sensor: entity });
                }
            }
        }
    }
}
```

This system is the *boundary* of your application. It is the only code that knows
the channel exists. A `SensorOnline` event becomes a sensor entity; a reading becomes
a `ReadingReceived` message addressed to that entity; a malformed line becomes a
`MalformedLine` message. Everything downstream works with ordinary ECS data and
messages (Chapter 7), and could be fed by a file replay, a test, or a BRP client
just as well as by a socket. In Chapter 14 you will write tests that push messages
like these directly into a world, with no network at all.

The `SensorIndex` resource maps the names used on the wire to entities. Note the
comment in the `SensorOnline` branch: `commands.spawn(...).id()` returns a valid
`Entity` immediately, even though the entity only appears in the world when the
commands are applied at the end of `PreUpdate`. That is why readings drained in the
same frame as the hello can already be addressed to the new entity, and why the
aggregation system, which runs later in `Update`, finds it.

The aggregation itself is an ordinary message reader. It keeps running statistics
with Welford's algorithm, which updates the mean and variance in constant memory
and is numerically stable, and it uses the sequence numbers to count gaps:

```rust
fn aggregate_readings(
    mut readings: MessageReader<ReadingReceived>,
    mut malformed: MessageReader<MalformedLine>,
    mut sensors: Query<(&Sensor, &mut SensorStats)>,
    mut totals: ResMut<TelemetryTotals>,
) {
    for line in malformed.read() {
        if let Ok((_, mut stats)) = sensors.get_mut(line.sensor) {
            stats.malformed += 1;
        }
    }
    for reading in readings.read() {
        let Ok((sensor, mut stats)) = sensors.get_mut(reading.sensor) else {
            continue;
        };
        if reading.seq != stats.next_seq {
            stats.gaps += u64::from(reading.seq - stats.next_seq);
        }
        stats.next_seq = reading.seq + 1;
        if stats.count == 0 {
            (stats.min, stats.max) = (reading.value, reading.value);
        }
        stats.count += 1;
        let delta = reading.value - stats.mean;
        stats.mean += delta / stats.count as f64;
        stats.m2 += delta * (reading.value - stats.mean);
        stats.min = stats.min.min(reading.value);
        stats.max = stats.max.max(reading.value);
        if reading.value > sensor.limit {
            stats.over_limit += 1;
        }
        totals.readings += 1;
    }
}
```

## Backpressure and bounded channels

What happens when data arrives faster than the ECS consumes it? With an *unbounded*
channel, nothing visible at first: the queue grows. Memory use climbs, and every
reading waits longer in the queue before the simulation sees it. A dashboard
showing "live" values that are thirty seconds old is a classic symptom. Unbounded
queues do not remove overload; they hide it until the process runs out of memory.

A *bounded* channel forces you to decide what overload should mean:

| When the channel is full | Call | Use it for |
| --- | --- | --- |
| producer waits | `send` | data you must not lose |
| producer drops the new item | `try_send` | samples where only freshness matters |
| producer waits up to a deadline | `send_timeout` | lossless with a watchdog |

The telemetry example chooses lossless delivery. Its channel holds 32 events and the
drain system takes at most 20 per frame. When the reader threads produce faster than
that, the channel fills, `send` blocks, and the reader stops reading from its socket.
The socket's receive buffer fills next, and then TCP flow control makes the sensor's
`writeln!` block. Pressure propagates all the way back to the source, and no queue
anywhere grows without limit. That is backpressure, and the bounded channel is what
makes it possible.

The per-frame budget (`take(MAX_EVENTS_PER_FRAME)`) is the other half of the design.
It caps how much of each frame the boundary may use, so a burst of input cannot
starve the simulation. It also makes your capacity explicit: 20 events per frame at
200 frames per second is 4,000 events per second. If your sources can exceed that,
you now know it, and you can raise the budget, batch the events, or decide to drop.

For telemetry that only feeds a display, dropping is often the right choice:
`try_send` and count the drops, or keep only the latest value per sensor in a
`Mutex`-protected slot that the ECS reads each frame. For alarms, transactions or
anything you would have to explain to an auditor, never drop silently.

## Graceful shutdown

When the ECS is done, the threads are still there. If `main` simply returns, the
process exits and the operating system kills them wherever they are: in the middle
of a write, holding a half-flushed file, with a client that never gets told the
connection is closing. A graceful shutdown stops the threads in a defined order and
waits for them.

Where should that code live? `App::run` *moves* the app into the runner and gives you
back only the `AppExit` value, so after `run()` returns you can no longer reach the
world or its resources. The natural place is therefore inside the app, in the frame
in which the exit is requested. The example runs an exclusive system in `Last`, with
the run condition `on_message::<AppExit>`:

```rust
/// Runs once, in `Last`, in the frame in which `AppExit` was written.
fn shutdown_network(world: &mut World) {
    // 1. Drop the receiving end first: a reader blocked on a full channel
    //    wakes up with an error instead of waiting forever.
    world.remove_resource::<TelemetryInbox>();
    // 2. and 3. Stop accepting, unblock the readers, join all threads.
    let readers = world
        .remove_resource::<TelemetryServer>()
        .map_or(0, TelemetryServer::shutdown);
    let sensors = world
        .remove_resource::<SensorFleet>()
        .map_or(0, SensorFleet::join);
    println!(
        "shutdown complete: acceptor, {readers} reader and {sensors} sensor \
         threads joined"
    );
}
```

The system removes the resources from the world, which gives it ownership of them,
and hands the server to its `shutdown` method in `net.rs`:

```rust
impl TelemetryServer {
    /// Stops accepting, unblocks and joins every thread. Drop the channel's
    /// receiver *before* calling this, so no reader is stuck on a full channel.
    /// Returns the number of reader threads that were joined.
    pub fn shutdown(mut self) -> usize {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.join().expect("acceptor thread panicked");
        }
        for stream in self.connections.lock().unwrap().drain(..) {
            // Wakes up a reader blocked in `read`. Fails harmlessly if the
            // peer has already closed the connection.
            let _ = stream.shutdown(Shutdown::Both);
        }
        let readers: Vec<_> = self.readers.lock().unwrap().drain(..).collect();
        let count = readers.len();
        for reader in readers {
            reader.join().expect("reader thread panicked");
        }
        count
    }
}
```

The order of the steps is the important part:

1. **Drop the receiving end of the channel first.** A reader thread that is blocked in
   `send` on a full channel would otherwise wait forever, because nobody drains the
   channel any more. Once the `Receiver` is dropped, every pending and future `send`
   returns an error and the reader exits its loop.
2. **Stop accepting new connections, then unblock the readers.** The acceptor sees
   the stop flag within a couple of milliseconds. A reader blocked in a socket read is
   woken by `shutdown(Shutdown::Both)` on the clone of its socket, which makes the read
   return immediately.
3. **Join every thread.** After `join`, nothing the app started is still running.

The alternative is to put this logic into a `Drop` implementation on the resource,
which runs when the world is torn down. That is idiomatic RAII and works, but the
order in which resources are dropped is not something you control, and step 1
depends on the receiver being gone *before* you join. An explicit shutdown system
keeps the order visible and lets you log what happened.

## Putting it together: `ch13_tcp_telemetry`

The `main` function binds the listener, starts the server and the simulated sensors,
and builds the app:

```rust
fn main() -> AppExit {
    // Port 0 asks the operating system for any free port.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind telemetry port");
    let address = listener.local_addr().expect("local address");
    println!("telemetry server listening on 127.0.0.1 (OS-assigned port)");

    let (server, receiver) = TelemetryServer::start(listener);
    let fleet = SensorFleet::start(address);

    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(5))),
        )
        .add_message::<ReadingReceived>()
        .add_message::<MalformedLine>()
        .insert_resource(server)
        .insert_resource(TelemetryInbox(receiver))
        .insert_resource(fleet)
        .init_resource::<SensorIndex>()
        .init_resource::<TelemetryTotals>()
        .add_systems(PreUpdate, drain_inbox)
        .add_systems(Update, (aggregate_readings, stop_after_quota).chain())
        .add_systems(Last, shutdown_network.run_if(on_message::<AppExit>))
        .run()
}
```

The sensors send 250 readings each, as fast as they can. One sensor corrupts one line
on purpose (reading 17 of the vibration sensor is cut in half), so the app expects
749 valid readings and exits when it has them:

```text
telemetry server listening on 127.0.0.1 (OS-assigned port)
malformed line from press-1/vibration: EOF while parsing a value at line 1 column 27
received 749 readings; per-sensor summary:
sensor                  n     mean   std     min     max >lim gaps  bad
oven/temperature      250   179.98  2.34  176.01  183.99   28    0    0  degC
press-1/temperature   250    72.06  3.43   66.07   77.86   47    0    0  degC
press-1/vibration     249     2.01  0.46    1.21    2.80   31    1    1  mm/s
timing (varies per run): 38 frames, readers waited on a full channel 49 times
shutdown complete: acceptor, 3 reader and 3 sensor threads joined
```

Everything except the "timing" line is deterministic. The malformed line is caught by
the reader thread, reported by the drain system, and shows up twice in the table: as
one "bad" line and as one gap in the sequence numbers. The two numbers in the timing
line depend on your machine and on how the operating system schedules the threads,
but the waits on a full channel will rarely be zero: three sensors sending as fast as
they can easily outrun a consumer that takes 20 events every 5 ms. That is
backpressure doing its job.

## Where tokio fits

Many networking libraries in the Rust ecosystem (HTTP clients and servers, gRPC,
MQTT clients, database drivers) are written for the tokio runtime. They need tokio's
reactor to be running on the thread that polls them; if you spawn one of their
futures on a Bevy task pool, it typically panics with a message saying that no
reactor is running. Bevy's pools are built on `async-executor`, not on tokio.
(Libraries from the `smol` family that use `async-io` do work on Bevy's pools; the
BRP HTTP server in Chapter 17 is built that way.)

The solution is the same architecture you just built, with a tokio runtime in the
role of the reader threads: start the runtime on its own thread, let it run its own
tasks, and connect it to the ECS with channels. You do not need any special
integration crate, and tokio does not have to be a dependency of the rest of your
app. Sketched, with tokio added to the crate that owns the bridge:

```rust
fn start_tokio_bridge(inbox: tokio::sync::mpsc::Sender<NetEvent>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async move {
            // Any tokio-based client or server can run here. When the ECS side
            // is slow, `inbox.send(event).await` suspends the tokio task
            // (async backpressure) instead of blocking a runtime thread.
            run_mqtt_client(inbox).await
        });
    })
}
```

On the Bevy side, the receiver goes into a resource and a drain system calls its
non-blocking `try_recv` in a loop, exactly like `drain_inbox`. Use tokio's own
channel (or another async-aware one) on the tokio side: a blocking `send` inside a
tokio task would block one of the runtime's worker threads, which is the async
equivalent of blocking the frame.

This bridge is all you need for one or two async libraries. When tokio does more of
the work, crates such as `bevy_tokio_tasks` run the runtime for you and let a task
reach back into the world. Volume 2, Chapter 5 compares them with this bridge, and
Chapters 13 and 14 of that volume put them to work with industrial protocols and
microcontrollers.

## Common pitfalls

- **Forgetting to keep or detach a task.** A `Task` dropped at the end of a statement
  cancels the task before it runs. Heed the `#[must_use]` warning: store the handle
  or call `.detach()`.
- **Polling a finished task again.** Remove the component in the same step that takes
  the output, or the next frame's poll panics.
- **Long jobs on the `ComputeTaskPool`.** `ComputeTaskPool::get().spawn(...)` compiles,
  but the job competes with the systems of every following frame. Use the
  `AsyncComputeTaskPool` for work that spans frames.
- **Blocking inside I/O tasks.** The `IoTaskPool` has at most four threads by default;
  a few blocking calls can stall asset loading and BRP. Give blocking APIs their own
  thread.
- **Expecting instant cancellation.** Dropping a `Task` stops the future at its next
  `.await`, not immediately. Add `yield_now().await` to long loops, or check a flag.
- **Unbounded channels.** They hide overload as growing latency and memory. Choose a
  bound and a policy for when it is reached.
- **`std::sync::mpsc::Receiver` in a resource.** It is not `Sync`, so it cannot be a
  resource. Use `crossbeam_channel`.
- **Leaving threads behind at exit.** Join them in an exit-time system, after dropping
  the receiving end of their channels.
- **Assuming results arrive in a fixed frame.** Background results land whenever they
  are ready. If a simulation must be reproducible, apply them at deterministic points,
  for example by waiting for a job at a fixed simulation tick.

## Summary

- A system that runs longer than a frame stalls everything. Fork-join parallelism
  (Chapter 12) shortens frames; task pools move work *out* of the frame.
- Bevy has three global pools: `ComputeTaskPool` (systems and `par_iter`),
  `AsyncComputeTaskPool` (CPU work spanning frames) and `IoTaskPool` (tasks that mostly
  wait). `TaskPoolPlugin` sizes them; `TaskPoolOptions` configures them.
- `pool.spawn(async move { .. })` returns a `Task<T>`. Store it in a component on the
  entity it belongs to, and poll it each frame with `check_ready`, removing the
  component when the result arrives.
- A task can return a `CommandQueue`; `commands.append(&mut queue)` applies its changes
  at the next sync point. Guard against entities that disappeared meanwhile.
- Dropping a `Task` cancels it at its next `.await`; cancellation is cooperative.
  `.detach()` runs a task to completion without a handle; report results through a
  channel.
- Blocking sources get their own threads. A crossbeam channel connects them to a
  drain system that turns external events into messages, with a per-frame budget.
- Bounded channels turn overload into backpressure; pick between blocking, dropping
  and timeouts based on what the data means.
- Shut down in order: drop the receiver, stop and unblock the threads, join them.
  tokio-based libraries run on their own runtime thread, bridged the same way.

## Exercises

1. **Progress bars.** Give each statistics job a shared `Arc<AtomicU32>` progress
   counter (in percent) and print the progress of all running jobs every 20 frames.
   *Hint:* split `compute_stats` into stages and store the counter in a component next
   to `StatsJob`, as `JobProbe` does for the re-analysis job.
2. **Restart on change.** Let a system change a station's `jitter_s` at frame 30, and
   restart that station's statistics job whenever its `Station` component changes.
   What happens to the old task?
   *Hint:* query `Changed<Station>` and insert a new `StatsJob`; inserting replaces
   (and drops) the old component.
3. **One job runner.** Convert the statistics jobs to `Task<CommandQueue>` so that a
   single generic polling system handles every kind of job. What do you lose?
   *Hint:* think about querying "jobs whose result is a `CycleStats`".
4. **Lossy telemetry.** Change `read_lines` to drop readings when the channel is full
   and count the drops per sensor. How do the statistics and the gap counts change,
   and why are they no longer deterministic?
   *Hint:* `try_send` returns `TrySendError::Full(event)`.
5. **Commands to the sensors.** Add an outbound channel per connection so that the ECS
   can tell a sensor to change its sampling interval when a reading exceeds its limit.
   *Hint:* the sensor thread needs to read from the socket as well as write; a second
   thread per sensor, or `set_read_timeout`, keeps it simple.
