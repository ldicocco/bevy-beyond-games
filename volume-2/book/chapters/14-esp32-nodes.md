# Chapter 14 · ESP32 Nodes

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, second chapter. Builds on Volume 1, Chapter 13
> (threads, channels, a wire protocol), and on Chapters 5 (tokio tasks), 6 (signals)
> and 13 (MQTT). Crates: on the node `esp-hal`, `esp-rtos`, `esp-radio` (beta),
> `embassy-executor`, `embassy-net`, `embassy-sync`, `embassy-time`, `trouble-host`,
> `rust-mqtt` or `minimq`, `embedded-tls`, `heapless`; shared `postcard`, `serde`;
> in the application `bevy_serialport` (or `serialport`), `rumqttc`, `btleplug`;
> tools `esp-generate`, `espflash`. Bevy 0.20 status: the firmware does not depend
> on Bevy, `bevy_serialport` 0.13 supports 0.20; `esp-radio` 1.0.0-beta.1 is the
> main risk. Plan: Section 2 (decisions 14 and 17), Sections 8.6 and 8.7, Appendix A.3.

Sooner or later a signal you need is on no network at all. A press has no free input
on its PLC, but you want its tool temperature; a test bench needs a light barrier, a
load cell and two relays, and nobody wants to buy a PLC for that. The usual answer
is a microcontroller next to the machine: it reads the sensors, drives the
actuators, and reports to the application. This book uses the ESP32 family:
inexpensive, with Wi-Fi and Bluetooth on the chip, and well supported by Rust.

You will write the firmware in Rust as well, without an operating system and without
the standard library: `no_std`, with Embassy, an async runtime for microcontrollers.
If you followed Chapter 5, the shape will be familiar: tasks that wait, channels
between them, timers. What changes is the budget: a few hundred kilobytes of RAM, no
allocator, and nobody to restart the program when it fails.

The firmware and the Bevy application share one crate with the message types. That
decision buys more than it costs: the compiler keeps both sides in agreement, and
the crate's version is the protocol's version. The chapter then connects a node to
Bevy in three ways (USB serial, Wi-Fi with MQTT, Bluetooth LE) and shows when to use
each.

**In this chapter you will learn:**
- what a microcontroller node is for, and what it decides on its own
- how a `no_std` firmware with Embassy is structured, and how its tasks mirror the
  tokio tasks of Chapter 5
- how to share message types between firmware and application without an allocator,
  and how to frame them on a serial line with COBS
- how to connect a node to Bevy over USB serial, Wi-Fi with MQTT, and Bluetooth LE
- how one `embedded-hal` driver reads the same sensor on an ESP32 and on a Raspberry Pi
- how a node keeps device time, watches a heartbeat and falls back to a safe state
- how to follow the chapter without a board

## A node next to the machine

A node does what the application cannot. It samples a sensor at an exact rate from
a hardware timer, debounces a switch, generates a PWM signal, and can close a small
control loop with a deadline. Above all, it is the one that stays when the link
goes. If the application crashes or the Wi-Fi drops, the node notices the missing
heartbeat and puts its outputs into a defined state by itself. Chapter 6 said that
Bevy is supervisory and control stays in the controller; for a test bench, the ESP32
*is* that controller.

The examples use an ESP32-C3 or C6. Both are RISC-V parts that build with upstream
Rust, and both have a built-in USB serial and JTAG interface, so one cable flashes
the chip, carries its log and carries data. The C6 adds Wi-Fi 6 and an 802.15.4
radio (Thread, Zigbee). The S3 appears only where an example needs its camera
interface or more performance, with Espressif's Xtensa toolchain from `espup`.

## A `no_std` firmware with Embassy

`no_std` means the firmware links only `core` (and `alloc` if you add a heap): no
threads, no files, no heap by default. Embassy fills the gap with an async executor.
Each task is a future allocated statically at compile time; when no task can make
progress, the executor puts the CPU to sleep until an interrupt wakes it. On the
ESP32, three crates provide the rest: `esp-hal` for the peripherals (and the
`embedded-hal` traits), `esp-rtos` for the scheduler and the Embassy integration (it
replaced `esp-hal-embassy`), and `esp-radio` for Wi-Fi, Bluetooth and ESP-NOW.

Plan:
- A project from `esp-generate`, flashed and monitored with `espflash`; `main`
  initializes `esp-hal`, starts `esp-rtos` (its start call changed between 0.2 and
  0.4: check) and spawns the tasks.
- `esp-radio` currently needs `esp-hal`'s `unstable` feature: what that means.

## Embassy tasks, tokio tasks

| Concern | Application (tokio, Chapter 5) | Node (Embassy) |
|---|---|---|
| A task | a future passed to `tokio::spawn` | a function marked `#[embassy_executor::task]`, started by a `Spawner` |
| A channel | tokio's `mpsc` | `embassy_sync::channel::Channel`, fixed capacity, in a `static` |
| Waiting | `tokio::time::sleep`, `interval` | `embassy_time::Timer`, `Ticker` |
| Memory | the heap | sized at compile time |

Plan:
- The node's tasks: sampling (a `Ticker` per sensor group), the link, actuators
  (limits, the heartbeat watch), status: the I/O boundary seen from the other end.

## One message crate

The message types live in one crate that both sides depend on: a `no_std` crate with
`serde` derives, encoded with `postcard`. The firmware has no allocator, so the types
use fixed-size arrays and `heapless` collections instead of `String` and `Vec`.
`postcard` is compact and not self-describing: both sides must agree on the types,
which the shared crate guarantees within one version. A `Hello` message at
connection time carries the protocol version, so a mismatch is reported instead of
decoded as garbage.

On a serial line, messages also need boundaries. COBS (consistent overhead byte
stuffing) encodes a frame so that it contains no zero byte, and a zero ends each
frame; a receiver that starts in the middle of a stream skips to the next zero and
is in step again. `postcard` provides `to_slice_cobs` and `from_bytes_cobs`, and an
`accumulator` module for input that arrives in pieces.

```rust
// Illustrative only: the shape of the shared messages, not a final API.
#[derive(Serialize, Deserialize)]
enum NodeMessage {
    Hello { node: u16, protocol: u16 },
    Reading { signal: u16, value: f32, at_us: u64, quality: Quality },
    Ack { command: u32, ok: bool },
    Heartbeat { seq: u32 },
}
```

Plan:
- Device time: microseconds since boot from `embassy-time`, mapped by the
  application with the offset learned from `Hello` and heartbeats (Chapter 6).
- Commands carry a sequence number, acknowledged by the node; the actuator entity's
  state follows. Rules for evolving the crate (check what `postcard` tolerates).

## One driver, two boards

Plan:
- `embedded-hal` 1.0 defines traits for I²C, SPI, pins and delays; `esp-hal`
  implements them on the ESP32, `linux-embedded-hal` and `gpiocdev-embedded-hal` on
  the Raspberry Pi (Chapter 16), so one sensor driver reads the same sensor on both boards.
- Blocking traits on Linux, async traits (`embedded-hal-async`) under Embassy: how a
  driver serves both (check current drivers).

## Three links to Bevy

| Link | On the node | In the application | Good for | Limits |
|---|---|---|---|---|
| USB serial | USB serial and JTAG, COBS frames | `bevy_serialport`, or `serialport` on a thread | a bench, one node, development | a cable, one host |
| Wi-Fi and MQTT | `esp-radio`, `embassy-net`, `rust-mqtt` or `minimq` | `rumqttc`, through a broker | many nodes, the plant network | a network, a broker, power |
| Bluetooth LE | `esp-radio`, `trouble-host` | `btleplug` | battery nodes, a laptop nearby | range, small payloads |

Plan:
- USB serial: logs and binary frames on one port conflict, so frames go on the data
  path and logs elsewhere (check `esp-println`). `bevy_serialport` provides
  `SerialPortPlugin`, `SerialResource` and `SerialData` messages; its documented
  write is `send_string`, so binary frames may need `serialport` on a thread
  (Volume 1, Chapter 13; check).
- Wi-Fi and MQTT: a Wi-Fi station, an `embassy-net` stack with DHCP, an MQTT client.
  `rust-mqtt` and `minimq` speak MQTT 5 only and need no allocator; pick one after a
  trial. The node's last will marks it lost (check support in both). `embedded-tls`
  is a TLS 1.3 client with limited certificate checking without `std` (check), so
  the chapter keeps MQTT on a trusted local segment and says so.
- Bluetooth LE: services, characteristics, notifications; `trouble-host` as a
  peripheral with a GATT server on `esp-radio`'s controller (check how they
  connect); `btleplug` as a central on a tokio task; the same `postcard` messages in
  a characteristic (size limits and pairing: check). ESP-NOW as a pointer.

## The node keeps itself safe

A node that drives an actuator must assume the application will disappear at the
worst moment, so the firmware enforces three things on its own. Limits: every
command is checked against limits compiled into the node, whatever the application
asked for. A heartbeat: the application sends one at a fixed period, and if several
are missed, the actuator task puts its outputs into their defined state (belt
stopped, heater off) and reports why when the link returns. A watchdog: if the
firmware itself hangs, the hardware resets it, and the outputs start in the same
defined state. Chapter 6's warning still holds above all of this: emergency stops
and safety functions stay in hardware, not in this firmware either.

## Without a board

Plan:
- The node's logic (messages, limits, heartbeat, command states) in a `no_std` crate
  without `esp-hal`, tested with `cargo test`; a simulated node on the host speaks the
  same protocol over a virtual serial port pair (check `socat`), TCP or MQTT.
- Wokwi simulates ESP32 boards running Rust firmware (check the chip and the radio).

## The example

Plan:
- `ch14_node_firmware` (firmware, own workspace): a light barrier on a debounced GPIO
  input, a temperature sensor on I²C, a relay on an output; a feature selects the
  link (serial, MQTT, Bluetooth).
- `ch14_node_sim` (headless): the node logic on the host, for readers without a board.
- `ch14_serial_node` (headless): reads COBS frames, prints readings with mapped
  device time, sends a command and waits for its acknowledgment; `ch14_ble_node`
  does the same over Bluetooth.
- `ch14_node_panel` (window): Chapter 6's panel with the node as source; pull the
  cable and watch quality fall; stop the heartbeat and watch the relay drop.

## The twin, version 2

Plan:
- `twin2-messages`, the shared `no_std` crate, and `twin2-node`, the firmware in its
  own workspace: it measures a real station (a light barrier and a cycle counter)
  and feeds the twin in shadow mode (plan Section 9.5). In `twin2-io`: a serial
  source, and the mapping from node messages to MQTT topics.

## When not to write firmware

Plan:
- The sensor already speaks Modbus or OPC UA (Chapter 13), or the machine's PLC has a
  free input: use those.
- Ready-made services (over-the-air updates, full TLS, an HTTP server): the ESP-IDF
  route with `std` (not this book's, decision 17), or a Raspberry Pi (Chapter 16).
- Safety functions: never on this node.

> [!IMPORTANT]
> **Open questions.** Pick the reference board (C3 or C6). `esp-radio` is in beta, so
> its API may change before 1.0: pin one tested combination (today `esp-hal` 1.2,
> `esp-rtos` 0.4, `esp-radio` 1.0.0-beta.1, `embassy-executor` 0.10; check what
> `esp-generate` produces) and check that Wi-Fi and Bluetooth build together. Choose
> `rust-mqtt` or `minimq`. Check byte-level writes in `bevy_serialport`, logs and
> frames on one USB port, `trouble-host` on `esp-radio`, `embedded-tls` without
> `std`, and Wokwi. Find a temperature sensor with a maintained `embedded-hal` 1.0
> driver. Design the firmware's I/O behind an interface: Chapter 19 runs the same
> control logic with inputs from the twin. Over-the-air updates are left out.
