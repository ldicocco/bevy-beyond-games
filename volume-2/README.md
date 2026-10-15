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

**Status:** being written. Until a chapter is written, its sketch in
[`sketches/`](sketches/) fixes its scope ([all sketches as one PDF](sketches/Volume-2-Sketches.pdf)).
The plan behind them is [`planning/volumes-2-3-plan.md`](../planning/volumes-2-3-plan.md).
The volume's code will be a Cargo workspace of its own in `code/`.

## Contents

<!-- toc:start -->
Preface (planned)


**Part I — Foundations**

| | Chapter |
|---|---|
| 1 | Data Formats and Loading Flows (planned) |
| 2 | Reproducible Randomness (planned) |
| 3 | Saving Scenarios (planned) |
| 4 | User-Defined Rules with Scripting (planned) |
| 5 | Async Ecosystems (planned) |
| 6 | Signals in the ECS (planned) |

**Part II — Physics with Avian**

| | Chapter |
|---|---|
| 7 | The Physics Step (planned) |
| 8 | Material Flow: Conveyors, Sensors and Collision Events (planned) |
| 9 | Mechanisms: Joints, Motors and a Robot Cell (planned) |
| 10 | Spatial Queries (planned) |
| 11 | Reproducible Physics (planned) |
| 12 | Vehicles and Routing (planned) |

**Part III — Sensors and Actuators**

| | Chapter |
|---|---|
| 13 | Industrial Protocols: MQTT, OPC UA and Modbus (planned) |
| 14 | ESP32 Nodes (planned) |
| 15 | Terminal Dashboards (planned) |
| 16 | Raspberry Pi at the Edge (planned) |
| 17 | Recording and Replay (planned) |
| 18 | Robots: Zenoh, Copper and ROS 2 (planned) |

**Part IV — Closing the Loop**

| | Chapter |
|---|---|
| 19 | Virtual Commissioning and Hardware in the Loop (planned) |
| 20 | Capstone: The Twin, Version 2 (planned) |
<!-- toc:end -->
