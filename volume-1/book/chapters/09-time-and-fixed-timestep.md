# Chapter 9 · Time, Timers and the Fixed Timestep

A simulation is a function of time, and time is where many simulations quietly go
wrong. If you advance a model by "however long the last frame took", its results depend
on the speed of the machine, on what else was running, and on whether the window was
being dragged. Numerical integrators become unstable when a step is unexpectedly long.
Two runs with the same inputs produce different outputs, which makes testing and
debugging a nightmare. On top of that, the people using your tool want to pause it,
slow it down to watch a transient, or fast-forward through a quiet night shift; and a
batch run on a server should go as fast as the CPU allows, not at wall-clock speed.

Bevy's time system was designed for exactly these needs (game physics has the same
ones). It separates the wall clock, a pausable and scalable *virtual* clock, and a
*fixed-timestep* clock that advances in identical increments however irregular the
frames are. In this chapter you will learn how the three relate, how to use timers on
the right clock, and how to build a simulation that integrates a physical model at a
fixed step and runs a full day in a fraction of a second, with results that do not
depend on how the frames happened to be sliced.

**In this chapter you will learn:**

- what `Time<Real>`, `Time<Virtual>` and `Time<Fixed>` measure, and what the generic
  `Res<Time>` means in `Update` versus `FixedUpdate`
- how the fixed-timestep accumulator decides to run `FixedUpdate` zero, one or many
  times per frame
- how to pause the simulation, change its speed and limit catch-up with `max_delta`
  (including a behavior change in 0.20)
- how to use `Timer`, `Stopwatch`, `on_timer` and related run conditions on the right
  clock, and where delayed commands fit
- how to integrate a model with the explicit Euler method at a fixed step, and how to
  pick the step
- how to run faster than real time, deterministically, with
  `TimeUpdateStrategy::ManualDuration` and a non-sleeping runner

## Three clocks

All clocks in Bevy are values of one generic type, `Time<T>`. The struct stores the
`delta` (how much the clock advanced in its last update) and `elapsed` (how much it
advanced in total), both as exact `Duration`s with nanosecond resolution, plus a
*context* `T` with clock-specific data. `TimePlugin` (part of both `MinimalPlugins` and
`DefaultPlugins`) inserts three of them as resources:

| Clock           | Advances by                                   | Paused / scaled? | Use it for                           |
|-----------------|-----------------------------------------------|------------------|--------------------------------------|
| `Time<Real>`    | wall-clock time between frames                | never            | UI animations, profiling, timeouts   |
| `Time<Virtual>` | real delta × speed, clamped to `max_delta`    | yes              | everything that follows "model time" per frame |
| `Time<Fixed>`   | exactly one `timestep` per fixed iteration    | follows virtual  | simulation, physics, control loops   |

The update happens in the `First` schedule, in a system called `time_system`. It
advances `Time<Real>` from the system clock (or from a mocked value, as you will see),
derives the virtual delta from the real one, and then copies the virtual clock into a
fourth resource: the generic `Time`, which is `Time<()>`.

The generic `Time` is what most systems should ask for, because its meaning adapts to
the schedule the system runs in. In `Update` (and every other schedule of the main
loop), `Res<Time>` is a copy of `Time<Virtual>`. While the `FixedMain` schedules run,
Bevy overwrites it with a copy of `Time<Fixed>` before every iteration and restores the
virtual copy afterwards. A system that integrates `velocity * time.delta_secs()` is
therefore correct in both places, which is why the official documentation calls such
systems "ambivalent". Ask for a specific clock only when you mean it: `Res<Time<Real>>`
for anything that must keep running while the simulation is paused, `Res<Time<Fixed>>`
in `Update` when you need the fixed clock's overstep, `ResMut<Time<Virtual>>` to pause
or change the speed.

A few details of the API are worth knowing before you use it:

- `delta()`/`elapsed()` return `Duration`. The `_secs()` variants return `f32`, the
  `_secs_f64()` variants `f64`. For simulation state, prefer `f64`: an `f32` elapsed
  time loses millisecond precision after about four and a half hours.
- `elapsed_secs_wrapped()` returns elapsed time modulo a wrap period (one hour by
  default, see `set_wrap_period`). It is meant for shaders and periodic animations, not
  for models.
- On the very first update, `Time<Real>` has no previous instant to compare against,
  so every clock reports a delta of zero. Code must handle `delta == 0`.

### Custom clocks

Because `Time<T>` is generic over its context, you can add clocks of your own. A typical
non-game example is a *replay clock* that follows the timestamps of a recorded sensor
log, so that the same analysis systems can run on live data (virtual time) and on
recordings (log time); Volume 2, Chapter 17 records and replays the signals of a whole
plant. The context type must implement `Default`; you advance the clock with
`advance_by(delta)` or `advance_to(elapsed)`:

```rust
#[derive(Default)]
struct Replay {
    next_record: usize,
}

fn advance_replay(mut clock: ResMut<Time<Replay>>, log: Res<SensorLog>) {
    let index = clock.context().next_record;
    if let Some(record) = log.records.get(index) {
        clock.advance_to(record.timestamp); // a Duration since the start of the log
        clock.context_mut().next_record += 1;
    }
}
// app.init_resource::<Time<Replay>>().add_systems(First, advance_replay.after(TimeSystems))
```

Systems that care ask for `Res<Time<Replay>>`. You could even copy it into the generic
`Time` with `as_generic()`, but remember that `TimePlugin` overwrites the generic clock
in `First` and around every fixed step.

## The fixed timestep

Most of the time you do not want your model to advance by the frame's delta at all.
You want it to advance in *fixed* steps of, say, 10 ms, whatever the frame rate. If a
frame took 33 ms, the model should take three steps (and carry 3 ms over); if a frame
took 4 ms, it should usually take no step at all. This is the classic fixed-timestep
loop with an accumulator, and it is what the `RunFixedMainLoop` schedule implements
between `PreUpdate` and `Update`:

![Each frame adds the virtual delta to the accumulator; FixedMain runs once per whole timestep it contains.](../images/ch09-fixed-timestep.svg)

The code in `bevy_time` is short enough to read in full. Every frame, the system
`run_fixed_main_schedule` adds the virtual delta to the accumulator (called the
*overstep*), then runs the `FixedMain` schedule while at least one timestep is
available:

```rust
// bevy_time/src/fixed.rs (0.20), slightly abridged
pub fn run_fixed_main_schedule(world: &mut World) {
    let delta = world.resource::<Time<Virtual>>().delta();
    world.resource_mut::<Time<Fixed>>().accumulate_overstep(delta);

    let _ = world.try_schedule_scope(FixedMain, |world, schedule| {
        // expend(): if overstep >= timestep { overstep -= timestep; elapsed += timestep }
        while world.resource_mut::<Time<Fixed>>().expend() {
            *world.resource_mut::<Time>() = world.resource::<Time<Fixed>>().as_generic();
            schedule.run(world);
        }
    });

    *world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();
}
```

`FixedMain` itself runs five schedules in order: `FixedFirst`, `FixedPreUpdate`,
`FixedUpdate`, `FixedPostUpdate` and `FixedLast`. You will almost always use
`FixedUpdate`. Some consequences of this design:

- **`FixedUpdate` can run zero, one or many times per frame.** Systems in it must not
  assume they run every frame, and per-frame systems must not assume a fixed step
  happened.
- **Inside a fixed step, `delta` is always exactly the timestep**, and `elapsed` grows
  by exactly one timestep per iteration. Because these are exact `Duration`s, after
  86,400 steps of one second the elapsed time is exactly 24 hours, not "about".
- **The leftover time stays in the accumulator.** `Time<Fixed>::overstep()` returns it
  as a `Duration`, `overstep_fraction()` as a fraction of the timestep. A renderer uses
  this fraction to interpolate between the last two simulation states so that motion
  looks smooth even when the simulation runs at a lower rate than the display.
- **The default timestep is 64 Hz** (15,625 µs), not 60 Hz. The documentation explains
  why: a power of two converts losslessly to floating point, and it avoids a beat with
  60 Hz monitors where frames alternate between two steps and none. For a simulation,
  choose the step from the physics instead, with `Time::<Fixed>::from_hz(..)`,
  `from_seconds(..)` or `from_duration(..)`, inserted as a resource, or
  `set_timestep(..)` at runtime.
- **Messages survive until fixed systems have seen them.** `TimePlugin` delays the
  rotation of message buffers until at least one `FixedMain` run happened, so a
  message written in `Update` is still readable by a `FixedUpdate` reader on a frame
  where no fixed step ran.

### A laboratory for clocks

The fastest way to build intuition is to watch the clocks frame by frame. The example
`code/examples/examples/ch09_clock_lab.rs` steps an app by hand (as in Chapter 4) and
prints one row per frame. Two systems do the observing:

```rust
fn count_fixed_step(time: Res<Time>, mut probe: ResMut<FixedProbe>) {
    // Inside FixedMain, the generic `Time` is a copy of `Time<Fixed>`.
    probe.steps_this_frame += 1;
    probe.generic_delta_in_fixed = time.delta();
}

fn print_frame(
    real: Res<Time<Real>>,
    virt: Res<Time<Virtual>>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut probe: ResMut<FixedProbe>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    // In Update, the generic `Time` is a copy of `Time<Virtual>`.
    assert_eq!(time.elapsed(), virt.elapsed());
    let fixed_delta = if probe.steps_this_frame > 0 {
        format!(
            "{:>4.0} ms",
            probe.generic_delta_in_fixed.as_secs_f64() * 1e3
        )
    } else {
        "     -".to_string()
    };
    println!(
        "{:>3}  {:>6.2}  {:>6.2}  {:>5.2}  {:>5.1}x  {:>5}  {}  {:>6.2}  {:>4.2}",
        *frame,
        real.elapsed_secs_f64(),
        virt.elapsed_secs_f64(),
        virt.delta_secs_f64(),
        virt.effective_speed_f64(),
        probe.steps_this_frame,
        fixed_delta,
        fixed.elapsed_secs_f64(),
        fixed.overstep_fraction_f64(),
    );
    probe.steps_this_frame = 0;
}
```

The app uses a fixed timestep of 250 ms and mocks the wall clock so that every
`app.update()` pretends exactly 100 ms passed (more on `TimeUpdateStrategy` below):

```rust
let mut app = App::new();
app.add_plugins(MinimalPlugins)
    // Fixed timestep: 250 ms (4 Hz) instead of the default 64 Hz.
    .insert_resource(Time::<Fixed>::from_seconds(0.25))
    // Every app.update() pretends that exactly 100 ms of wall time passed.
    .insert_resource(TimeUpdateStrategy::ManualDuration(WALL_TIME_PER_FRAME))
    .init_resource::<FixedProbe>()
    .add_systems(FixedUpdate, count_fixed_step)
    .add_systems(Update, print_frame);
```

Between batches of frames, the script changes the virtual clock directly through the
`World`, the way a UI button or a remote command would through `ResMut<Time<Virtual>>`:

```rust
let run_frames = |app: &mut App, n: u32| {
    for _ in 0..n {
        app.update();
    }
};
run_frames(&mut app, 6);

println!("-- virtual clock at 2x");
let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
virt.set_relative_speed(2.0);
run_frames(&mut app, 3);

println!("-- virtual clock at 3x (default max_delta = 250 ms)");
let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
virt.set_relative_speed(3.0);
run_frames(&mut app, 2);

println!("-- virtual clock paused");
app.world_mut().resource_mut::<Time<Virtual>>().pause();
run_frames(&mut app, 2);

println!("-- unpaused at 50x, max_delta = 1 s");
let mut virt = app.world_mut().resource_mut::<Time<Virtual>>();
virt.unpause();
virt.set_relative_speed(50.0);
virt.set_max_delta(Duration::from_secs(1));
run_frames(&mut app, 2);
```

```text
frame  real   virtual  v.dt  speed  steps  Time in   fixed  over-
        [s]     [s]     [s]           Fixed     [s]   step
  1    0.00    0.00   0.00    1.0x      0       -    0.00  0.00
  2    0.10    0.10   0.10    1.0x      0       -    0.00  0.40
  3    0.20    0.20   0.10    1.0x      0       -    0.00  0.80
  4    0.30    0.30   0.10    1.0x      1   250 ms    0.25  0.20
  5    0.40    0.40   0.10    1.0x      0       -    0.25  0.60
  6    0.50    0.50   0.10    1.0x      1   250 ms    0.50  0.00
-- virtual clock at 2x
  7    0.60    0.70   0.20    2.0x      0       -    0.50  0.80
  8    0.70    0.90   0.20    2.0x      1   250 ms    0.75  0.60
  9    0.80    1.10   0.20    2.0x      1   250 ms    1.00  0.40
-- virtual clock at 3x (default max_delta = 250 ms)
 10    0.90    1.35   0.25    2.5x      1   250 ms    1.25  0.40
 11    1.00    1.60   0.25    2.5x      1   250 ms    1.50  0.40
-- virtual clock paused
 12    1.10    1.60   0.00    0.0x      0       -    1.50  0.40
 13    1.20    1.60   0.00    0.0x      0       -    1.50  0.40
-- unpaused at 50x, max_delta = 1 s
 14    1.30    2.60   1.00   10.0x      4   250 ms    2.50  0.40
 15    1.40    3.60   1.00   10.0x      4   250 ms    3.50  0.40
```

Read the table row by row:

- **Frame 1** reports zeros everywhere: the first update has no previous instant, so
  even the mocked real clock has a zero delta.
- **Frames 2 to 6** run at normal speed. The virtual clock follows the real one, 100 ms
  per frame, and the accumulator fills up: 0.4, then 0.8 of a step. In frame 4 it holds
  1.2 steps, so `FixedUpdate` runs once and 0.2 of a step (50 ms) is carried over. With
  10 frames per second and 4 fixed steps per second, `FixedUpdate` runs in two frames
  out of five, never in between. The "Time in Fixed" column shows what `Res<Time>`
  reported *inside* `FixedUpdate`: always exactly 250 ms. In `Update`, the same
  `Res<Time>` equals the virtual clock (the `assert_eq!` in `print_frame` checks it on
  every frame).
- **At 2×**, every frame adds 200 ms of virtual time, and a step runs in two frames out
  of three.
- **At 3×**, each frame should add 300 ms, but the virtual delta is 250 ms and the
  effective speed is 2.5×: the default `max_delta` of 250 ms caps it. You will meet
  this limit again below.
- **While paused**, real time keeps advancing, virtual time stands still, and no fixed
  step runs. Note that the accumulator keeps its 0.4 of a step: a pause freezes the
  fixed loop, it does not reset it.
- **At 50× with `max_delta` raised to 1 s**, a frame would need 5 s of virtual time but
  gets 1 s, so the effective speed is 10×, and `FixedUpdate` runs four times in a row
  within the same frame, while `Update` runs once.

In every row, the fixed clock lags the virtual clock by exactly the overstep: in frame
15, 3.60 s of virtual time minus 0.4 × 250 ms of overstep is the 3.50 s of fixed time.
Simulation time and frame time are decoupled, but never more than one step apart.

## Pausing, speeding up and `max_delta`

`Time<Virtual>` is the clock you control. Its methods:

- `pause()`, `unpause()`, `toggle()`, `is_paused()`. While paused, the virtual delta is
  zero, `elapsed` does not grow, and therefore `FixedUpdate` does not run at all.
  `Update` keeps running every frame, so your user interface stays responsive. Note
  that `pause()` affects the *next* update; `was_paused()` tells you whether the
  current frame was paused.
- `set_relative_speed(f32)` / `set_relative_speed_f64(f64)`: 2.0 runs the model twice
  as fast as the wall clock, 0.1 in slow motion. `relative_speed()` returns the
  requested factor, `effective_speed()` the factor actually applied in this frame
  (zero when paused, lower than requested when clamped).
- `set_max_delta(Duration)`, `max_delta()`: the most virtual time a single frame may
  add, 250 ms by default. You can also create the resource with
  `Time::<Virtual>::from_max_delta(..)`.

The `max_delta` limit exists for two reasons. If the process was suspended (a laptop
lid closed for an hour), you do not want the next frame to simulate an hour of
catch-up. And if each frame takes longer to compute than the time it simulates, an
unlimited accumulator grows every frame: more fixed steps, longer frames, more steps,
the infamous *death spiral*. With the limit, the simulation falls behind real time
gracefully instead of freezing, and recovers when the load drops.

> [!IMPORTANT]
> **Changed in 0.20:** `max_delta` is applied *after* the relative speed. In 0.19 a
> 16 ms frame at 1000× speed added 16 s of virtual time; in 0.20 it adds at most
> `max_delta` (250 ms by default), and `effective_speed()` reports the factor actually
> achieved. If you fast-forward with `set_relative_speed`, raise `max_delta` to match,
> or your speed-up will silently cap at about 15× at 60 frames per second.

## Timers and stopwatches

Systems often need to do something "every 30 minutes" or "for 60 seconds". Bevy's
`Timer` and `Stopwatch` are small value types for that. They are not tied to any clock:
you advance them yourself with `tick(delta)`, and the delta you pass decides which clock
they follow. A timer ticked with the generic `Time` in `FixedUpdate` follows simulated
time step by step; the same timer ticked with `Time<Real>` follows the wall clock.

- `Timer::from_seconds(secs, mode)` or `Timer::new(duration, mode)`, with
  `TimerMode::Once` or `TimerMode::Repeating`.
- `tick(delta)` advances it and returns `&Self`, so you can write
  `timer.tick(time.delta()).just_finished()`.
- `just_finished()` is true only on the tick that completed the duration;
  `is_finished()` stays true for a finished `Once` timer. A repeating timer wraps
  around, and if one tick spans several periods, `times_finished_this_tick()` tells you
  how many.
- `elapsed()`, `remaining()`, `fraction()`, `fraction_remaining()`, `pause()`,
  `unpause()`, `reset()`, `set_duration()`, `finish()` and `almost_finish()` do what
  their names say.
- `Stopwatch` measures accumulated time: `tick(delta)` adds while unpaused,
  `pause()`/`unpause()` gate it, `elapsed()` reads it, `reset()` clears it.

Neither type is a component or a resource on its own. Wrap them: a `Rack { cure: Timer }`
component per work item, a `Production { cadence: Timer }` resource for a schedule.

For the common case of "run this system periodically", `bevy::time::common_conditions`
provides ready-made run conditions: `on_timer(duration)` and `on_real_timer(duration)`
(repeating), `once_after_delay` and `once_after_real_delay`, `repeating_after_delay`
and `repeating_after_real_delay`, and `paused` (true while the virtual clock is
paused). The non-`real` variants tick their internal timer with `Res<Time>`, so in
`FixedUpdate` they count fixed steps exactly; in `Update` they count virtual time. One
caveat from the documentation: a run condition fires at most once per run of its
schedule, even if the delta covered several periods. Use a `Timer` and
`times_finished_this_tick` (or put the system in `FixedUpdate`) when every period
counts.

Chapter 5 introduced **delayed commands**: `commands.delayed().secs(60.0)` returns a
`Commands` whose commands are applied later. They are stored as entities and checked in
`PreUpdate` against the generic `Time`, which there is the virtual clock. That makes
them convenient for application-level delays ("hide this notification in five
seconds"), but they are frame-granular: a command delayed by 60 s is applied at the
first frame boundary after 60 s of virtual time, which may be in the middle of a batch
of fixed steps. Inside a fixed-step model, use timers ticked in `FixedUpdate` instead,
as the oven example below does for its door.

## Integrating a model at a fixed step

Suppose the state of your model is a vector $x$ that evolves according to
$\dot{x} = f(x, u, t)$, where $u$ are the inputs. The simplest numerical method, the
**explicit (forward) Euler** method, takes a step $h$ as

$$x_{k+1} = x_k + h \, f(x_k, u_k, t_k).$$

It is first-order accurate: halving $h$ roughly halves the global error. For a linear
first-order system with time constant $\tau$ (such as a body cooling toward ambient
temperature), it is stable only if $h < 2\tau$, and it is non-oscillating if
$h < \tau$. In practice you choose $h$ well below the fastest time constant of the
model and check that halving it does not change the answers that matter. If your model
is stiff (time constants spanning many orders of magnitude) or you need high accuracy,
use a better method, such as semi-implicit Euler for mechanical systems or a
Runge–Kutta scheme, but the structure in Bevy stays the same.

What the fixed timestep gives you is that $h$ really is constant, which has three
practical benefits. The stability analysis holds at every step. A discrete controller
(a PI controller is just a difference equation) sees the sampling period it was tuned
for. And the computation becomes **deterministic**: the same sequence of floating-point
operations is performed no matter how the steps were distributed over frames, so two
runs give bit-for-bit identical results. That last property is the foundation for
reproducible experiments (Chapter 11) and for tests (Chapter 14).

To keep it, follow three rules:

1. **Everything that affects the model runs in `FixedUpdate`** and uses the generic
   `Time` (or `Time<Fixed>`). Systems in `Update` may observe the model and send
   commands to it, but not integrate it.
2. **The order of systems inside a step is explicit.** If the controller and the
   integrator are unordered, the scheduler may run them in either order (Chapter 6), and
   the controller may see the new or the old temperature. `.chain()` the model's
   systems.
3. **Inputs from the outside world enter at step boundaries**, through resources or
   messages read by fixed systems, never by peeking at wall-clock time.

## Running faster than real time

A headless simulation usually wants to run as fast as possible. Two independent
mechanisms are involved: who drives the frames, and what the clocks believe.

**The runner.** In a headless app, `ScheduleRunnerPlugin` (part of `MinimalPlugins`)
calls `app.update()` in a loop. Its default mode does not sleep between frames, which
is exactly what a batch job wants. `ScheduleRunnerPlugin::run_loop(wait)` sets a
*minimum* frame duration: the runner sleeps for the remainder if a frame was faster.
`run_loop(Duration::from_secs_f64(1.0 / 60.0))` caps a monitoring server at 60 frames
per second; `run_loop(Duration::ZERO)` states explicitly that it should never sleep.
`ScheduleRunnerPlugin::run_once()` runs a single frame.

**The clock.** A frame that takes 40 µs of CPU time would advance the clocks by
40 µs, so running frames fast does not by itself make simulated time pass fast. The
`TimeUpdateStrategy` resource changes where `Time<Real>` gets its delta from:

- `Automatic` (default): the system clock (or an instant sent by the renderer).
- `ManualDuration(d)`: every frame advances `Time<Real>` by exactly `d`, regardless of
  how long the frame took.
- `ManualInstant(i)`: `Time<Real>` jumps to the instant you set each frame.
- `FixedTimesteps(n)`: every frame advances by `n` fixed timesteps.

With `ManualDuration(Duration::from_secs(60))`, each frame represents a minute of
"wall" time, the virtual clock follows (subject to speed and `max_delta`!), and
`FixedUpdate` runs 60 times per frame at a 1 s step. Note what this means for
`Time<Real>`: it is now a mock, and you must not use it to measure how long the
computation actually took. Use `std::time::Instant` for that.

> [!WARNING]
> `max_delta` applies to manual strategies too. With the default of 250 ms, a 60 s
> `ManualDuration` adds only 0.25 s of virtual time per frame, and your 24-hour run
> silently becomes a 6-minute run. Insert
> `Time::<Virtual>::from_max_delta(...)` with a value at least as large as your frame
> duration.

For interactive tools, the alternative is to keep `Automatic` and offer speed buttons
that call `set_relative_speed` (raising `max_delta` accordingly). The model stays
deterministic, because it only sees fixed steps; only the mapping from wall time to
model time changes.

## Putting it together: the oven controller

The example `code/examples/examples/ch09_oven_controller.rs` simulates a curing oven,
one station of the production line, for 24 hours. Racks of freshly coated parts enter
the oven every 30 minutes during the production shift, cure for 25 or 45 minutes
depending on the product, and leave; a rack is good if its parts reached 170 °C. A PI
controller drives a 30 kW heater to hold the setpoint. From 13:00 to 15:00, one of the
three heating elements fails, and the simulation shows what that costs.

### The model

The plant is a lumped thermal model with one state per body: the oven chamber (air,
walls and fixtures together) and each rack. With heat capacities $C$ in kJ/K and powers
in kW, temperatures change in kelvins per second:

$$C_\text{oven}\,\dot{T}_\text{oven} = P_\text{heater} - UA\,(T_\text{oven} - T_\text{amb}) - \sum_i hA\,(T_\text{oven} - T_i)$$

$$C_i\,\dot{T}_i = hA\,(T_\text{oven} - T_i)$$

The loss coefficient $UA$ increases while the door is open after loading. The
parameters are constants:

```rust
// Plant parameters (power in kW, heat capacity in kJ/K, so dT/dt is in K/s).
const AMBIENT_C: f64 = 20.0;
const OVEN_CAPACITY: f64 = 250.0; // chamber, walls and fixtures
const WALL_UA: f64 = 0.10; // insulation losses, kW per K above ambient
const DOOR_UA: f64 = 0.40; // extra losses while the door is open
const RACK_HA: f64 = 0.08; // convection from oven air into a rack of parts
const HEATER_MAX_KW: f64 = 30.0;
const CURE_MIN_C: f64 = 170.0; // a rack is good if its parts reached this
```

The time constants are what matter for the step size. The oven alone has
$\tau = C/UA = 250/0.1 = 2500$ s; a light rack heats with
$\tau = 35/0.08 \approx 440$ s. The fastest dynamics involve the oven exchanging heat
with the door open and a rack inside, still well above 100 s. A step of 1 s is
therefore far inside the stability limit and accurate enough; the third run below checks
that claim with a 10 s step.

The state lives in components, so the oven is an entity with a `Temperature`, a
`HeatCapacity`, a `Heater` and a `PiController`, and each rack is an entity with its own
`Temperature` and `HeatCapacity`:

```rust
/// The station: one oven with a heater and a controller.
#[derive(Component)]
struct Oven;

/// Lumped temperature of a body, in °C (the oven air or a rack of parts).
#[derive(Component)]
struct Temperature(f64);

/// Heat capacity in kJ/K.
#[derive(Component)]
struct HeatCapacity(f64);

#[derive(Component)]
struct Heater {
    power_kw: f64,
    max_kw: f64,
}

/// A discrete PI controller with anti-windup.
#[derive(Component)]
struct PiController {
    setpoint_c: Option<f64>,
    kp: f64,
    ki: f64,
    integral: f64,
}

/// Present while the door is open; the timer closes it again.
#[derive(Component)]
struct DoorOpen(Timer);

/// A rack of parts curing inside the oven.
#[derive(Component)]
struct Rack {
    cure: Timer,
}
```

### One step of the model

All model systems run in `FixedUpdate`, chained in a fixed order: first the shift
schedule (setpoints and the heater fault), then loading, control, the heat balance,
and the bookkeeping. The shift schedule derives the time of day from the generic clock,
which here is the fixed clock:

```rust
/// Setpoint by time of day, plus a heater fault from 13:00 to 15:00
/// (one of three heating elements fails).
fn shift_schedule(time: Res<Time>, oven: Single<(&mut PiController, &mut Heater)>) {
    // In FixedUpdate, `Time` is the fixed clock: elapsed grows by exactly
    // one timestep per run, independent of frames.
    let hour = time.elapsed_secs_f64() / HOUR;
    let (mut controller, mut heater) = oven.into_inner();
    controller.setpoint_c = match hour {
        h if h < 5.0 => None,         // off overnight
        h if h < 22.0 => Some(180.0), // preheat and production
        _ => Some(80.0),              // standby
    };
    heater.max_kw = if (13.0..15.0).contains(&hour) {
        HEATER_MAX_KW * 2.0 / 3.0
    } else {
        HEATER_MAX_KW
    };
}
```

Loading uses a repeating `Timer` that counts simulated time. The first rack is loaded at
06:10 exactly; after that the timer fires every 30 minutes until 21:10. Each new rack is
an entity with its own cure timer, and loading opens the door for 60 s:

```rust
fn load_racks(
    time: Res<Time>,
    mut production: ResMut<Production>,
    oven: Single<Entity, With<Oven>>,
    mut commands: Commands,
) {
    let now = time.elapsed();
    let due = if now == FIRST_LOAD {
        true
    } else if now > FIRST_LOAD && now <= LAST_LOAD {
        // A repeating timer fires every 30 minutes of *simulated* time.
        production.cadence.tick(time.delta()).just_finished()
    } else {
        false
    };
    if !due {
        return;
    }
    let (_, capacity, cure_s) = PRODUCTS[PLAN[production.loaded % PLAN.len()]];
    production.loaded += 1;
    commands.spawn((
        Rack {
            cure: Timer::from_seconds(cure_s as f32, TimerMode::Once),
        },
        Temperature(AMBIENT_C),
        HeatCapacity(capacity),
    ));
    let door = Timer::from_seconds(60.0, TimerMode::Once);
    commands.entity(*oven).insert(DoorOpen(door));
}
```

The controller is a textbook discrete PI controller with *anti-windup*: while the
heater is saturated and the error keeps pushing in the same direction, the integral
stops growing, so the controller does not overshoot badly once the disturbance is
gone. Note that `dt` is the fixed timestep:

```rust
fn pi_control(
    time: Res<Time>,
    oven: Single<(&Temperature, &mut PiController, &mut Heater)>,
) {
    let dt = time.delta_secs_f64(); // always the fixed timestep here
    let (temperature, mut pi, mut heater) = oven.into_inner();
    let Some(setpoint) = pi.setpoint_c else {
        pi.integral = 0.0;
        heater.power_kw = 0.0;
        return;
    };
    let error = setpoint - temperature.0;
    let unclamped = pi.kp * error + pi.integral;
    // Anti-windup: stop integrating while the output is saturated in the
    // direction the error is pushing.
    let pushing_high = unclamped >= heater.max_kw && error > 0.0;
    let pushing_low = unclamped <= 0.0 && error < 0.0;
    if !(pushing_high || pushing_low) {
        pi.integral += pi.ki * error * dt;
    }
    heater.power_kw = (pi.kp * error + pi.integral).clamp(0.0, heater.max_kw);
}
```

The heat balance is one explicit Euler step. It reads the oven temperature once at the
start, so every rate is computed from the state at time $t_k$, then updates the racks
and the oven. `Without<Oven>` on the rack query makes the two `&mut Temperature`
accesses provably disjoint (Chapter 3):

```rust
/// One explicit Euler step of the heat balance:
/// C dT/dt = P_heater - UA (T - T_ambient) - sum of heat flows into racks.
fn heat_balance(
    time: Res<Time>,
    oven: Single<(&mut Temperature, &HeatCapacity, &Heater, Has<DoorOpen>), With<Oven>>,
    mut racks: Query<(&mut Temperature, &HeatCapacity), (With<Rack>, Without<Oven>)>,
    mut kpis: ResMut<Kpis>,
) {
    let dt = time.delta_secs_f64();
    let (mut oven_temp, oven_capacity, heater, door_open) = oven.into_inner();
    let t_oven = oven_temp.0; // all rates use the state at the start of the step

    let mut into_racks = 0.0;
    for (mut rack_temp, rack_capacity) in &mut racks {
        let q = RACK_HA * (t_oven - rack_temp.0);
        rack_temp.0 += q / rack_capacity.0 * dt;
        into_racks += q;
    }
    let ua = WALL_UA + if door_open { DOOR_UA } else { 0.0 };
    let net_kw = heater.power_kw - ua * (t_oven - AMBIENT_C) - into_racks;
    oven_temp.0 = t_oven + net_kw / oven_capacity.0 * dt;

    kpis.energy_kwh += heater.power_kw * dt / HOUR;
    kpis.min_temp_c = kpis.min_temp_c.min(oven_temp.0);
}
```

The remaining fixed systems tick timers and a stopwatch. A stopwatch measures how long
the oven is more than 15 K away from its setpoint during production, a simple quality
indicator:

```rust
fn close_door(
    time: Res<Time>,
    mut doors: Query<(Entity, &mut DoorOpen)>,
    mut commands: Commands,
) {
    for (oven, mut door) in &mut doors {
        if door.0.tick(time.delta()).just_finished() {
            commands.entity(oven).remove::<DoorOpen>();
        }
    }
}

fn unload_racks(
    time: Res<Time>,
    mut racks: Query<(Entity, &mut Rack, &Temperature)>,
    mut kpis: ResMut<Kpis>,
    mut commands: Commands,
) {
    for (rack, mut state, temperature) in &mut racks {
        if state.cure.tick(time.delta()).just_finished() {
            if temperature.0 >= CURE_MIN_C {
                kpis.good += 1;
            } else {
                kpis.rejected += 1;
            }
            commands.entity(rack).despawn();
        }
    }
}

fn track_off_target(
    time: Res<Time>,
    oven: Single<(&Temperature, &PiController)>,
    mut kpis: ResMut<Kpis>,
) {
    let (temperature, controller) = *oven;
    let hour = time.elapsed_secs_f64() / HOUR;
    let off = controller.setpoint_c.is_some_and(|sp| {
        (6.0..22.0).contains(&hour) && (temperature.0 - sp).abs() > 15.0
    });
    // A stopwatch only accumulates while unpaused.
    if off {
        kpis.off_target.unpause();
    } else {
        kpis.off_target.pause();
    }
    kpis.off_target.tick(time.delta());
}
```

### Reports and the end of the day

The hourly report is a fixed system with the `on_timer` run condition. Because its
`Res<Time>` is the fixed clock, it fires exactly at every full simulated hour,
whatever the frame length:

```rust
fn hourly_report(
    time: Res<Time>,
    oven: Single<(&Temperature, &Heater, &PiController)>,
    racks: Query<(), With<Rack>>,
    mut kpis: ResMut<Kpis>,
) {
    let (temperature, heater, controller) = *oven;
    let setpoint = controller
        .setpoint_c
        .map_or("off".to_string(), |sp| format!("{sp:.0}"));
    let avg_kw = kpis.energy_kwh - kpis.energy_at_last_report; // kWh in 1 h
    println!(
        "{:>5.0}  {:>5}  {:>6.1}  {:>6.1}  {:>5.1} / {:>2.0}  \
         {:>6.1}  {:>5}  {:>4}  {:>4}",
        time.elapsed_secs_f64() / HOUR,
        setpoint,
        temperature.0,
        kpis.min_temp_c,
        avg_kw,
        heater.max_kw,
        kpis.energy_kwh,
        racks.iter().count(),
        kpis.good,
        kpis.rejected,
    );
    kpis.min_temp_c = temperature.0;
    kpis.energy_at_last_report = kpis.energy_kwh;
}
```

The day ends after 86,400 s. With 7 s frames, the last frame would run one fixed
step past midnight, so a run condition on the whole model set stops the model at
exactly 24 hours, and a per-frame system in `Update` prints the summary and exits:

```rust
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
struct OvenModel;

fn before_end_of_day(time: Res<Time>) -> bool {
    time.elapsed() <= END_OF_DAY
}

fn finish_day(
    fixed: Res<Time<Fixed>>,
    frames: Res<FrameCount>,
    oven: Single<&Temperature, With<Oven>>,
    kpis: Res<Kpis>,
    run: Res<RunInfo>,
    mut exit: MessageWriter<AppExit>,
) {
    if fixed.elapsed() < END_OF_DAY {
        return;
    }
    println!(
        "{}: {:>5} frames, oven {:.9} °C, {:.6} kWh, {}/{} racks good, \
         off target {:.1} min, wall {:.2} s",
        run.label,
        frames.0,
        oven.0,
        kpis.energy_kwh,
        kpis.good,
        kpis.good + kpis.rejected,
        kpis.off_target.elapsed_secs_f64() / 60.0,
        run.started.elapsed().as_secs_f64(),
    );
    exit.write(AppExit::Success);
}
```

### Assembling and running the app

```rust
fn run_day(label: &'static str, step_s: f64, frame: Duration, hourly: bool) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
        // The simulation step: Time<Fixed> advances in increments of step_s.
        .insert_resource(Time::<Fixed>::from_seconds(step_s))
        // Each frame pretends `frame` of wall time passed, however long it took.
        .insert_resource(TimeUpdateStrategy::ManualDuration(frame))
        // Allow the virtual clock to advance that much in a single frame.
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(3600)))
        .insert_resource(Production {
            cadence: Timer::from_seconds(1800.0, TimerMode::Repeating),
            loaded: 0,
        })
        .insert_resource(Kpis {
            min_temp_c: AMBIENT_C,
            ..default()
        })
        .insert_resource(RunInfo {
            label,
            started: Instant::now(),
        })
        .add_systems(Startup, spawn_oven)
        .configure_sets(FixedUpdate, OvenModel.run_if(before_end_of_day))
        .add_systems(
            FixedUpdate,
            (
                shift_schedule,
                load_racks,
                pi_control,
                heat_balance,
                close_door,
                unload_racks,
                track_off_target,
            )
                .chain()
                .in_set(OvenModel),
        )
        .add_systems(Update, finish_day);
    single_threaded_fixed_loop(&mut app);

    if hourly {
        // `on_timer` reads `Res<Time>`: inside FixedUpdate that is the fixed
        // clock, so the report fires exactly every 3600 simulated seconds.
        app.add_systems(
            FixedUpdate,
            hourly_report
                .after(OvenModel)
                .run_if(before_end_of_day)
                .run_if(on_timer(Duration::from_secs(3600))),
        );
        println!(" hour     SP  T oven   T min  heater kW  energy  racks  good  rej.");
        println!("          °C      °C      °C   avg / max     kWh  in oven");
    }
    app.run();
}
```

`main` simulates the same day three times: run A with 60 s frames and the hourly table,
run B with 7 s frames, and run C with a coarser 10 s step:

```text
 hour     SP  T oven   T min  heater kW  energy  racks  good  rej.
          °C      °C      °C   avg / max     kWh  in oven
    1    off    20.0    20.0    0.0 / 30     0.0      0     0     0
    2    off    20.0    20.0    0.0 / 30     0.0      0     0     0
    3    off    20.0    20.0    0.0 / 30     0.0      0     0     0
    4    off    20.0    20.0    0.0 / 30     0.0      0     0     0
    5    180    20.1    20.0    0.0 / 30     0.0      0     0     0
    6    180   180.0    20.1   23.3 / 30    23.4      0     0     0
    7    180   181.0   165.5   20.9 / 30    44.2      1     1     0
    8    180   181.3   165.9   21.9 / 30    66.2      1     3     0
    9    180   181.3   166.0   21.9 / 30    88.1      1     5     0
   10    180   180.9   165.9   21.5 / 30   109.5      1     7     0
   11    180   180.9   166.0   21.9 / 30   131.5      1     9     0
   12    180   181.0   166.0   21.3 / 30   152.8      1    11     0
   13    180   181.3   165.9   21.9 / 20   174.7      1    13     0
   14    180   168.1   156.7   19.4 / 20   194.0      1    14     1
   15    180   165.7   160.2   20.0 / 30   214.0      1    14     3
   16    180   180.9   165.7   23.1 / 30   237.1      1    16     3
   17    180   181.0   166.0   21.3 / 30   258.4      1    18     3
   18    180   181.3   165.9   21.9 / 30   280.3      1    20     3
   19    180   181.3   166.0   21.9 / 30   302.2      1    22     3
   20    180   180.9   165.9   21.5 / 30   323.7      1    24     3
   21    180   180.9   166.0   21.9 / 30   345.6      1    26     3
   22     80   180.0   166.1   18.9 / 30   364.5      0    28     3
   23     80    80.1    80.1    2.0 / 30   366.4      0    28     3
   24     80    80.0    80.0    6.0 / 30   372.4      0    28     3
A  dt=1 s,  60 s/frame:  1440 frames, oven 80.000002654 °C, 372.411723 kWh, 28/31 racks good, off target 64.1 min, wall 0.24 s
B  dt=1 s,   7 s/frame: 12343 frames, oven 80.000002654 °C, 372.411723 kWh, 28/31 racks good, off target 64.1 min, wall 0.69 s
C  dt=10 s, 60 s/frame:  1440 frames, oven 80.000004226 °C, 372.441557 kWh, 28/31 racks good, off target 64.8 min, wall 0.07 s
```

The table tells the story of the day:

- **Night and preheat.** The heater is off until 05:00. The 05:00 row still shows
  20.1 °C because the setpoint has only just switched on. During the following hour the
  controller drives the heater at its 30 kW limit, then backs off as the oven
  approaches 180 °C: 23.3 kW on average, 23.4 kWh.
- **Production.** From 06:10 a rack enters every 30 minutes. The "T min" column shows
  what each loading costs: the open door and a cold rack pull the oven down to about
  166 °C, and the controller brings it back. Holding temperature takes about 21–22 kW
  on average: 16 kW of insulation losses at 180 °C, plus heating the parts, plus the
  door. The hourly rows from 08:00 on look almost identical because the process is
  periodic, a good sign that the controller is well behaved.
- **The heater fault.** From 13:00 the heater can deliver only 20 kW, less than the
  oven needs. The temperature sags (156.7 °C at worst), three racks fail to reach
  170 °C, and the stopwatch accumulates 64 minutes far from the setpoint. When the
  fault clears at 15:00, the heater works at up to its full 30 kW (23.1 kW on average
  over the hour) and the anti-windup keeps the recovery free of overshoot: the next
  rows are back at 181 °C.
- **Standby.** At 22:00 the setpoint drops to 80 °C. The heater stays almost off while
  the oven cools, then holds 80 °C with 6 kW (0.1 kW/K × 60 K).

The three summary lines are the real point of the example. Runs A and B differ only in
how the day was sliced into frames, 1,440 frames of 60 s versus 12,343 frames of 7 s
(the frame counter starts at zero, and the very first frame has a zero delta). Their
results agree to every printed digit, because the model performed exactly the same
86,400 fixed steps in the same order. That is the determinism the fixed timestep buys.
Run C uses a ten times coarser step: the energy changes in the fifth significant
digit and the final temperature in the eighth, the off-target time changes by less than a minute (the
stopwatch now advances in 10 s increments), and the count of good racks is unchanged.
For this model, a 1 s step is comfortably accurate and even 10 s would do; you can
check such claims cheaply because the step is a parameter and the runs are reproducible.

The wall-clock times (measured with `Instant`, not with the mocked `Time<Real>`) vary
from run to run and machine to machine, but a simulated day takes a fraction of a
second. Run B is slower than A even though it computes the same steps, because every
frame costs the overhead of running the whole main schedule (`First`, `PreUpdate`,
`Update`, ...): longer frames amortize that overhead over more fixed steps.

One configuration line has a surprisingly large effect on these numbers:

```rust
/// The model is a strict chain of tiny systems, so parallelism cannot help,
/// while the multi-threaded executor's fixed cost per schedule run would be
/// paid by every schedule in `FixedMain`, 86,400 times per simulated day.
fn single_threaded_fixed_loop(app: &mut App) {
    let labels = app
        .world()
        .resource::<FixedMainScheduleOrder>()
        .labels
        .clone();
    for label in labels {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
}
```

By default, every schedule uses the multi-threaded executor, which pays a fixed cost
on each run to dispatch systems to worker threads and wait for them. For an app
running 60 frames per second that cost is negligible; for a simulation that runs the
`FixedMain` schedules 86,400 times per day, it dominates. On the machine used for this
book, run A took about 10 s with the default executor and 0.2–0.4 s with the
single-threaded one. Measure before you parallelize: a chain of systems that each touch
a handful of entities has no parallelism to exploit. Chapter 12 returns to this
trade-off for models that do have heavy, parallel work.

## Common pitfalls

- **Integrating in `Update` with the frame delta.** It works on your machine and fails
  on a slower one. Put models in `FixedUpdate`.
- **Assuming one fixed step per frame.** Per-frame logic in `FixedUpdate` (reading
  input, drawing, logging "per frame") runs zero or several times. Per-step logic in
  `Update` (integrating, ticking simulation timers) runs at the wrong rate.
- **Forgetting `max_delta`.** Fast-forwarding through `set_relative_speed` or a manual
  strategy is capped by `max_delta` (250 ms per frame by default), and since 0.20 the
  cap applies after the speed factor.
- **Measuring performance with `Time<Real>` under a manual strategy.** It is a mock.
  Use `std::time::Instant`.
- **Using `f32` for elapsed simulation time.** After a day of seconds, `f32` resolves
  only a few milliseconds. Keep `Duration` or `f64`.
- **Ticking a timer on the wrong clock.** A timer ticked with `Time<Real>` keeps running
  while the simulation is paused; one ticked in `Update` with the virtual clock is
  frame-granular. Decide which time the timer measures.
- **Unordered model systems.** If two systems in a step read and write the same state
  without an order, results can depend on scheduling. Chain them.

## Summary

- `Time<Real>` follows the wall clock, `Time<Virtual>` follows it with pause, speed and
  `max_delta`, and `Time<Fixed>` advances in exact timesteps, driven by the virtual
  clock.
- `Res<Time>` is the virtual clock in `Update` and the fixed clock inside `FixedMain`;
  write systems against it unless you need a specific clock.
- The fixed loop accumulates virtual time and runs `FixedMain` once per whole timestep;
  the remainder is the overstep. `FixedUpdate` may run zero, one or many times per frame.
- Pause and speed are properties of the virtual clock; `max_delta` bounds catch-up and,
  since 0.20, is applied after the speed factor.
- `Timer` and `Stopwatch` follow whatever clock you tick them with; `on_timer` and
  friends tick with `Res<Time>`. Delayed commands are frame-granular.
- A fixed step makes explicit integration stable and the simulation deterministic,
  independent of frame timing.
- To run faster than real time, use a runner that does not sleep and a manual
  `TimeUpdateStrategy`, and raise `max_delta`.

## Exercises

1. **Interpolated display.** Add an `Update` system to the clock lab that prints
   `overstep_fraction` alongside a value interpolated linearly between the last two
   fixed-step states of a counter. *Hint:* store the previous and current state in a
   resource updated by the fixed system.
2. **Halve the step.** Run the oven with a 0.5 s step and compare the energy and final
   temperature with runs A and C. Estimate the order of convergence. *Hint:* for a
   first-order method, the error should roughly halve when the step halves.
3. **Real-time dashboard speed.** Switch the oven example to
   `TimeUpdateStrategy::Automatic` and `set_relative_speed(3600.0)`, so a simulated hour
   takes a real second. What must you change for this to work, and how many fixed steps
   run per frame? *Hint:* `max_delta`, and remember that the wall clock now decides the
   frame length.
4. **Tune the controller.** Try `kp = 4.0` and `ki = 0.01`, then disable the
   anti-windup. Compare the minimum temperatures and the number of rejected racks.
   *Hint:* watch the hours right after the heater fault ends.
5. **Night setback with a timer.** Replace the time-of-day `match` in `shift_schedule`
   with `Timer`s that switch the setpoint at 05:00 and 22:00. Which version is easier
   to test? *Hint:* think about what happens if the simulation starts at 12:00.
