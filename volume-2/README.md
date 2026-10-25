# Bevy Beyond Games, Volume 2: Simulation, Physics and Devices

The second volume of [*Bevy Beyond Games*](../README.md) takes the simulated plant of
Volume 1 and connects it. Part I adds the ecosystem crates that simulations need:
configuration files with loading flows, reproducible random streams, saved scenarios,
user-defined rules in a scripting language, async I/O with tokio, and a signal model
for sensors and actuators. Part II adds physics with Avian: conveyors, mechanisms,
spatial queries as sensors, reproducible runs and vehicles. Part III goes out along
the wire, to industrial protocols, ESP32 nodes, terminal dashboards, Raspberry Pi
gateways, recordings and robots. Part IV closes the loop: a real controller drives
the simulated plant, and the capstone assembles version 2 of Volume 1's
production-line twin.

**Status:** preliminary edition, being written. Chapters 1–11, 13–17 and 19 are
written; their crates support Bevy 0.20 or do not depend on Bevy, and the physics
chapters use Avian 0.8, its release for Bevy 0.20. Chapters 12 and 18 are written but
for one section each: free navigation, which waits for a navigation crate, and Copper.
The capstone, Chapter 20, is written in a preliminary version, before the volume's
cutoff for crates in mid-January 2027, so that Volume 3 can build on the twin: the
`twin2-*` crates as it describes them are the twin's release 0.1.0, tagged
`volume-2-twin-0.1.0`. It is revised after the cutoff. The plan behind the volume is
[`planning/volumes-2-3-plan.md`](../planning/volumes-2-3-plan.md).

The code is a Cargo workspace of its own in [`code/`](code/): one crate per chapter
(`crates/chNN-*`), the twin's version 2 in the `twin2-*` crates, and the ESP32 firmware
in a workspace of its own (`code/firmware/`). Run everything from `volume-2/code/`, for
example `cargo run -p ch02-randomness --example ch02_streams`.

## Contents

<!-- toc:start -->
[Preface](book/chapters/00-preface.md)


**Part I — Foundations**

| | Chapter |
|---|---|
| 1 | [Data Formats and Loading Flows](book/chapters/01-data-formats-and-loading-flows.md) |
| 2 | [Reproducible Randomness](book/chapters/02-reproducible-randomness.md) |
| 3 | [Saving Scenarios](book/chapters/03-saving-scenarios.md) |
| 4 | [User-Defined Rules with Scripting](book/chapters/04-user-defined-rules.md) |
| 5 | [Async Ecosystems](book/chapters/05-async-ecosystems.md) |
| 6 | [Signals in the ECS](book/chapters/06-signals-in-the-ecs.md) |

**Part II — Physics with Avian**

| | Chapter |
|---|---|
| 7 | [The Physics Step](book/chapters/07-the-physics-step.md) |
| 8 | [Material Flow: Conveyors, Sensors and Collision Events](book/chapters/08-material-flow.md) |
| 9 | [Mechanisms: Joints, Motors and a Robot Cell](book/chapters/09-mechanisms.md) |
| 10 | [Spatial Queries](book/chapters/10-spatial-queries.md) |
| 11 | [Reproducible Physics](book/chapters/11-reproducible-physics.md) |
| 12 | [Vehicles and Routing](book/chapters/12-vehicles-and-routing.md) |

**Part III — Sensors and Actuators**

| | Chapter |
|---|---|
| 13 | [Industrial Protocols: MQTT, OPC UA and Modbus](book/chapters/13-industrial-protocols.md) |
| 14 | [ESP32 Nodes](book/chapters/14-esp32-nodes.md) |
| 15 | [Terminal Dashboards](book/chapters/15-terminal-dashboards.md) |
| 16 | [Raspberry Pi at the Edge](book/chapters/16-raspberry-pi-at-the-edge.md) |
| 17 | [Recording and Replay](book/chapters/17-recording-and-replay.md) |
| 18 | [Robots: Zenoh, Copper and ROS 2](book/chapters/18-robots.md) |

**Part IV — Closing the Loop**

| | Chapter |
|---|---|
| 19 | [Virtual Commissioning and Hardware in the Loop](book/chapters/19-virtual-commissioning.md) |
| 20 | [Capstone: The Twin, Version 2](book/chapters/20-capstone-the-twin-version-2.md) |
<!-- toc:end -->
