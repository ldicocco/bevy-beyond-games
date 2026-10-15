# Chapter 6 · Signals in the ECS

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, last chapter. Builds on Volume 1,
> Chapters 7 (messages and observers), 8 (relationships), 9 (time) and 13 (async I/O),
> and on Chapter 5. Crates: none required; `uom` to evaluate for units. Bevy 0.20
> status: nothing to wait for, can be written now. Plan: Sections 8.1 to 8.5 and 8.8.

A production line is full of signals. A light barrier at the end of a belt switches
when a part interrupts it; an encoder counts the turns of a drive; a temperature probe
reports the oven every second; a valve opens when the controller tells it to. Some of
these are *sensors*, which report what the plant is doing, and some are *actuators*,
which change it. A Bevy application in a laboratory or a plant spends much of its life
reading the first kind and, carefully, writing the second.

There are two ways a Bevy application meets them. In a simulation, sensors and
actuators are part of the model: an Avian sensor collider plays the light barrier, a
joint motor plays the drive. In a monitoring tool, a test bench or an operator panel,
they are real devices outside the process, reached through a protocol or a driver.
It is tempting to build these as two separate programs. This chapter builds one model
for both, so that the rest of the application cannot tell where a value came from.
That single decision is what later lets one twin run against the real plant, against
itself, or against yesterday's recording (Chapters 17 and 19).

Nothing in this chapter needs a new crate. You will use what Volume 1 taught:
components and relationships to describe the signals, messages and observers for
their events, the fixed timestep for their clock, and channels to bring values in from
other threads. What is new is the discipline: timestamps that belong to the device,
values that can be *bad*, commands that are not done until the device says so. That
is also why the chapter closes Part I: everything after it uses this model, from the
simulated sensors of Part II, built with physics, to the real devices of Part III.

**In this chapter you will learn:**
- why simulated and real sensors should look the same to the rest of an application
- how to model sensors and actuators as entities with readings, commands, feedback and
  quality
- how a *source* (device, simulation or recording) plugs in behind those entities
- how to bring device data into the ECS without ever blocking a frame
- why a reading keeps the device's timestamp, and what that means for plots and logs
- how to add realistic imperfections to simulated sensors
- what a Bevy application should never do with real actuators

## Two kinds of sensor

Picture the light barrier at the end of the third conveyor in the twin. In the
physical mode of the twin (Chapter 8), it is a thin sensor collider: when a part's
collider enters it, Avian reports a collision, and the barrier is "interrupted". In
the plant, it is a photoelectric switch wired to an input of a PLC, which publishes
its state on the network. The controller of the line does not care which of the two
it is talking to. It wants to know one thing: *is the barrier interrupted, since
when, and can I trust that answer?*

That question is the model of this chapter. A sensor has a value, a time at which the
value was true, and a quality. An actuator has a command, the feedback that confirms
it, and a state between the two. Whether a physics engine, a network client or a
file produces the values is a separate concern, handled by a **source**.

## Sensors and actuators as entities

Plan:
- A sensor is an entity: an identity (a tag from the configuration), the latest
  reading (value, unit, device timestamp, quality), a short history for plots, and the
  period in which an update is expected.
- An actuator is an entity: the command the application wants, the feedback the device
  reports, and the command's state (sent, acknowledged, failed, timed out).
- Relationships (Volume 1, Chapter 8) place them in the plant: a sensor mounted on a
  station, an actuator driving a conveyor. Queries then answer "all temperature
  sensors of oven 2" without string matching.
- Edges and limits (barrier interrupted, temperature over its limit) become messages
  and entity events, observed as in Volume 1, Chapter 7.
- An illustrative shape of the components; the names are for the chapter to settle.

```rust
// Illustrative only: the shape of a reading, not a final API.
#[derive(Component)]
struct Reading { value: f64, at: DeviceTime, quality: Quality }

enum Quality { Good, Uncertain, Bad }
```

## Sources: device, simulation, replay

| Source | Readings come from | Commands go to |
|---|---|---|
| Device | a driver or protocol client | the real actuator, through its controller |
| Simulation | the twin's model | the twin's model |
| Replay | a recorded log | a log, never a real device |

Plan:
- A source is a plugin that writes readings into sensor entities and reads commands
  from actuator entities. Exactly one source feeds each signal at a time.
- Switching source is a configuration change, not a code change. The example switches
  from simulation to replay at run time.
- Preview of what mixing sources allows: shadow mode, virtual commissioning, hardware
  in the loop (developed in Chapter 19).

## The I/O boundary

Plan:
- Devices are slow, blocking or asynchronous. Drivers run on tokio tasks or threads
  (Volume 1, Chapter 13; Chapter 5) and send values through channels.
- Inbound: one system drains the channel at the start of each step and writes
  readings. Outbound: one system sends changed commands after the step.
- In the twin: readings enter in a set before the simulation tick, commands leave in a
  set after it (system sets as in Volume 1, Chapter 6).
- A diagram: device thread, channel, inbound system, sensor entities, simulation,
  actuator entities, outbound system, channel, device thread.

## Two clocks

A sensor samples at its own rate, and your application runs frames at another. A
temperature probe that reports once per second and a light barrier that switches
within a millisecond both end up in an application running at sixty frames per
second, or at a fixed step of a tenth of a second. If you stamp each reading with the
frame in which it arrived, every plot is wrong by up to a frame, and two signals that
changed in a known order can appear to change together.

The rule is simple: a reading keeps the timestamp of the device that produced it.
The frame decides *when you look* at the value, not *when it was true*. Plots,
recordings (Chapter 17) and any logic that compares signals use the device time.

Plan:
- Mapping device clocks to application time; what to do when a device has no clock.
- Late and out-of-order readings: keep the newest by device time.

## Quality, staleness and lost links

Plan:
- Quality as a first-class value, after OPC UA's status codes (good, uncertain, bad).
- Staleness: no update within the expected period makes a reading uncertain, then bad.
- A lost link marks all its readings bad. The worst display is a confident last value
  from a sensor that died ten minutes ago.
- How the views show quality (dimmed values, hatched plot segments).

## Simulated imperfections

Plan:
- Real sensors are noisy, quantized, delayed and sometimes stuck or silent. Control
  logic tested only against perfect values fails on the first real one.
- A small chain of imperfections per simulated sensor: noise, quantization, delay,
  dropouts, stuck values; seeded random streams from Chapter 2 keep runs
  reproducible.
- Process values (temperatures, pressures) from a small model, cameras from render
  targets (Volume 1, Chapter 24).

## The tag map

Plan:
- A configuration asset (Chapter 1) connects each signal to its external address: an
  MQTT topic, an OPC UA node, a Modbus register, a GPIO line, a field in an ESP32
  message (Chapters 13, 14 and 16), with scaling and unit.
- Units: carried with values, or typed at the boundary with `uom`; decide after a
  trial.

## Bevy is supervisory

Bevy's frame loop and fixed timestep are fast and regular, but they make no hard
real-time promises: the operating system can pause your process, a frame can take
longer than planned, and nothing guarantees that a command leaves within a deadline.
Closed control loops with deadlines therefore stay in the PLC, the drive or the
microcontroller. A Bevy application reads, displays, simulates, records, and sends
setpoints.

> [!WARNING]
> Safety functions never depend on the application. Emergency stops, interlocks and
> guards stay in hardware and in the controller, and every command from the
> application passes through the controller's own checks.

Plan:
- Writing to real actuators: an explicit write mode, confirmation of operator
  commands, rate limits, a heartbeat the controller watches, a defined state on
  disconnect.
- This box returns in every chapter that writes to a device.

## The example

Plan:
- `ch06_signals` (headless): a small cell with four sensors (two light barriers, an
  encoder, a temperature) and two actuators (a belt drive, a heater). A simulated
  source runs for a minute of simulated time, then the example switches to replaying
  the first half from a recording. The output shows readings with device time and
  quality, a stale sensor turning bad, and a command waiting for its feedback.
- `ch06_signal_panel` (window): the same cell with live values, quality shown in the
  panel, and a history plot per sensor, built with Volume 1's tools: an egui panel
  with `egui_plot` (Volume 1, Chapter 23), or Feathers (Volume 1, Chapter 21).

## The twin, version 2

Plan:
- The signal layer of the twin (`twin2-signals`): sensors and actuators for every
  station and belt, fed by the discrete or physical mode, by a recording or by a
  device (Chapter 20, Section "A signal layer").
- The plant's control logic reads sensors and writes actuator commands instead of
  reaching into the model, so an external controller can replace it (Chapter 19).
- A signal panel in `twin2-viz`, next to the panels of Volume 1's twin (Feathers and
  BSN): each station's sensors and actuators with value, device time and quality, and
  a short history per signal.

## When not to build your own signal layer

Plan:
- The plant already has a SCADA system or a historian: read from it (Chapter 13)
  instead of modeling every signal again.
- You only need to look at recorded sensor data: a dedicated viewer such as Rerun may
  be enough (Chapter 17).
- A handful of values on a dashboard: plain components and a channel are fine; the
  full model pays off when sources change or when signals are many.

> [!IMPORTANT]
> **Open questions.** Settle the component names and whether readings are generic
> over their value type or use an enum. Decide on `uom` after trying it on the
> example. Check how Avian reports sensor contacts in its 0.20 release before writing
> the first section's prose about it. Decide how much of the source mechanism is a
> plugin API the later chapters reuse unchanged. Decide whether the signal panel uses
> egui (quicker for tables and plots) or Feathers, like the rest of the twin's panels.
