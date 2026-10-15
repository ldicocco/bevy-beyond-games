# Material Flow: Conveyors, Sensors and Collision Events

> [!NOTE]
> **Sketch, 15 October 2026.** Part IV, second chapter. Builds on Volume 1, Chapters 7
> (messages, events and observers) and 27 (the twin), and on Chapters 13 and 26.
> Crates: `avian3d` (bodies, colliders, sensors and collision events, all default).
> Bevy 0.20 status: `avian3d` 0.7.0 targets Bevy 0.19; PR #1070 is on the 0.20
> release candidate and a release is promised for 17–18 October. Plan: Sections 7.1,
> 8.8, 9.3 (refactorings 2 to 4 and 9) and 9.4.

In Volume 1's twin, the conveyor between Saw and Mill is a queue with room for four
parts and a transit time of twenty seconds. A part gets on, waits its twenty seconds,
and is then available to Mill; the 3D view slides it along the belt so that the
arithmetic looks like motion. The model never knows where a part is. For throughput
and lead time it does not need to.

Other questions need positions. How closely can parts follow each other before the
light barrier at a transfer stops seeing the gaps between them? When Mill stops and
parts keep arriving, do they line up against the stop, push each other off the belt,
or jam at the transfer? How does spacing change when the belt runs faster? In the
physical mode of the twin, a belt carries parts as rigid bodies, its capacity follows
from its length and the size of the parts, and a part arrives when it enters a sensor
at the end of the belt, as it does on the real line.

That sensor is the center of this chapter. A light barrier becomes a collider that
detects but does not push, Avian reports what enters and leaves it as collision
events, and Chapter 26's signal model turns those events into readings. Along the way
the twin gets its most important refactoring: stations stop knowing how parts reach
them, so a queue and a physics engine can take turns as the transport.

**In this chapter you will learn:**
- three ways to model a belt, and why a moving surface is the default
- how a sensor collider stands in for a light barrier or a proximity switch
- how collision events arrive, and when to handle them as messages or with observers
- how to turn a sensor's contacts into a reading with a device time and a quality
- how accumulation, stops and transfers behave when parts are bodies
- how the twin separates stations from transport, so a queue or physics moves parts

## A belt in a physics engine

A real belt is a loop of fabric or rubber pulled by a drive drum, and parts ride on it
by friction. Simulating the loop itself, as a chain of links, would be expensive and
pointless. What matters to the parts is only the top surface: it stays where it is,
and it moves at the belt's speed. There are three ways to model that:

| Approach | How it works | Strength | Weakness |
|---|---|---|---|
| Moving surface | a kinematic belt with a set speed carries parts by friction | parts slip, queue and jam as on a real belt | needs support in the engine (check) |
| Driven parts | a system sets the velocity of every part touching the belt | full control, easy curves | fights the solver when parts collide |
| Parts on a path | parts are kinematic and follow the belt; dynamic only at transfers | cheap, exact transit times | no slip and no jams on the belt |

This chapter uses the first. It is the only one in which the line's troubles (slip,
back pressure, jams) emerge from the physics instead of being written into the model,
and they are exactly what the physical mode exists to show.

Plan:
- How a kinematic body moves its surface without moving itself in Avian 0.20 (check:
  a velocity with the position held, or a contact modification).
- Friction between part and belt, the part's mass, the drive's start and stop ramps.
- The drive is an actuator in Chapter 26's sense (command: a speed; feedback: the
  speed reached). The encoder on its drum is a sensor: the belt's travel, integrated
  each step (plan Section 8.8).

## Sensors: colliders that only detect

A light barrier is a sender and a receiver on either side of the belt with a beam
between them; a part interrupts the beam. A proximity switch senses metal a few
millimeters from its face. Both answer one question: is something here? A sensor
collider answers the same question. It has a shape and takes part in collision
detection, but the solver ignores it: parts pass through untouched, and Avian reports
which colliders are inside it.

For a light barrier, the shape is a thin box across the belt at the beam's height. A
beam is a line, not a box, so this barrier switches a little early and releases a
little late. Where that matters, Chapter 16 replaces it with a ray cast.

Plan:
- Filtering: a barrier must see parts, not the belt or the frame (collision layers;
  check names in 0.20, and that sensors detect dynamic and kinematic bodies alike).
- Where they go: every belt's arrival end, every transfer, in front of every stop.

## Collision events

Plan:
- Avian reports when two colliders start and stop touching. Check in 0.20 whether
  these arrive as messages, as entity events for observers, or both, and whether a
  collider must opt in.
- Choose with Volume 1, Chapter 7's table: barrier changes are frequent and handled
  in bulk (messages); a part falling off a belt is rare and per entity (an observer).
- Events describe the last physics step; the systems that react run after it
  (Chapter 13). Count parts inside a sensor from current contacts, not from events
  alone (check what is reported when a part is despawned inside a sensor).

## From contacts to a signal

A collision event says that a part's collider entered the barrier's collider. The
rest of the twin should not care. In Chapter 26's terms the barrier is a sensor with a
boolean reading, a device timestamp and a quality, and the physics engine is only its
source. The translation is a small system: it keeps the parts inside each barrier,
sets the reading to "interrupted" while there is at least one, and stamps each change
with the simulated time of the physics step in which it happened, not the frame in
which you noticed it. A replay of the same run, or a real barrier wired to a PLC,
produces the same reading with a different source behind it.

Plan:
- Edges become messages for the control logic: a rising edge is "part arrived".
- Imperfections from Chapter 26: response time, hysteresis, a dirty lens (a stuck
  value). A perfect barrier hides timing bugs in the control logic.
- The drive's speed feedback and the drum encoder join the barrier in the signal layer.

## Accumulation and stops

Plan:
- When the station downstream is busy, parts must wait. Real accumulation conveyors
  use a stop (a pin or blade a cylinder raises into the path) or zones that switch off
  when the next zone is occupied.
- Simulated: a kinematic collider raised and lowered by an actuator command (its
  cylinder becomes a prismatic joint in Chapter 15). Without it: back pressure.
- Capacity is no longer a configured number: count the parts between the stop and the
  entry when the belt backs up, and compare with Volume 1's `conveyor_capacity` of 4.

## Transfers between belts and stations

Plan:
- A station takes the part in front of the stop; the part leaves the physics world
  while it is processed (check how 0.20 disables and restores a body).
- A finished part is set onto the next belt at rest, once a shape query (Chapter 16)
  confirms that the spot is free.
- A right-angle transfer between two belts: a pusher (Chapter 15) or a transfer unit;
  friction decides whether parts turn.
- A part below the floor has fallen off: an alarm, not a silent loss. A conservation
  check (released = on belts + in stations + completed + scrapped) catches the rest.

## The transport seam

In Volume 1, the system `transfer_parts` does two jobs. It moves parts between
stations and conveyors, and, through `Conveyor::pop_arrived`, it decides when a part
has crossed a conveyor. Only the second job changes between the modes, so version 2
separates them: stations take parts from a conveyor's arrival end and put parts on its
entry, and a transport model decides when a part reaches the arrival end. The FIFO
with a transit time becomes the discrete transport; Avian is the physical one, and its
arrival barrier decides. Each transport also writes the part's `Transform`, so the
view draws parts where they are instead of computing positions of its own.

```rust,ignore
// Illustrative only: the seam. A transport fills `arrived`; stations drain it.
#[derive(Component)]
struct ConveyorEnds { entry_free: bool, arrived: VecDeque<Entity> }
```

Plan:
- `twin2-core` holds the seam and the discrete transport, `twin2-physics` the
  physical one. Volume 1's placement of parts along the belt moves from the view into
  the discrete transport (plan Section 9.3, refactoring 4).
- The station tests run against both transports, and the Little's law test of
  Volume 1, Chapter 27 applies to both.

## The example

Plan:
- `ch14_belt_sensors` (window): two belts joined by a right-angle transfer, a feeder
  releasing parts at random intervals, barriers at both arrival ends and before a
  stop that a key raises and lowers. A panel lists barrier readings with their device
  time and the drum encoder; debug rendering is on.
- `ch14_transit_times` (headless): one belt for a simulated hour at three speeds and
  three release rates; prints transit time statistics (entry to arrival barrier) and
  the capacity measured against the stop. Chapter 17 turns this into calibration.

## The twin, version 2

Plan:
- The seam and discrete transport in `twin2-core`, with Volume 1's results.
- The physical transport in `twin2-physics`: belts from the layout in the
  configuration (refactoring 3, Chapter 7), parts as dynamic bodies, an arrival
  barrier and a stop at the end of each belt.
- Barriers, stops and drives registered in the signal layer (Chapter 26). Both modes
  produce readings (refactoring 9), so the discrete FIFO can feed the same barriers
  and the control logic sees the same signals in either mode.

## When not to use physics for material flow

Plan:
- Throughput, lead time, buffer sizing, studies over months: the discrete transport,
  calibrated from this chapter's measurements (Chapter 17).
- Indexed motion (a rotary indexing table, a walking-beam transfer that moves every
  part one station per cycle): the timing is the model; animate it kinematically.
- Many belts and thousands of parts in real time: parts on paths (the third row of
  the table) keep positions and sensors at a fraction of the cost.
- Bulk material (granulate, powder, liquids): a flow model, not rigid bodies.

> [!IMPORTANT]
> **Open questions.** Prototype the moving-surface belt first, on Avian's 0.20
> release: if 0.20 offers no clean way for a kinematic body to carry parts without
> moving, the chapter falls back to driven parts and says why. Check sensors, collision
> events (messages, observers, opt-in), collision layers, and how a body is taken out
> of the simulation and put back. Measure stability with parts pressing against a stop
> at 64 Hz and the cost of a few hundred parts. Decide whether the discrete mode feeds
> the same barrier signals. Fallback (plan Section 10): if Avian misses the cutoff,
> Part IV and the physical mode move to the next edition; the transport seam stays in
> `twin2-core`, where it also serves the discrete mode and Chapter 26's signal layer.
