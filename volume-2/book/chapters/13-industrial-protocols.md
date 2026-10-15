# Chapter 13 · Industrial Protocols: MQTT, OPC UA and Modbus

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, first chapter. Builds on Volume 1,
> Chapters 13 (threads, channels, where tokio fits) and 17 (BRP as Bevy's own remote
> protocol), and on Chapters 5 (tokio tasks) and 6 (signals, sources, the tag map).
> Crates: `rumqttc`, `rumqttd`, `sparkplug-rs`, `async-opcua` (client and server),
> `open62541` (the alternative), `tokio-modbus`; Mosquitto as the external broker.
> Bevy 0.20 status: none of these crates depends on Bevy; can be written now. Plan:
> Sections 8.3 to 8.5, 8.7 and 9.5, Appendix A.3.

Volume 1, Chapter 17 gave your application a remote protocol of its own. BRP exposes
the `World` to any program that can send JSON, and for your own tools it is the
right choice. A plant, however, already has its languages, older and slower to
change than any application. A PLC, a drive, an energy meter, a SCADA system or a
historian does not speak BRP. It speaks MQTT, OPC UA or Modbus, and it will still
speak them in twenty years.

This chapter teaches the three from the point of view of Chapter 6's signal model.
Each protocol becomes a *source*: a client on a tokio task that reads values from
the plant, writes readings into sensor entities, and sends actuator commands back.
Each can also run the other way round, with the application as the *server*: the
plant's software, and in Chapter 19 a PLC, then reads the twin as if it were a
machine.

Why three? Because they answer different questions. MQTT moves messages from
whoever has them to whoever wants them, through a broker. OPC UA describes a machine
as a typed, browsable model with timestamps and quality. Modbus reads and writes
numbered registers, and nothing more. You will meet all three on the same shop
floor, often in the same control cabinet.

**In this chapter you will learn:**
- what MQTT, OPC UA and Modbus each model, and which one fits a given device
- how each protocol becomes a source behind Chapter 6's sensor and actuator entities
- how the tag map connects a signal to a topic, a node or a register
- how to run a broker, and what Sparkplug B adds to MQTT
- how to serve the twin over OPC UA and Modbus, so other software reads it as a machine
- where protocols carry timestamps and quality, and what to do where they do not
- how these protocols compare with BRP

## Three protocols, three questions

| Protocol | Model | Who starts an exchange | Time and quality | Typical peers |
|---|---|---|---|---|
| MQTT | topics through a broker | the publisher | whatever the payload carries | gateways, ESP32 nodes, cloud services |
| OPC UA | a typed address space of nodes | the client (reads, or subscriptions) | status code and timestamps on every value | PLCs, machines, SCADA, historians |
| Modbus | four tables of numbered bits and registers | the client, by polling | none | drives, meters, remote I/O, small PLCs |

For this book the fourth column matters most. OPC UA carries a timestamp and a
quality on every value, as Chapter 6's readings do; MQTT carries whatever you put
in the payload; Modbus carries neither, and the client must supply them. That
difference shapes the three sources below more than any API does.

## A contract, not a type path

As a server, your application offers its signals to software it does not control,
and here the comparison with BRP is instructive. BRP names things by type path, so
its clients see your internal structure, and a renamed field breaks them; Volume 1,
Chapter 17 recommended custom methods to give clients a stable contract. An
industrial protocol takes that idea to its end: the contract is a tag namespace,
decoupled from the ECS by the tag map. BRP stays for your own tools; the protocols
of this chapter are for the plant's.

## One source per protocol

Plan:
- Each client runs on a tokio task (Chapter 5) behind Chapter 6's I/O boundary:
  readings in before the tick, commands out after it, channels in between.
- Each link has a state (connected, reconnecting, lost) that sets the quality of its
  readings; reconnection with backoff lives in the task.
- The tag map (Chapter 1's assets) gains one address kind per protocol:

| Signal | MQTT | OPC UA | Modbus |
|---|---|---|---|
| barrier at the end of belt 3 | `plant/line1/belt3/barrier` | `ns=2;s=Line1.Belt3.Barrier` | discrete input 12 |
| oven temperature | `plant/oven2/temperature` | `ns=2;s=Oven2.Temperature` | input registers 100 and 101 (f32) |
| belt 3 drive command | `plant/line1/belt3/run/set` | `ns=2;s=Line1.Belt3.Run` | coil 7 |

## MQTT

MQTT is publish and subscribe through a broker. A client publishes a message to a
topic, a slash-separated name such as `plant/line1/belt3/barrier`, and the broker
forwards it to every client subscribed to a matching filter. Three features matter
for signals: the quality-of-service level (at most once, at least once, exactly
once), *retained* messages, which give a new subscriber the last value at once, and
the *last will*, which the broker publishes on a client's behalf when that client
disappears. The last will is how a subscriber learns that a node is gone, and
Chapter 6 turns it into readings marked bad. The payload is yours to define: JSON
when other software must read it, Chapter 14's `postcard` messages between the
book's own programs.

Plan:
- `rumqttc`: `MqttOptions`, `AsyncClient` and its `EventLoop`, which a task polls
  continuously because polling drives the connection; commands on their own topics.
- Brokers: Mosquitto on the Pi of Chapter 16; `rumqttd` embedded in examples and
  tests. The ESP32 clients of Chapter 14 speak only MQTT 5, so the broker must
  support it; `rumqttc` has a `v5` module, and TLS through rustls.

## Sparkplug B

Plain MQTT leaves three questions open: what is in a payload, whether a publisher is
still alive, and whether you missed a message. Sparkplug B, an Eclipse
specification, answers them for industrial use. It fixes the topic namespace
(starting with `spBv1.0`, then a group, a message type and the node), defines a
protobuf payload of named, typed and timestamped metrics, and adds *birth* and
*death* messages that announce what a node publishes and when it has gone away.
Sequence numbers reveal a lost message, and a host that sees a gap asks the node to
publish its birth again.

Plan:
- `sparkplug-rs` provides the payload types and topic names; the session logic
  (births, deaths, sequence numbers, rebirth) is the chapter's own state machine.
  Use Sparkplug when the plant's SCADA expects it, plain topics otherwise.

## OPC UA

OPC UA is the protocol of the modern machine. A server publishes an *address
space*: nodes connected by references, organized into folders and objects, each
identified by a node id. A variable's value arrives as a *data value*: the value, a
status code, a source timestamp and a server timestamp. That is Chapter 6's reading
almost field for field, which is no accident, since Chapter 6 took its quality model
from OPC UA's status codes. A client can read a value once, or create a
*subscription* with monitored items, and the server then sends changes as they
happen, at the sampling interval the client asked for.

Plan:
- Client: `async-opcua`'s client on a tokio task; node ids from the tag map;
  subscriptions turned into readings; writes to actuator variables as commands;
  certificates and trust lists, with security mode "None" only on a lab bench.
- Server: `async-opcua`'s server with custom node managers (its `node-managers`
  sample, check the API): stations as objects, sensors as variables, actuators as
  writable variables, the namespace built from the relationships.
- `open62541`: bindings to the widely used C library, for a feature `async-opcua`
  lacks or a stack the plant already trusts, at the cost of a C build.

## Modbus

Modbus is older than most of the people who use it, and simpler than either of the
others. A client asks a server for a range of numbered items and gets them back.
There are four tables: *coils* (bits you can write), *discrete inputs* (bits you can
only read), *input registers* (16-bit words you can only read) and *holding
registers* (words you can write). There are no names, no types, no timestamps and no
quality. A 32-bit float spans two registers, and which word comes first is the
device's choice, documented, with luck, in its manual. Everything Chapter 6 wants
from a reading, the client adds itself: the time the response arrived, and a quality
derived from whether the request succeeded.

Plan:
- `tokio-modbus` as a client over TCP (port 502) and RTU (serial, usually RS-485);
  one poll loop per device, adjacent registers in one request; scaling, signedness
  and word order in the tag map.
- Server: the `tcp-server` feature, answering from a register image; writes to coils
  and holding registers become commands. `rmodbus`, which also builds without `std`
  (check), for a Modbus node on an ESP32.

## The twin as a server

When the twin serves its signals, other software cannot tell it from a machine, and
Chapter 19 depends on that. The design follows the I/O boundary. After each
simulation tick a system copies the signal layer into a *process image*, the values
of one consistent instant; the server tasks answer from the latest image and never
touch the `World`. Writes from clients go the other way, as commands through a
channel, and take effect in the inbound set of the next tick. A client never sees
half a tick, and a write never changes the model in the middle of one. The OPC UA
namespace and the Modbus register map are both generated from the tag map, and the
source timestamp is the simulated time, so servers suit runs at real-time pace.

## Writing to the plant

Every write in this chapter can reach a real actuator, so Chapter 6's rule applies:
Bevy supervises, while real-time control and safety stay in the controller. Prefer
writing a setpoint to a PLC that checks it over writing an output directly. And
anyone who can reach a Modbus server can write its coils, so a write-capable server
belongs on a separated network segment, never on the office network.

## The example

Plan:
- `ch13_mqtt` (headless): `rumqttd` in-process; Chapter 6's simulated cell
  publishes, a device source subscribes; killing the publisher triggers its last
  will, and the readings turn bad. A Sparkplug variant shows births, a death, and a
  sequence gap leading to a rebirth request.
- `ch13_opcua` (headless): the cell as an OPC UA server, and a client subscribing to
  it that prints source timestamps and status codes.
- `ch13_modbus` (headless): server and client; a float in both word orders; a timeout.
- `ch13_protocol_panel` (window): Chapter 6's panel with the source switchable
  between simulation, MQTT, OPC UA and Modbus.

## The twin, version 2

Plan:
- `twin2-io`: an MQTT client, an OPC UA server and a Modbus server over the signal
  layer, each enabled by configuration (plan Section 9.5). Chapter 16 hosts the
  broker; Chapter 19 points OpenPLC at the Modbus server.

## When not to use these protocols

Plan:
- Your own tools: BRP (Volume 1, Chapter 17), or a replication crate (Volume 3,
  Chapter 14). A plant with an OPC UA aggregation server or a historian: connect
  once, to it.
- Conversion between many devices: a gateway (Chapter 16), not the Bevy application.
- Modbus when the device also offers OPC UA.

> [!IMPORTANT]
> **Open questions.** Check `async-opcua`'s server API for custom node managers and
> how values reach it from outside, and which security policies to show. Check
> `rumqttd`'s embedding API and MQTT 5 support (last release September 2025), else
> examples use Mosquitto in a container. Check whether Sparkplug B, as plant SCADA
> systems expect it, works over MQTT 5, the only version the ESP32 clients speak.
> Check `tokio-modbus`'s server trait, RTU on a serial port, and `rmodbus` without
> `std`. Pick a free OPC UA desktop client. Decide whether `bevy_mqtt` (Bevy 0.20,
> small user base) earns a mention. Risk: OPC UA is large; the chapter stays at the
> level of a source and a server, not an OPC UA course.
