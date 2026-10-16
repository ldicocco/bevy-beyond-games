# Chapter 19 · Virtual Commissioning and Hardware in the Loop

> [!NOTE]
> **Sketch, 15 October 2026.** Part IV, first chapter. Builds on Volume 1,
> Chapter 27 (the twin), and on Chapters 4 (user-defined rules), 6 (signals), 8
> (material flow), 13 (the OPC UA and Modbus servers), 14 (ESP32 nodes), 16 (the
> Raspberry Pi) and 17 (recording). Crates: those of Chapters 13 and 14; Avian for
> the physical mode. OpenPLC is not a crate but a soft PLC (runtime and editor). Bevy
> 0.20 status: Avian's 0.20 release is promised for 17–18 October; fallback: the
> discrete mode only. Plan: Section 2 (decision 13), Sections 8.4 and 8.5, Section
> 9.3 (items 8 and 9), Sections 9.4, 9.5 and 10.

A new line's control program usually meets the machine for the first time during
commissioning: weeks in which mechanics, wiring and software come together, and in
which every logic error costs time on a line that should already be producing.
*Virtual commissioning* moves that first meeting earlier. The controller runs its
real program against a simulation of the plant, which answers through the same
signals the machine will: the light barrier goes dark when a part arrives, the belt
runs when the output is set. An error found against the twin costs an afternoon at a
desk.

Chapter 6 and the whole of Part III lead here. Chapter 6 made sensors and actuators
entities with interchangeable sources; Chapter 13 put protocol servers in front of
them; Chapter 14 wrote firmware for a real controller. This chapter connects a
controller to the twin and lets it drive the simulated line. Two controllers take turns:
OpenPLC, a free soft PLC programmed in the languages of IEC 61131-3, over Modbus;
and an ESP32 running the book's own control firmware, unchanged, over serial or
Wi-Fi.

For that to work, the twin has to stop controlling itself. In Volume 1, a station
both modeled the machine and decided what the machine did. Version 2 separates the
two, and that separation, more than any protocol, is the subject of this chapter.

**In this chapter you will learn:**
- what shadow mode, virtual commissioning and hardware in the loop each test
- why the twin's plant must be separated from its control, and how the built-in
  rules become one controller among several
- how the twin presents its simulated sensors and actuators as remote I/O
- how OpenPLC runs an IEC 61131-3 program against the twin over Modbus
- how an ESP32 runs its real control firmware against the twin
- why virtual commissioning runs in real time, and what that means for the two modes
- how to inject faults on purpose and record each session

## Three ways to put a twin next to a controller

| Setup | Real | Simulated | What it tests | Chapters |
|---|---|---|---|---|
| Shadow mode | the plant and its controller | the twin, running alongside | the model | 16, 17 |
| Virtual commissioning | the controller and its program | the plant | the control program | 19 |
| Hardware in the loop | one device and its firmware | everything around it | the device, its firmware, its link | 19 |

Each setup proves something different and leaves something unproven. Shadow mode
tells you whether the model is right, but the twin never acts. Virtual
commissioning tests the control logic against every situation the twin can
produce, but not the wiring, nor the timing of real inputs. Hardware in the loop
runs the production firmware on the production chip, but only for that one device.

## Plant and control

In Volume 1's twin, the station systems do two jobs at once. They model the machine
(a cycle takes a log-normal time, a failure an exponential one), and they decide
what the machine does: take a part when the station is starved, hand it off when the
next conveyor has room. In a real line a PLC does the second job, so the twin must
give it up. Version 2 splits each station into a *plant*, with actuators (belt
drive, station start, clamp) and sensors (part present, barrier at the end of the
belt, station busy, station fault), and a *controller* that reads the sensors and
writes actuator commands, exactly as a PLC would.

The built-in rules become one controller among several, a set of systems that runs
between the inbound and outbound signal sets of Chapter 6. A script (Chapter 4),
OpenPLC over Modbus and an ESP32 over its messages are others. Exactly one
controller drives each station at a time, just as exactly one source feeds each
signal. The separation has its own test: the built-in controller, driving the plant
only through signals, must reproduce the KPIs of the twin before the split,
compared statistically over many seeds.

Plan:
- A plant without a controller is still: belts stopped, stations idle; a controller
  that stops sending its heartbeat returns the plant to that state.
- The controller of each station chosen in the line configuration (Chapter 1).

## The twin as remote I/O

To a PLC, the twin should look like remote I/O: a box of inputs and outputs on the
network. Modbus is the simplest such box. The twin's Modbus server (Chapter 13) maps
sensors to discrete inputs and input registers, and actuator commands to coils and
holding registers. OPC UA is the richer alternative where the controller can act as
an OPC UA client.

Plan:
- The register map generated from the tag map and printed for the PLC programmer;
  consistency through Chapter 13's process image.
- Edges shorter than a poll: a part that passes a barrier between two polls is
  invisible to the PLC. Hold an edge for two poll periods, or expose a counter; real
  remote I/O has the same problem.

## Real time, and the two modes

A PLC cannot run faster than real time. Its scan cycle and its timers follow the
wall clock, so the twin must as well: virtual commissioning runs at a simulation
speed of one, the opposite of Volume 1's batch runs. That decides the mode. The
discrete mode's half-second tick is too coarse for a light barrier that is
interrupted for two hundred milliseconds. The physical mode, with Avian stepping
64 times a second and the barrier as a sensor collider (Chapter 8), is the natural
choice. The discrete mode remains for logic-level tests, possibly with a
smaller step (check that the tick's logic holds). The latency budget (the twin's
step, the server, the network, the PLC's poll period and scan cycle) is measured as
the round trip from a command to the sensor that reacts to it.

## OpenPLC drives the line

OpenPLC is an open-source PLC: an editor for programs in the IEC 61131-3 languages
(ladder diagram, structured text and others) and a runtime that executes them on
Linux, on Windows or on a Raspberry Pi. Its runtime can read remote devices over
Modbus, so the twin takes the place of the I/O modules. The PLC program does not
know, and should not know, that the conveyor it controls is made of rigid bodies in
a Bevy application.

Plan:
- The runtime in a container or on the Pi of Chapter 16, the editor on the
  workstation. The current runtime (version 4, 2026) is headless with a REST API,
  driven from the editor (check how devices are configured).
- The twin as a Modbus TCP device: address, unit identifier, register ranges,
  polling period (check that version 4 still polls remote devices); how OpenPLC's
  located variables (`%IX`, `%QX`, `%IW`, `%QW`) map onto them (check).
- The program, in structured text or ladder: run the belt while the next buffer has
  room, stop when the barrier is interrupted and the station is busy, raise a fault.
- If polling is not available: OpenPLC's own Modbus server, with the twin as client
  (check which areas a client may write). Vendor simulators only as pointers.

## An ESP32 in the loop

The second controller is the ESP32 node of Chapter 14, running the book's own
station controller: it reads a light barrier and a part-present sensor, and drives a
belt and a clamp. In production its inputs come from pins; in the loop they come
from the twin. The firmware is written so that its control logic sees an I/O
interface, not pins: one implementation reads GPIO, the other exchanges the messages
of Chapter 14 with the twin over serial or Wi-Fi. Everything else (the tasks, the
timing, the limits, the heartbeat, the safe state) is the production firmware,
running on the production chip.

Plan:
- The I/O implementation chosen by a build feature, never both at once; `Hello`
  reports the mode, and the twin refuses a node that reports pins.
- Serial against Wi-Fi: latency and jitter measured. Mixing controllers: the ESP32
  drives one station, the built-in controller the others.
- Electrical hardware in the loop as an extension: the Pi of Chapter 16 drives the
  ESP32's real input pins from the twin and reads its outputs (check levels, timing).

## Faults on purpose

The value of virtual commissioning lies in the situations nobody wants to create on
a real line: a jammed belt, a barrier that sticks, a sensor that falls silent, a
station that faults in the middle of a cycle, a link that drops. The twin produces
them on command, with Chapter 6's imperfections, physical jams in the physical
mode, and scripted scenarios (Chapter 4). A controller that passes the list is not
proven correct, but it has met its failures before the plant has. Fault scenarios
are saved like any other scenario (Chapter 3), with the controller's expected
reactions as assertions, and every session is recorded (Chapter 17).

## Safety

In virtual commissioning nothing moves, and that is the point. Benches for hardware
in the loop, though, mix real and simulated parts: an ESP32 with a relay board on
its pins, OpenPLC on a Pi with real outputs wired. Chapter 6's rule applies (Bevy
supervises, while real-time control and safety stay in the controller) with one
addition: make the boundary physical. Disconnect real actuators from a controller
under test, or build the firmware's loop mode so that it drives no pins at all. A
twin that tests a controller must never be one configuration change away from
running a real belt. And virtual commissioning never replaces the safety validation
of the real machine.

## The example

Plan:
- `ch19_modbus_line` (headless): a short line (one conveyor, two stations) with the
  built-in controller off, served over Modbus in either mode; prints the register
  map and the round-trip latency.
- `ch19_openplc`: the OpenPLC project (program and device configuration) in the
  repository, with instructions; not a Rust program.
- `ch14_node_firmware` with a loop feature: the ESP32's station controller.
- `ch19_commissioning` (window): the line in 3D, the controller of each station, the
  live I/O image, and a fault-injection panel.
- `ch19_fault_suite` (headless test): the scenarios against the built-in controller
  in `cargo test`, and against OpenPLC on the author's bench.

## The twin, version 2

Plan:
- Plant and control separated, a controller chosen per station (plan Section 9.3,
  item 8); the signal layer (item 9) and `twin2-protocols`' servers as the twin's I/O;
  OpenPLC or an ESP32 controlling the simulated line (Section 9.5). Chapter 20
  assembles it.

## When not to commission against this twin

Plan:
- Vendor PLCs in a commercial project: the vendors' simulators and commissioning
  suites integrate with their engineering tools. Safety functions: certified
  procedures on the real machine.
- Motion control with tight timing (servo loops, synchronized axes): the network and
  the twin's step are too slow; that belongs to the drive's own tools.
- A controller's state machine alone: unit tests in its own language may be enough.

> [!IMPORTANT]
> **Open questions.** OpenPLC first: check with the current runtime (version 4) that
> it still polls remote Modbus devices, where the polling period is set, how located
> variables map to registers, and whether it runs on a Pi 4 or Pi 5 with the current
> Raspberry Pi OS (decision 13); check whether it can be an OPC UA client. Avian's
> 0.20 release decides the physical mode; check the discrete tick at small steps.
> The firmware's I/O interface must be designed in Chapter 14. Risk: the plant and
> control split is the largest refactoring of `twin2-core` after the physical mode;
> coordinate it with Chapters 6 and 20 so it is explained once.
