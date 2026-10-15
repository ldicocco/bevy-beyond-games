# Messages, Events and Observers

Systems so far have communicated only through shared data: one system writes a
component or a resource, another reads it later. That is the ECS way, and it
covers most needs. But some information is not *state*; it is an
*occurrence*. A sensor produced a sample. A temperature crossed a limit. An
alarm was cleared. Storing occurrences as state is awkward: who resets the
flag, and what if two things happened in the same frame?

Bevy offers two communication models for occurrences, and this chapter is
about both, and about how to choose:

- **Messages** are buffered and pulled. Writers append to a queue; readers
  process the queue when their system runs, at a well-defined point in the
  schedule. Think of a message bus or a log table that every consumer reads at
  its own pace.
- **Events and observers** are pushed. Triggering an event immediately runs
  every observer interested in it, like a callback or a database trigger.
  Events can target entities, and can travel along a hierarchy.

On top of these, Bevy has built-in occurrences you can react to: the
**lifecycle events** fired when components are added, inserted, discarded,
removed or despawned, which you can handle with observers or with
**component hooks**.

The running example is the alarm system of a production line: sensor readings
travel as messages, threshold violations become alarm events on machines,
critical alarms propagate to the line and stop it, and lifecycle observers keep
an index of active alarms.

**In this chapter you will learn:**

- How to define, write and read messages, including in-place modification
  with `MessageMutator`, and exactly how long a message lives.
- How events and observers work: `Event`, `EntityEvent`, `trigger`,
  `add_observer`, entity observers, and why observers are entities.
- How entity events propagate along `ChildOf`, and how observers control
  propagation.
- How to give observers run conditions.
- The five component lifecycle events (`Add`, `Insert`, `Discard`, `Remove`,
  `Despawn`) and the 0.20 syntax `On<Add<T>>`.
- How component hooks differ from observers, and how to choose between
  messages, observers, hooks and plain change detection.

## Messages: buffered communication

### Defining, writing and reading messages

A message is any `Send + Sync + 'static` type that derives `Message`. The
full program is in `code/examples/examples/ch07_alarm_system.rs`:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:messages}}
```

Each message type must be registered with `app.add_message::<M>()`, as `main`
does below. Registration creates a `Messages<M>` resource, the actual queue,
and enrolls it in the automatic cleanup described in the next section.

A system writes messages through the `MessageWriter<M>` parameter:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:sample}}
```

`write` returns a `MessageId<M>`, a sequence number that increases with every
message written; `write_batch` writes many at once and `write_default`
writes `M::default()`. Outside of systems, `world.write_message(m)` and
`commands.write_message(m)` do the same.

A system reads with `MessageReader<M>`:

```rust,ignore
fn report(mut readings: MessageReader<SensorReading>) {
    for reading in readings.read() {
        // ...
    }
}
```

`read()` yields every message this system has not seen yet, in the order they
were written, and then remembers how far it got. The bookmark is a cursor
stored in a `Local` (Chapter 5), so every reader system has its own: ten
systems can read the same messages independently, each seeing each message
exactly once. `read_with_id()` also yields the ids, `len()` and `is_empty()`
count unread messages without consuming them, and `clear()` skips them.

Two variants are worth knowing. `PopulatedMessageReader<M>` behaves like a
reader but makes the system skip entirely when there is nothing to read, so
you do not pay for the system's other parameters in quiet frames. The
`on_message::<M>` run condition (Chapter 6) does the same for systems that do
not read the messages themselves.

### Modifying messages in flight: `MessageMutator`

Sometimes a stage of a pipeline should *correct* messages before the next
stage sees them rather than produce new ones. `MessageMutator<M>` reads like a
reader but yields `&mut M`:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:correct}}
```

Each machine's sensor has a known calibration error, and `correct_offsets`
removes it from every reading in place. Because this system is chained before
`check_thresholds`, the checker only ever sees corrected values. Without it,
the press, whose sensor reads 1.5 degrees high, would cross its 46-degree
warning limit on the first tick. A mutator can also `write` new messages.

### Messages are resources, so access matters

`Messages<M>` is an ordinary resource. `MessageWriter<M>` and
`MessageMutator<M>` access it mutably, and `MessageReader<M>` reads it. The
scheduling rules of Chapter 6 follow: readers of the same message type run in
parallel with each other, but a writer conflicts with every reader and every
other writer of that type. Order them deliberately: if a reader runs before
the writer in a frame, it simply sees the message one frame later. That is
often acceptable for messages (they survive the frame boundary, as you will
see next), but it adds latency, and an unordered pair is an ambiguity.

### How long a message lives

A message queue that is never cleaned grows forever, but a queue that is
cleaned too early loses messages. Bevy resolves this with **double
buffering**. `Messages<M>` holds two buffers. New messages go into the
second one. Once per frame, the `message_update_system` (in the `First`
schedule) swaps the buffers and clears the one that is now oldest:

![Messages are double buffered: a message written in frame N is still readable in frame N+1 and is dropped at the start of frame N+2.](../images/ch07-message-buffers.svg)

The consequences:

- A message written in frame N can be read during the rest of frame N and
  during all of frame N+1. At the start of frame N+2 it is gone.
- A reader that runs **at least once per frame** never misses a message,
  regardless of whether it runs before or after the writer.
- A reader that runs less often, behind a run condition for example, misses
  whatever was dropped in between, and no error tells you so.

The example demonstrates the last point with a deliberately slow consumer:

```rust,ignore
slow_historian.run_if(|tick: Res<TickCount>| tick.0.is_multiple_of(4)),
```

It runs every fourth tick, sees the readings of the last two ticks, and at the
end reports having seen 90 of 180 readings. If you need every message in a
system that does not run every frame, buffer them yourself (for example, have
an every-frame system append them to a resource), or use an observer.

There is one refinement when the time plugin is present (it is part of both
`MinimalPlugins` and `DefaultPlugins`). Systems in `FixedUpdate` may run zero
times in a frame (Chapter 9), and they must not miss messages either. So with
`TimePlugin`, the buffer swap in `First` only happens in frames that follow at
least one `FixedUpdate` step. When frames are longer than the fixed timestep
(as in this example, with 100 ms frames and the default 64 Hz fixed rate),
that is every frame and the rule above holds. When frames are shorter, a
message survives longer: each swap waits for a frame that ran at least one
fixed step, so the message lives until two such frames have passed.

Without an `App`, nothing swaps buffers for you: call `messages.update()` on
the `Messages<M>` resource once per step, or messages accumulate forever.

> [!NOTE]
> Older Bevy versions used the word *event* for both models: buffered events
> were sent with `EventWriter` and read with `EventReader`, and observers
> received a `Trigger<E>`. Today the buffered kind is a *message*
> (`MessageWriter`, `MessageReader`, `add_message`), and observers receive
> `On<E>`.

## Events and observers: pushed communication

Messages are processed when the reading system runs. Sometimes you want the
reaction *now*, as part of the action that caused it, or you want to react to
something that happens to *one particular entity*. That is the job of events
and observers.

### Events and global observers

An event is a type deriving `Event`. You **trigger** it, and every
**observer** watching for that event type runs, immediately, in the middle of
the trigger call:

```rust,ignore
#[derive(Event)]
struct ShiftEnded { shift: u32 }

app.add_observer(|event: On<ShiftEnded>, stats: Res<ProductionStats>| {
    println!("shift {} ended after {} batches", event.shift, stats.batches);
});

// in a system:
commands.trigger(ShiftEnded { shift: 2 });
// or, with &mut World:
world.trigger(ShiftEnded { shift: 2 });
```

An observer is a system whose first parameter is `On<E>`. `On<E>`
dereferences to the event, so `event.shift` reads a field. All other
parameters work as in any system: queries, resources, `Commands`, `Local`.

*When* an observer runs depends on how the event was triggered:

- `world.trigger(event)` runs the observers before `trigger` returns.
- `commands.trigger(event)` is a command, so the observers run when the
  command is applied, at the next sync point (Chapter 5).
- Commands queued *by observers* are applied after all observers of that
  trigger have run. Events triggered by those commands are then handled
  recursively, until no commands are left.

Bevy does not guarantee the order in which several observers of the same
event run. If the order matters, have one observer do the work, or chain the
logic through a second event.

### Entity events and entity observers

Most occurrences in a simulation happen *to something*: an alarm on a machine,
a fault on a conveyor. An `EntityEvent` carries a target entity:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:event}}
```

The derive uses the field named `entity` as the target (use `#[event_target]`
on a field to pick another one). Triggering an entity event runs two kinds of
observers: the global ones registered with `add_observer`, as before, and the
**entity observers** watching that specific target. You attach an entity
observer with `.observe(...)` on `EntityCommands` (or `EntityWorldMut`):

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:spawn}}
```

Every machine gets its own `record_alarm` observer, and the line gets
`stop_line`. An entity observer runs only for events targeting its entity, so
`record_alarm` never has to ask "is this event for me?".

The threshold checker reads messages and turns violations into events. Note
the escalation logic: it only triggers when there is no alarm yet or the new
severity is higher, so a machine that stays hot does not raise the same alarm
every tick:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:check}}
```

### Observers are entities

`app.add_observer(system)` is shorthand for spawning an entity with an
`Observer` component that holds the system, and `.observe(system)` spawns such
an entity configured to watch the target. You can do it by hand:

```rust,ignore
let mut observer = Observer::new(record_alarm);
observer.watch_entity(machine);          // or Observer::new(..).with_entity(machine)
commands.spawn(observer);
```

This design has practical consequences:

- An observer is removed by despawning its entity. `On::observer()` returns
  the observer's own entity, so a one-shot observer can despawn itself.
- An observer that watches entities is despawned automatically when all the
  entities it watches have been despawned, so per-entity observers do not
  leak.
- Watched entities get an `ObservedBy` component listing their observers,
  which is handy for debugging and inspection.
- Observers show up in broad queries such as `Query<Entity>`, just like
  resource entities (Chapter 5).

### Under the hood: how a trigger finds its observers

It helps to know roughly what `trigger` does, because it explains both the
cost model and the restrictions. Every event type gets an `EventKey` (an
internal id, assigned the first time the type is used). The world keeps, per
key, a cache of the observers that are interested: a list of global
observers, a map from entity to the observers watching that entity, and a map
from component to observers (used by the lifecycle events below). Spawning or
despawning an `Observer` entity updates this cache through component hooks.

Triggering an event looks up that cache and calls each matching observer's
system, one after the other, on the current thread. There is no queue and no
scheduling: the cost of a trigger is a few hash lookups plus the observers
themselves, which is why observers are a good fit for occurrences that are
rare compared to the frame rate, and a poor one for tens of thousands per
frame.

While observers run, the world is in the middle of an operation (a command
being applied, or a component being inserted), so observers get the same
restricted access as hooks: they can read and write data through their
parameters, but structural changes must go through `Commands`. That is also
why an observer cannot be an exclusive system; `Observer::new` panics if you
try.

### Propagation: events that travel up a hierarchy

Alarms have a natural hierarchy: a machine belongs to a line, a line to a
plant. A critical alarm on the welder is also a problem for the line. With
`#[entity_event(propagate)]` on the event type, an observer can let the event
continue to the *parent* of the current target, following the `ChildOf`
relationship (`ChildOf` and hierarchies are the subject of Chapter 8; here it
is enough that each machine was spawned with `ChildOf(line)`).

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:observers}}
```

How the propagation works:

- Propagation is opt-in per trigger: by default, `propagate` is false and the
  event stops at its target. An observer calls `event.propagate(true)` to let
  it continue. `#[entity_event(propagate, auto_propagate)]` flips the default
  so that the event always travels until an observer calls
  `propagate(false)`.
- At each hop, the event is retargeted: `event.entity` becomes the parent, and
  the observers for that hop run. `event.original_event_target()` still
  returns the entity first targeted, which is how `stop_line` knows which
  machine caused the stop.
- Observers can modify the event (`On<E>` dereferences mutably), and later
  hops see the modification. A filter stage could, for example, downgrade the
  severity before the event reaches the line.
- **Global observers run at every hop.** `audit_log` is called once for the
  welder and once for the line, which is why it checks whether `event.entity`
  equals the original target. Forgetting this check is a common source of
  duplicated log lines.
- `#[entity_event(propagate = &'static MyRelation)]` propagates along any
  relationship instead of `ChildOf` (custom relationships are covered in
  Chapter 8). Propagation does not detect cycles, so the relationship must be
  a tree.

![A critical alarm hops from the welder to its parent line. Global observers run at each hop; entity observers only at their own entity.](../images/ch07-alarm-propagation.svg)

### Observer run conditions

Observers accept run conditions, just like systems (Chapter 6). The pager runs
only while paging is enabled:

```rust,ignore
.add_observer(page_engineer.run_if(|policy: Res<PagingPolicy>| policy.enabled))
```

`.run_if` works on observer systems passed to `add_observer` and to
`.observe(...)`, and on `Observer::new(...)`. Several chained `.run_if` calls
must all be true, and all of them are evaluated every time; use
`a.and_then(b)` for short-circuit evaluation.

> [!NOTE]
> **New in 0.19:** observers can have run conditions. Older code checks the
> condition inside the observer body.

## Component lifecycle events

Some of the most useful events are the ones Bevy triggers itself whenever the
set of components on an entity changes. There are five:

| Event | Fires when | Notes |
|---|---|---|
| `Add` | a component is added to an entity that did not have it | spawning counts |
| `Insert` | a component is inserted, whether or not it was present | after `Add` |
| `Discard` | a component value is about to be dropped (replaced or removed) | can still read the old value |
| `Remove` | a component is removed and not replaced | can still read it |
| `Despawn` | an entity holding the component is despawned | before `Discard`/`Remove` |

`Add` and `Remove` are counterparts that track *presence*: they fire only when
the component appears or disappears. `Insert` and `Discard` are counterparts
that track *values*: inserting a new value over an old one fires `Discard`
(for the old value) and `Insert` (for the new one), but neither `Add` nor
`Remove`. Despawning an entity fires `Despawn`, then `Discard`, then `Remove`
for each of its components. None of them fires when a component is merely
mutated through a query; that is what change detection is for (Chapter 5).

> [!NOTE]
> **Changed in 0.20:** the observed component is part of the event type:
> `On<Add<ActiveAlarm>>`. In 0.19 it was a second type parameter,
> `On<Add, ActiveAlarm>`, and older tutorials show
> `Trigger<OnAdd, ActiveAlarm>`. The event that fires when a value is about
> to be dropped is `Discard`; older code calls it `Replace`.

The example keeps an index of machines with active alarms using a pair of
lifecycle observers:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:lifecycle}}
```

`On<Add<ActiveAlarm>>` dereferences to an `AddEvent`, whose `entity` field is
the entity that received the component. Inside the observer, the component is
already present, so you could query it; inside a `Remove` or `Discard`
observer, it is still present, so you can read the value that is about to
disappear. The type parameter is a bundle and means "any of": `On<Add<(A,
B)>>` fires when either `A` or `B` is added.

The index is a good illustration of choosing `Add`/`Remove` over
`Insert`/`Discard`. When the welder's alarm escalates from warning to critical
at tick 28, `record_alarm` inserts a new `ActiveAlarm` over the old one. That
fires `Discard` and `Insert`, but not `Add`: the welder is already in the
index, and the output shows no index line at tick 28.

### Complete tracking with immutable components

Lifecycle events have one blind spot: a value mutated through a query,
`machine.warn_above = 85.0`, fires no event at all. If you keep an index keyed
by a component's *value* (machines by line, sensors by bus address), that
blind spot is a correctness bug. The remedy is to declare the component
immutable with `#[component(immutable)]`. Immutable components cannot be
borrowed mutably through queries; the only way to change one is to insert a
new value, which always fires `Discard` for the old value and `Insert` for
the new one. An observer pair on `Insert` and `Discard` then sees every
change, and the index can never drift out of sync.

Lifecycle events work for resources too, since resources are components on
their own entities (Chapter 5): `On<Add<Maintenance>>` fires when the
`Maintenance` resource is inserted.

## Component hooks

Observers are a flexible, application-level mechanism: any number of them can
watch the same component, they can be added and removed at run time, and they
have run conditions. **Component hooks** are the opposite: at most one hook of
each kind per component type, fixed when the type is defined, part of the
component's identity. They are the ECS equivalent of constructors and
destructors.

You declare hooks with the `#[component(...)]` attribute: `on_add`,
`on_insert`, `on_discard`, `on_remove` and `on_despawn`, each naming a
function with the signature `fn(DeferredWorld, HookContext)`. In the example,
`ActiveAlarm` has an `on_remove` hook:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:components}}
```

The hook function is `announce_cleared` in the lifecycle snippet above. It
writes an `AlarmCleared` message whenever an `ActiveAlarm` disappears,
whoever removed it and however (an explicit `remove`, a despawn, or a
`clear()`), and `report_cleared` consumes the message.

A hook receives a `DeferredWorld` and a `HookContext` (the entity, the
component id, the caller location, and a relationship detail you can ignore).
`DeferredWorld` is a `World` that forbids structural changes: you can read and
write components and resources, write messages, and queue commands with
`world.commands()`, but you cannot spawn, despawn or insert directly. Those
must go through commands, which run after the current operation completes.

Hooks and observers run in a fixed relative order, which lets hooks act as
constructors and destructors: **when a component is added or inserted, hooks
run first, then observers; when it is discarded or removed, observers run
first, then hooks.** Hooks can also be registered at run time with
`world.register_component_hooks::<T>().on_add(...)`, but only before the
component is used by any entity, and only once per kind.

When should a behavior be a hook rather than an observer? Use a hook for
invariants that must hold whenever the component exists, in every app that
uses it: maintaining a registry, releasing an external handle, enforcing that
two components appear together. Use an observer for reactions that belong to
your application rather than to the component: logging, UI updates, rules
that may change.

## Choosing a mechanism

| You want to... | Use |
|---|---|
| process many occurrences in bulk, at a known point in the frame | messages |
| react immediately to a rare occurrence, possibly per entity | events + observers |
| let an occurrence bubble up a hierarchy | entity events with propagation |
| keep an index or cache in sync with a component's presence | lifecycle observers (`Add`/`Remove`) |
| enforce an invariant every user of a component relies on | component hooks |
| react to values that *changed* (not appeared) | change detection (`Changed<T>`) |
| know which entities lost a component, in a regular system | `RemovedComponents<T>` |

A few rules of thumb sharpen the table. Messages are cheap per item and
batch-friendly; a system reading 10,000 sensor messages pays the scheduling
cost once. Observers run one system invocation per trigger (per hop, per
observer), which is ideal for rare occurrences and expensive for frequent
ones. Messages run where the schedule says; observers run where the trigger
happens, which makes their timing less visible when reading a schedule but
gives them immediacy. Finally, messages need a reader that runs often enough
(the double buffer), whereas an observer cannot miss its event.

## Putting it together: the alarm system

The full `main` wires the pieces together:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:main}}
```

Every tick, in order: `sample_sensors` writes three readings;
`correct_offsets` fixes them in place; `check_thresholds` reads them and
triggers alarm events or removes recovered alarms (applied at the sync point
after it, where the observers run); `report_cleared` reads the messages
written by the hook; `restart_line` restarts the line when the index is empty;
and the slow historian and the stop condition finish the tick. The remaining
systems are in the example file:

```rust
{{#include ../../code/examples/examples/ch07_alarm_system.rs:followup}}
```

Run it:

```sh
cargo run --example ch07_alarm_system
```

```text
[t21] ALARM Warning on welder: 82.0 C
[t21] alarm index: 1 active
[t28] ALARM Critical on welder: 96.0 C
      paging on-call engineer about welder
      alarm propagated to line-1
      line-1 STOPPED by critical alarm on welder
[t39] alarm index: 0 active
[t39] alarm on welder cleared
[t39] line-1 restarted
[t44] ALARM Warning on oven: 205.0 C
[t44] alarm index: 1 active
[t48] alarm index: 0 active
[t48] alarm on oven cleared
historian (reads every 4th tick) saw 90 of 180 readings
```

Reading the output from the top:

- **Tick 21**: the welder's corrected reading (82 degrees) exceeds its warning
  limit. `check_thresholds` triggers `AlarmRaised` with `Warning`. At the sync
  point, the global `audit_log` prints the alarm; the welder's entity observer
  `record_alarm` inserts `ActiveAlarm` and leaves propagation off. When that
  observer's command is applied, `ActiveAlarm` is *added*, and `index_alarm`
  reports one active alarm.
- **Tick 28**: 96 degrees, above the trip limit. This is an escalation, so a
  `Critical` alarm is triggered. The pager's run condition passes, so it
  pages. `record_alarm` now calls `propagate(true)`, the event hops to
  `line-1`, `audit_log` runs again for the second hop (printing "alarm
  propagated"), and the line's own observer stops the line. `ActiveAlarm` is
  re-inserted with the new severity: `Insert`, not `Add`, so the index does
  not change.
- **Tick 39**: the welder has cooled below its warning limit minus the
  hysteresis. `check_thresholds` removes `ActiveAlarm`. Two things react to
  the removal: the `Remove` observer updates the index, and the `on_remove`
  hook writes an `AlarmCleared` message, which `report_cleared` prints in the
  same tick. With the index empty, `restart_line` restarts the line.
- **Ticks 44 to 48**: the oven's short excursion produces a warning. The
  warning does not propagate, so the line keeps running.
- **The last line** shows the double buffer at work: the historian, running
  every fourth tick, saw only the last two ticks' readings each time.

## Common pitfalls

- **Forgetting `add_message`.** A `MessageWriter<M>` for an unregistered
  message type fails parameter validation. Every message type needs
  `app.add_message::<M>()`.
- **Reading messages too rarely.** A reader behind a run condition can lose
  messages silently. Read every frame, or buffer, or use observers.
- **Duplicated work in global observers of propagating events.** They run at
  every hop; compare `event.entity` with `event.original_event_target()`.
- **Assuming an order between observers.** Observers of the same event run in
  an unspecified order. Commands they queue are applied after all of them.
- **Using `Add` where you mean `Insert` (or vice versa).** Re-inserting a
  component fires `Discard` and `Insert`, not `Remove` and `Add`.
- **Expecting lifecycle events for mutations.** Changing a component's value
  through a query fires no lifecycle event; use `Changed<T>`, or make the
  component immutable so that every change is an insertion.
- **Structural changes in hooks.** `DeferredWorld` cannot spawn or insert
  directly; use `world.commands()`.

## Summary

- Messages (`#[derive(Message)]`, `add_message`) are buffered occurrences:
  `MessageWriter` appends, `MessageReader` reads each message once per
  system, `MessageMutator` reads mutably. They live for two buffer swaps, by
  default the frame they were written in and the next one; with `TimePlugin`,
  swaps wait for a fixed-timestep step.
- Events (`#[derive(Event)]`) are pushed to observers when triggered with
  `world.trigger` (immediately) or `commands.trigger` (at the next sync
  point). Observers are systems whose first parameter is `On<E>`, and they are
  entities.
- `EntityEvent`s target an entity and also run the entity observers attached
  with `.observe(...)`. With `#[entity_event(propagate)]`, observers can let
  them travel up `ChildOf` (or another relationship); global observers run at
  every hop, and `original_event_target()` names the first target.
- Observers support run conditions (`.run_if`).
- Lifecycle events `Add`, `Insert`, `Discard`, `Remove` and `Despawn` are
  observed with `On<Add<T>>` (0.20 syntax). `Add`/`Remove` track presence,
  `Insert`/`Discard` track values.
- Component hooks (`#[component(on_add = ...)]`, `fn(DeferredWorld,
  HookContext)`) are a component's fixed constructors and destructors; they
  run before observers on add and after observers on removal.
- Choose messages for bulk, scheduled processing; observers for immediate,
  targeted reactions; hooks for invariants; change detection for mutations.

## Exercises

1. **Without the correction stage.** Remove `correct_offsets` from the chain
   and run the example. Explain the new alarm in terms of the press's sensor
   offset.
   *Hint:* the press reads its true temperature minus an offset of -1.5
   degrees; compare the result with its warning limit.

2. **A plant level.** Spawn a `plant` entity, make `line-1` its child, and
   attach an observer that counts critical alarms reaching the plant. Which
   observer must call `propagate(true)` for the event to get there?
   *Hint:* propagation stops at the line unless the line's observer, or the
   `auto_propagate` attribute, lets it continue.

3. **No lost readings.** Make the historian see all 180 readings while still
   doing its expensive work only every fourth tick.
   *Hint:* add a cheap system that runs every tick, reads the messages and
   appends them to a buffer resource; let the slow system drain the buffer.

4. **Night shift.** Insert a `NightShift` resource from tick 30 on (a delayed
   command from Chapter 5 works well) and make the pager run only during the
   night shift and only for critical alarms.
   *Hint:* combine `resource_exists::<NightShift>` with the existing condition
   using `and_then`.

5. **Hook versus observer.** Move the `AlarmCleared` message from the hook to
   an `On<Remove<ActiveAlarm>>` observer. Then despawn the welder entity at
   tick 35. Does the message still appear? Does the order of the output lines
   change, and why?
   *Hint:* despawning fires `Despawn`, `Discard` and `Remove`; on removal,
   observers run before hooks.
