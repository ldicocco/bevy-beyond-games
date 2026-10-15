# Chapter 16 · Raspberry Pi at the Edge

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, fourth chapter. Builds on Volume 1,
> Chapters 11 (headless simulation), 13 (threads and channels) and 28 (features, a
> slim headless service), and on Chapters 13 (MQTT, brokers), 14 (ESP32 nodes,
> `embedded-hal` drivers) and 15 (terminal dashboards). Crates: `gpiocdev` and
> `gpiocdev-embedded-hal` (GPIO), `linux-embedded-hal` (I²C, SPI), `rumqttc`,
> `socketcan`; Mosquitto as the broker; `cargo-zigbuild` (`cross` has had no release
> since 2023). Bevy 0.20 status: no crate here depends on Bevy; a
> headless Bevy application runs on the Pi today; a windowed panel waits for
> measurements of wgpu on the board. Plan: Section 2 (direction 12, decision 15),
> Sections 8.6, 8.7 and 9.5, Appendix A.3.

Between the ESP32 next to the machine and the workstation in the office there is
room for a third computer: a small Linux board in the control cabinet. It runs for
years without a keyboard, hosts the broker the nodes talk to, reads a few sensors of
its own, and connects the shop floor's devices to the plant network. In this book
that board is a Raspberry Pi of the Pi 4 or Pi 5 class: the classic, Linux-based
boards, not the Pico microcontrollers, whose role the ESP32 already plays.

For a Rust programmer the Pi is the easy part of Part III. It runs Linux, with the
standard library, threads, tokio, and Bevy. Two things differ from your
workstation. The hardware I/O (GPIO lines, I²C and SPI buses) comes from the kernel
through device files. And the deployment: you build on a fast machine for a slow
one, and the program runs as a service that starts with the board and restarts when
it fails.

The chapter does three things with the Pi. It reads sensors and drives outputs
through Linux's interfaces, with the same `embedded-hal` driver the ESP32 used in
Chapter 14. It becomes a gateway: the broker for the nodes and the bridge to the
plant network. And it runs the twin's core headless next to the line, as Volume 1,
Chapter 11 ran simulations without a window. A touch panel comes last, and only
after measuring.

**In this chapter you will learn:**
- what a Raspberry Pi is for in a plant, next to ESP32 nodes and workstations
- how Linux exposes GPIO, I²C and SPI, and how to use them with `gpiocdev` and
  `linux-embedded-hal`
- why `rppal` is no longer the default choice
- how to run Chapter 14's sensor driver unchanged on the Pi
- how to make the Pi a gateway: broker, bridge to the plant network, translation
- how to run a headless Bevy application on the Pi, and when a windowed panel is
  realistic
- how to cross-compile for 64-bit ARM Linux and run the result as a service
- how to reach a CAN bus with `socketcan`

## Why a third computer

Could the ESP32 nodes not talk to the workstation directly? On a bench they can, and
Chapter 14 does exactly that. In a plant, three things get in the way. The
workstation is not always on, but the nodes report all the time. The network the
nodes live on is usually separated from the plant network, for good reasons. And
when the uplink fails, someone has to keep the readings until it returns. A Pi in
the cabinet solves all three: it is always on, it sits on both networks, and it can
buffer. The device timestamps of Chapter 6 make late delivery harmless, because a
reading still says when it was true.

## GPIO, I²C and SPI from Linux

Linux owns the hardware, and user programs reach it through device files: one GPIO
character device per GPIO chip (`/dev/gpiochipN`), one file per I²C bus
(`/dev/i2c-N`), and one per SPI device (`/dev/spidevB.C`). The older sysfs interface
for GPIO is deprecated. Access is a matter of file permissions, so a service runs as
a user in the right groups instead of as root.

Plan:
- `gpiocdev`: requests built with `Request::builder()`; inputs with a bias, edge
  detection and a debounce period; outputs with an initial value; async through its
  `tokio` module. Edge events carry a kernel timestamp, the reading's device time
  (check which clock). Lines found by name (`find_named_line`), not chip number,
  since the numbering differs between Pi models (check on Raspberry Pi OS).
- `linux-embedded-hal`: `I2cdev` and `SpidevDevice` implement the `embedded-hal` 1.0
  traits, so Chapter 14's driver runs unchanged. Its GPIO pin type wraps the older
  `gpio-cdev` crate, so the book's pins come from `gpiocdev-embedded-hal`, which offers
  the traits over `gpiocdev` (decision 19).
- Why not `rppal`: archived in July 2025. It works up to the Pi 5 but gets no more
  updates, while `gpiocdev` and `linux-embedded-hal` work on any Linux board.
- Enabling I²C and SPI, and the 3.3 V limit: industrial 24 V signals reach the Pi
  only through isolated input modules or a HAT.

## The gateway

The gateway has three jobs. It is the broker for the local nodes. It forwards
selected topics to the plant: Mosquitto can bridge to another broker, so most of
this is configuration, not code. And it translates where the plant wants something
other than what the nodes send: the `postcard` messages of Chapter 14 become JSON
or Sparkplug B (Chapter 13), or values in an OPC UA server.

Should the gateway be a Bevy application? A gateway that only translates messages
has no use for an ECS, and a plain tokio service is simpler. Once it holds the
signal model (quality, staleness, the tag map, link states), the model of Chapter 6
starts to pay off, and a headless Bevy application is the natural home. Volume 1,
Chapter 28's `bevy_ecs` without the engine is the option in between.

Plan:
- Mosquitto from the distribution's packages: listeners, authentication, MQTT 5 for
  the ESP32 clients, a bridge to the plant broker (check current defaults).
- Store and forward: a bounded buffer that survives a restart; Chapter 17's
  recorder as that buffer (check whether it fits).
- Two networks, one board: a firewall, and no BRP on the plant side (Volume 1,
  Chapter 17).

## A headless twin on the Pi

Plan:
- `twin2-core` under `MinimalPlugins`, without a GPU (Volume 1, Chapters 11 and 27),
  built slim with `default-features = false` (Volume 1, Chapter 28).
- Shadow mode next to the line: fed by the nodes' readings, it publishes predicted
  against measured values and its KPIs over MQTT.
- Watched over SSH with Chapter 15's terminal dashboard.
- Measured on a Pi 4 and a Pi 5: tick rate, memory, CPU load, and throttling when the
  board runs hot.

## A touch panel, after measuring

A screen on the cabinet door, showing the line, is a tempting next step: the Pi has
display outputs and supports touchscreens, and Bevy runs on Linux. But Bevy renders
through wgpu, which on the Pi uses Mesa's Vulkan driver for the board's GPU, and a
3D view that is smooth on a workstation may not be smooth there. Measure before you
plan around it: run the panel with frame-time diagnostics (Volume 1, Chapter 14) on
the exact board you will install. If the numbers are poor, you still have options:
a 2D panel, a lower resolution, a reduced update rate, the panel on another device
as a BRP client of the Pi (Volume 1, Chapter 17), or no panel at all and the
terminal dashboard of Chapter 15 over SSH. Volume 3 returns to remote views with
replication.

## Cross-compiling and running as a service

Building on the Pi works, but slowly. The usual route is to cross-compile on the
workstation for `aarch64-unknown-linux-gnu`. The compiler is the easy part; linking
against the target's C library is where it gets awkward. `cargo-zigbuild` uses Zig
as the linker and lets you choose the glibc version to link against. `cross` builds
inside a container that has the target's toolchain and libraries; its last crates.io
release dates from 2023, and its documentation suggests installing from Git (check).
A headless application without system libraries cross-compiles easily; a windowed
one needs the target's libraries, which favors `cross` or a build on the board.

Plan:
- Copy with `rsync`; a systemd unit that restarts on failure; a dedicated user in
  the hardware groups; logs to the journal (Bevy's log output goes to standard
  error).
- Configuration and the tag map next to the binary (Chapter 1).
- Updates and rollback: keep the previous binary.
- SD cards wear out under constant writes: logs and recordings on an SSD or in RAM.

## CAN with `socketcan`

Plan:
- Where CAN appears: drives, battery systems, automated guided vehicles; higher
  layers such as CANopen named, not taught.
- A CAN HAT (for example one with an SPI CAN controller, check) appears as a network
  interface such as `can0`; bring it up with a bit rate.
- `socketcan` reads and writes frames, asynchronously with tokio (check the feature);
  the tag map gains CAN addresses (identifier, byte offset, scaling).
- The ESP32's TWAI controller with an external transceiver as a node on the same bus
  (check `esp-hal`'s status).
- Readers without a CAN HAT use Linux's virtual CAN interface (`vcan`).

## Outputs and safety

A relay on a Pi's GPIO is an actuator, and Chapter 6's rule applies: Bevy
supervises, while real-time control and safety stay in the controller. Linux is no
more real-time than Bevy: the kernel timestamps an edge precisely, but your
program's reaction to it has no bound, so fast loops stay on the ESP32 or the PLC.
One question is specific to Linux: what happens to an output when your program
exits or crashes? The program releases the line, and what the line does then
depends on the kernel and the driver (check). Do not rely on it. Give every output
a defined state on start and on a clean exit, and wire relays so that the
de-energized state is the safe one.

## The example

Plan:
- `ch16_gpio` (headless, on a Pi): a light barrier on an input with edge events and
  kernel timestamps, a relay on an output; readings into Chapter 6's entities; the
  output returns to its defined state on exit.
- `ch16_i2c_sensor` (headless, on a Pi): Chapter 14's driver on `I2cdev`.
- `ch16_gateway` (headless service): ESP32 nodes publish to Mosquitto on the Pi; the
  gateway republishes as JSON to a plant broker and buffers while the uplink is down.
- `ch16_edge_twin` (headless): the twin core in shadow mode, with a terminal dashboard.
- `ch16_panel_bench` (window): frame times of a 2D panel and a 3D view, on a Pi 4
  and a Pi 5.
- `ch16_can` (headless): frames from `can0`, or from `vcan0` on any Linux machine.
- Readers without a Pi: most examples run on any Linux machine; simulated GPIO chips
  through the kernel's `gpio-sim` module (check).

## The twin, version 2

Plan:
- The Raspberry Pi gateway next to the line, running the headless twin core (plan
  Section 9.5): a slim edge binary in `twin2-app` (name to settle), Mosquitto and
  the bridge.
- Shadow mode on the Pi, fed by the ESP32 nodes of Chapter 14.
- Possibly the PLC on the same board: OpenPLC's runtime also runs on a Pi
  (Chapter 19; check with the current version).

## When not to use a Raspberry Pi

Plan:
- Hard real-time I/O: an ESP32 or a PLC.
- Harsh environments (temperature, 24 V supply, DIN rail, certification): an
  industrial PC or an industrial device built around a Pi compute module.
- Only a broker: any server the plant already runs.

> [!IMPORTANT]
> **Open questions.** The GPIO stack is settled (decision 19); check
> `gpiocdev-embedded-hal`'s maturity on both boards. Check GPIO line names and chip numbering on a Pi 4 and a
> Pi 5 with the current Raspberry Pi OS, which clock edge timestamps use, and what
> happens to an output line when its request is released. Measure wgpu with Bevy 0.20
> on both boards before promising a panel. Check `cargo-zigbuild` for a windowed build. Check Mosquitto's current default configuration, a CAN HAT and the
> `socketcan` async feature, and `gpio-sim` for readers without hardware. Risk:
> hardware variety; every board-specific claim needs a test on the board.
