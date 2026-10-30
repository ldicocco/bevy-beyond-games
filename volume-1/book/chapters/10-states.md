# Chapter 10 · States: Modeling Application Modes

Every non-trivial application has modes. A measuring instrument is idle, calibrating,
acquiring or paused. A digital twin is loading its plant model, running live, or
replaying yesterday's data. An editor is in "select" mode or "connect" mode. Each mode
decides which logic is active, what must be set up when the mode begins and torn down
when it ends, and which transitions are legal.

Without explicit support, modes turn into a resource holding an enum and a scattering of
`if mode == ...` checks in every system, plus "was it already initialized?" flags for
the setup code. Bevy's **states** make modes first-class: a state is an app-wide finite
state machine, with dedicated schedules that run on entering and leaving a state, run
conditions that switch systems on and off cheaply, and components that tie the lifetime
of entities to a state. States can be layered too: a *sub-state* exists only inside
certain parent states, and a *computed state* is derived automatically from others.

**In this chapter you will learn:**

- how to define and register states, and why headless apps need `StatesPlugin`
- how to read the current state and request a transition with `NextState`
  (`set` versus `set_if_different`)
- when transitions are applied, and in which order `OnExit`, `OnTransition` and
  `OnEnter` run
- how to gate systems with `in_state` and `state_changed`
- how `DespawnOnExit` and `DespawnOnEnter` scope entities to a state
- how `SubStates` and `ComputedStates` model nested and derived modes
- how to observe transitions with `StateTransitionEvent`

## Defining and registering a state

A state is a type that implements `States`. You almost always derive it on a fieldless
enum, together with the traits the state machinery needs to clone, compare, hash and
print values (the snippets of this chapter come from
`code/examples/examples/ch10_instrument_modes.rs`):

```rust
/// The main operating mode of the instrument.
#[derive(States, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Instrument {
    #[default]
    Idle,
    Calibrating,
    Acquiring,
    Paused,
    Report,
}

/// Only exists while a measurement run is in progress (acquiring or paused).
/// It can be changed freely while it exists, and keeps its value across a pause.
#[derive(SubStates, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[source(Instrument = Instrument::Acquiring | Instrument::Paused)]
enum AcquisitionMode {
    #[default]
    Survey,
    Fine,
}

/// Derived, never set by hand: the sample door must stay locked.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Busy;

impl ComputedStates for Busy {
    type SourceStates = Instrument;

    // Acquiring -> Paused recomputes `Some(Busy)` again; don't treat that
    // as leaving and re-entering `Busy`.
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(instrument: Instrument) -> Option<Self> {
        match instrument {
            Instrument::Calibrating | Instrument::Acquiring | Instrument::Paused => {
                Some(Busy)
            }
            Instrument::Idle | Instrument::Report => None,
        }
    }
}
```

Leave `AcquisitionMode` and `Busy` aside for a moment; they are the layered states
discussed later. `Instrument` is a plain state: `#[default]` marks the initial value.
Variants may carry data (`Running { speed: u8 }`), but every distinct value is a
distinct state with its own `OnEnter`/`OnExit` schedules, so keep the value space small
and meaningful.

Registering the state with the app creates two resources and wires up the transition
machinery:

- `app.init_state::<Instrument>()` starts in `Instrument::default()` (more precisely,
  it uses `FromWorld`, which falls back to `Default`).
- `app.insert_state(Instrument::Calibrating)` starts in a given value.

Both insert `State<Instrument>` (the current value), `NextState<Instrument>` (a pending
request) and the message type `StateTransitionEvent<Instrument>`, and register the
systems that apply transitions in the **`StateTransition`** schedule. That schedule is
created by **`StatesPlugin`**, which is part of `DefaultPlugins` but *not* of
`MinimalPlugins`. In a headless app, add it yourself:

```rust
App::new().add_plugins((MinimalPlugins, StatesPlugin)).init_state::<Instrument>()
```

Forget it, and `init_state` logs "States were added to the app, but `StatesPlugin` is
not installed" and then panics because the `StateTransition` schedule is missing.

> [!NOTE]
> **Changed in 0.20:** the `States` derive no longer accepts a `#[states(...)]`
> attribute (in 0.19 it was already ignored). State-scoped entities, covered below, are
> always enabled. Code written for older versions may use `StateScoped(...)`,
> `#[states(scoped_entities)]` or `app.enable_state_scoped_entities::<S>()`; today you
> write `DespawnOnExit(...)` and need no opt-in at all.

## Reading and changing the state

The current state is a resource. `Res<State<Instrument>>` dereferences to the enum and
also offers `get()`; it implements `PartialEq<Instrument>`, so `*state == Instrument::Idle`
works. You cannot change `State<S>` directly. Instead you *request* a transition through
`ResMut<NextState<S>>`:

- `next.set(value)` schedules a transition to `value`. If `value` equals the current
  state, it is an **identity transition**: `OnExit` and `OnEnter` of that state run
  again. That is a feature, for example to restart a calibration.
- `next.set_if_different(value)` schedules a transition only if `value` differs from the
  current state at the time the transition is applied. Use it for idempotent requests
  such as "the Pause button was pressed".
- `next.reset()` cancels a pending request.

The `NextState` resource is an enum (`Unchanged`, `Pending(S)`, `PendingIfDifferent(S)`)
holding at most one request. Several systems setting it in the same frame simply
overwrite each other; the last write before the transition wins. From code that only
has `Commands`, `commands.set_state(value)` and `commands.set_state_if_different(value)`
queue the same requests.

> [!NOTE]
> **Changed in 0.20:** `NextState::set_if_neq` is now `set_if_different` (and
> `PendingIfNeq` is `PendingIfDifferent`, `set_state_if_neq` is
> `set_state_if_different`), to avoid confusion with `Mut::set_if_neq` from change
> detection. The 0.20 migration guide mentions deprecated wrappers with the old names,
> but the published `bevy_state` (0.20.0 and 0.20.1) does not contain them: old code
> must be renamed before it compiles.

## When transitions happen

A request does nothing until the `StateTransition` schedule runs. `StatesPlugin` places
it in the main schedule right after `PreUpdate`, before the fixed-timestep loop and
`Update`, and it also runs once at startup, *before* `PreStartup`. Two consequences:

- `OnEnter` of the initial state runs before your `Startup` systems. If the initial
  state's setup needs resources created in `Startup`, create them earlier (in the plugin's
  `build` or with `init_resource`).
- A request made in `Update` during frame *N* is applied at the beginning of frame
  *N+1*, after `PreUpdate`. Systems running later in frame *N* still see the old state.
  If you need a transition applied immediately, an exclusive system can call
  `world.run_schedule(StateTransition)`.

Within `StateTransition`, every registered state type is processed in four phases,
configured as chained system sets (`StateTransitionSystems`):

1. **`DependentTransitions`**: `NextState` values are taken and applied, and sub-states
   and computed states are recomputed from their sources. Each state type changes at
   most once per run.
2. **`ExitSchedules`**: `OnExit(old)` runs, for derived states before their sources
   ("leaf to root").
3. **`TransitionSchedules`**: `OnTransition { exited: old, entered: new }` runs.
4. **`EnterSchedules`**: `OnEnter(new)` runs, for sources before derived states
   ("root to leaf").

`OnEnter`, `OnExit` and `OnTransition` are schedule labels, so you add systems to them
like to any schedule: `app.add_systems(OnEnter(Instrument::Report), write_report)`. They
are run with the world exclusively borrowed by the transition, and commands issued in them
are applied before the next phase. `OnTransition` is handy for behavior that depends on
where you came from, such as "resume" versus "start fresh". If you need the previous
value elsewhere, the `PreviousState<S>` resource holds it after the first transition.

![The instrument's state machine: Busy is computed from the main state, and the AcquisitionMode sub-state exists only while acquiring or paused.](../images/ch10-instrument-states.svg)

## Gating systems with run conditions

The most common use of a state is to switch systems on and off. `bevy_state` provides
three run conditions:

- `in_state(value)`: true while the state exists and equals `value`.
- `state_exists::<S>`: true while `State<S>` exists (relevant for sub-states and computed
  states, which come and go).
- `state_changed::<S>`: true in frames where `State<S>` changed, including when it was
  just inserted.

They combine with the generic combinators from Chapter 6:
`.run_if(in_state(Instrument::Acquiring).and_then(in_state(AcquisitionMode::Fine)))`. A
system whose condition is false costs almost nothing; the executor does not even fetch
its parameters.

> [!NOTE]
> **Changed in 0.20:** the condition combinators `and`, `or`, `nand` and `nor`, deprecated
> in 0.19, are gone. Use the short-circuiting `and_then`, `or_else`, `nand_then`,
> `nor_else`, or the `_eager` variants that always evaluate both sides (`and_eager`,
> `or_eager`, ...). `xor` and `xnor` are unchanged.

## State-scoped entities

Many modes own entities: a calibration needs a reference-standard entity, a live view
needs its visualization, a dialog needs its UI tree. Spawning them in `OnEnter` is easy;
remembering to despawn them on every way out of the mode is where bugs live. Bevy
automates it with marker components:

- `DespawnOnExit(state)`: despawned when the given state is exited.
- `DespawnOnEnter(state)`: despawned when the given state is entered.
- `DespawnWhen::new(|transition| ...)`: despawned when a transition matches a predicate.

The despawn is recursive (it follows `Children`, as you saw in Chapter 8). Sibling
components `DisableOnExit`, `DisableOnEnter`, `EnableOnExit`, `EnableOnEnter` and the
`...When` variants insert or remove the `Disabled` component instead of despawning,
which hides entities from queries while keeping them for later. All of these work for
every kind of state, including sub-states and computed states, and they respect identity
transitions: `set(Calibrating)` while calibrating exits and re-enters, so the
calibration's scoped entities are despawned and can be spawned fresh.

## Sub-states: modes inside modes

The acquisition mode (coarse survey scans or fine, high-resolution scans) only makes
sense while a measurement run is in progress. Modeling it as a separate top-level state
would allow nonsense combinations ("Idle and Fine") and leave a stale value from the
previous run. A **sub-state** exists only while its source state matches a pattern:

```rust
#[derive(SubStates, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[source(Instrument = Instrument::Acquiring | Instrument::Paused)]
enum AcquisitionMode { #[default] Survey, Fine }
```

Register it with `app.add_sub_state::<AcquisitionMode>()`. Its behavior:

- When `Instrument` enters a matching value and the sub-state does not exist yet,
  `State<AcquisitionMode>` is created with the default value (or the pending
  `NextState` value), and its `OnEnter` runs.
- While it exists, it is a normal state: `NextState<AcquisitionMode>` changes it,
  `in_state(AcquisitionMode::Fine)` tests it.
- When the source moves between matching values (`Acquiring` to `Paused`), the sub-state
  keeps its value and no sub-state schedules run.
- When the source leaves the pattern, `State<AcquisitionMode>` is removed and its
  `OnExit` runs. `in_state(AcquisitionMode::Fine)` is then false.

The `#[source(...)]` value is an ordinary Rust pattern, so `|` alternatives work. For
existence rules that a pattern cannot express, or several sources, implement the
`SubStates` trait by hand (its `should_exist` method returns `Option<Self>`), or put a
computed state in between.

## Computed states: derived modes

Some modes are pure functions of others. The instrument's sample door must be locked
whenever the instrument is calibrating, acquiring or paused. You could add
`.run_if(in_state(A).or_else(in_state(B)).or_else(in_state(C)))` everywhere, but it is cleaner to
name the concept. A **computed state** implements `ComputedStates` instead of deriving
`States`; you saw `Busy` at the start of the chapter. The `compute` function receives the
source state (or a tuple of sources, any of them optionally wrapped in `Option` to
observe their absence) and returns `Some(value)` for the state to exist or `None` to
remove it. Register it with `app.add_computed_state::<Busy>()`.

A computed state cannot be set: there is no `NextState<Busy>`. Everything else works:
`OnEnter(Busy)`, `OnExit(Busy)`, `in_state(Busy)`, `DespawnOnExit(Busy)`. Computed states
can be sources for other computed states and sub-states; the `DEPENDENCY_DEPTH`
constant that the traits maintain lets Bevy order them and reject cycles at compile time.

One associated constant deserves attention. `ALLOW_SAME_STATE_TRANSITIONS` defaults to
`true`, which means that whenever a source state goes through a transition (even a no-op
`set_if_different` request) and `compute` returns the *same* value as before, Bevy
treats it as an identity transition and runs `OnExit(Busy)` and `OnEnter(Busy)` again. For the door that would mean unlocking and relocking it on every
`Acquiring` ↔ `Paused` switch. Setting the constant to `false`, as `Busy` does, makes the
computed state change only when its value really changes. The official
`computed_states` example sets it to `false` for every computed state, and you usually
want the same.

### Several sources

Real applications usually have more than one state machine, and they are often
*orthogonal*: the instrument's operating mode is independent of whether the remote
monitoring link is up. Keep them as separate states and derive combined views with a
computed state whose `SourceStates` is a tuple. Wrapping a source in `Option` lets
`compute` run even when that state does not exist (for example a sub-state outside its
region); without the `Option`, the computed state simply does not exist while any
source is missing:

```rust
#[derive(States, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Link { #[default] Offline, Online }

/// Whether a remote client may start a measurement right now.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Remote { Available, Busy }

impl ComputedStates for Remote {
    type SourceStates = (Instrument, Option<Link>);
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute((instrument, link): (Instrument, Option<Link>)) -> Option<Self> {
        match (instrument, link) {
            (_, None | Some(Link::Offline)) => None,
            (Instrument::Idle, Some(Link::Online)) => Some(Remote::Available),
            (_, Some(Link::Online)) => Some(Remote::Busy),
        }
    }
}
```

With `app.init_state::<Link>().add_computed_state::<Remote>()`, the `State<Remote>`
resource exists only while the link is online, and switches between `Available` and
`Busy` as the instrument works. A remote-control plugin can then gate all its systems
with `in_state(Remote::Available)` and never look at the instrument's internal modes.

States with data are another way to express structure (`Running { line: u8 }`), but each
distinct value is its own state: `OnEnter(Running { line: 1 })` does not run for line 2.
When you need "any running line", add a computed state that drops the data, exactly like
the official `computed_states` example does with its `InGame` state.

## Observing transitions

Every applied transition of a state type writes a `StateTransitionEvent<S>` message
with three fields: `exited: Option<S>`, `entered: Option<S>` and
`allow_same_state_transitions`. `None` means the state did not exist before or does not
exist after, which happens for sub-states and computed states, and for the initial
transition at startup. Read it with a normal `MessageReader` (Chapter 7) to log, record
an audit trail, or drive a UI. For quick debugging, the `bevy_dev_tools` crate (enabled
by the `dev` feature in this course) offers `bevy::dev_tools::states::log_transitions::<S>`,
a ready-made system that logs every transition with `info!`.

## Under the hood

States are not a special engine feature. They are built from the pieces you already
know, which is why their behavior is predictable once you see the parts:

- `State<S>` and `NextState<S>` are resources, and `StateTransitionEvent<S>` is a
  message type registered with `add_message`.
- `init_state` adds a handful of systems to the `StateTransition` schedule. In the
  `DependentTransitions` set, a system takes the value out of `NextState<S>` (resetting
  it to `Unchanged`), writes the new value into `State<S>`, remembers the old one in
  `PreviousState<S>`, and writes a `StateTransitionEvent<S>`. For sub-states and computed
  states, the corresponding system instead reads the transition messages of the source
  states and recomputes.
- In each of the three schedule phases, a small pipeline (Chapter 6's system piping)
  reads the last transition message of `S` and passes it to an exclusive system that
  calls `world.try_run_schedule(OnExit(old))`, `OnTransition { .. }` or
  `OnEnter(new)`. Transition schedules are ordinary schedules that only exist if you
  added systems to them.
- `in_state(value)` is a run condition reading `Option<Res<State<S>>>`;
  `state_changed` uses the change detection of that resource (Chapter 5).
- The state-scoped components are handled by systems in the same phases that read the
  transition message and despawn or disable matching entities through commands.

Two subtleties follow directly from this design. First, a transition message is
written even for a `set_if_different` request that turns out to be a no-op; its
`exited` and `entered` are equal and `allow_same_state_transitions` is `false`, and the
schedule-running systems check exactly that flag before running `OnExit`/`OnEnter`. Any
code that reads the messages must apply the same check if it wants to ignore no-ops.
Second, because `State<S>` is only written when the value actually differs, an identity
transition does not trip `state_changed`.

## States, resources or components?

States are the right tool for a small number of global, mutually exclusive modes whose
changes need setup and teardown. They are the wrong tool for several things that look
similar:

- **Per-entity modes.** Whether a machine is running, starved or blocked is a property of
  that machine. Model it as a component (an enum or marker components) and use queries
  with filters; you will have one value per station instead of one per app.
- **Values that change every step.** States change at most once per frame, outside the
  fixed loop. A controller mode that switches inside the simulation at a precise
  simulated time belongs in a resource or component that `FixedUpdate` systems read.
- **Pure configuration.** A setting that never triggers setup or teardown ("units:
  metric or imperial") is just a resource; a run condition such as
  `resource_equals(Units::Metric)` (Chapter 6) gates systems equally well.
- **Independent flags.** Two dimensions that vary independently (connected or not;
  recording or not) are two states, not one state with four variants. Computed states
  can combine them when you need a joint view.

A useful test: if you can draw the mode as a small state diagram with labeled
transitions, and entering or leaving a node has side effects, it is a state.

## Testing state machines

Because transitions happen in a schedule, you can test a state machine by stepping an
app by hand (Chapter 4), without timing or threads getting in the way. Request a
transition, call `app.update()` once, and assert on the resources:

```rust
let mut app = App::new();
app.add_plugins((MinimalPlugins, StatesPlugin))
    .init_state::<Instrument>()
    .init_state::<Link>()
    .add_computed_state::<Remote>();
app.update(); // startup: initial transitions
assert!(app.world().get_resource::<State<Remote>>().is_none()); // link is offline

app.world_mut().resource_mut::<NextState<Link>>().set(Link::Online);
app.update();
assert_eq!(*app.world().resource::<State<Remote>>().get(), Remote::Available);

app.world_mut().resource_mut::<NextState<Instrument>>().set(Instrument::Calibrating);
app.update();
assert_eq!(*app.world().resource::<State<Remote>>().get(), Remote::Busy);
```

Each `update()` runs exactly one `StateTransition`, so the test also documents the
one-frame delay. Chapter 14 builds on this pattern for larger app-level tests.

## Putting it together: instrument modes

The example `code/examples/examples/ch10_instrument_modes.rs` drives a spectrometer
through a complete measurement run. An operator script presses buttons at given frames;
calibration takes three scans and then moves to acquisition by itself; the report state
writes a summary and returns to `Idle`, where the app exits. Each system prints the
frame number and the schedule it runs in, so the output shows exactly when everything
happens.

### The app

```rust
App::new()
    // MinimalPlugins has no StatesPlugin: add it, or init_state panics.
    .add_plugins((MinimalPlugins, StatesPlugin))
    .init_state::<Instrument>()
    .add_sub_state::<AcquisitionMode>()
    .add_computed_state::<Busy>()
    .init_resource::<Calibration>()
    .init_resource::<Measurements>()
    // Transition schedules
    .add_systems(OnEnter(Instrument::Idle), enter_idle)
    .add_systems(OnEnter(Instrument::Calibrating), start_calibration)
    .add_systems(
        OnTransition {
            exited: Instrument::Calibrating,
            entered: Instrument::Acquiring,
        },
        begin_run,
    )
    .add_systems(
        OnTransition {
            exited: Instrument::Paused,
            entered: Instrument::Acquiring,
        },
        resume_run,
    )
    .add_systems(OnEnter(Instrument::Paused), pause_run)
    .add_systems(OnEnter(Instrument::Report), write_report)
    .add_systems(OnEnter(Busy), lock_door)
    .add_systems(OnExit(Busy), unlock_door)
    // Per-frame systems, gated by state
    .add_systems(
        Update,
        (
            operator,
            calibrate.run_if(in_state(Instrument::Calibrating)),
            acquire_survey.run_if(
                in_state(Instrument::Acquiring)
                    .and_then(in_state(AcquisitionMode::Survey)),
            ),
            acquire_fine.run_if(
                in_state(Instrument::Acquiring)
                    .and_then(in_state(AcquisitionMode::Fine)),
            ),
            log_mode_transitions,
            audit_scoped_entities.run_if(state_changed::<Instrument>),
        )
            .chain(),
    )
    .run();
```

Read it from top to bottom as a specification: three state types, setup and teardown in
transition schedules, and per-frame work gated by `in_state`. The `Update` systems are
chained only to make the printed output deterministic.

### The operator

```rust
/// What the operator does, and at which frame.
#[derive(Clone, Copy, Debug)]
enum Action {
    Start,
    Recalibrate,
    FineMode,
    Pause,
    PauseAgain,
    Resume,
    Stop,
}

const SCRIPT: &[(u32, Action)] = &[
    (1, Action::Start),
    (3, Action::Recalibrate),
    (9, Action::FineMode),
    (11, Action::Pause),
    (13, Action::PauseAgain),
    (15, Action::Resume),
    (18, Action::Stop),
];

fn operator(
    frame: Res<FrameCount>,
    mut instrument: ResMut<NextState<Instrument>>,
    mut mode: ResMut<NextState<AcquisitionMode>>,
) {
    for &(_, action) in SCRIPT.iter().filter(|(at, _)| *at == frame.0) {
        log(&frame, "Update", format!("operator: {action:?}"));
        match action {
            Action::Start => instrument.set(Instrument::Calibrating),
            // `set` to the current state is an identity transition:
            // OnExit and OnEnter run again, restarting the calibration.
            Action::Recalibrate => instrument.set(Instrument::Calibrating),
            Action::FineMode => mode.set(AcquisitionMode::Fine),
            Action::Pause => instrument.set(Instrument::Paused),
            // Pressing Pause twice must not run the Paused schedules twice.
            Action::PauseAgain => instrument.set_if_different(Instrument::Paused),
            Action::Resume => instrument.set(Instrument::Acquiring),
            Action::Stop => instrument.set(Instrument::Report),
        }
    }
}
```

The operator only *requests* transitions. Note the two special cases: `Recalibrate`
uses `set` with the state the instrument is already in, which deliberately restarts
calibration, and `PauseAgain` uses `set_if_different`, which ignores the second press.

### Calibration and the run lifecycle

```rust
fn start_calibration(
    frame: Res<FrameCount>,
    mut calibration: ResMut<Calibration>,
    mut commands: Commands,
) {
    calibration.scans_left = 3;
    // Despawned automatically when we leave Calibrating, however we leave it.
    commands.spawn((ReferenceStandard, DespawnOnExit(Instrument::Calibrating)));
    log(
        &frame,
        "OnEnter(Calibrating)",
        "reference standard inserted",
    );
}

fn calibrate(
    frame: Res<FrameCount>,
    mut calibration: ResMut<Calibration>,
    mut next: ResMut<NextState<Instrument>>,
) {
    calibration.scans_left -= 1;
    let message = format!("calibrating, scans left: {}", calibration.scans_left);
    log(&frame, "Update", message);
    if calibration.scans_left == 0 {
        next.set(Instrument::Acquiring);
    }
}
```

`start_calibration` runs in `OnEnter(Calibrating)`: it resets the scan counter and
spawns a `ReferenceStandard` entity scoped to the state. `calibrate` runs every frame
while calibrating and requests `Acquiring` when done. The instrument then distinguishes
a fresh start from a resume with two `OnTransition` schedules:

```rust
fn begin_run(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    data.survey.clear();
    data.fine.clear();
    log(
        &frame,
        "OnTransition(Cal.->Acq.)",
        "new run, buffers cleared",
    );
}

fn resume_run(frame: Res<FrameCount>) {
    log(&frame, "OnTransition(Paused->Acq.)", "resumed, data kept");
}

fn pause_run(frame: Res<FrameCount>) {
    log(&frame, "OnEnter(Paused)", "acquisition halted");
}
```

### Acquisition and the door

```rust
/// A deterministic stand-in for the detector signal.
fn absorbance(frame: u32, i: u32) -> f64 {
    1.0 + 0.05 * ((frame * 4 + i) as f64 * 0.7).sin()
}

fn acquire_survey(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    data.survey.push(absorbance(frame.0, 0)); // one coarse spectrum per scan
}

fn acquire_fine(frame: Res<FrameCount>, mut data: ResMut<Measurements>) {
    for i in 0..4 {
        data.fine.push(absorbance(frame.0, i)); // four fine spectra per scan
    }
}
```

The two acquisition systems contain no mode checks at all; the run conditions in the
app decide which one runs. The door interlock belongs to the computed state:

```rust
fn lock_door(frame: Res<FrameCount>, mut commands: Commands) {
    // DespawnOnExit also works with computed states.
    commands.spawn((DoorInterlock, DespawnOnExit(Busy)));
    log(&frame, "OnEnter(Busy)", "sample door locked");
}

fn unlock_door(frame: Res<FrameCount>) {
    log(&frame, "OnExit(Busy)", "sample door unlocked");
}
```

### Report and exit

```rust
fn write_report(
    frame: Res<FrameCount>,
    mut data: ResMut<Measurements>,
    mut next: ResMut<NextState<Instrument>>,
) {
    let all: Vec<f64> = data.survey.iter().chain(&data.fine).copied().collect();
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    log(
        &frame,
        "OnEnter(Report)",
        format!(
            "{} spectra ({} survey, {} fine), mean {mean:.4}",
            all.len(),
            data.survey.len(),
            data.fine.len()
        ),
    );
    data.runs_completed += 1;
    next.set(Instrument::Idle);
}

fn enter_idle(
    frame: Res<FrameCount>,
    data: Res<Measurements>,
    mut exit: MessageWriter<AppExit>,
) {
    log(&frame, "OnEnter(Idle)", "ready");
    if data.runs_completed > 0 {
        exit.write(AppExit::Success);
    }
}
```

### Watching it happen

Two systems that watch the state machine complete the example. One reads the
transition messages of the sub-state, the other runs only in frames where the main
state changed and counts the scoped entities:

```rust
/// Sub-states appear and disappear: the transition message shows `None`.
fn log_mode_transitions(
    frame: Res<FrameCount>,
    mut transitions: MessageReader<StateTransitionEvent<AcquisitionMode>>,
) {
    for t in transitions.read() {
        // At startup, a message records that the sub-state does not exist yet.
        if t.exited.is_none() && t.entered.is_none() {
            continue;
        }
        // Messages are also written when the value did not change.
        let note = if t.exited == t.entered {
            " (unchanged)"
        } else {
            ""
        };
        let message =
            format!("AcquisitionMode {:?} -> {:?}{note}", t.exited, t.entered);
        log(&frame, "Update", message);
    }
}

/// Runs only in frames where `State<Instrument>` changed.
fn audit_scoped_entities(
    frame: Res<FrameCount>,
    state: Res<State<Instrument>>,
    references: Query<(), With<ReferenceStandard>>,
    interlocks: Query<(), With<DoorInterlock>>,
) {
    let message = format!(
        "now {:?}: {} reference standard, {} interlock",
        state.get(),
        references.iter().count(),
        interlocks.iter().count()
    );
    log(&frame, "Update", message);
}
```

Here is the complete output:

```text
[ 0] OnEnter(Idle)              ready
[ 0] Update                     now Idle: 0 reference standard, 0 interlock
[ 1] Update                     operator: Start
[ 2] OnEnter(Calibrating)       reference standard inserted
[ 2] OnEnter(Busy)              sample door locked
[ 2] Update                     calibrating, scans left: 2
[ 2] Update                     now Calibrating: 1 reference standard, 1 interlock
[ 3] Update                     operator: Recalibrate
[ 3] Update                     calibrating, scans left: 1
[ 4] OnEnter(Calibrating)       reference standard inserted
[ 4] Update                     calibrating, scans left: 2
[ 5] Update                     calibrating, scans left: 1
[ 6] Update                     calibrating, scans left: 0
[ 7] OnTransition(Cal.->Acq.)   new run, buffers cleared
[ 7] Update                     AcquisitionMode None -> Some(Survey)
[ 7] Update                     now Acquiring: 0 reference standard, 1 interlock
[ 9] Update                     operator: FineMode
[10] Update                     AcquisitionMode Some(Survey) -> Some(Fine)
[11] Update                     operator: Pause
[12] OnEnter(Paused)            acquisition halted
[12] Update                     AcquisitionMode Some(Fine) -> Some(Fine) (unchanged)
[12] Update                     now Paused: 0 reference standard, 1 interlock
[13] Update                     operator: PauseAgain
[14] Update                     AcquisitionMode Some(Fine) -> Some(Fine) (unchanged)
[15] Update                     operator: Resume
[16] OnTransition(Paused->Acq.) resumed, data kept
[16] Update                     AcquisitionMode Some(Fine) -> Some(Fine) (unchanged)
[16] Update                     now Acquiring: 0 reference standard, 1 interlock
[18] Update                     operator: Stop
[19] OnExit(Busy)               sample door unlocked
[19] OnEnter(Report)            23 spectra (3 survey, 20 fine), mean 1.0045
[19] Update                     AcquisitionMode Some(Fine) -> None
[19] Update                     now Report: 0 reference standard, 0 interlock
[20] OnEnter(Idle)              ready
[20] Update                     now Idle: 0 reference standard, 0 interlock
```

Follow the frame numbers, because they show the scheduling rules at work:

- **Frame 0.** `OnEnter(Idle)` runs before any frame logic, during the startup run of
  `StateTransition`. `state_changed` is true because the state was just inserted.
- **The one-frame delay.** The operator presses Start in frame 1, but the instrument
  enters `Calibrating` in frame 2. The request sat in `NextState` until the next
  `StateTransition` run. The same pattern repeats for every operator action and for
  `calibrate`, which requests `Acquiring` in frame 6 and gets it in frame 7.
- **Phases and their order.** In frame 2, `OnEnter(Calibrating)` runs before
  `OnEnter(Busy)`: the computed state is entered after its source. In frame 19, the
  exit phase comes first: `OnExit(Busy)` runs before `OnEnter(Report)`. (Had the example
  a system in `OnExit(Instrument::Acquiring)`, it would run after `OnExit(Busy)`, since
  exits go from leaf to root.)
- **An identity transition.** `Recalibrate` in frame 3 is `set(Calibrating)` while
  calibrating. In frame 4, `OnEnter(Calibrating)` runs again (the old reference standard
  was despawned by `DespawnOnExit` and a new one inserted) and the scan counter restarts
  at three. `audit_scoped_entities` does not print in frame 4: the value of
  `State<Instrument>` did not change, so `state_changed` is false. `Busy` is not
  re-entered either.
- **The sub-state appears and disappears.** In frame 7, `AcquisitionMode` comes into
  existence with its default `Survey`; in frame 10 the operator's request changes it to
  `Fine`; in frame 19, leaving the `Acquiring | Paused` region removes it (`-> None`).
- **Pause keeps the mode.** From frame 12 to 16 the instrument goes to `Paused` and back.
  The sub-state keeps its value `Fine`, and the `OnTransition` schedules distinguish the
  resume in frame 16 from the fresh start in frame 7. The `(unchanged)` messages in
  frames 12, 14 and 16 show the "under the hood" behavior: whenever the source state's
  transition systems run, the sub-state is re-evaluated and a message is written, even
  if its value stays the same.
- **`set_if_different` is a no-op.** The second Pause in frame 13 produces no schedule
  runs in frame 14, only the `(unchanged)` message.
- **Scoped entities.** The audit lines show one reference standard only while
  calibrating, and one door interlock exactly while `Busy`, without a single explicit
  despawn in the code.
- **Gated work.** The report counts 3 survey spectra (frames 7 to 9) and 20 fine spectra
  (frames 10 and 11, then 16 to 18, four per scan): nothing was acquired while paused,
  although no acquisition system checks for it.

Finally, the report requests `Idle`, the instrument enters it in frame 20, and
`enter_idle` writes `AppExit` because a run has been completed.

## Common pitfalls

- **No `StatesPlugin` in a headless app.** `MinimalPlugins` does not include it;
  `init_state` panics without it.
- **Expecting the state to change immediately.** `NextState` is applied in the next
  `StateTransition` run, normally at the start of the next frame. Systems later in the
  same frame see the old state.
- **Accidental identity transitions.** `set` to the current state runs `OnExit` and
  `OnEnter` again. Use `set_if_different` for idempotent requests.
- **Computed states re-entering.** With the default `ALLOW_SAME_STATE_TRANSITIONS =
  true`, a computed state re-runs its `OnExit`/`OnEnter` whenever a source changes, even
  if the computed value stays the same.
- **Transitions inside the fixed loop.** States change at most once per frame, outside
  `FixedMain`. If several fixed steps run in a frame, they all see the same state, and a
  request from the first step is applied only after the last. Model fast, per-step modes
  of a simulation as components or resources, and use states for application modes.
- **Using states for per-entity modes.** A state is global. If each of 50 stations has
  its own mode (running, blocked, starved), that is a component on each station, not a
  state.

## Summary

- A state is an app-wide finite state machine: derive `States`, register it with
  `init_state` or `insert_state`, and add `StatesPlugin` when not using `DefaultPlugins`.
- Read the current value with `Res<State<S>>`; request changes with
  `ResMut<NextState<S>>` (`set`, `set_if_different`, renamed from `set_if_neq` in 0.20).
- Transitions are applied in the `StateTransition` schedule, after `PreUpdate` each
  frame and once before `PreStartup`, in the order exit (leaf to root), transition,
  enter (root to leaf).
- `OnEnter`, `OnExit` and `OnTransition` hold setup and teardown; `in_state`,
  `state_exists` and `state_changed` gate per-frame systems.
- `DespawnOnExit`/`DespawnOnEnter` (and the `Disable`/`Enable` variants) scope entities
  to states.
- `SubStates` exist only while their source matches; `ComputedStates` are derived and
  read-only. Set `ALLOW_SAME_STATE_TRANSITIONS = false` on computed states unless you
  want identity transitions.
- `StateTransitionEvent<S>` messages record every transition, with `None` for states
  that appear or disappear.

## Exercises

1. **Abort.** Add an `Abort` action that the operator can trigger during calibration or
   acquisition, returning straight to `Idle` without a report. Which scoped entities are
   cleaned up, and which messages appear? *Hint:* check what `OnExit(Busy)` and the
   sub-state transition log print.
2. **Re-entering `Busy`.** Set `ALLOW_SAME_STATE_TRANSITIONS` to `true` on `Busy` and
   run the example. Explain each new line. *Hint:* compare frames 12 and 16.
3. **Immediate transitions.** Make the calibration finish in the same frame as its last
   scan by running the `StateTransition` schedule from an exclusive system ordered after
   `calibrate`. What are the risks? *Hint:* `world.run_schedule(StateTransition)`.
4. **A computed status for a dashboard.** Add a computed state `Status { Ready,
   Working, Attention }` derived from `Instrument` and use `state_changed::<Status>` to
   print a status line only when it changes. *Hint:* map `Paused` to `Attention`.
5. **Audit trail.** Record every `StateTransitionEvent<Instrument>` with its frame
   number into a resource and print the trail as a table at the end. *Hint:* use
   `MessageReader` in `Update` and print from `OnEnter(Instrument::Idle)` when exiting.
