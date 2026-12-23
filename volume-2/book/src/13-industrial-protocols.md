# Industrial Protocols: MQTT, OPC UA and Modbus

Volume 1, Chapter 17 gave your application a remote protocol of its own. BRP exposes
the `World` to any program that can send JSON, and for your own tools it is the right
choice. A plant, however, already has its languages, older and slower to change than
any application. A PLC, a drive, an energy meter, a SCADA system or a historian does
not speak BRP. It speaks MQTT, OPC UA or Modbus, and it will still speak them in
twenty years.

This chapter teaches the three from the point of view of Chapter 6's signal model.
Each protocol becomes a *source*: a client on a tokio task that reads values from the
plant, hands them to sensor entities, and sends actuator commands back. Each can also
run the other way round, with the application as the *server*: the plant's software,
and in Chapter 19 a PLC, then reads the twin as if it were a machine.

Why three? Because they answer different questions. MQTT moves messages from whoever
has them to whoever wants them, through a broker. OPC UA describes a machine as a
typed, browsable model whose values carry timestamps and a quality. Modbus reads and
writes numbered registers, and nothing more. You will meet all three on the same
shop floor, often in the same control cabinet. None of the crates that implement them
depends on Bevy: they run on tokio, behind the I/O boundary of Chapters 5 and 6, and
the chapter's work is the boundary, not the plumbing.

**In this chapter you will learn:**

- what MQTT, OPC UA and Modbus each model, and which one fits a given device
- how each protocol becomes a source behind Chapter 6's sensor and actuator entities,
  and how the tag map connects a signal to a topic, a node or a register
- how a broker, retained messages and the last will tell a subscriber that a
  publisher is gone, and what Sparkplug B adds to MQTT
- how to serve the application's signals over all three from one consistent process
  image, so that other software reads it as a machine
- where the protocols carry timestamps and quality, and what to do where they do not
- how to let clients write to actuators without giving them the plant

## Three protocols, three questions

| Protocol | Model | Who starts an exchange | Time and quality | Typical peers |
|---|---|---|---|---|
| MQTT | topics through a broker | the publisher | whatever the payload carries | gateways, ESP32 nodes, cloud services |
| OPC UA | a typed address space of nodes | the client (reads, or subscriptions) | status code and timestamps on every value | PLCs, machines, SCADA, historians |
| Modbus | four tables of numbered bits and registers | the client, by polling | none | drives, meters, remote I/O, small PLCs |

For this book the fourth column matters most. OPC UA carries a timestamp and a
quality on every value, as Chapter 6's readings do; MQTT carries whatever you put in
the payload; Modbus carries neither, and the client must supply them. That difference
shapes the code below more than any API does, and the chapter's last example shows
what it means on screen: one fault, seen through three protocols, three different
ways.

The code is in two crates. `code/crates/twin2-protocols` is part of the twin's
version 2, generic like the layers it builds on: it depends on `twin2-io` (Chapter 5)
and `twin2-signals` (Chapter 6), never on the twin's model. `code/crates/ch13-protocols`
holds the chapter's programs and what they share:

```toml
{{#include ../../code/crates/ch13-protocols/Cargo.toml:crates}}
```

The versions are those of the workspace: `rumqttc` 0.25.1 and `rumqttd` 0.20.0 for
MQTT, `async-opcua` 0.20.1 for OPC UA, `tokio-modbus` 0.17.0 for Modbus, and
`sparkplug-rs` 0.5.1.

## A machine on the network

Every program in this chapter needs a machine to talk to. No real one is attached to
the machine this book was written on, so `src/machine.rs` builds one: Chapter 6's
cell, a belt that carries parts through a curing oven, as a headless Bevy app on a
thread of its own, serving its signals over the protocols. The other programs reach
it only through the network, exactly as they would reach a machine in a plant. Its
tag map is Chapter 6's, with a stack light added, the one actuator that clients will
be allowed to write:

```text
{{#include ../../code/crates/ch13-protocols/assets/cell.tags.csv}}
```

The `address` column, which Chapter 6 left to each source, now holds Modbus
addresses (the section "Modbus" explains them). The other two protocols need no
column of their own, because their names are derived from the tag, one convention for
the whole crate:

| | derived from the tag | for `cell.oven_temp` |
|---|---|---|
| MQTT topic | root + tag, `.` as `/` | `plant/cell/oven_temp` |
| OPC UA node | the tag as a string identifier | `ns=2;s=cell.oven_temp` |
| Modbus | the tag map's `address` column | `ir:2:f32` |

The tag map is therefore the whole contract between the application and the plant's
software, and that is the deeper point. BRP names things by type path, so its clients
see your internal structure and a renamed field breaks them; Volume 1, Chapter 17
recommended custom methods to give clients a stable contract. An industrial protocol
takes that idea to its end: the contract is a namespace of tags, decoupled from the
ECS. BRP stays for your own tools; the protocols of this chapter are for the plant's.

Two more helpers stand in for the plant's network. `src/cable.rs` is a TCP proxy, a
cable you can pull: *cut*, it closes every connection, as a device that loses power
does; *stalled*, it keeps connections open but lets no byte through, which only
timeouts notice. `src/monitor.rs` builds the other side, a headless app that follows
the machine through one protocol with Chapter 6's device source (its signal sets run
in `Update`, `SignalsPlugin::in_schedule(Update)`) and prints what happens to its link
and signals.

## Two roles: source and server

A protocol client that feeds signals is a `twin2-io` driver (Chapter 5) that speaks
Chapter 6's device contract: `DeviceUpdate`s in, `DeviceCommand`s out. Scaling, clock
mapping, link quality, acknowledgments, rate limits and resends are the layer's job,
the same for every protocol, so the three sources of `twin2-protocols`, `MqttSource`,
`OpcUaSource` and `ModbusSource`, are mostly protocol.

A server is a driver too, with the roles of its two channels reversed. Its session
runs the server, and what it sends to the application are the requests of its
clients:

```rust
{{#include ../../code/crates/twin2-protocols/src/lib.rs:protocol_server}}
```

`spawn_server` is `spawn_link` with one component more, `ServerWrites`, which says
what the server's clients may write. A server is a link like any other: it has a
`LinkState`, it is restarted with backoff when it fails, and it stops cleanly with the
app. What it serves is the subject of the next section.

## The process image

A server answers requests whenever they arrive, from tasks that run on tokio's
threads, at any moment of a frame. If it read the `World` directly, it would have to
lock it, and a client could see the oven's temperature from this step next to the
heater's state from the previous one. A PLC solves the same problem with its *process
image*: at the start of each scan it copies all inputs into memory, runs its program
against that copy, and writes all outputs at the end. A value that changes during the
scan waits for the next one.

`twin2-protocols` does the same. Once per step, in Chapter 6's `Publish` set, when
every reading and command of the step is final, a system copies the signal layer into
a `Snapshot`:

```rust
{{#include ../../code/crates/twin2-protocols/src/image.rs:snapshot}}
```

The layout, which says what each signal is, changes rarely, so it is shared through
an `Arc` and rebuilt only when signals are added, removed or redescribed; the points,
one small `Copy` value per signal, are new every step. The snapshot travels to the
servers through a `tokio::sync::watch` channel, which keeps only the latest value: a
server that is busy for a few steps never reads a backlog, only the newest picture.

```rust
{{#include ../../code/crates/twin2-protocols/src/image.rs:publish_image}}
```

The system does nothing while no server listens (`receiver_count() == 0`), so an
application pays for the image only when it serves. The `epoch` ties the signal clock
to the wall clock: OPC UA and MQTT carry wall-clock timestamps, and the image computes
them as `epoch + at_s`, the time the value was true on the application's timeline.
That is right while the application runs at real-time pace; a simulation running at
twenty times real time would stamp its values far in the future, which is why the
servers suit live runs, and why the chapter's panel resets the epoch with
`set_epoch` when its machine ends a fast warm-up.

Writes travel the other way, never into the `World` directly. A server task hands
each write to its link's inbox as a `ClientRequest`:

```rust
{{#include ../../code/crates/twin2-protocols/src/image.rs:client_request}}
```

and in the `Control` set of a later step, a system turns the requests into commands,
as if the client were one more controller of the application:

```rust
{{#include ../../code/crates/twin2-protocols/src/image.rs:apply_client_writes}}
```

A write becomes `ActuatorCommand::set`, so everything Chapter 6 built for commands
applies: the command is dispatched by the actuator's source, confirmed by its
feedback, and announced with an event, here `ClientWrote`, so that the application can
log who wrote what. The check is repeated in the world because a server's view of the
layout may be one step old. The second half of the function is a *watchdog*, which the
section "Writing to the plant" returns to.

![The process image: in Publish, publish_image copies the signals into the latest Snapshot of a watch channel; the server tasks answer their clients from it and hand writes back through their link's inbox, which apply_client_writes turns into commands in the Control set of a later step.](../images/ch13-process-image.svg)

A client therefore never sees half a step, and a write never changes the model in the
middle of one. Every server keeps something derived from the layout: the OPC UA
namespace, the Modbus register map, the MQTT publisher's topics. When the layout's
version changes, because signals were added or removed, the OPC UA and Modbus servers
end their session; the link reconnects, the next session builds them again, and their
clients reconnect once. The MQTT publisher follows the new layout on the same connection
instead, because a reconnect would make the broker announce its last will, `offline`, to
every subscriber. `ProtocolsPlugin` adds the two systems to the signal schedule, after
`SignalsPlugin` and `TwinIoPlugin`:

```rust
{{#include ../../code/crates/twin2-protocols/src/lib.rs:plugin}}
```

The machine of this chapter uses all of it. Its app is Chapter 6's cell with
`ProtocolsPlugin`, and its servers are bound before the app runs, so that the programs
learn the ports at once:

```rust
{{#include ../../code/crates/ch13-protocols/src/machine.rs:machine_app}}
```

Every server receives its own receiver of the same image (`image.subscribe()`), and
every server lets clients write the stack light and nothing else
(`Writes::tags([STACK_LIGHT])`). The stack light's model is one line in
`follow_stack_light`: it shows what it was told, at once.

## MQTT

MQTT is publish and subscribe through a broker. A client publishes a message to a
*topic*, a slash-separated name such as `plant/cell/oven_temp`, and the broker
forwards it to every client subscribed to a matching *filter*: `plant/cell/+` matches
one level, `plant/#` everything below `plant`. Publishers and subscribers never meet;
they only know the broker and the topic names, which makes MQTT the protocol of choice
for many small devices, for gateways, and for anything that crosses into the cloud.

Three features of MQTT matter for signals:

- **Quality of service** per message: at most once (QoS 0, fire and forget), at least
  once (QoS 1, acknowledged and resent, so possibly duplicated) or exactly once
  (QoS 2, a four-step handshake). The acknowledgment is the broker's, not the final
  receiver's.
- **Retained messages.** The broker keeps the last retained message of each topic and
  hands it to every new subscriber at once, so a dashboard that starts now sees the
  current values instead of waiting for the next change.
- **The last will.** A client registers a message when it connects, and the broker
  publishes it on the client's behalf when the client disappears without saying
  goodbye: when its TCP connection breaks, or when it has been silent for one and a
  half keepalive periods. A DISCONNECT, the goodbye, discards the will.

The payload is a byte string, and its meaning is the publisher's business. That is
MQTT's freedom and its weakness: time and quality exist only if the payload carries
them.

### Topics and payloads

`twin2-protocols` fixes one layout for a plant:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/mod.rs:topics}}
```

| Topic | Payload | Retained | Published by |
|---|---|---|---|
| `plant/cell/oven_temp` | a value message (JSON) | yes | the owner of the signal |
| `plant/cell/stack_light/set` | a command message (JSON) | never | whoever commands it |
| `plant/status/<node>` | `online` or `offline` | yes, and the last will | every participant |
| `plant/heartbeat/<node>` | a counter, as text | no | a participant that writes |

Values are retained, so a late subscriber gets the current picture, and they can be
retained safely because each carries the time it was true: a retained value from an
hour ago says so. Commands are never retained, because a retained command would be
delivered again to a machine that restarts hours later. `status` and `heartbeat` are
reserved as the first level below the root. Chapter 14's ESP32 nodes follow the same
layout, with the same status, last will and heartbeat; their value payloads are
`postcard` messages rather than JSON, compact enough for a microcontroller and encoded
without an allocator, so the twin reads them with a driver of their own. The topic
layout is the plant's convention; the payload is a contract between a publisher and its
subscribers. For this chapter's publishers it is JSON:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/mod.rs:payloads}}
```

`time` is in milliseconds since the Unix epoch, the convention of most MQTT tools,
and `quality` is Chapter 6's `Quality` as text, which parses back. Any MQTT client can
read these messages, and so can a person with `mosquitto_sub`.

### Publishing the process image

`MqttPublisher` is a server over the process image: it publishes each signal on its
topic when its value, time or quality changes, and turns messages on the `set` topics
of writable actuators into client writes. Its driver is where the last will lives:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/publisher.rs:publisher_driver}}
```

`connect` waits for the first snapshot, because the topics to subscribe come from the
layout. It registers the will, `offline` on the node's status topic, retained, and
publishes `online` on the same topic once connected. From then on the status topic
always tells the truth: `online` while the connection lives, `offline` as soon as the
broker notices it is gone. Leaving cleanly is the one case the will does not cover,
since a DISCONNECT discards it, so the stopping branch publishes `offline` itself
before disconnecting.

`rumqttc` splits a connection into an `AsyncClient`, a cheap handle that queues
requests, and an `EventLoop`, which owns the socket. Nothing moves until someone
polls the event loop: polling sends the queued requests, reads incoming packets,
answers pings and reconnects. That is why `run` is a `select!` over three things, the
event loop, the image's `changed()` and the stop signal, and why `publish_changes`
uses `try_publish`:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/publisher.rs:publish_changes}}
```

`publish(...).await` waits until the client's queue has room, and only polling the
event loop makes room. Awaited inside the task that polls, it can wait forever. A full
queue simply leaves the point unpublished, and the next change publishes it again.
Values are published with QoS 0 by default: a value that is lost is replaced by the
next one, and the retained copy on the broker is always the latest. `MqttPublisher::qos`
raises it where losses matter more: a broker that bridges to another one (Chapter 16)
queues QoS 1 and 2 messages while its uplink is down, but not QoS 0.

When signals are added or removed, the publisher subscribes to the new commands and
publishes everything again, without leaving:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/publisher.rs:follow_layout}}
```

### Following a node

The other side, `MqttSource`, feeds signals from the value topics of one publishing
node. The interesting decision is what "connected" means. The source's own connection
to the broker says nothing about the publisher behind it, which may have been gone for
an hour while the broker happily serves its retained values. The source therefore
treats the publisher's status topic as the link: the session starts when the status
says `online` and ends when it says anything else.

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/source.rs:source_driver}}
```

After subscribing, `connect` waits for the publisher's retained status; values that
arrive first are kept and delivered once the session starts. A status of `offline`
fails the attempt, so the link stays down, and `twin2-io`'s supervisor keeps trying
with backoff until the publisher is back. During a session, the last will arriving on
the status topic ends it, and Chapter 6's layer does the rest: the signals turn
uncertain while the link reconnects and bad once it is lost.

The source is a participant too, so it has a status and a last will of its own, and,
when the application writes, a heartbeat on `plant/heartbeat/<client id>`, which a
node with a watchdog can watch. Decoding a message is the only protocol-specific step:

```rust
{{#include ../../code/crates/twin2-protocols/src/mqtt/source.rs:decode}}
```

MQTT carries engineering values, the device source expects raw ones and scales them
with the tag map, so `point.raw` applies the scaling backwards; the publisher's time
becomes the device time, which the layer maps onto the application's timeline; and
the publisher's own verdict on quality is passed on, so a value that was already
stale at its source arrives stale.

![The status topic as the link: the machine connects with a last will of offline on plant/status/cell and publishes online and its values, retained; the monitor's source is connected only while that status says online, and writes commands and heartbeats on topics of its own.](../images/ch13-mqtt-status.svg)

### Brokers

A broker is infrastructure: in a plant it runs on a server or, in Chapter 16, on the
Raspberry Pi next to the line. The examples need one that starts with them, and
`rumqttd`, a broker written in Rust by the authors of `rumqttc`, can run inside the
program's own process:

```rust
{{#include ../../code/crates/ch13-protocols/src/broker.rs:broker}}
```

Embedding it took some care. `rumqttd`'s configuration types are meant to be read
from its configuration file, and their defaults are zero, including a segment size
that panics the router at the first subscription, so the router's limits are set
explicitly. The broker cannot report the port it bound, so the function picks a free
port first, and `wait_until_listening` connects to learn when the listener is up. The
`v5` map declares an MQTT 5 listener. Both ends of every connection in this chapter
speak MQTT 5 (`rumqttc::v5`; the crate's top level is MQTT 3.1.1), because Chapter
14's ESP32 clients speak MQTT 5 and one broker serves them all.

For anything beyond an example, use a broker that is built to be run: Mosquitto, the
Eclipse project's broker, is small, packaged everywhere and speaks MQTT 3.1 to 5. The
MQTT example takes one from the environment instead of starting its own:

```sh
docker run -d --rm --name mosquitto -p 127.0.0.1:1883:1883 eclipse-mosquitto:2 \
    mosquitto -c /mosquitto-no-auth.conf
CH13_MQTT_BROKER=127.0.0.1:1883 cargo run -p ch13-protocols --example ch13_mqtt
```

Against Mosquitto 2.1.2 it prints the same as the run below, without the broker's
line. A broker outlives the programs that use it, and so do retained messages. Ask
Mosquitto what it holds after the run:

```sh
docker exec mosquitto mosquitto_sub -v -t 'plant/#' -W 1
```

```text
plant/status/cell offline
plant/status/monitor offline
plant/cell/belt_drive {"value":0.501,"time":1792120305385,"quality":"good"}
plant/cell/belt_encoder {"value":2425.0,"time":1792120305385,"quality":"good"}
...
plant/cell/oven_temp {"value":79.0,"time":1792120304885,"quality":"good"}
Timed out
```

Both participants left cleanly and said so. The values still say `good`, because a
retained message cannot change once its publisher is gone; their times tell how old
they are, and the status tells that nobody is measuring any more. That is why the
source treats the status as the link. A second run starts from these leftovers: its spy
sees `offline` and the old values first, and its monitor waits for the new machine's
`online`. `docker stop mosquitto` ends the broker, and its retained messages with it.

The configuration file in that command allows anonymous clients and is meant for a
laptop; a plant's broker needs users, access control lists (which client may publish
to which `set` topic) and TLS, which `rumqttc` supports through `rustls`, its default.

### Running `ch13_mqtt`

`examples/ch13_mqtt.rs` starts the broker, the machine with an MQTT publisher behind a
cable, a spy that subscribes to `plant/#` and prints the status messages and the first
value it sees, and the monitor:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_mqtt.rs:monitor}}
```

The link is writable, with a heartbeat every half second and at most one write per
actuator per 200 ms. A script switches the stack light on at 1 s, cuts the machine's
cable at 2 s and restores it at 3.5 s:

```sh
cargo run -p ch13-protocols --example ch13_mqtt
```

```text
broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)
spy: plant/status/cell online
link mqtt: Connecting -> Connected
  6 signals: bad (no value) -> good
spy: plant/cell/oven_temp {"value":20.1,"time":1792120223808,"quality":"good"}
  1 signal: bad (no value) -> good
monitor: stack light on
  cell.stack_light command 1: pending -> sent
  cell.stack_light command 1: sent -> confirmed
monitor: cell.oven_temp = 27.4 degC, good
cable: cut
spy: plant/status/cell offline
link mqtt: Connected -> Reconnecting: `cell` went offline
  7 signals: good -> uncertain (link down)
  2 signals: uncertain (link down) -> bad (stale)
link mqtt: Reconnecting -> Lost: `cell` is offline
  5 signals: uncertain (link down) -> bad (link lost)
cable: restored
spy: plant/status/cell online
link mqtt: Lost -> Connected
  cell.stack_light command 2: pending -> sent
  5 signals: bad (link lost) -> good
  2 signals: bad (stale) -> good
  cell.stack_light command 2: sent -> confirmed
monitor: cell.oven_temp = 67.1 degC, good
```

Read it from the top. The link comes up when the machine's status says `online`, and
six signals turn good at once from their retained values; the oven follows later,
because its transmitter reports half a second late, as in Chapter 6. The stack light's
command goes from `sent` straight to `confirmed`: MQTT has no acknowledgment from the
receiver, only the broker's, so the only confirmation is the feedback, the machine's
next published value of the light. When the cable is cut, the machine's connection
drops, the broker publishes its will, and the spy sees `offline` within milliseconds.
The monitor's link reconnects, finds the retained `offline`, and after half a second
(`lost_after` in `quick_link`) counts as lost. Depending on timing, the two signals
with a period of 0.1 s may go bad as stale a moment before the link counts as lost;
both happen half a second after the cut. When the cable is back, the machine's
publisher reconnects, announces itself, publishes every value again, and the monitor
sends its intent once more (command 2), as Chapter 6's device source does after every
reconnect.

## Sparkplug B

Plain MQTT leaves three questions open: what is in a payload, whether a publisher is
still alive, and whether you missed a message. The layout above answers the first two
for this book's programs. Sparkplug B, an Eclipse specification (version 3.0.0),
answers all three for industrial use, in a way SCADA systems from several vendors
understand.

- **A fixed topic namespace**: `spBv1.0/<group>/<message type>/<edge node>`, for
  example `spBv1.0/Line1/NDATA/cell`. The message types are the node's birth, death,
  data and commands (`NBIRTH`, `NDEATH`, `NDATA`, `NCMD`), the same for devices behind
  the node (`DBIRTH` and so on), and `STATE` for host applications, on a topic of its
  own that names the host instead of a group and a node.
- **A protobuf payload** of *metrics*: named, typed and timestamped values. A birth
  declares every metric with its name, type, current value and an optional numeric
  *alias*; data messages may then send only aliases, which keeps them short.
- **Births and deaths.** The node registers an `NDEATH` as its last will, and
  publishes its `NBIRTH` once connected. Both carry a *bdSeq* metric, which counts the
  node's MQTT sessions, so that a host can tell the death of the current session from
  a late will of an earlier one.
- **Sequence numbers.** Every birth and data message carries `seq`, 0 for the birth,
  then counting up to 255 and wrapping. A gap means a lost message; the host does not
  guess what it carried but asks the node to be born again, by writing `true` to its
  `Node Control/Rebirth` metric in an `NCMD`.

The specification allows MQTT 3.1.1 and MQTT 5.0, so Sparkplug fits next to
Chapter 14's MQTT 5 nodes on one broker. `sparkplug-rs` provides the payload types
(generated from the specification's protobuf file) and topic names, and nothing more:
births, deaths, sequence numbers and rebirths are the application's job. The example,
`examples/ch13_sparkplug/`, has both sides: an edge node with the oven and the entry
barrier as metrics, and the twin as a host. Their shared file builds topics and
metrics:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/spb.rs:topic}}
```

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/spb.rs:metric}}
```

The node, in `node.rs`, connects with its death certificate as the will and is born:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/node.rs:birth}}
```

The host is a `twin2-io` driver behind the device source, like the MQTT source, with
the session's rules as its state:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/host.rs:host_state}}
```

A birth starts the picture afresh, and data is accepted only in sequence:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/host.rs:birth}}
```

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/host.rs:data}}
```

Where the MQTT source's link followed a status topic, this one follows births and
deaths: `connect` succeeds with a birth, and `run` returns, ending the session, at the
death of the current bdSeq. A node that was born before the host subscribed sends data
without a birth the host has seen, so `connect` asks for a rebirth:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_sparkplug/host.rs:connect}}
```

The scenario starts the node before the host, loses one data message at 1.5 s and
crashes the node at 3 s; the node comes back two seconds later:

```sh
cargo run -p ch13-protocols --example ch13_sparkplug
```

```text
broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)
node: NBIRTH, bdSeq 0, seq 0
host: NDATA before any NBIRTH
host: rebirth requested
node: rebirth requested
node: NBIRTH, bdSeq 0, seq 0
host: NBIRTH, bdSeq 0, 2 metrics
link sparkplug: Connecting -> Connected
  2 signals: bad (no value) -> good
node: NDATA seq 6 lost on its way
host: NDATA seq 7, expected 6
host: rebirth requested
node: rebirth requested
node: NBIRTH, bdSeq 0, seq 0
host: NBIRTH, bdSeq 0, 2 metrics
node: crashes
host: NDEATH, bdSeq 0
link sparkplug: Connected -> Reconnecting: `cell` died
  2 signals: good -> uncertain (link down)
link sparkplug: Reconnecting -> Lost: no birth from `cell`
  2 signals: uncertain (link down) -> bad (link lost)
node: NBIRTH, bdSeq 1, seq 0
host: NBIRTH, bdSeq 1, 2 metrics
link sparkplug: Lost -> Connected
  2 signals: bad (link lost) -> good
```

Every rule of the session appears once: the rebirth for a host that came late, the
rebirth after a gap, the death delivered by the broker when the node's socket closed
without a DISCONNECT, and a new session with the next bdSeq.

> [!NOTE]
> Over MQTT 5, Sparkplug 3.0 asks a node that leaves cleanly to send a DISCONNECT
> with reason code 0x04, "Disconnect with Will Message", so that the broker delivers
> the death certificate itself. `rumqttc` 0.25's `disconnect` always sends reason code
> 0x00, a normal disconnection, which discards the will, so the example's node follows
> the specification's MQTT 3.1.1 rule instead: it publishes its `NDEATH` itself, then
> disconnects.

The example leaves out what a production host adds: the `STATE` messages with which a
*primary host* tells edge nodes that it is online (nodes may hold their data until it
is), devices behind a node, commands to metrics, and the many data types and
properties of the payload. Use Sparkplug when the plant's SCADA expects it, and the
plain layout of this chapter when the consumers are your own programs, which then read
the payloads with any MQTT tool.

## OPC UA

OPC UA is the protocol of the modern machine. A server publishes an *address space*:
nodes connected by references, organized into folders and objects, each identified by
a *node id*, a namespace index and an identifier, such as `ns=2;s=cell.oven_temp`. A
namespace is identified globally by its URI; the index is a short number the server
assigns, which may differ after the server restarts. The node of a variable carries
attributes, among them its data type, its access level and its value, and a client can
*browse* the space to discover what a server offers, which no Modbus client can.

A variable's value arrives as a *data value*: the value, a status code, a source
timestamp (when the value was true) and a server timestamp (when the server last knew
it). That is Chapter 6's reading almost field for field, which is no accident, since
Chapter 6 took its quality model from OPC UA's status codes. The mapping is short:

```rust
{{#include ../../code/crates/twin2-protocols/src/opcua/mod.rs:status_codes}}
```

A client reads a value once, or creates a *subscription* with *monitored items*. The
server then samples each item at the interval the client asked for, queues the
changes, and sends them in one notification per *publishing interval*. Data flows
from server to client without polling, with the timestamps of the source.

`async-opcua` 0.20 implements both sides in Rust. It continues the `opcua` crate,
whose last release was in January 2024; `open62541` 0.12 is the alternative, safe
bindings to the widely used C library of the same name, for a feature `async-opcua`
lacks or a stack the plant's vendor has already certified, at the cost of a C build.

### The twin as an OPC UA server

`OpcUaServer` builds an `async-opcua` server whose namespace comes from the snapshot's
layout:

```rust
{{#include ../../code/crates/twin2-protocols/src/opcua/server.rs:build_server}}
```

The builder takes the application's identity (OPC UA applications are identified by
a URI, and the stack wants a certificate even when security is off, so it creates a
self-signed one), one endpoint with security mode `None` and anonymous users, and a
node manager for the twin's namespace.
`simple_node_manager` is `async-opcua`'s in-memory node manager: an address space
that the application fills, and values it sets. Two lines deserve a comment.
`min_sampling_interval_ms` is set to 0 because `async-opcua` otherwise holds back a
change that follows the previous one sooner than the sampling interval until the next
sampling instant, and a further change in that time replaces it; the process image
already *is* the sampling, once per step, so clients get every change when it happens. And the
write callback runs while the node manager holds its address space's lock, so it only
hands the write to a channel; touching the node manager from inside would deadlock.

The namespace has one folder under the standard `Objects` folder, one object per piece
of equipment (the `Name` of the entity a signal is `MountedOn`), and one variable per
signal:

```rust
{{#include ../../code/crates/twin2-protocols/src/opcua/server.rs:add_nodes}}
```

Binary signals are `Boolean` variables, numbers `Double`, in engineering units, and
only writable actuators get a writable access level. In each session, the server's
task copies changed points into their variables:

```rust
{{#include ../../code/crates/twin2-protocols/src/opcua/server.rs:push_values}}
```

The node manager notifies subscribed clients itself. Note the comment: a data value
without a value reports `Good`, whatever status it carries, so even a signal that has
no value yet gets one, with the status `BadWaitingForInitialData`.

### A plain client

To see what a client sees, `examples/ch13_opcua.rs` uses `async-opcua`'s client
directly, without the signal layer. Connecting means choosing an endpoint, a
security policy and mode, and an identity:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_opcua.rs:connect}}
```

As with `rumqttc`, the session needs its event loop polled, here by a task of its
own (`event_loop.spawn()`). Node ids are built from the namespace's URI, looked up
once per session:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_opcua.rs:namespace}}
```

The example reads three attributes of the oven's and the stack light's variables (data
type, access level, value), subscribes to both with a filter that reports changes of
value or status, writes `true` to the stack light and to the heater at 2.8 s, and
silences the oven's transmitter at 4.2 s:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_opcua.rs:write}}
```

```sh
cargo run -p ch13-protocols --example ch13_opcua
```

```text
machine: OPC UA server on 127.0.0.1 (OS-assigned port)
client: urn:bevy-beyond-games:twin is namespace 2
client: ns=2;s=cell.oven_temp  Double, read only, BadWaitingForInitialData
client: ns=2;s=cell.stack_light  Boolean, read/write, Good
  ns=2;s=cell.oven_temp = 20.1  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 27.4  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 41.5  Good  source 0.5 s before server
client: write cell.stack_light := true -> Good
client: write cell.heater := true -> BadNotWritable
  ns=2;s=cell.stack_light = true  Good  source 0.0 s before server
  ns=2;s=cell.oven_temp = 54.6  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 67.1  Good  source 0.5 s before server
  ns=2;s=cell.oven_temp = 67.1  UncertainLastUsableValue  source 2.6 s before server
  ns=2;s=cell.oven_temp = 67.1  Bad  source 5.6 s before server
```

Everything Chapter 6 modeled is visible on the wire. The oven had no value yet when
the client read it, and said so. Each temperature arrives with a source timestamp half
a second older than its server timestamp: the transmitter's delay, preserved from the
simulated device through the signal layer and the process image to a client in another
program. The stack light, which follows its command at once, has no such delay. The
write to the heater is refused with a status code, because the heater belongs to the
cell's own controller. And when the transmitter falls silent, the value stays 67.1 while
its status follows the reading's quality, uncertain after two periods and bad after
five, with a source timestamp that shows how old the value is. A client that displays
the status cannot mistake the frozen value for a live one.

To explore the server by hand, run the protocol panel at the end of the chapter, which
keeps its machine on the standard port 4840 when it is free, and connect a desktop
client to `opc.tcp://127.0.0.1:4840/`: UaExpert (free of charge from Unified
Automation, after registration, for Windows and Linux) is the usual choice, and
`opcua-commander`, built on Node.js, runs in a terminal anywhere. Browse to
`Objects/Twin/Cell` and the cell's variables are there.

### The OPC UA source

`OpcUaSource` feeds signals from a server's variables: one subscription, one monitored
item per signal. The monitored item is where OPC UA's model pays off:

```rust
{{#include ../../code/crates/twin2-protocols/src/opcua/source.rs:monitored_item}}
```

The trigger `StatusValueTimestamp` reports a new timestamp even when the value is
unchanged, so the layer sees that a steady temperature is still being measured, and
staleness works as Chapter 6 defined it. The queue of ten keeps both edges of a light
barrier that switches twice within one publishing interval. A sampling interval of 0
asks for the fastest sampling the server offers, which for this chapter's server is
every change. The handle, the point's index plus one, comes back with every
notification, so the callback needs no lookup.

`connect` builds a client (with `session_retry_limit(0)`: the link's supervisor
retries, and the link's state tells the layer), connects to the endpoint, looks up the
namespace index by URI, because a server may number its namespaces differently after a
restart, and creates the subscription. The callback that receives data changes is
called by the session's event loop while it holds the subscription state's lock, so
it only forwards each change through a channel to `run`, which turns each data value
into a `DeviceUpdate`: the value, the source timestamp as device time, the status code
as quality. Commands become writes to the same variables, and the
write's status code becomes the acknowledgment. A write must match the variable's data
type, since servers refuse a `Double` for a `Float`, so the source writes in the type
of the last value it received (`variant_like`).

### Security

The examples use security mode `None`: no signatures, no encryption, anonymous users.
That is fine on a lab bench and nowhere else. OPC UA's security is built on X.509
certificates for both applications: each side presents its certificate, each side
decides whether it trusts the other, and the session is then signed, or signed and
encrypted, with a *security policy* such as `Basic256Sha256` or
`Aes256Sha256RsaPss`. `OpcUaServer::encrypted` adds both, in mode sign and encrypt,
next to `None`. Trust is a file operation: a client whose certificate the server does
not know is rejected, and its certificate lands in the server's `rejected/`
directory; someone who decides to trust it moves the file to `trusted/`. The test
`an_encrypted_endpoint_trusts_a_client_once_its_certificate_is_moved` in
`twin2-protocols/tests/opcua.rs` does exactly that and connects twice: refused, then
accepted. User authentication (user names and passwords, or user certificates) comes
on top and is not covered here. On a plant network, drop the `None` endpoint
altogether.

## Modbus

Modbus is older than most of the people who use it (Modicon published it in 1979), and
simpler than either of the others. A client asks a server for a range of numbered
items and gets them back. There are four tables:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/address.rs:table}}
```

There are no names, no types, no timestamps and no quality. A request names a
function (read coils, read input registers, write a single coil, and so on), a start
number and a count; a reply carries the bits or 16-bit words, or an *exception code*
when the device refuses: `IllegalFunction` (0x01), `IllegalDataAddress` (0x02),
`IllegalDataValue` (0x03), `ServerDeviceBusy` (0x06). One request reads at most 125
registers or 2000 bits. Modbus TCP wraps requests in a small header and runs on port
502; Modbus RTU sends them over a serial line, usually RS-485, where several devices
share one pair of wires and each answers to its own *unit identifier*, 1 to 247.

### Addresses in the tag map

Everything else is convention, documented, with luck, in the device's manual: which
register holds which value, in which type, in which units. The tag map's `address`
column writes that down in a short grammar of its own, `<table>:<number>[:<type>[:<word
order>]]`: `di:0` is discrete input 0, `ir:2:f32` a 32-bit float in input registers 2
and 3, `hr:0` holding register 0 as an unsigned 16-bit integer. The numbers are the
protocol's, counted from 0. Many manuals use another notation, in which "40001" means
holding register 0: the first digit names the table and the rest counts from 1, an
off-by-one that every Modbus integrator meets once.

A 32-bit value spans two registers, and which comes first is the device's choice:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/address.rs:encoding}}
```

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/address.rs:encode}}
```

Scaling is the tag map's, as for every source: the belt drive is `hr:0` with a
scale of 0.001, so a speed of 0.5 m/s travels as the integer 500. Integers keep
Modbus' sixteen bits useful, which is why so many devices publish tenths of a degree
in a `u16` rather than a float in two registers.

### The register map as a server

`ModbusServer` derives a *register map* from the snapshot's layout, and checks it:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/mod.rs:register_map}}
```

The map refuses what a device would never offer: overlapping points, numbers in a bit
table, actuators in a table a client cannot write. A signal whose address names no
Modbus table belongs to another protocol and is left out. A gap between points reads
as 0,
and a read past the last register is refused with `IllegalDataAddress`, as a real
device does. Writes are checked whole: a write must cover a writable point from its
first register to its last, because half of a 32-bit value merged with the old other
half is a value nobody wrote:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/mod.rs:write_words}}
```

`tokio-modbus` 0.17 runs the TCP server; the application supplies a `Service`, one
per connection, that answers each request:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/server.rs:service}}
```

The service never waits. A read is a lookup in the latest snapshot, and a write is
handed to the world through a channel and acknowledged at once; a full channel answers
`ServerDeviceBusy`, which tells the client to try again. So does a snapshot whose
layout is newer than the map: until the session has built a new map, a register
number might name another signal. The write reaches the
actuator's command a step later, which is how remote I/O behaves too: the
acknowledgment says the request was received, the feedback says it happened.

### The Modbus source: a poll loop

A Modbus client learns nothing unless it asks, so `ModbusSource` polls. Each poll
reads the points the tag map names, and adjacent points of one table share a request:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/source.rs:plan}}
```

The cell's seven points need four requests: one for the two coils, one for the two
discrete inputs, one for the four input registers of the encoder and the oven, one for
the holding register. A gap starts a new request rather than reading registers in
between, because many devices answer a read of a register they do not have with an
exception, and the whole request fails.

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/source.rs:source_driver}}
```

Three decisions are in this driver. First, `connect` succeeds only when the device has
answered a read. A TCP connection proves nothing: a Modbus TCP gateway accepts
connections while the RTU device behind it is unplugged, and a hung device's network
stack may still accept them. Second, a timeout ends the session. A reply that
arrives after its timeout is still on its way, and the next request would read it.
Over TCP, `tokio-modbus` compares the reply's transaction id with the request's and
reports a mismatch as an error; over RTU there is no transaction id, and the late
reply would be taken for the answer to the next request, with the wrong registers
decoded into the wrong signals. A new connection starts clean. Third, the values are
stamped on arrival (`device_time_s: None`) and good unless the device answered with an
exception, because Modbus has nothing else to offer. Heartbeats, if the device has a
communication watchdog, are writes to a register.

Over a serial line, only the transport changes. With the feature `rtu`,
`ModbusSource::rtu` opens a port with `tokio-serial` and puts RTU framing on it, and
from there on the `Context` is the same as over TCP:

```rust
{{#include ../../code/crates/twin2-protocols/src/modbus/source.rs:rtu_connect}}
```

> [!NOTE]
> **Not yet run on hardware:** `ModbusSource::rtu` has not been run against a real
> RS-485 device for this book. To try it, connect one (an energy meter or a remote I/O
> module behind a USB-to-RS-485 adapter), set its baud rate and unit identifier, and
> run a small program like `ch13_modbus`'s part 2 with the device's register map.

For the other direction, a Modbus device on an ESP32, `rmodbus` 0.13 is a Modbus
server framework whose default `std` feature can be turned off, with fixed-size
storage from `heapless` or `fixedvec`; Chapter 14's nodes speak MQTT instead, and
Chapter 19 returns to Modbus devices in the loop.

### Running `ch13_modbus`

`examples/ch13_modbus.rs` has two parts. The first is a plain `tokio-modbus` client,
to see what any Modbus client sees:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_modbus.rs:registers}}
```

The second follows the machine through a `ModbusSource` behind a cable, polled every
100 ms with a 500 ms timeout, writable, with heartbeats to the machine's heartbeat
register; the machine's server has a watchdog of 1.5 s. The script switches the stack
light on, stalls the cable at 1.5 s and restores it at 4.5 s:

```sh
cargo run -p ch13-protocols --example ch13_modbus
```

```text
machine: Modbus TCP server on 127.0.0.1 (OS-assigned port)
client: discrete inputs 0-1 = [false, false]
client: input registers 2-3 = [0x41a0, 0xcccd]
  decoded as ir:2:f32: 20.1
  decoded as ir:2:f32:cdab: -107613440
client: write coil 0 (heater) -> exception IllegalDataAddress (0x02)
client: write holding register 0 (belt drive) -> exception IllegalDataAddress (0x02)
client: read input register 40 -> exception IllegalDataAddress (0x02)
link modbus: Connecting -> Connected
  7 signals: bad (no value) -> good
monitor: stack light on
  cell.stack_light command 1: pending -> sent
  cell.stack_light command 1: sent -> acknowledged
  cell.stack_light command 1: acknowledged -> confirmed
cable: stalled (connected, but no byte passes)
  2 signals: good -> uncertain (stale)
  2 signals: uncertain (stale) -> bad (stale)
link modbus: Connected -> Reconnecting: no answer within 500 ms
  5 signals: good -> uncertain (link down)
link modbus: Reconnecting -> Lost: no answer within 500 ms
  5 signals: uncertain (link down) -> bad (link lost)
machine: watchdog: no client heard from, 1 actuator(s) to their defined state
cable: restored
link modbus: Lost -> Connected
  cell.stack_light command 2: pending -> sent
  cell.stack_light command 2: sent -> acknowledged
  5 signals: bad (link lost) -> good
  2 signals: bad (stale) -> good
  cell.stack_light command 2: acknowledged -> confirmed
```

The two registers of the oven's temperature, 0x41a0 and 0xcccd, are the float 20.1
with the high word first; read with the other word order, the same registers give
-107,613,440, a value no oven reaches but many dashboards have shown. The writes the
register map refuses come back as exceptions, the protocol's only way to say no.

The second part shows a failure TCP cannot see. While the cable is stalled the
connection stays open, and the first sign of trouble is silence: the belt's two
signals with a period of 0.1 s go stale before the request's 500 ms timeout ends the
session. The reconnects succeed at the TCP level, since the proxy still accepts
connections, and fail at the first read, which is why `connect` reads. Unlike MQTT's
command, this one is acknowledged: a Modbus write has a reply. Meanwhile the machine
hears nothing from its client for 1.5 s, and its watchdog puts the stack light, the
one actuator written through it, back to its defined state, off. When the cable is
back, the source resends its intent (command 2), and the light comes on again with
the monitor's consent rather than by chance.

## Writing to the plant

Every write in this chapter can reach a real actuator, so Chapter 6's rules apply, and
the servers add rules of their own, because now the application is the device and
someone else is writing.

> [!CAUTION]
> **Writing to real actuators, as a client and as a server.**
>
> - **Read-only by default.** A server's clients may write nothing until `Writes`
>   says otherwise, and then only the tags it lists (Chapter 19's controller writes
>   the robot cell's three actuators); `Writes::AllActuators` is for a client that
>   controls everything the server serves. OPC UA shows the decision in
>   each variable's access level, Modbus answers `IllegalDataAddress`, MQTT simply
>   does not subscribe.
> - **A watchdog on every write path.** A server with a watchdog puts the actuators
>   written through it into their defined state (off, zero) when no writing client
>   has shown a sign of life for a while, as a remote I/O module does when its
>   controller stops talking. A client that writes sends heartbeats. Off is not
>   always safe: Chapter 19 lets chosen actuators keep their last command instead.
> - **The controller keeps the last word.** Write a setpoint to a PLC that checks it,
>   not an output directly, and never let a protocol bypass an interlock.
> - **Separate networks.** Anyone who can reach a Modbus server can write its coils,
>   and an OPC UA endpoint with security `None` is no better. A write-capable server
>   belongs on a separated network segment, behind a firewall, never on the office
>   network; MQTT brokers need access control per topic.

The watchdog is the second half of `apply_client_writes`: every request, a write or
a heartbeat (`ClientRequest::Alive`), is a sign of life, and after `watchdog_s` of
silence the actuators written through that server, and only those, are set to zero
once, with a `WatchdogTripped` event.

## Putting it together: the protocol panel

`examples/ch13_protocol_panel.rs` is Chapter 6's signal panel with one change: the
source of the cell's signals can be switched between the local simulation and the
machine on the network, reached over MQTT, OPC UA or Modbus. The machine runs the same
cell and warms up for a minute of simulated time at twenty times real time before it
serves, so it is hot when the panel starts cold. The panel holds one read-only link
per protocol, all connected all the time:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_protocol_panel.rs:links}}
```

Each link receives values for all seven signals, but a device source applies a value
only to signals it feeds (Chapter 6), so the others are counted in
`DeviceSource::unknown` and ignored. Switching the source is one insert per signal:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_protocol_panel.rs:switch_source}}
```

A tour switches every four seconds, simulation, MQTT, OPC UA, Modbus, and at 3 s it
silences the machine's temperature transmitter. The screenshot is taken at 14 s:

```sh
cargo run -p ch13-protocols --example ch13_protocol_panel
```

![The protocol panel at 14 s, fed over Modbus: the oven plot shows the local simulation, then its last value dashed as uncertain over MQTT and shaded as bad over OPC UA, because the machine's frozen readings are older, and the machine's frozen temperature solid as good over Modbus; the belt speed is the same through every source.](../images/screens/ch13_protocol_panel.png)

The plot of the oven tells the chapter's story. Until 4 s the panel shows its own
simulated oven, warming up from cold. Over MQTT the line does not jump to the machine's
oven, near 170 °C: the machine's transmitter fell silent at 3 s, and the publisher
sends only changes, so no new temperature comes. When the machine's reading turns
uncertain, two periods after its last sample, the publisher does forward it with that
verdict, but the value keeps its source timestamp, from before 3 s, and the panel
already holds a newer reading, its own simulation's. A sample older than the current
reading never replaces it (Chapter 6), so the panel keeps its value and judges it by
the same rules: dashed, uncertain, from about 5.5 s, and over OPC UA, whose frozen
value is just as old, shaded red, bad, from about 8.5 s. Neither protocol's verdict
was needed; the timestamps alone were enough. Over Modbus the line is solid and green,
at the machine's frozen value near 170 °C. Nothing got better: Modbus has no quality
and no timestamps, the server keeps answering with the last value it has, and the
client, which can only judge whether its requests succeed, stamps every answer good,
at the time it arrives. A dead transmitter behind Modbus looks like a very stable one.

That is the most important practical lesson about Modbus, and it has a standard
remedy: devices that care publish a status word or a "value valid" bit next to their
values, and the client's tag map reads it (Exercise 1). The signal table shows a
second detail: the cell's own controller still commands the belt drive and the
heater, and the read-only links refuse those commands, `failed (ReadOnly)`, exactly
as Chapter 6's write rules intend.

## The twin, version 2

Since Chapter 6, every station and belt of the twin has its sensors and actuators as
signals, named in the twin's tag map, each with a default Modbus address. This
chapter makes them reachable: `twin2-headless --serve` serves them with the servers of
`twin2-protocols`, so that a SCADA client, a historian or a PLC reads the simulated
line as it would read the real one. The code is in `twin2-app/src/protocols.rs`, and
the options are three, one per protocol:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-plc --serve --speed 60 \
    --hours 0.5 --report --opcua 127.0.0.1:4840 --modbus 127.0.0.1:5020 \
    --mqtt 127.0.0.1:1883
```

`--opcua ADDR` and `--modbus ADDR` bind a server, `--modbus-watchdog S` gives the Modbus
server a watchdog, `--mqtt HOST:PORT` publishes through a broker, `--mqtt-root ROOT`
changes the first level of the twin's topics, and `--mqtt-qos 1` publishes the values
with QoS 1, for a broker that bridges them onward (Chapter 16). Serving is the headless
binary's job: the twin that runs next to a PLC or on the Raspberry Pi of Chapter 16 has
no window, and a batch run, thousands of times faster than real time, refuses these
options, because no client could follow it. The binary passes them to one function:

```rust
{{#include ../../code/crates/twin2-app/src/protocols.rs:add_protocols}}
```

Without any of these options the function returns at once and adds nothing, not even
the process image, so every run of the twin that does not serve is the run it was
before: `twin2-headless --hours 8 --seed 42 --report` prints the same report, byte for
byte. With them, the servers are bound before anything runs, so that a port already in
use stops the program with a message instead of a link that retries forever, and they
are spawned once the plant is loaded, because what their clients may write depends on
the line file.

### Who may write

A client of the twin is a controller of the line, and the line file already says
which decisions a controller outside the twin takes. Chapter 6 gave every station a
`load` and a `service` actuator, and made them decide for a station whose rules are
`external`. The plant `line1-plc` is line 1 with such a drill:

```toml
{{#include ../../code/crates/twin2-app/assets/plant/line1-plc.line.toml:external_drill}}
```

The servers let clients write exactly those actuators:

```rust
{{#include ../../code/crates/twin2-app/src/protocols.rs:twin_writes}}
```

On `line1`, whose stations follow their built-in rules, the twin is read-only; on
`line1-signals`, whose `signal_program` writes the actuators itself, too, because two
controllers writing one actuator is a fault, not a feature. A write that arrives
becomes `ActuatorCommand::set` in the `Control` set, where Chapter 6's built-in
program would have written, and the station's own interlocks still decide the moment:
`load` permits the drill to take a part, the drill takes it when one has arrived and
the drill is free. The run above wrote once, over MQTT:

```sh
docker exec mosquitto mosquitto_pub -t twin/drill/load/set -m '{"value":true}'
```

```text
Serving OPC UA at opc.tcp://127.0.0.1:4840/
Serving Modbus TCP at 127.0.0.1:5020
Publishing over MQTT through 127.0.0.1:1883, status twin/status/line1-plc
Line KPIs after 0.5 h
  output        30 good, 1 scrapped, 1 failures
...
Drill    100.0%  65.2% 100.0%  65.2%  75.1%   24.9%    0.0%     0
...
Client writes: drill.load 1
```

Without that write, the drill of `line1-plc` never loads a part, and everything after
it starves.

### Names, addresses and topics

Each protocol names the twin's signals by the conventions of this chapter:

- **OPC UA**: under `Objects/Twin`, one object per station (`Saw` to `Inspect`) with
  its station signals, and one per belt (`Conveyor 0 -> 1` and so on, the names of the
  twin's conveyor entities) with the `infeed_*` signals of the station it feeds. A
  variable's node id is its tag, `ns=2;s=drill.busy`; `drill.load` is writable on
  `line1-plc`, `saw.load` answers `BadNotWritable`.
- **Modbus**: the tag map's addresses, which Chapter 6 laid out in blocks per station:
  station *i* has discrete inputs `8i` to `8i+6`, coils `2i` (load) and `2i+1`
  (service), and input registers `4i` and `4i+1` (its good parts, a 32-bit counter)
  and `4i+2` (parts on its infeed belt). The plant's process values follow at input
  register 100. A signal whose address belongs to another protocol is left out of the
  register map.
- **MQTT**: `twin/<tag>`, `.` as `/`, with the status `twin/status/<plant>`. The twin
  publishes under a root of its own so that its simulated values are never mistaken
  for the plant's measurements, which share a broker with them in shadow mode
  (Chapters 14 and 16); `--mqtt-root plant` makes it stand in for the plant, as in
  virtual commissioning. Commands arrive on `twin/<tag>/set`.

A PLC programmer needs the register map in writing, and gets it from the twin itself:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-plc --print-register-map
```

```text
Modbus register map of line1-plc (Line 1 - pump housings): 55 signals, unit 1
Clients may write: drill.load, drill.service

table address  type     access     tag                    unit   scale
coil  0        bit      read       saw.load               bool
...
coil  4        bit      read/write drill.load             bool
coil  5        bit      read/write drill.service          bool
...
di    16       bit      read       drill.part_present     bool
di    17       bit      read       drill.busy             bool
...
di    22       bit      read       drill.infeed_full      bool
...
ir    8-9      u32      read       drill.good_count       count
ir    10       u16      read       drill.infeed_count     count
...
ir    100      u16      read       mill.spindle_temp      degC   x 0.1
ir    101      u16      read       mill.spindle_speed     rpm
ir    102      u16      read       wash.tank_temp         degC   x 0.1
```

The table comes from the same `RegisterMap` the server builds from its first process
image, through `RegisterMap::describe` in `twin2-protocols`, so the paper and the
server cannot disagree.

### Timestamps on the twin's clock

The twin's signals live on simulated time: Chapter 6 made the signal clock follow the
line's `SimClock`, the seconds since the start of the run. OPC UA and MQTT carry
wall-clock timestamps, so the twin decides once how one maps onto the other:

```rust
{{#include ../../code/crates/twin2-app/src/protocols.rs:anchor_timestamps}}
```

The system runs once, before the first fixed step after the plant is ready. From then
on, a client sees the twin's present as its own present at `--speed 1`, which is the
speed for a real controller; a scenario loaded later over BRP moves the twin's clock,
and its timestamps with it. At `--speed 60` the timestamps run ahead of the client's
clock, one simulated hour per minute: they are honest about the simulation, and a
client that judges staleness against its own clock must be told. The watchdog of
`--modbus-watchdog` counts simulated seconds too, and stands still while the line is
paused.

### A PLC against the twin

`examples/ch13_twin_plc.rs` in this chapter's crate puts the pieces together, as
Chapter 19 will with a real soft PLC. It runs `line1-plc` on a thread, at 60 times
real time, with the Modbus server and a watchdog of 30 simulated seconds, through the
same `add_protocols` as the binary:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_twin_plc.rs:twin}}
```

The PLC is a plain `tokio-modbus` client that knows nothing of Bevy, only the register
map:

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_twin_plc.rs:register_map}}
```

```rust
{{#include ../../code/crates/ch13-protocols/examples/ch13_twin_plc.rs:plc}}
```

It writes the drill's permission on every scan, as a PLC writes its outputs, for six
seconds, six simulated minutes, and then stops writing, as a PLC in STOP does:

```sh
cargo run -p ch13-protocols --example ch13_twin_plc
```

```text
twin: line1-plc at 60x real time, Modbus TCP on 127.0.0.1 (OS-assigned port), watchdog 30 s
plc  0.0 s: drill load false  busy false  infeed 2  good 0
plc  1.5 s: drill load true   busy false  infeed 1  good 2
plc  3.0 s: drill load true   busy true   infeed 1  good 3
plc  4.5 s: drill load true   busy true   infeed 1  good 5
plc: STOP, no more writes
plc  6.0 s: drill load true   busy true   infeed 0  good 7
twin: watchdog, 30 s without a client: 1 actuator(s) off
plc  7.5 s: drill load false  busy false  infeed 1  good 8
plc  9.0 s: drill load false  busy false  infeed 3  good 8
twin: after 9.4 simulated min, the drill made 8 good parts
twin: Client writes: drill.load 60
twin: Watchdog trips: 1
```

The first scan reads the drill before its first write has reached the twin. Then the
drill works as fast as its parts arrive, the infeed belt running nearly empty. Half a
second after the PLC stops, thirty simulated seconds, the twin's watchdog takes the
permission back; the drill finishes the part it holds and takes no other, and its belt
fills. Sixty writes in six seconds are the PLC's sixty scans: `set` ignores a value
that is already commanded, so they cost the twin nothing, and each one tells the
watchdog that the controller is alive. The exact numbers change a little from run to
run, because the PLC samples a twin that runs in real time.

The twin's other tests are in `twin2-app/tests/protocols.rs`: which plants are
writable, that every plant's tag map is a register map, a Modbus client that drives
the drill, and an OPC UA client that browses `Objects/Twin`, writes the drill's
permission and is refused the saw's.

## When not to use these protocols

- **Your own tools.** For a panel, an inspector or a script that talks to your own
  application, BRP (Volume 1, Chapter 17) gives you the whole `World` with no
  translation, and Volume 3 shares the twin between operators with a replication
  crate. The protocols are for software you do not control.
- **A plant with an aggregation server or a historian.** If an OPC UA aggregation
  server or a historian already collects every signal, connect once, to it, instead
  of to fifty devices, and let it own the connections, the buffering and the access
  rights.
- **Many devices, many protocols.** Converting between them is a gateway's job
  (Chapter 16), next to the devices, not the job of the Bevy application on an
  operator's desk.
- **Modbus when the device also offers OPC UA.** You get names, types, timestamps and
  quality for free, and a subscription instead of a poll loop.
- **MQTT without a broker you can run.** MQTT needs one, highly available if the
  plant depends on it; robots that talk peer to peer use Zenoh or DDS instead
  (Chapter 18).
- **An MQTT plugin for Bevy.** `bevy_mqtt` 0.11, released a day after Bevy 0.20,
  wraps `rumqttc` 0.25 for an application that only exchanges a few messages with a
  broker. Its user base is small, and a signal source needs link states, quality and
  the device contract, which a `twin2-io` driver gives every protocol alike.

## Common pitfalls

- **Taking a connection for a device.** An open TCP connection, or a connection to a
  broker, says nothing about the device behind it. Count a link as up when the device
  has answered (Modbus) or announced itself (an MQTT status, a Sparkplug birth).
- **A DISCONNECT that hides a departure.** A clean disconnect discards the last will;
  publish `offline` yourself before leaving.
- **Awaiting a publish inside the task that polls `rumqttc`'s event loop.** It waits for
  room that only polling makes. Use `try_publish`, or publish from another task.
- **Retained commands.** A retained `set` message is delivered again to a machine that
  restarts tomorrow. Retain values, which carry their time, never commands.
- **A fixed namespace index.** `ns=2` is the server's numbering of the moment. Look the
  index up by namespace URI on every connect.
- **Word order and the 40001 notation.** A float read with the wrong word order is a
  plausible-looking number some of the time; "40001" is holding register 0. Test each
  new device against a known value.
- **Answers after a timeout.** Over Modbus RTU, a late reply is taken for the next
  request's. End the session and reconnect.
- **Edges shorter than a poll.** A part that interrupts a barrier between two polls is
  invisible to a Modbus client. Expose a counter, or hold the edge for two poll
  periods (Chapter 19).

## Summary

- MQTT moves messages through a broker, OPC UA serves a typed address space with a
  status code and timestamps on every value, Modbus serves numbered bits and
  registers and nothing else. Who carries time and quality shapes the code more than
  any API.
- Each protocol client is a `twin2-io` driver that speaks Chapter 6's device contract,
  so scaling, clock mapping, link quality, acknowledgments, heartbeats and resends are
  the layer's job, the same for every protocol.
- The tag map is the contract with the plant: MQTT topics and OPC UA node ids derive
  from the tag, Modbus addresses come from its `address` column.
- As a server, the application publishes a process image once per step, in `Publish`;
  server tasks answer from the latest snapshot through a `watch` channel, and client
  writes return as `ActuatorCommand::set` in `Control`. No client sees half a step.
- Over MQTT, a publisher's retained status with a last will is its link; values are
  retained with their time and quality, commands never. Sparkplug B standardizes
  topics, payloads, births, deaths and sequence numbers; the session logic is yours.
- OPC UA's data value is Chapter 6's reading; a subscription delivers changes with
  their source timestamps, and security is certificates and trust lists.
- Modbus needs a register map, a word order and a poll loop; values are stamped on
  arrival, and a frozen value looks good unless the device publishes a status.
- Servers are read-only unless told otherwise, and every write path has a watchdog.
- The twin serves its signals with `twin2-headless --serve --opcua --modbus --mqtt`;
  clients may write only the actuators of `external` stations, and the twin prints its
  register map for the PLC programmer.

## Exercises

1. **Quality over Modbus.** Give the cell's Modbus server a status register: one bit
   per signal, set while the signal's reading is good, at an address of your choice in
   the input registers. Then teach the source to read it and pass the quality on. Run
   the protocol panel again: does the Modbus stretch now show the silent transmitter?
   *Hint:* the status word is one more point in the register map, computed from the
   snapshot's qualities in `read_words`; on the source side, a tag map column that
   names the status bit of each signal keeps `ModbusAddress` unchanged.
2. **Acknowledged MQTT commands.** Chapter 14's nodes acknowledge writes on
   `plant/<node>/ack`. Add a sequence number to `CommandMessage`, let `MqttPublisher`
   answer every command it receives on its node's `ack` topic, and let `MqttSource`
   turn the answer into `DeviceUpdate::Ack`. What does an acknowledgment mean here
   that the broker's PUBACK does not?
   *Hint:* `DeviceCommand::Write` already carries `seq`; the publisher can answer as
   soon as it has handed the write to the world, and refuse a tag its `Writes` does
   not allow.
3. **A deadband.** Subscribe to the oven with an absolute deadband of 0.5 °C in
   `OpcUaSource` and compare the number of values received (`LinkStatus::received`)
   over a minute with and without it. What happens to staleness when the oven holds
   its temperature?
   *Hint:* `DataChangeFilter` takes `DeadbandType::Absolute` and a `deadband_value`.
   The trigger decides what counts as a change: try `StatusValue` as well as
   `StatusValueTimestamp`, and watch what Chapter 6's staleness check makes of a
   steady oven.
4. **A Sparkplug command.** Make the Sparkplug host writable: an actuator command
   becomes an `NCMD` with the metric's name and value, and the node applies it and
   reports the new value in its next `NDATA`.
   *Hint:* the host already builds an `NCMD` for rebirths in `request_rebirth`; the
   command's confirmation comes from the data, as over plain MQTT.
5. **Two servers, one actuator.** Start the machine with both an OPC UA and a Modbus
   server that may write the stack light, write it from two clients at once, one
   switching it on and one off every second. What does the application see, and how
   would you give one client priority?
   *Hint:* both requests become `set` on the same `ActuatorCommand`; the last one
   applied in `Control` wins. Priority belongs in `Writes`, or in a system that runs
   before `apply_client_writes`.
