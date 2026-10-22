# Signals in the ECS

A production line is full of signals. A light barrier at the end of a belt switches
when a part interrupts it; an encoder counts the turns of a drive; a temperature probe
reports the oven every second; a heater switches on when the controller tells it to.
Some of these are *sensors*, which report what the plant is doing, and some are
*actuators*, which change it. A Bevy application in a laboratory or a plant spends much
of its life reading the first kind and, carefully, writing the second.

There are two ways a Bevy application meets them. In a simulation, sensors and
actuators are part of the model: a thin collider plays the light barrier, a motor in a
joint plays the drive. In a monitoring tool, a test bench or an operator panel, they are
real devices outside the process, reached through a protocol or a driver. It is
tempting to build these as two separate programs. This chapter builds one model for
both, so that the rest of the application cannot tell where a value came from. That
single decision is what later lets one twin run against the real plant, against itself,
or against yesterday's recording (Chapters 17 and 19).

The chapter needs only one new ecosystem crate, `uom`, and only to try it and decide
against it. It uses what Volume 1 taught: components and relationships to describe the
signals, messages and observers for their events, the fixed timestep for their clock,
channels to bring values in from other threads, and egui for a panel. What is new is the
discipline: timestamps that belong to the device, values that can be *bad*, commands
that are not done until the device says so. The result is a crate, `twin2-signals`, that
the rest of the volume builds on, from the simulated sensors of Part II to the
protocols, boards and recordings of Part III.

**In this chapter you will learn:**

- why simulated and real sensors should look the same to the rest of an application
- how to model sensors and actuators as entities with readings, commands, feedback and
  quality, placed in the plant with relationships
- how a *source* (simulation, recording or device) plugs in behind those entities, and
  how one component switches it
- how to bring device data into the ECS without blocking a frame, and in which order
- why a reading keeps the device's timestamp, and how to map a device's clock
- how to give simulated sensors the imperfections of real ones, reproducibly
- what a Bevy application should never do with real actuators

## Two kinds of sensor

Picture the light barrier at the end of a belt. In the physical mode of the twin
(Chapter 8), it is a thin sensor collider at the right place: when a part's collider
overlaps it, Avian, the physics engine of Part II, reports the contact, and the barrier
is "interrupted". In the plant, it is a photoelectric switch wired to an input of a PLC,
which publishes its state on the network. The control logic of the line does not care
which of the two it is talking to. It wants to know one thing: *is the barrier
interrupted, since when, and can I trust that answer?*

That question is the model of this chapter. A sensor has a value, a time at which the
value was true, and a quality. An actuator has a command, the feedback that confirms
it, and a state between the two. Whether a physics engine, a network client or a file
produces the values is a separate concern, handled by a **source**.

The code is in two crates. `code/crates/twin2-signals` is the signal layer, part of the
twin's version 2 and generic enough for any application: it knows nothing about
stations or lines. `code/crates/ch06-signals` holds the chapter's programs and a small
plant to run them on, a belt that carries parts through a curing oven:

```toml
{{#include ../../code/crates/ch06-signals/Cargo.toml:crates}}
```

## Sensors and actuators as entities

### One type for every value

The first decision is the type of a value. A light barrier is a `bool`, a temperature
an `f64`, and Rust invites a generic `Reading<T>`. It fits a signal you know at compile
time, and fights everything that handles *all* signals: a panel that lists them, a
recorder that logs them, a server that publishes them (Chapter 13). Each of those would
need a query per value type, and the tag map, a file, could not decide at run time
which type a signal has. Industrial protocols made the same choice long ago: an OPC UA
value is a variant, a Modbus register is a number whose meaning the configuration
supplies. So the layer uses one enum, the first of the model's types in
`code/crates/twin2-signals/src/model.rs`:

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:value}}
```

Two variants are enough for supervisory signals. An encoder count is a number like any
other (an `f64` holds integers exactly up to $2^{53}$), and a station's state becomes
several binary signals, as it would on a PLC's inputs. The price of the enum is a
`match` or an `as_number()` where a value is used, and a type mismatch found at run
time, when a sample does not fit its signal, rather than at compile time.

### What the tag map says, and what was measured

A signal's description, from the tag map, is a component:

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:signal}}
```

The unit is a string, scaling turns a device's raw value into engineering units, and the
other fields drive the behavior of the sections that follow: `period_s` the staleness
check, `timeout_s` commands, `deadband`, `low` and `high` the limits. A signal without a
period reports only when it changes, as a light barrier on a fieldbus usually does.

`Signal` is *immutable*. Sources need to find the entity behind a recorded tag or a
device address, so the layer keeps an index, and Volume 1, Chapters 7 and 8 showed the
one way an index keyed by component values never drifts: make the component
immutable, so that every change is a new insert, and maintain the index from its
`on_insert` and `on_discard` hooks:

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:index}}
```

Whoever spawns a signal, despawns it, or replaces its description, the index follows.

The measurement itself is a second component, the latest reading:

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:reading}}
```

Two times, and the difference matters enough for a section of its own ("Two clocks").
The quality follows OPC UA, whose status codes are the industry's answer to "can I
trust this value?": the two highest bits of every status code say good, uncertain or
bad, and the rest says why.

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:quality}}
```

The causes map onto OPC UA's codes, which a server can report as they are (Chapter
13). A reading that has not arrived yet is not zero: it is `Bad(NoValue)`, and the
layer creates every reading that way. Even a value of the right type has no meaning
without its quality; the worst display in a control room is a confident last value
from a sensor that died ten minutes ago.

### Commands and feedback

An actuator is a signal too, with a reading that holds its *feedback*: the speed the
drive reports, the state of the contactor behind a heater. On top of that it carries
the command the application wants:

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:command}}
```

> [!NOTE]
> The component is called `ActuatorCommand` and not `Command` because Bevy's prelude
> already exports a `Command`: the trait behind `Commands`. A crate whose prelude
> exported its own `Command` would make every `use bevy::prelude::*` next to it
> ambiguous, as the first build of this crate found out.

The states are a small state machine, and the section "Commands and their feedback"
walks through it. The rule behind it fits on one line: **a command has not taken
effect until the feedback says so.**

### Placing signals with relationships

Two relationships (Volume 1, Chapter 8) place a signal: on the equipment it belongs to,
and behind the source that feeds it.

```rust
{{#include ../../code/crates/twin2-signals/src/model.rs:relationships}}
```

`MountedOn` answers "all sensors of oven 2" with a query instead of string matching,
and `linked_spawn` removes a station's signals with the station when the twin rebuilds
its line (Chapter 1). `FedBy` is the more interesting one. A relationship holds one
target, so **exactly one source feeds each signal**, by construction, and switching a
signal from the simulation to a recording is one insert of `FedBy(replay)`. A source
finds its signals through `Feeds`.

![A signal entity is mounted on its equipment and fed by exactly one source: the simulation, a replay, or a device link.](../images/ch06-signal-entities.svg)

### Events

What happens to signals is announced as entity events (Volume 1, Chapter 7), defined
in `twin2-signals/src/layer.rs` with the systems that trigger them:

```rust
{{#include ../../code/crates/twin2-signals/src/layer.rs:events}}
```

An edge of a binary signal and a limit crossed by a number are what control logic
reacts to; a change of quality and a command's progress are what an operator panel and
an alarm list show. As entity events they serve both kinds of listener: an observer on
one signal ("when *this* barrier is interrupted") and a global observer that logs them
all. The section "Applying samples" explains why edges are found per sample and not
with change detection.

## The tag map

Chapter 1 loaded the twin's tag map as a CSV asset, with five columns: `tag`,
`station`, `kind`, `unit` and `address`. The signal layer needs more about each signal,
and adds seven optional columns (`twin2-signals/src/tags.rs`):

```rust
{{#include ../../code/crates/twin2-signals/src/tags.rs:tag_row}}
```

Every new column is an `Option`, so an empty cell means "not set", and a file with
only Chapter 1's five columns still parses: serde treats a missing column like an
empty one, which a test in `src/tags.rs` checks. The chapter's cell has six signals,
in `assets/cell.tags.csv` of the chapter's crate:

```text
{{#include ../../code/crates/ch06-signals/assets/cell.tags.csv}}
```

Read a line or two. The barriers have no period: they report changes. The oven's
transmitter sends tenths of a degree (`scale` 0.1) once a second, and its high limit is
200 °C with a deadband of 1 K. The drive's command and feedback are speeds in m/s, the
heater's are on and off, and each actuator has a `timeout_s` for its feedback. The
addresses are Modbus-style, as in Chapter 1; to the layer they are opaque strings,
unique in the plant, and Chapter 13 gives them meaning.

`TagMap::new` checks the rows the way Chapter 1 checked the line: every problem at once,
with the line of the file. Unique tags and addresses, positive periods, `low` below
`high`, no scaling or limits on a binary signal, and a timeout for every actuator,
because a command without one could wait for its feedback forever. Then
`spawn_signals` creates the entities:

```rust
{{#include ../../code/crates/twin2-signals/src/tags.rs:spawn_signals}}
```

Equipment is found by name through a closure, so the layer stays ignorant of what a
station is. The cell's plugin (`src/cell.rs` in the chapter's crate) loads the file as
an asset with `bevy_common_assets`' `CsvAssetPlugin`, which `TagMapPlugin` registers
for `*.tags.csv`, and keeps the virtual clock paused until it has arrived, so every run
starts at simulated time zero. Then, in `spawn_cell`, it checks the map and builds the
cell, its source and its signals:

```rust
{{#include ../../code/crates/ch06-signals/src/cell.rs:cell_signals}}
```

The rest of `spawn_cell` looks up the six entities by tag into a `CellSignals`
resource, and attaches an *entity* observer to the oven's signal with
`commands.entity(signals.oven_temp).observe(watch_oven_limit)`: the controller's
over-temperature alarm listens to that one signal's limits, not to every limit in the
plant.

### Units: a trial of `uom`

The plan of this series left one question open: should units travel as strings, or be
typed with `uom`, the crate for dimensional analysis in Rust? `uom` 0.38 represents
every quantity as its own type, `Velocity`, `Length`, `ThermodynamicTemperature`, and
checks dimensions at compile time. The program `examples/ch06_units.rs` tries it on the
cell's quantities:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_units.rs:typed}}
```

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_units.rs:parse}}
```

```sh
cargo run -p ch06-signals --example ch06_units
```

```text
0.498 m/s for 6 s: 2988 mm
182.3 °C + 10.0 K = 192.3 °C = 378.1 °F
margin: 10.0 K
              182.3 °C -> 455.45 K
 182.3 degrees Celsius -> 455.45 K
            182.3 degC -> UnknownUnit
```

Inside a model, `uom` does what it promises. A speed times a time is a length, units
convert without a factor in sight, and a temperature is a point on a scale, which you
can shift by an interval but not add to another temperature. Adding a speed to a length
does not compile, with a message in type-level integers (`expected NInt<UInt<UTerm,
B1>>, found Z0`), and even the difference of two temperatures does not compile in this
version: it goes through plain numbers, as the listing shows.

The decisive lines are the last three. A quantity parses from text only when its type
is already known at compile time, and only in `uom`'s own spellings: `°C` and `degrees
Celsius`, not the ASCII `degC` that tag maps and PLC tools write. A tag map is data. Its
unit column decides at run time what a signal measures, and a layer that handles every
signal through one query cannot have one Rust type per quantity. So **the signal layer
carries values as numbers in the engineering unit the tag map names**, scales them at
the boundary, and leaves `uom` to model code, where the quantities are known when the
code is written. The cell's model is small enough to do without it, with the unit in
every name (`oven_c`, `belt_speed`), the convention of Chapter 1's files.

## The I/O boundary

Devices are slow, blocking or asynchronous, simulations step, recordings play back.
Somewhere all of them must meet the entities above, in a fixed order, once per step.
That place is five system sets, defined with the plugin in `twin2-signals/src/lib.rs`:

```rust
{{#include ../../code/crates/twin2-signals/src/lib.rs:signal_systems}}
```

```rust
{{#include ../../code/crates/twin2-signals/src/lib.rs:plugin}}
```

The order is a PLC's scan cycle: read the inputs, run the program, write the outputs.
Sources deliver samples in `Acquire`. The layer applies and judges them in `Evaluate`.
Control logic sees a consistent picture in `Control`: every reading of this step, and
nothing from the next one. Sources take the commands in `Dispatch`, and `Publish` is
the point where readings and commands describe one instant, which is what a recorder
(Chapter 17) and a protocol server's process image (Chapter 13) need. A simulated plant
steps *before* `Acquire`, so that the sensors measure the plant as it is at the end of
its step; the cell orders its model with `plant_step.before(SignalSystems::Acquire)`.

![One step of the signal schedule: the model steps, sources deliver samples, the layer evaluates them and announces events, control logic writes commands, sources dispatch them, and the step is published. A device's values arrive through Chapter 5's channels, drained in PreUpdate.](../images/ch06-boundary.svg)

The sets run in `FixedUpdate` by default, in the simulation's fixed steps (Volume 1,
Chapter 9). An application that only follows devices can run them once per frame
instead, with `SignalsPlugin::in_schedule(Update)`, as the device example below does.

### Applying samples

Every source delivers the same thing, a `Sample`, as a Bevy message:

```rust
{{#include ../../code/crates/twin2-signals/src/layer.rs:sample}}
```

A message rather than a direct write, for two reasons: the layer is the only writer of
readings, so its rules hold whatever the source, and other systems can read the same
stream with their own cursor (Volume 1, Chapter 7), as the recorder does. The layer
applies them in the first system of `Evaluate`:

```rust
{{#include ../../code/crates/twin2-signals/src/layer.rs:apply_samples}}
```

Three decisions are in this function. A sample of the wrong kind is rejected with a
warning, the run-time price of the value enum. A sample older than the current reading,
by device time, never replaces it: readings that arrive out of order happen on any
network with more than one path, and the newest *fact* wins, not the newest *message*.
And edges and limits are found per sample. Change detection (`Changed<Reading>`) would
see one change per step, so a part that interrupts a barrier and clears it within one
step would leave no trace; the test `edges_and_limits_are_detected_per_sample_not_per_step`
in `tests/layer.rs` delivers exactly that and gets both edges. The limit logic in
`check_limits` uses the deadband as hysteresis: a temperature above 200 °C is back below
the limit only under 199 °C, so noise around the limit does not raise a stream of
alarms.

## Two clocks

A sensor samples at its own rate, and your application runs frames at another. A
temperature transmitter that reports once a second and a light barrier that switches
within a millisecond both end up in an application running sixty frames per second, or
twenty fixed steps per second in the cell. Stamp each reading with the frame in which
it arrived, and every plot is wrong by up to a frame, delays disappear, and two signals
that changed in a known order can appear to change together.

The rule is simple: **a reading keeps the time at which its value was true.** The frame
decides when you *look* at the value, not when it was true. Plots, recordings and any
logic that compares signals use that time, `at_s`; `arrived_s` records when the
application learned it. The cell's temperature transmitter filters its signal and
reports half a second late, and its readings show it:

```text
 12.50  cell.oven_temp      143.20 degC at  12.00 s, arrived  12.50 s, good
```

Both times are on the application's timeline: simulated time in the twin, time since
start in a monitoring tool. The layer reads that timeline from one resource,
`SignalClock`, which follows the generic `Time` of the signal schedule unless the
application clears its `follow_time` flag and writes `now_s` itself, as a model that
keeps a clock of its own must (Chapter 3 gave the twin's line such a clock, so that a
loaded scenario resumes at its saved time). A simulated sensor stamps its samples with
that time. A device has a clock of its own, and the device source
(`twin2-signals/src/device.rs`) maps it:

```rust
{{#include ../../code/crates/twin2-signals/src/device.rs:clock}}
```

The offset between the two clocks is learned from the samples. Each sample says "device
time $d$ arrived at application time $a$", so the offset is at most $a - d$, and the
fastest delivery bounds it best: the minimum over all samples. No mapped reading can
then claim to come from the future. The same mechanism works for an ESP32 that counts
microseconds since boot (Chapter 14) and for an OPC UA server that stamps values in UTC
(Chapter 13). When a device restarts, its clock starts again: the driver reports the
restart (`DeviceUpdate::Restarted`), or the connection drops, and either resets the
clock, so learning starts again. A device time earlier than the last one proves nothing
by itself: samples overtake each other on the network, and the points of one device
carry their own measurement times. A device without a clock, such as most Modbus
devices, gets its values stamped on arrival (`device_time_s: None`). The mapping keeps
the smallest delivery delay it has seen, a few milliseconds on a local network, and a
device clock that drifts slowly against the host's defeats a plain minimum (Exercise 2).

## Quality, staleness and lost links

A reading's quality comes with its sample, and then it can only get worse until the
next sample arrives. Two things make it worse: silence, and a source that has lost its
device.

```rust
{{#include ../../code/crates/twin2-signals/src/layer.rs:judge_quality}}
```

**Staleness** applies to signals with a period. More than two periods without an update
make a reading uncertain, more than five make it bad (`SignalSettings` holds the
multiples). Silence is measured from the *arrival* of the last sample, not from its
device time: a transmitter that is always half a second late is not stale, only late.
A single lost sample is tolerated; two in a row are not.

**Link state** applies to signals fed by a `twin2-io` link (Chapter 5). While the link
reconnects, its readings are uncertain; once it is lost, they are bad. The layer reads
the link's `LinkStatus` here, in `Evaluate`, after the step's samples were applied,
rather than reacting to `LinkStateChanged` with an observer. Chapter 5 drains values
before it applies link states so that the newest fact about a link wins; an observer
that marked readings bad the moment the link dropped could be followed, in the same
step, by a sample from just before the drop, which would make the reading good again.
Judging after applying keeps that order, and the quality, once lowered, stays lowered
until a new sample arrives. When both apply in the same step, the link's cause is
reported, since a lost link explains a silent signal; once a reading is bad, its first
cause stays.

Notice what neither check can catch: a *stuck* sensor. It keeps reporting, on time,
with good quality, a value that no longer changes. Quality describes the delivery, not
the physics; catching a frozen value takes knowledge of the plant (a temperature that
cannot stay constant while the heater runs), which belongs to the application.

## Commands and their feedback

A command goes through the states of `CommandState`:

![A command is set by the application, sent by its source, perhaps acknowledged by the device, and confirmed when the feedback shows the commanded value. It fails if it cannot be sent or the device refuses it, and times out if the feedback does not confirm it in time. A new value, or a resend, starts again at Pending.](../images/ch06-command-states.svg)

The application only ever calls `set`, or `resend` to retry (below). The source moves
the command to `Sent` (or `Failed`) in `Dispatch`, a device may acknowledge it, and the
layer decides the rest:

```rust
{{#include ../../code/crates/twin2-signals/src/layer.rs:check_commands}}
```

*Acknowledged* and *confirmed* are different facts. An acknowledgment says the device
received the command; the feedback says the actuator did it. A drive acknowledges a
speed setpoint at once and reaches it seconds later, and a heater whose contactor has
welded shut acknowledges "off" and stays on. Numbers are confirmed within the deadband,
so a drive whose speed ripples by a millimeter per second still confirms its setpoint.
Only feedback measured after the command went out counts: a reading from before it
cannot show the command's effect, and a heater switched on, off and on again would
otherwise be confirmed "on" by a reading taken before it ever went off.

`set` does nothing when the value is already commanded, whatever became of it. A
controller can therefore express its intent every step ("the heater should be off")
without sending a command every step, and a timed-out command is not retried behind
the operator's back. A retry is a decision, made with `resend`, which the device source
also uses after a reconnect: the device may have restarted, or someone may have changed
its state meanwhile, so the application sends its intent again, as Chapter 5's oven
example did with its setpoint.

## Sources

### The simulation

A simulated signal has two sides. The model owns the truth, the source turns it into
readings (`twin2-signals/src/sim.rs`):

```rust
{{#include ../../code/crates/twin2-signals/src/sim.rs:model_side}}
```

The cell's model, `plant_step`, runs before `Acquire`. It starts with its actuators,
which follow what reached them:

```rust
{{#include ../../code/crates/ch06-signals/src/cell.rs:plant_actuators}}
```

It then moves the parts along the belt, lets new ones arrive at random from a stream of
the plant's own (`stream_rng(RUN_SEED, "Cell", "parts")`), and integrates the oven's
temperature. Its last lines write what perfect sensors would see:

```rust
{{#include ../../code/crates/ch06-signals/src/cell.rs:plant_truth}}
```

This is the plant, and nothing in it looks at a `Reading` or an `ActuatorCommand`. The
drive ramps toward the speed that reached it, the contactor follows the heater command
unless it has welded shut, and a barrier is interrupted while a part covers it.
Process values such as the oven's temperature come from a small model, here a single
time constant; a camera would come from a render target (Volume 1, Chapter 24), and in
Part II barriers, encoders and drives come from the physics.

Real sensors are not perfect, and control logic tested only against perfect values
fails on the first real one. Each simulated signal carries its imperfections and a
random stream of its own:

```rust
{{#include ../../code/crates/twin2-signals/src/sim.rs:imperfections}}
```

The stream follows Chapter 2's conventions: a `ChaCha8Rng` from `bevy_rand`, seeded
with `stream_seed(run_seed, tag, "noise")`, so a sensor's noise depends on the run
seed and its tag and on nothing else. (`twin2-signals` carries its own copy of
Chapter 2's `stream_seed`, pinned to the same test value, because a generic layer
cannot depend on the chapter's crate or on the twin's core.) One measurement:

```rust
{{#include ../../code/crates/twin2-signals/src/sim.rs:measure}}
```

The first four lines of the body are the important ones: every measurement draws the
same random numbers in the same order, whether the sensor is noisy or not, lost or not,
stuck or not. The decisions compare uniform draws with probabilities rather than calling
`random_bool`, which skips its draw when the probability is exactly 1 and would shift
every number after it when a test cuts a transmitter's cable. Chapter 2 showed what a
shared or shifting stream does to an experiment; the test
`simulated_noise_depends_on_the_tag_and_nothing_else` checks, in a small test app, that
adding a sensor leaves another sensor's noise unchanged.

The source system, `sample_simulated` in `src/sim.rs`, runs in `Acquire` and visits
the signals in the simulation source's `Feeds`. For each, it first delivers the samples
whose delay has passed, stamped with the time they were measured and arrived now; then,
if the signal's next sample is due, it measures. A periodic signal keeps its phase
(samples at 1 s, 2 s, 3 s, whatever the step), but after a pause it starts afresh
rather than catching up with a burst. A signal without a period is measured every step
and reported only when its value changes, which is what a light barrier on a fieldbus
does: report by exception.

The cell's sensors are imperfect in the ways their real counterparts would be:

```rust
{{#include ../../code/crates/ch06-signals/src/cell.rs:imperfections}}
```

Commands take the short way: in `Dispatch`, the simulation source writes each pending
command into the actuator's `Actuation` and marks it sent. The model decides how fast
the actuator follows, and the feedback, measured like any sensor, decides when the
command is confirmed.

### Replay

A recording (`twin2-signals/src/replay.rs`) is a list of samples, with the tag in place
of the entity (entities do not survive a run) and both times:

```rust
{{#include ../../code/crates/twin2-signals/src/replay.rs:recording}}
```

The replay source reads through the `ReplayReader` trait. `RecordingReader` plays a
recording held in memory, which `Recording::write_csv` and `read_csv` also store in a
file; Chapter 17 implements the same trait for MCAP files, without touching the source:

```rust
{{#include ../../code/crates/twin2-signals/src/replay.rs:replay_source}}
```

```rust
{{#include ../../code/crates/twin2-signals/src/replay.rs:replay_systems}}
```

The source plays the recording by *arrival* time and keeps every sample's delay, so a
replayed transmitter is exactly as late as the recorded one. A sample for a signal
that this source does not feed is skipped, which makes partial replays possible: some
signals from the file, the rest from the simulation. And a replayed actuator has no
device behind it. Commands to it go to a log and fail with `Failure::Replay`, by
construction, whatever the application does; and an application that replays without
spawning any device source cannot write to the plant by mistake at all.

The recorder at the other end is a few lines in `Publish`: while active, it copies the
step's `Sample` messages into a `Recording`.

```rust
{{#include ../../code/crates/twin2-signals/src/replay.rs:recorder}}
```

### A device

A device source is a `twin2-io` link (Chapter 5) whose driver speaks a small contract:

```rust
{{#include ../../code/crates/twin2-signals/src/device.rs:contract}}
```

The driver translates its protocol into addresses and raw values, and nothing more:
JSON lines here, Modbus registers, OPC UA data values or an ESP32's `postcard` frames in
Part III. Everything a signal needs beyond that happens in the layer, the same for every
protocol: scaling with the tag map's `scale` and `offset`, clock mapping, quality from
the link's state, acknowledgments, heartbeats and resends. The link entity becomes a
source with one more component:

```rust
{{#include ../../code/crates/twin2-signals/src/device.rs:device_source}}
```

Writing is off unless it is enabled, and enabling it brings a heartbeat and a rate
limit with it, two of the rules in the section "Bevy is supervisory". The values pass
through three systems. In `PreUpdate`, in `twin2-io`'s `IoSystems::Receive` set, a
system drains each link's inbox into the `DeviceSource`, so that Chapter 5's order
holds: values first, then the link's state. In `Acquire`, `acquire_devices` turns the
drained updates into samples. A value's address is looked up in the `SignalIndex`, and
used only if that signal is fed by this link: an unknown address is counted in
`DeviceSource::unknown`, not guessed at. The raw value is scaled, the device time
mapped with the link's `DeviceClock` (or the arrival time used, for a device without a
clock), and the sample written. An acknowledgment moves its command to `Acknowledged`
or `Failed(Rejected)`, unless it answers an older command than the current one, and
`Restarted` resets the clock. In `Dispatch`, the commands go out:

```rust
{{#include ../../code/crates/twin2-signals/src/device.rs:dispatch_devices}}
```

Nothing is sent while the link is down. The outbound channel would accept it, the
driver would deliver it after the reconnect, and a command meant for the situation
before the outage would reach the device in the situation after it. Instead, commands
stay pending, and an observer sends every command again when the link is back:

```rust
{{#include ../../code/crates/twin2-signals/src/device.rs:reconnect}}
```

### Mixing sources

Because each signal has its own `FedBy`, sources can be mixed signal by signal, and
the classic uses of a digital twin are combinations of them:

| Setup | Sensors fed by | Commands go to | Proves |
|---|---|---|---|
| Monitoring, operator panel | devices | devices, through their controller | nothing about the model |
| Shadow mode | devices, and the model alongside | nowhere: the twin only predicts | whether the model is right |
| Virtual commissioning | the simulation | the simulated plant, written by a real controller | whether the control logic is right |
| Hardware in the loop | the simulation, except one device | that device, and the simulation | whether that device and its firmware are right |
| Regression test, demonstration | a recording | a log | that a change did not change the result |

Shadow mode returns in Chapters 14, 16 and 17, virtual commissioning and hardware in the
loop in Chapter 19, where a PLC writes the twin's actuator commands through a protocol
server (Chapter 13).

## Bevy is supervisory

Bevy's frame loop and fixed timestep are fast and regular, but they make no hard
real-time promises: the operating system can pause your process, a frame can take
longer than planned, and nothing guarantees that a command leaves within a deadline.
Closed control loops with deadlines therefore stay in the PLC, the drive or the
microcontroller. A Bevy application reads, displays, simulates, records, and sends
setpoints. The cell's thermostat is fine as a simulation; on a real oven, it belongs in
the temperature controller, and the application would send its setpoint.

**Safety functions never depend on the application.** Emergency stops, interlocks and
guards stay in hardware and in the controller, and every command from the application
passes through the controller's own checks.

> [!CAUTION]
> **Writing to real actuators.** Every chapter of this volume that writes to a device
> repeats these rules:
>
> - **An explicit write mode.** A device source is read-only until writing is enabled
>   (`DeviceSource::writable`); commands to a read-only source fail.
> - **Confirmation for operator commands.** A button that starts a drive asks first,
>   and shows the command's state until the feedback confirms it.
> - **Rate limits.** At most one write per actuator per interval
>   (`min_write_interval_s`), and no write at all for an unchanged value (`set`).
> - **A heartbeat**, so that the controller notices when the application stops, and
>   acts on it (`heartbeat_s`; the device example shows a device that does).
> - **A defined state on disconnect**, kept by the device or controller itself: belt
>   stopped, heater off. The application cannot enforce it, because when it matters,
>   the application is gone.

## Putting it together: the cell

`examples/ch06_signals.rs` runs the cell for ninety seconds of simulated time, one
fixed step of 50 ms per update, so every run prints the same:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_signals.rs:main}}
```

The cell's controller, in `src/cell.rs`, is the one part of the program that the signal
layer was built for. It reads readings and writes commands, and knows nothing about the
plant behind them:

```rust
{{#include ../../code/crates/ch06-signals/src/cell.rs:control}}
```

The thermostat works on the *measured* temperature, with hysteresis between 178 and
182 °C, because the true one is not available to it, any more than to a real
controller. A temperature that is not good turns the heater off: a controller must
decide what an untrustworthy value means, and here the safe side is the answer. The
over-temperature alarm comes from the oven's limit, through the entity observer, and
stops the belt.

The scenario script, in `FixedPreUpdate` so that it acts at the start of a step, stops
the recorder at 30 s, welds the contactor at 40 s (`plant.welded = true`), cuts the
transmitter's cable at 50 s (its `dropout` becomes 1), and at 60 s switches every
signal to a replay of the first thirty seconds:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_signals.rs:switch}}
```

```sh
cargo run -p ch06-signals --example ch06_signals
```

```text
  0.05  cell: 6 signals from cell.tags.csv, fed by the simulation
  0.05  cell.belt_drive := 0.5: pending -> sent
  0.05  cell.heater := false: pending -> sent
  0.50  cell.heater := false: sent -> confirmed
  0.55  cell.heater := true: pending -> sent
  1.00  cell.heater := true: sent -> confirmed
  1.30  cell.belt_drive := 0.5: sent -> confirmed
  1.45  cell.entry_barrier: rising edge
  1.95  cell.entry_barrier: falling edge
  6.65  cell.exit_barrier: rising edge
  7.15  cell.exit_barrier: falling edge
 12.50  cell.oven_temp      143.20 degC at  12.00 s, arrived  12.50 s, good
 12.50  cell.belt_drive        0.50 m/s at  12.50 s, arrived  12.50 s, good
 30.00  recorder: 741 samples kept
 40.00  fault: the heater's contactor welds shut
 40.50  cell.heater := true: pending -> sent
 41.00  cell.heater := true: sent -> confirmed
 43.50  cell.heater := false: pending -> sent
 45.55  cell.heater := false: sent -> timed out
 47.50  cell.oven_temp: above its high limit (200.1 at 47.00 s)
 47.50  cell.belt_drive := 0: pending -> sent
 48.80  cell.belt_drive := 0: sent -> confirmed
 50.00  fault: the temperature transmitter goes silent
 50.55  cell.oven_temp: good -> uncertain (stale)
 53.55  cell.oven_temp: uncertain (stale) -> bad (stale)
 60.00  switch: every signal now fed by the replay of 0-30 s
 60.55  cell.oven_temp: back below its high limit (20.1 at 60.05 s)
 60.55  cell.oven_temp: bad (stale) -> good
 72.50  cell.oven_temp      143.20 degC at  72.00 s, arrived  72.50 s, good
 72.50  cell.belt_drive        0.50 m/s at  72.50 s, arrived  72.50 s, good
 90.00  replay finished: true, 741 samples delivered, 6 commands logged, the first 3:
           60.55  cell.belt_drive = 0.5
           60.55  cell.heater = true
           79.50  cell.heater = false
```

The first column is application time, and the run tells the chapter's story in order.
It prints the commands of the first two seconds and of the faults; the thermostat's
routine cycles in between are left out.

**The start.** In the first step the controller has no temperature yet (the
transmitter's first sample is half a second away), so it commands the heater off, and
the next feedback sample, at 0.5 s, confirms it: the heater was off already, but only a
reading taken after the command can say that the command holds. The first temperature
arrives at 0.55 s; the heater goes on, confirmed at the next feedback sample. The
drive's command waits until the belt has ramped up to within the deadband. The first
part covers the entry barrier for half a second, and reaches the exit barrier 5.2 s
later: 2.6 m of belt at 0.5 m/s.

**Two clocks.** At 12.5 s the oven reads 143.2 °C, measured at 12.0 s, half a second
older than the drive's reading of the same step.

**A command that does not take effect.** The contactor welds at 40 s. The thermostat
switches the heater on at 40.5 s, which the next feedback confirms (it is on), and off
at 43.5 s, which is acknowledged by nobody and confirmed by no feedback: two seconds
later it times out. The temperature climbs, and the measurement taken at 47.0 s crosses
the limit; the controller learns it half a second later, at 47.5 s, and stops the belt,
whose command is confirmed when the drive has come to rest.

**Silence.** At 50 s the transmitter goes silent. Its readings turn uncertain at 50.55
s and bad at 53.55 s, earlier than two and five periods after 50 s would suggest,
because the sample measured at 49 s was one of the one-in-fifty that the transmitter
loses: the reading had not been refreshed since 48.5 s.

**Replay.** At 60 s, one insert of `FedBy` per signal switches the cell to the
recording. The replayed oven is cold again, its limit clears, and its quality is good;
at 72.5 s it reads exactly what the simulation read at 12.5 s. The controller keeps
commanding, in reaction to the replayed temperatures, but its six commands went to the
replay's log, and nothing reached the model.

### A device on the link

`examples/ch06_device_link.rs` replaces the simulation with a device: the oven's
temperature controller, simulated on a thread of its own with its own tokio runtime and
its own clock, and reached over TCP on localhost, like Chapter 5's probe. It speaks JSON
lines, reports the temperature register and the heater's contactor every 100 ms with
its uptime, answers each write with an acknowledgment, and keeps itself safe: it starts
every boot with the heater off, and switches it off when the heartbeats stop. The
driver is the whole protocol-specific part:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_device_link.rs:driver}}
```

The setup spawns the link with a writable device source and the oven's two signals,
fed by that link; the tag map is parsed directly, with `parse_tag_rows`, the way a
command-line tool would read it:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_device_link.rs:setup}}
```

An operator system switches the heater on and later pauses the heartbeats for a second.
The device loses power once, after 1.5 s:

```sh
cargo run -p ch06-signals --example ch06_device_link
```

```text
device: listening on 127.0.0.1 (OS-assigned port)
link oven-io: Connecting -> Connected
  oven.temp: bad (no value) -> good
  oven.heater: bad (no value) -> good
  oven.heater command 1: pending -> sent
  oven.heater command 1: sent -> acknowledged
  oven.heater command 1: acknowledged -> confirmed
device: power cut
link oven-io: Connected -> Reconnecting: end of stream
  oven.heater: good -> uncertain (link down)
  oven.temp: good -> uncertain (link down)
link oven-io: Reconnecting -> Lost: connect: connection refused
  oven.heater: uncertain (link down) -> bad (link lost)
  oven.temp: uncertain (link down) -> bad (link lost)
device: power back, boot 2, heater off
link oven-io: Lost -> Connected
  oven.heater command 2: pending -> sent
  oven.heater command 2: sent -> acknowledged
  oven.temp: bad (link lost) -> good
  oven.heater: bad (link lost) -> good
  oven.heater command 2: acknowledged -> confirmed
app: heartbeats paused
device: no heartbeat for 500 ms, heater off
  oven.heater feedback is now false, but the command says true
app: heartbeats resumed
oven.temp: samples from both boots in order on the application's timeline: true
device: the application disconnected during boot 2
```

This time the command goes through every state, acknowledged before confirmed. The
outage lowers both readings to uncertain, then to bad, and when the device is back the
heater command goes out again (command 2), as after every reconnect; here it matters,
because the device restarted with its heater off. Its clock restarted at zero too, and
the second-to-last line checks that the mapping followed: with the first boot's
offset, the second boot's readings would have been dated more than two seconds too
early (the first boot's uptime plus the outage), and the layer would have dropped them
as late. Then the heartbeats pause, and the device does what a device should: it
switches the heater off by itself. The feedback now contradicts a command confirmed
long ago; what the application should do about that is Exercise 1.

The run takes about six seconds and prints the same every time. `tests/device.rs` in
`twin2-signals` checks the same behaviors with a scripted device, without a network,
except the clock across a restart, which only this example checks.

### The signal panel

`examples/ch06_signal_panel.rs` puts the cell on screen with `bevy_egui` and
`egui_plot` (Volume 1, Chapter 23), four times faster than real time and with the same
faults at the same moments. The top bar switches the source and toggles the faults;
switching the source is one insert of `FedBy` per signal:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_signal_panel.rs:switch_source}}
```

The table, an `egui::Grid`, shows each signal with its value, device time, quality,
source and command, with the quality and the command's state in color. A value that is
not good is dimmed and struck through, so it cannot be read at a glance as if it were
current:

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_signal_panel.rs:dim}}
```

The plots draw each signal's `History` against device time. Points are grouped into
runs of equal quality level: good runs are solid lines, uncertain runs dashed, and bad
runs are shaded spans with no line at all, since a bad value, even where there is one,
must not look like a measurement.

```rust
{{#include ../../code/crates/ch06-signals/examples/ch06_signal_panel.rs:plot}}
```

![The signal panel at 56 s of simulated time: the oven's reading is struck through as bad (stale), the heater's command to switch off has timed out, the event list shows the limit and the quality changes, and the oven's plot ends in a dashed uncertain stretch and a shaded bad span above the dashed limit line.](../images/screens/ch06_signal_panel.png)

`egui_plot`'s `Span` shades a range of the x axis, `LineStyle::dashed_loose()` dashes a
line, and `link_axis` keeps the three plots on one time axis while you pan and zoom.

## The twin, version 2

In this chapter's piece of the twin (refactoring 9 of the plan of this series), every
station and belt gets its sensors and actuators as entities of `twin2-signals`, fed by
the twin's simulation, and stations can be controlled over them. The code is in
`twin2-core/src/signals.rs`, with smaller pieces in `twin2-scenarios` (the tag map),
`twin2-control` (routing), `twin2-viz` (a panel) and `twin2-app` (two flags).

### Standard signals

Every station has the same eight signals, named after it, and the belt that feeds a
station has three more, named after that station:

```rust
{{#include ../../code/crates/twin2-core/src/signals.rs:suffixes}}
```

The Mill's are `mill.busy`, `mill.load`, `mill.infeed_arrived` and so on. Each has a
Modbus-style default address, in a block per station: discrete inputs from `di:8i`,
coils `coil:2i` and `coil:2i+1`, a 32-bit counter at `ir:4i:u32` and the belt's count
at `ir:4i+2`, for the station at position `i`. A Modbus server or a PLC (Chapters 13
and 19) therefore finds every signal of any line without a word in the plant's files.
The files only add what the model cannot know. The twin's tag map
(`twin2-app/assets/plant/line1.tags.csv`), which replaced Chapter 1's five-column
file, now holds three process values that small models compute from a station's state
(a spindle that warms while it works, a bath that cools while its station is down):

```text
{{#include ../../code/crates/twin2-app/assets/plant/line1.tags.csv}}
```

`twin_tag_map` merges the two: a file row with a standard tag replaces that signal's
defaults (an address, a period, a limit), any other row adds a signal, and it reports a
row that would turn a sensor into an actuator or take another signal's address. For line
1 that makes 55 signals. `twin2-scenarios` checks the merge with the rest of the plant
and keeps the result as the `TagMap` resource; a row that the model has no value for
(a sensor a device will feed, Chapter 14) gets its entity anyway, and stays without a
value until a source takes it over.

### One step: read, decide, write

```rust
{{#include ../../code/crates/twin2-core/src/signals.rs:plugin}}
```

Three details make the layer fit the twin. Signal time is the line's `SimClock`
(Chapter 3), copied into `SignalClock` before each step, so a loaded scenario's readings
continue at its saved time. The signals are derived data: `sync_signals` builds them for
every station that has none, which covers a new line, a rebuilt one and a loaded
scenario, and rebuilds all of them when the tag map changes. And the signal sets run
before the tick: the sensors measure the plant as the previous tick left it, the control
logic decides, and its commands reach the plant in this tick. That is the cell's cycle
again (plant, inputs, logic, outputs, plant), with the step boundary in another place,
so that the first commands of a run reach the plant in its first tick. Measuring is a
plain system over the model:

```rust
{{#include ../../code/crates/twin2-core/src/signals.rs:measure_plant}}
```

Sensor noise has a stream per tag, keyed on the line's seed with the purpose `noise`, as
Chapter 2 prescribed, and the plant never reads a signal unless a station is controlled
over them. The test `more_sensors_and_more_noise_change_nothing_in_the_plant` in
`twin2-core/tests/signals.rs` adds three noisy process values and compares the line's
KPIs after an eight-hour run bit for bit. And the headless reports of all five plants
of Chapters 1 to 4, with their hourly CSVs, are byte-identical to those of the same
twin without its signal layer, apart from their timing lines.

### Stations controlled over signals

Chapter 4 gave every station rules, and the rule `external` for a controller outside
the twin. The twin's own `external` controllers answer from signals:

```rust
{{#include ../../code/crates/twin2-core/src/signals.rs:controllers}}
```

`twin2-control` puts these two controllers in its `ExternalControllers`, so every
station marked `external` in the line file decides from the commands that reached its
`load` and `service` actuators, whoever wrote them: the twin's own program, a test, or,
in Chapters 13 and 19, a PLC through a protocol server. The plant `line1-signals` is
line 1 with every station `external` and the twin's program driving them:

```toml
{{#include ../../code/crates/twin2-app/assets/plant/line1-signals.line.toml:signal_program}}
```

```toml
{{#include ../../code/crates/twin2-app/assets/plant/line1-signals.line.toml:external}}
```

The `load` command is a *permissive*, not an order: it says that the station may load,
and the plant's own interlocks (a part has arrived, the station is free) decide the
moment, as they would in a machine. With Volume 1's rules, the program permits every
load and no service, so the twin over its signals must do exactly what it does without
them, as a test in `twin2-app/tests/signals.rs` checks:

```rust
{{#include ../../code/crates/twin2-app/tests/signals.rs:same_kpis_test}}
```

```text
running 2 tests
test an_outside_controller_drives_a_station_over_its_signals ... ok
test the_built_in_rules_over_signals_give_the_same_run ... ok
```

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-signals --report
```

```text
...
Line KPIs after 8.0 h
  output        421 good, 22 scrapped, 14 failures
  throughput    52.6 parts/h
...
Rules
  Saw      dispatch external, service external: 0 services, 0.0 h
  Mill     dispatch external, service external: 0 services, 0.0 h
  Drill    dispatch external, service external: 0 services, 0.0 h
  Wash     dispatch external, service external: 0 services, 0.0 h
  Inspect  dispatch external, service external: 0 services, 0.0 h
```

Every number is line 1's, down to the hourly CSV. The equality is exact because the
program's commands do not depend on sensors. A program whose permissives do (stop
loading the Drill while the Wash's infeed is full) sees each step's inputs and acts in
the same step, so it reacts to a change one step after it happened, exactly as a PLC
reacts one scan late; such a controller can only be compared statistically, with
Chapter 2's method. The second test plays such an outside controller: it lets the Drill
load for one hour of the run and then withdraws the permission, and the Drill stops
after the part it is holding.

### Scenarios, recordings and the panel

Signals are not saved with a scenario. They are derived from the line and the tag map,
a loaded line gets fresh ones on its first step (the test in
`twin2-scenarios/tests/signals.rs` checks it), and their noise streams start again from
their seeds. What an outside controller had commanded is its own state, and it sends
its commands again, as after a reconnect. The scenario format is unchanged.

Two options of the headless twin (its batch and served runs) and of the window record
and replay the twin's signals:

```sh
cargo run -p twin2-app --bin twin2-headless -- --report --record-signals line1.csv
cargo run -p twin2-app --bin twin2-headless -- --report --replay-signals line1.csv
```

```text
Signals recorded to line1.csv: 97755 samples of 55 signals
Signals replayed from line1.csv: 97745 samples to 45 sensors, 10 skipped
```

The replay feeds every sensor in the recording from it and leaves the actuators to the
simulation, so that commands still reach the plant; the ten skipped samples are the
actuators' feedback. The file's extension chooses the format
(`twin2-app/src/signal_files.rs`), and Chapter 17 adds `.mcap`. Finally, the window
shows the selected station's signals in an egui panel at the top right (`G` hides it),
a plugin of its own, `TwinSignalPanelPlugin`, so that applications using
`TwinVizPlugins` without signals on screen do not get it:

![The twin with the Mill selected: its thirteen signals with value, device time, quality, source and command (the program's load and service commands confirmed), and fifteen minutes of history, in which the Mill, the bottleneck, has been busy throughout.](../images/screens/ch06_twin_signals.png)

The layer has a price. When it was added, it made an eight-hour batch run of line 1
about an eighth slower on the author's machine (0.9 s instead of 0.8 s), for 55 signals
measured every half-second step; wall times vary with the machine and its load, and the
chapters after this one add more to the twin.

## When not to build your own signal layer

- **The plant already has a SCADA system or a historian.** It has modeled every signal,
  with quality and timestamps, and keeps their history. Read from it (Chapter 13)
  instead of modeling every signal again, and keep a signal layer for what you add.
- **You only need to look at recorded sensor data.** A dedicated viewer such as Rerun
  or Foxglove may be all you need (Chapter 17).
- **A handful of values on a dashboard.** Plain components and a channel, as in
  Volume 1, Chapter 13, are fine. The full model pays off when sources change, when
  signals are many, or when anything is written back.
- **Hard real-time control.** No signal layer makes a frame loop deterministic in time;
  that logic belongs in a controller (the section "Bevy is supervisory").

## Common pitfalls

- **Stamping readings with the frame time.** Plots, recordings and comparisons need the
  time the value was true. Keep the device's time, mapped onto the application's.
- **A last value that looks current.** A reading without a quality, or a display that
  ignores it, shows a dead sensor's last value as if it were live.
- **Edges from change detection.** `Changed<Reading>` fires once per step; a barrier
  that opens and closes within a step leaves no trace. Detect edges per sample.
- **Treating an acknowledgment as success.** The device received the command; only the
  feedback says the actuator did it.
- **Retrying commands silently.** A timed-out command retried every step floods a
  device and hides a fault. Retry deliberately, and after a reconnect, resend once.
- **Queueing writes into a link that is down.** They arrive late, after the situation
  they were meant for. Keep them pending and resend after the reconnect.
- **One random stream for the plant and its sensors.** Changing a sensor's noise then
  changes the plant (Chapter 2). Give each sensor its own stream, keyed on its tag.
- **A stuck sensor passes every quality check.** Plausibility checks need knowledge of
  the plant.
- **Naming a component `Command`.** It collides with Bevy's prelude.

## Summary

- Sensors and actuators are entities: `Signal` (from the tag map), `Reading` (value,
  device time, arrival time, quality) and, for actuators, `ActuatorCommand`, whose
  feedback is the reading.
- One value type, `Value::Bool` or `Value::Number`, lets one query reach every signal;
  the tag map decides each signal's kind and unit at run time.
- Quality follows OPC UA: good, uncertain or bad, with a cause. A missing value is bad,
  not zero; silence makes a reading stale; a link that is down makes its readings
  uncertain, then bad.
- `MountedOn` places a signal on its equipment; `FedBy` names its source, so exactly one
  source feeds each signal, and switching source is one insert.
- Five system sets form the I/O boundary: `Acquire`, `Evaluate`, `Control`, `Dispatch`,
  `Publish`, a PLC's scan cycle. Sources deliver `Sample` messages; the layer alone
  writes readings, and finds edges and limits per sample.
- Readings keep the time their value was true. Device clocks are mapped by an offset
  learned from the fastest delivery, and relearned after a restart.
- A command is pending, sent, perhaps acknowledged, and confirmed only by its feedback;
  otherwise it fails or times out.
- The simulation source adds noise, quantization, delay, dropouts and stuck values from
  a stream keyed on the tag; the replay source plays recordings by arrival time and logs
  commands; the device source puts any `twin2-io` driver behind the same entities.
- `uom` types quantities at compile time; a tag map's units are data, so the layer
  carries numbers in the tag map's units and leaves `uom` to model code.
- Bevy supervises: control loops with deadlines and every safety function stay in the
  controller, and writing to real actuators follows five rules.

## Exercises

1. **A discrepancy alarm.** In the device example, the heater's feedback turned off
   while its command was confirmed on. Add a check to the layer that raises an event
   when a confirmed command's feedback has disagreed with it for longer than the
   signal's timeout, and decide whether the application should resend.
   *Hint:* a system after `check_commands` in `Evaluate` that compares `Confirmed`
   commands with their readings; remember when the disagreement started, in a component
   of your own.
2. **A drifting clock.** Make the simulated device's clock run 0.1 % slow and run it for
   a minute. What does `DeviceClock` do, and how would you let it follow the drift?
   *Hint:* with a slow device clock, arrival minus device time grows steadily, the
   minimum stays where it was, and readings are dated ever earlier; let the offset rise
   slowly toward each new candidate instead of keeping the minimum forever.
3. **Replay at ten times the speed.** Give `ReplaySource` a speed factor, and replay the
   cell's first thirty seconds in three.
   *Hint:* recording time is `start + (now - then) * speed`; device times must be scaled
   the same way, or every replayed sample arrives "before" it was measured.
4. **A chattering barrier.** Real light barriers chatter when a part's edge is ragged.
   Add an imperfection that, for a short time after each change, flips a binary
   signal at random, and a debounce in the controller that accepts a change only once
   it has lasted three steps.
   *Hint:* draw the chatter decision on every measurement, as `measure` does for the
   others, so a quiet barrier consumes the same random numbers as a chattering one.
5. **Shadow mode in miniature.** Feed only `cell.oven_temp` from a replay while the
   rest of the cell stays simulated, and print the difference between the replayed
   temperature and the model's `TrueValue` at each new sample.
   *Hint:* insert `FedBy(replay)` on one signal only; the replay source skips the
   recording's other tags, and a system in `Publish` can read both the `Reading` and the
   `TrueValue` of that entity.
