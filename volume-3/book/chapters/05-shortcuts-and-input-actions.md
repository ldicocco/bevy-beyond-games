# Chapter 5 · Shortcuts and Input Actions

Every tool in Volume 1 read its keys directly, and Volume 2's twin still does. The CSV
viewer of Volume 1, Chapter 26 checks `ButtonInput<KeyCode>` for G, C and V; the twin's
dashboard pauses when `KeyCode::Space` is pressed. That is the right amount of machinery
for an example, and it fails in predictable ways as a tool grows. The viewer copies on C
and cannot tell C from Ctrl+C, so a second command on Ctrl+C would run both. A Space
typed into a search field pauses the line, unless every such system remembers to ask
egui first. A user who wants another key for stepping the simulation has to ask for a
new build. And nothing in the program can answer the simplest question an operator
asks: which key does what?

*Input actions* separate what the user wants from how they ask for it. An action is a
named intent: pause, step, acknowledge the alarm, frame the selection, save. Bindings
connect keys and chords to actions, and they are data, so they can be changed, saved,
displayed in a menu and checked for conflicts. Systems read the action and never see the
key. Bevy 0.20 has no action mapping of its own, so this is a gap the ecosystem fills,
with two crates that model it differently. `leafwing-input-manager` keeps the state of
every action in a component that your systems poll, much like `ButtonInput`.
`bevy_enhanced_input` describes contexts, actions and bindings as entities, and reports
what happens to observers, much like the entity events of Volume 1, Chapter 7.

This chapter builds one set of operator shortcuts for Chapter 2's workbench and runs it
through both crates, so that the comparison rests on the same keys pressed in the same
order. The trial settles which crate the rest of this volume and the twin use, and it
finds three things that neither crate does for you.

**In this chapter you will learn:**

- how keys, actions and commands relate, and why a command should not care who asked
- how `leafwing-input-manager` and `bevy_enhanced_input` model actions, and how each
  fits a Bevy application
- how to keep a tool's shortcuts as data that both crates, the menus and the settings
  file share
- how contexts make one key mean different things in the 3D view, a table, a text field
  and a dialog, and why Ctrl+S must reach Save before S reaches anything else
- why both crates fire on key *states*, and how a released chord can trigger the wrong
  command
- how to let users rebind shortcuts, check conflicts, show the bindings in menus and keep
  them in the settings
- how to test input without a keyboard

## Keys, actions and commands

There are three layers between a finger and a change in the model. A physical input (the
Space key, a chord such as Ctrl+S) is what the hardware reports. An action (pause) is
what the user means. A command (stop the clock) is the code that does it. Volume 1's
twin already got the last layer right: its dashboard buttons wrote the run state, never
the widgets, so the dashboard stayed correct "whoever changes the model" (Volume 1,
Chapter 27). Volume 2, Chapter 1 moved that state onto the line entity as `RunState`,
which the pause button, the Space key and remote clients all write.

The chapter's crate is `code/crates/ch05-input-actions/`. It builds on Chapter 2's
crate: the cell, its views and the dock come from there, and this crate adds a command
layer in front of them. The commands of the cell tool are an enum that says what the
user wants and nothing about keys:

```rust
/// Everything the cell tool can do on request. The variants say what the
/// user wants, not which key they pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum CellCommand {
    TogglePause,
    /// One sample period of device time, also while paused.
    Step,
    Faster,
    Slower,
    /// Acknowledges the oldest alarm nobody has acknowledged yet.
    Acknowledge,
    FrameSelection,
    TopView,
    SideView,
    ResetView,
    SelectNext,
    SelectPrevious,
    /// Copies the station table as tab-separated text.
    CopyRows,
    SaveAlarms,
    SaveAlarmsAs,
    OpenRecording,
    ShowShortcuts,
    Quit,
    /// Dialogs: confirm or cancel what the dialog asks.
    Confirm,
    Cancel,
}
```

A front end asks for a command with a message, and says who it is:

```rust
/// Who asked. The command does not depend on it; the log shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Shortcut(Chord),
    Menu,
    Script,
}

/// A request to run a command, from any front end.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandRequest {
    pub command: CellCommand,
    pub via: Via,
}
```

`Via` is information for the log and the tests, not for the command: pausing works the
same whether a key, the Run menu or a script asked. Ordinary systems in `Update` carry
the requests out. The run control is data in a resource, as `RunState` is in the twin:

```rust
/// Whether the cell runs, and how fast. Commands change this; one system
/// mirrors it into Bevy's virtual clock, which drives `FixedUpdate`. In the
/// twin, the same data is `RunState` on the line entity (Volume 2, Chapter 1).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct RunControl {
    pub paused: bool,
    /// An index into `SPEEDS`.
    pub speed: usize,
}

pub const SPEEDS: [f32; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

impl Default for RunControl {
    fn default() -> Self {
        Self {
            paused: false,
            speed: 2,
        }
    }
}

impl RunControl {
    pub fn factor(&self) -> f32 {
        SPEEDS[self.speed]
    }
}
```

```rust
/// Carries out the commands that change how the cell runs.
fn run_commands(
    mut requests: MessageReader<CommandRequest>,
    mut run: ResMut<RunControl>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::TogglePause => run.paused = !run.paused,
            CellCommand::Step => {
                // Bevy runs `FixedUpdate` until the accumulated time is
                // spent, also while the virtual clock is paused: one sample
                // period of device time, in 64 fixed steps.
                fixed.accumulate_overstep(Duration::from_secs_f64(SAMPLE_S));
            }
            CellCommand::Faster => run.speed = (run.speed + 1).min(SPEEDS.len() - 1),
            CellCommand::Slower => run.speed = run.speed.saturating_sub(1),
            _ => {}
        }
    }
}
```

Stepping uses a detail of Bevy's fixed timestep (Volume 1, Chapter 9). Each frame, Bevy
adds the virtual clock's delta to `Time<Fixed>`'s accumulated time and runs
`FixedUpdate` until that time is spent. A paused virtual clock adds nothing, but time
added by hand with `accumulate_overstep` is still spent: one second of device time, the
cell's sample period, in 64 fixed steps, while everything else stays paused. A second
system mirrors the run control into the virtual clock:

```rust
/// The run control as data, the clock as its mirror: written only when it
/// differs, so that `Time<Virtual>` does not look changed in every frame.
fn apply_run_control(run: Res<RunControl>, mut time: ResMut<Time<Virtual>>) {
    if !run.is_changed() {
        return;
    }
    if run.paused != time.is_paused() {
        if run.paused {
            time.pause();
        } else {
            time.unpause();
        }
    }
    if time.relative_speed() != run.factor() {
        time.set_relative_speed(run.factor());
    }
}
```

With the commands in place, the input crates have a small job: turn keys into
`CommandRequest`s. Each gets an adapter of 130 to 150 lines in front of the same command
layer, which is what makes a fair trial possible.

![The three layers. An input crate and its adapter turn keys into command requests, using the shortcuts as data and the keyboard focus; menus, scripts and tests send the same requests; the command systems change the model.](../images/ch05-layers.svg)

## What a tool needs from input mapping

A game binds a dozen actions to a gamepad. An engineering tool has a few dozen commands,
most on the keyboard, and needs more from its mapping:

- **Chords** with modifiers, Ctrl+S and Ctrl+Shift+S, with Cmd instead of Ctrl on macOS,
  and without the plain S firing too.
- **Contexts.** The same key means different things in the 3D view, the station table
  and a dialog. A text field takes every key, but Ctrl+S should still save.
- **Focus.** egui knows when a text field has the keyboard (`EguiWantsInput`, Volume 1,
  Chapter 23); the dock knows which tab the user last clicked.
- **Holds and repeats.** Step once on a press, and again and again while the key is
  held.
- **Rebinding**, with conflicts checked, and the user's choices kept in the settings.
- **Display.** Menus show each command's current shortcut, in the user's platform
  conventions.
- **Tests** that press keys without a keyboard.

The two crates differ most in contexts, chords across contexts, and repeats. The rest is
the application's job whichever crate it uses.

## leafwing-input-manager

`leafwing-input-manager` is the older of the two: its README lists a release for every
Bevy version since 0.9, and 0.22.0 followed Bevy 0.20 by a week. Its model is
`ButtonInput` one level up. The actions are the variants of an enum:

```rust
/// leafwing-input-manager: the actions are the variants of an enum.
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
enum OperatorAction {
    Pause,
}
```

`Actionlike` asks for little more than what a map key needs (`Eq`, `Hash`, `Clone`) plus
`Reflect`. A plugin per action type registers the systems that update the state:

```rust
app.add_plugins(InputManagerPlugin::<OperatorAction>::default())
    .add_systems(Startup, spawn_leafwing)
    .add_systems(Update, poll_leafwing);
```

The bindings and the state are two components. An `InputMap<A>` maps actions to inputs,
many to many; `ActionState<A>` is a required component of the map, so spawning the map is
enough. A system asks the state, exactly as it would ask `ButtonInput<KeyCode>`:

```rust
/// The bindings are a component; `ActionState` is added with it.
fn spawn_leafwing(mut commands: Commands) {
    commands.spawn(InputMap::new([(OperatorAction::Pause, KeyCode::Space)]));
}

/// A system asks the state, as it would ask `ButtonInput<KeyCode>`.
fn poll_leafwing(
    actions: Single<&ActionState<OperatorAction>>,
    mut report: ResMut<Report>,
) {
    if actions.just_pressed(&OperatorAction::Pause) {
        report.leafwing.push("just_pressed");
    } else if actions.pressed(&OperatorAction::Pause) {
        report.leafwing.push("pressed");
    }
    if actions.just_released(&OperatorAction::Pause) {
        report.leafwing.push("just_released");
    }
}
```

The plugin updates every `ActionState` in `PreUpdate`, after Bevy's input systems, and
once more before the fixed-step loop, so that `FixedUpdate` systems see each press once.
Chords are `ButtonlikeChord`s of keys and `ModifierKey`s, such as
`ButtonlikeChord::modified(ModifierKey::Control, KeyCode::KeyS)`. When two actions of
one map are pressed and one's inputs are a strict subset of the other's (S and Ctrl+S),
the `ClashStrategy` resource decides; the default, `PrioritizeLongest`, releases S. An
`ActionState` can be disabled as a whole or per action, and it serializes, which is what
leafwing's `ActionDiff` uses to send input over a network. How long an action has been
held is behind the crate's `timing` feature.

## bevy_enhanced_input

`bevy_enhanced_input` is modeled on Unreal Engine's Enhanced Input and built on Bevy's
entities, relationships and observers. A context is an ordinary component; each action is
a type of its own, with the type of its value:

```rust
/// bevy_enhanced_input: a context is an ordinary component...
#[derive(Component, Default, Clone)]
struct Operator;

/// ...and each action is a type of its own, with the type of its value.
#[derive(InputAction)]
#[action_output(bool)]
struct Pause;
```

```rust
app.add_plugins(EnhancedInputPlugin)
    .add_input_context::<Operator>()
    .add_systems(Startup, spawn_enhanced)
    .add_observer(on_start)
    .add_observer(on_fire)
    .add_observer(on_complete);
```

`add_input_context` registers the component as a context and makes `ContextPriority` and
`ContextActivity` required components of it. The bindings are entities: the context
entity has action entities, related to it with `ActionOf<C>`, and each action entity has
binding entities, related to it with `BindingOf` (Volume 1, Chapter 8). BSN (Volume 1,
Chapter 15) writes the three levels as one tree:

```rust
/// The context entity, its action and the action's binding: three entities
/// linked by relationships, written in BSN.
fn spawn_enhanced(mut commands: Commands) {
    commands.spawn_scene(bsn! {
        Operator
        Actions<Operator> [
            Action::<Pause>::new()
            Bindings [
                Binding(KeyCode::Space)
            ]
        ]
    });
}

/// Observers run when the action changes state, targeted at the context.
fn on_start(_start: On<Start<Pause>>, mut report: ResMut<Report>) {
    report.enhanced.push("Start");
}
```

The crate evaluates every active context in `PreUpdate`, highest priority first, and each
action from its bindings: read the input, apply the *modifiers* (dead zones, scaling,
negation), then the *conditions*. Without conditions an action behaves as `Down`: fired
while its input is held. Other conditions include `Press` (once per press), `Hold`,
`Tap`, `Pulse` (repeat while held), `Chord` (fire only while other actions fire) and
`BlockBy`. The result is a `TriggerState` (`None`, `Ongoing`, `Fired`) per action, and
each change triggers an event at the context entity: `Start` when the action starts,
`Fire` while it fires, `Complete` when it ends after firing, and `Cancel` and `Ongoing`
for conditions that take time.

> [!NOTE]
> `bevy_enhanced_input` changes faster than most crates: from 0.23 in February 2026 to
> 0.27 in October. Its `actions!` and `bindings!` macros have been deprecated since 0.26
> in favor of BSN, and what it called `ActionState` is now `TriggerState`. The old name
> is still exported as a deprecated alias, which matters when both crates are used in
> one module: both preludes export an `ActionState`, the compiler calls the name
> ambiguous, and `use leafwing_input_manager::prelude::{ActionState, *}` settles it.

The program `ch05_first_actions` has one Pause action in each crate and feeds both the
same simulated key presses:

```sh
cargo run -p ch05-input-actions --example ch05_first_actions
```

```text
frame 1: Space pressed
  leafwing-input-manager: just_pressed
  bevy_enhanced_input:    Start, Fire
frame 2: Space held
  leafwing-input-manager: pressed
  bevy_enhanced_input:    Fire
frame 3: Space released
  leafwing-input-manager: just_released
  bevy_enhanced_input:    Complete
frame 4: nothing
  leafwing-input-manager: -
  bevy_enhanced_input:    -
```

The same information arrives in two shapes: a state you ask for, and events you are
told about. The key presses are `KeyboardInput` messages, which is what the window
backend sends:

```rust
/// What the window backend sends when a key goes down or up. Bevy's
/// `InputPlugin` turns these messages into `ButtonInput<KeyCode>` in
/// `PreUpdate`, which both input crates read.
fn send_key(world: &mut World, key_code: KeyCode, state: ButtonState) {
    world.write_message(KeyboardInput {
        key_code,
        logical_key: Key::Space,
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}
```

## Shortcuts as data

Both crates can hold a tool's bindings, but neither is a good place to *own* them. In
`bevy_enhanced_input` they are entities with an immutable `Binding` component; in
`leafwing-input-manager` an `InputMap` of boxed trait objects, serialized through a
registry of input types of its own (the `serde_typetag` attribute). Menus, the
rebinding dialog and the settings file need the bindings too, and the trial needs one
set of bindings for both crates. So the crate keeps them as plain data in
`src/shortcuts.rs`, and builds each crate's representation from it.

A shortcut belongs to a context:

```rust
/// Where a shortcut applies. Several contexts are active at once; which
/// ones depends on who has the keyboard (`focus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect)]
pub enum Context {
    /// A modal dialog: while one is open, no other context is active.
    Dialog,
    /// Chords and function keys, which never type text: active even while
    /// a text field has the keyboard.
    Workbench,
    /// The 3D view, while its tab has the focus.
    Scene,
    /// The station table, while its tab has the focus.
    Table,
    /// Single keys that run the cell: off while a text field has the
    /// keyboard.
    Operator,
}
```

Two rules come with the contexts. The priority orders them, and the overlap says which
can be active together:

```rust
/// The order in which contexts see a key, highest first. Chords come
/// before single keys, so that Ctrl+S reaches Save before S reaches
/// anything else.
pub fn priority(self) -> usize {
    match self {
        Context::Dialog => 4,
        Context::Workbench => 3,
        Context::Scene | Context::Table => 2,
        Context::Operator => 1,
    }
}

/// Whether the two can be active at the same time, so that one chord
/// in both would be a conflict. A modal dialog excludes everything
/// else, and only one tab has the focus.
pub fn overlaps(self, other: Context) -> bool {
    use Context::*;
    match (self, other) {
        (Dialog, Dialog) => true,
        (Dialog, _) | (_, Dialog) => false,
        (Scene, Table) | (Table, Scene) => false,
        _ => true,
    }
}
```

The Workbench context holds only chords and function keys, which never type text; it
stays active while the user types into a field, so that Ctrl+S still saves. The Operator
context holds the single keys that run the cell, and goes quiet while the user types.
The Scene and Table contexts follow the focused tab. Why chords come first is the
subject of the trial below.

A chord is a key and the modifiers held with it:

```rust
/// The modifier keys of a chord. `primary` is Cmd on macOS and Ctrl
/// elsewhere, so that one settings file works on every platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A key with the modifiers that must be held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: KeyCode,
    pub mods: Mods,
}
```

The *primary* modifier is what a Mac calls Cmd and other systems Ctrl. A binding stored
as "Primary+S" means the platform's own save shortcut everywhere, and the same settings
file works on both. Chords are stored as text, which a user can read and edit:

```rust
/// The settings file stores chords as text, such as `Primary+Shift+KeyS`:
/// readable, and the same on every platform.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (held, name) in [
            (self.mods.primary, "Primary"),
            (self.mods.shift, "Shift"),
            (self.mods.alt, "Alt"),
        ] {
            if held {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{:?}", self.key)
    }
}

impl std::str::FromStr for Chord {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut mods = Mods::default();
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        for part in parts {
            match part {
                "Primary" => mods.primary = true,
                "Shift" => mods.shift = true,
                "Alt" => mods.alt = true,
                other => return Err(format!("unknown modifier {other:?} in {text:?}")),
            }
        }
        // `KeyCode` deserializes from the name of its variant, so serde
        // knows every key name and this code needs no table of its own.
        let key = KeyCode::deserialize(key.into_deserializer())
            .map_err(|e: ValueError| format!("{text:?}: {e}"))?;
        if is_modifier(key) {
            return Err(format!("{text:?}: a modifier cannot be the key of a chord"));
        }
        Ok(Chord { key, mods })
    }
}
```

Parsing needs no table of key names. With Bevy's `serialize` feature, `KeyCode` derives
serde's `Deserialize`, and a unit variant deserializes from its name, so
`KeyCode::deserialize("KeyS".into_deserializer())` is `KeyCode::KeyS`, and a typo is a
serde error that names it.

Each shortcut of the tool is an entry in a table, with an id for the settings file, a
name for the menus, its command, its context and its default chords:

```rust
/// One shortcut of the tool, with its default chords.
pub struct ShortcutSpec {
    /// The name in the settings file.
    pub id: &'static str,
    pub name: &'static str,
    pub command: CellCommand,
    pub context: Context,
    /// Runs again and again while the chord is held.
    pub repeats: bool,
    pub defaults: &'static [Chord],
}
```

```rust
/// Every shortcut of the tool. The order is the order of the shortcuts
/// window; a context's shortcuts stay together.
pub const SHORTCUTS: &[ShortcutSpec] = &[
    spec(
        "save-alarms",
        "Save alarms",
        C::SaveAlarms,
        Workbench,
        &[Chord::primary(K::KeyS)],
    ),
    spec(
        "save-alarms-as",
        "Save alarms as...",
        C::SaveAlarmsAs,
        Workbench,
        &[Chord::primary(K::KeyS).shift()],
    ),
```

A shortcut that repeats while held sets one more field:

```rust
ShortcutSpec {
    repeats: true,
    ..spec("step", "Step", C::Step, Operator, &[Chord::key(K::Period)])
},
```

The table has twenty-one entries. A command can appear more than once: Select next is
the Right arrow in the scene and the Down arrow in the table. The chords in use live in a
resource, one list per entry, with the conflict check that the rebinding dialog needs:

```rust
/// The chords in use, one list per entry of `SHORTCUTS`: the defaults, with
/// the user's changes applied. Both input crates build their bindings from
/// this resource, and rebuild them when it changes.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Shortcuts(Vec<Vec<Chord>>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(SHORTCUTS.iter().map(|s| s.defaults.to_vec()).collect())
    }
}

impl Shortcuts {
    /// Every shortcut with its chords.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (usize, &'static ShortcutSpec, &[Chord])> {
        SHORTCUTS
            .iter()
            .zip(&self.0)
            .enumerate()
            .map(|(i, (spec, chords))| (i, spec, chords.as_slice()))
    }

    pub fn chords(&self, index: usize) -> &[Chord] {
        &self.0[index]
    }

    pub fn set(&mut self, index: usize, chords: Vec<Chord>) {
        self.0[index] = chords;
    }

    /// The shortcut that already uses `chord` where `context` would also be
    /// active, other than the shortcut at `except`.
    pub fn conflict(
        &self,
        chord: Chord,
        context: Context,
        except: usize,
    ) -> Option<usize> {
        self.iter()
            .find(|(i, spec, chords)| {
                *i != except
                    && spec.context.overlaps(context)
                    && chords.contains(&chord)
            })
            .map(|(i, ..)| i)
    }
```

A chord conflicts only with shortcuts whose context can be active at the same time. S is
Side view in the scene and could be Next row in the table, since only one tab has the
focus; it cannot also be Step, because the Operator context is active together with the
scene. Ctrl+S and S are different chords, and the contexts' priority keeps them apart.

## The shortcuts in bevy_enhanced_input

The adapter in `src/enhanced.rs` builds one context entity per `Context`. The tool's
shortcuts are data, loaded at start and changed by the user, so the adapter does not give
each one a Rust type, as `ch05_first_actions` did with `Pause`. It uses one action type
for all of them, and puts the shortcut's index on the action entity:

```rust
/// The input context: one entity for each `Context`, with that context as
/// data. Its `ContextPriority` and `ContextActivity` are per entity.
#[derive(Component)]
pub struct KeyContext(pub Context);

/// The tool's shortcuts are data, so they share one action type...
#[derive(InputAction)]
#[action_output(bool)]
pub struct Shortcut;

/// ...and each action entity knows which entry of `SHORTCUTS` it is.
#[derive(Component)]
pub struct ShortcutIndex(pub usize);
```

`KeyContext` carries its `Context` as data, so the five context entities share one
component type; `ContextPriority<KeyContext>` and `ContextActivity<KeyContext>` are per
entity, which is what contexts need. A tool with a fixed set of actions, known at compile
time, would give each its type and gain typed queries such as
`Single<&Action<Pause>>`; a command palette or a rebinding table is easier with the
command as data.

The plugin orders its systems against the crate's:

```rust
pub struct EnhancedShortcutsPlugin;

impl Plugin for EnhancedShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EnhancedInputPlugin)
            .add_input_context::<KeyContext>()
            .add_systems(
                PreUpdate,
                (rebuild_contexts, follow_focus)
                    .chain()
                    .after(FocusSystems)
                    .before(EnhancedInputSystems::Prepare),
            )
            .add_observer(on_start)
            .add_observer(on_fire);
    }
}
```

`FocusSystems` decides who has the keyboard (the section on contexts below), and the
adapter applies that to the contexts before the crate reads any input. Without the
ordering, both would run in `PreUpdate` after Bevy's input systems in an unspecified
order, and a context could react to a key in the frame it should have been switched off.

The contexts, actions and bindings are built from `Shortcuts`, at start and after every
change:

```rust
/// Builds the contexts, actions and bindings from `Shortcuts`, at start and
/// whenever the user changes a shortcut. Despawning a context despawns its
/// actions and their bindings, which are linked to it by relationships.
fn rebuild_contexts(
    mut commands: Commands,
    shortcuts: Res<Shortcuts>,
    contexts: Query<Entity, With<KeyContext>>,
) {
    if !shortcuts.is_changed() {
        return;
    }
    for entity in &contexts {
        commands.entity(entity).despawn();
    }
    for context in Context::ALL {
        let parent = commands
            .spawn((
                KeyContext(context),
                ContextPriority::<KeyContext>::new(context.priority()),
            ))
            .id();
        for (index, spec, chords) in shortcuts.iter() {
            if spec.context != context {
                continue;
            }
            let mut action = commands.spawn((
                ActionOf::<KeyContext>::new(parent),
                Action::<Shortcut>::new(),
                ShortcutIndex(index),
                ActionSettings {
                    // Ctrl+S takes the S away from contexts evaluated later.
                    consume_input: true,
                    // A key held when the binding appears does not count
                    // until it is released.
                    require_reset: true,
                    ..default()
                },
            ));
            if spec.repeats {
                // Once on the press, after 0.4 s ten times a second. Pulse
                // counts real time, so it keeps going while the cell is
                // paused.
                action.insert(Pulse::new(0.1).with_initial_delay(0.4));
            }
            let action = action.id();
            for chord in chords {
                commands.spawn((BindingOf(action), binding(*chord)));
            }
        }
    }
}
```

```rust
/// A chord as a binding: the key, and the modifiers that must be held.
fn binding(chord: Chord) -> Binding {
    let mut mod_keys = ModKeys::empty();
    if chord.mods.primary {
        mod_keys |= if cfg!(target_os = "macos") {
            ModKeys::SUPER
        } else {
            ModKeys::CONTROL
        };
    }
    if chord.mods.shift {
        mod_keys |= ModKeys::SHIFT;
    }
    if chord.mods.alt {
        mod_keys |= ModKeys::ALT;
    }
    Binding::Keyboard {
        key: chord.key,
        mod_keys,
    }
}
```

Two `ActionSettings` matter. `consume_input`, off by default, makes an action that fires
take its inputs away from every action evaluated after it, in any context: Save, on
Ctrl+S, takes the S away from Side view. `require_reset` makes a binding that appears
while its key is held wait until the key is released. The adapter replaces all bindings
after a rebinding, so this keeps a freshly bound key from firing at once. Step gets a
`Pulse`: fired on the press, after 0.4 s, and every 0.1 s after that. A `Pulse` measures
real time by default, which matters here: Step is used while the cell is paused, and a
pulse in virtual time would never come.

![Where the bindings live. bevy_enhanced_input: a context entity, its action entities and their binding entities, linked by relationships, with conditions such as Pulse as components. leafwing-input-manager: an InputMap and an ActionState on one entity.](../images/ch05-entities.svg)

Switching a context off is a component insert:

```rust
/// Switches each context on or off with the keyboard focus. An inactive
/// context's actions read nothing and end their current state.
fn follow_focus(
    mut commands: Commands,
    focus: Res<KeyFocus>,
    contexts: Query<(Entity, &KeyContext, &ContextActivity<KeyContext>)>,
) {
    for (entity, context, activity) in &contexts {
        let active = focus.is_active(context.0);
        if **activity != active {
            commands
                .entity(entity)
                .insert(ContextActivity::<KeyContext>::new(active));
        }
    }
}
```

The actions of an inactive context read nothing, end their current state, and, with
`require_reset`, leave their held keys to nobody until released. Two observers turn
actions into requests:

```rust
/// A shortcut runs its command once, when its action starts...
fn on_start(
    start: On<Start<Shortcut>>,
    actions: Query<&ShortcutIndex>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    require_press: Res<RequireKeyPress>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if let Ok(index) = actions.get(start.action)
        && !SHORTCUTS[index.0].repeats
        && let Some(request) = shortcuts.request(index.0, &keys, require_press.0)
    {
        requests.write(request);
    }
}

/// ...or, if it repeats, every time its `Pulse` fires.
fn on_fire(
    fire: On<Fire<Shortcut>>,
    actions: Query<&ShortcutIndex>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if let Ok(index) = actions.get(fire.action)
        && SHORTCUTS[index.0].repeats
        && let Some(request) = shortcuts.request(index.0, &keys, false)
    {
        requests.write(request);
    }
}
```

Shortcuts that do not repeat react to `Start`, once per press. They keep the default
`Down` condition rather than `Press`, and that is not a detail. An action consumes its
inputs only while its state is not `None`; with `Press` the state returns to `None` on
the second frame of the press, the S is free again, and a held Ctrl+S runs Save and then
Side view. A probe written for this chapter showed exactly that. With `Down`, Save
stays `Fired` as long as the chord is held, and keeps the S. `shortcuts.request`, which
both adapters call, comes up in the trial.

## The shortcuts in leafwing-input-manager

The adapter in `src/leafwing.rs` has the same structure. Its action is also the shortcut:

```rust
/// The action is the shortcut: an index into `SHORTCUTS`, which names the
/// command. `Actionlike` makes it a button.
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
pub struct ShortcutAction(pub usize);
```

```rust
#[derive(Default)]
pub struct LeafwingShortcutsPlugin {
    pub maps: Maps,
}

impl Plugin for LeafwingShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputManagerPlugin::<ShortcutAction>::default())
            .insert_resource(self.maps)
            .add_systems(
                PreUpdate,
                (
                    (rebuild_maps, follow_focus)
                        .chain()
                        .after(FocusSystems)
                        .before(InputManagerSystem::Update),
                    send_requests.after(InputManagerSystem::ManualControl),
                ),
            );
    }
}
```

Requests are sent after `InputManagerSystem::ManualControl`, the set in which code that
presses actions by hand runs, so tests can press actions there. The maps are built from
`Shortcuts`, either one map per context, like the enhanced adapter's context entities, or
one map for all; the trial compares both:

```rust
/// The input maps, built from `Shortcuts` at start and after every change.
fn rebuild_maps(
    mut commands: Commands,
    shortcuts: Res<Shortcuts>,
    maps: Res<Maps>,
    existing: Query<Entity, With<KeyMap>>,
) {
    if !shortcuts.is_changed() {
        return;
    }
    for entity in &existing {
        commands.entity(entity).despawn();
    }
    let groups: Vec<Option<Context>> = match *maps {
        Maps::One => vec![None],
        Maps::PerContext => Context::ALL.into_iter().map(Some).collect(),
    };
    for group in groups {
        let mut map = InputMap::<ShortcutAction>::default();
        for (index, spec, chords) in shortcuts.iter() {
            if group.is_none_or(|context| context == spec.context) {
                for chord in chords {
                    insert_chord(&mut map, ShortcutAction(index), *chord);
                }
            }
        }
        commands.spawn((KeyMap(group), map));
    }
}
```

```rust
/// A plain key goes in as a `KeyCode`, a chord as a `ButtonlikeChord`. A
/// chord of a single key would never clash with a longer one: leafwing
/// compares only chords with more than one part.
fn insert_chord(
    map: &mut InputMap<ShortcutAction>,
    action: ShortcutAction,
    chord: Chord,
) {
    let mut modifiers = Vec::new();
    if chord.mods.primary {
        modifiers.push(if cfg!(target_os = "macos") {
            ModifierKey::Super
        } else {
            ModifierKey::Control
        });
    }
    if chord.mods.shift {
        modifiers.push(ModifierKey::Shift);
    }
    if chord.mods.alt {
        modifiers.push(ModifierKey::Alt);
    }
    if modifiers.is_empty() {
        map.insert(action, chord.key);
    } else {
        map.insert(action, ButtonlikeChord::new(modifiers).with(chord.key));
    }
}
```

The comment in `insert_chord` records a trap. A `ButtonlikeChord` of a single key looks
like the natural uniform representation, but leafwing compares only chords with more
than one part when it looks for clashes, so with plain keys stored as one-key chords,
Ctrl+S also presses S. Plain keys go in as `KeyCode`s.

Contexts become disabled actions:

```rust
/// The shortcuts of inactive contexts are disabled: leafwing still follows
/// their keys, but reports them as released.
fn follow_focus(
    focus: Res<KeyFocus>,
    mut maps: Query<&mut ActionState<ShortcutAction>, With<KeyMap>>,
) {
    for mut state in &mut maps {
        for action in state.keys() {
            let active = focus.is_active(SHORTCUTS[action.0].context);
            if state.action_disabled(&action) == active {
                if active {
                    state.enable_action(&action);
                } else {
                    state.disable_action(&action);
                }
            }
        }
    }
}
```

And a system polls the states. leafwing has no repeat condition; it reports how long an
action has been held, and the repeat is the adapter's:

```rust
/// Repeating shortcuts fire on the press, after `DELAY` and then every
/// `INTERVAL`, like `Pulse` in bevy_enhanced_input. leafwing reports how
/// long an action has been held; the repeat is ours to write.
const DELAY: Duration = Duration::from_millis(400);
const INTERVAL: Duration = Duration::from_millis(100);

fn send_requests(
    maps: Query<&ActionState<ShortcutAction>, With<KeyMap>>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    require_press: Res<RequireKeyPress>,
    mut fired: Local<HashMap<usize, u32>>,
    mut requests: MessageWriter<CommandRequest>,
) {
    for state in &maps {
        for action in state.get_pressed() {
            let index = action.0;
            if !SHORTCUTS[index].repeats {
                if state.just_pressed(&action)
                    && let Some(request) =
                        shortcuts.request(index, &keys, require_press.0)
                {
                    requests.write(request);
                }
                continue;
            }
            // How many times the shortcut should have fired by now.
            let held = state.current_duration(&action);
            let due = 1 + held.checked_sub(DELAY).map_or(0, |after| {
                1 + (after.as_millis() / INTERVAL.as_millis()) as u32
            });
            let count = fired.entry(index).or_default();
            while *count < due {
                *count += 1;
                if let Some(request) = shortcuts.request(index, &keys, false) {
                    requests.write(request);
                }
            }
        }
    }
    // A released shortcut starts counting again at its next press.
    fired.retain(|index, _| maps.iter().any(|s| s.pressed(&ShortcutAction(*index))));
}
```

Counting how many repeats are due, rather than firing when a timer runs out, gives the
same count whatever the frame rate. leafwing measures durations in real time, so this
repeat also keeps going while the cell is paused.

## The trial

The trial in `src/trial.rs` runs scripted key presses through headless apps, one fresh
app per script and adapter. Time advances by exactly 1/60 s per update, so every run is
the same (Volume 1, Chapter 14's tests of a whole plugin in an `App`):

```rust
/// A headless app with the cell, the shortcuts and one input crate. Time
/// advances by exactly 1/60 s per update, so every run is the same.
pub fn trial_app(input: InputCrate, require_press: bool) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .add_plugins((CellPlugin, ShortcutCorePlugin))
        .insert_resource(RequireKeyPress(require_press));
    match input {
        InputCrate::Enhanced => app.add_plugins(EnhancedShortcutsPlugin),
        InputCrate::LeafwingPerContext => app.add_plugins(LeafwingShortcutsPlugin {
            maps: Maps::PerContext,
        }),
        InputCrate::Leafwing => {
            app.add_plugins(LeafwingShortcutsPlugin { maps: Maps::One })
        }
    };
    app.finish();
    app.cleanup();
    app.update();
    app
}
```

A script is a list of steps: keys going down and up, frames, a change of focus, a
rebinding:

```rust
/// One step of a scenario.
#[derive(Clone, Debug)]
pub enum Step {
    Press(KeyCode),
    Release(KeyCode),
    /// Runs this many frames.
    Frames(u32),
    Focus(KeyFocus),
    /// Replaces the chords of a shortcut, as the rebinding dialog does.
    Rebind(&'static str, Vec<Chord>),
}

pub struct Scenario {
    pub name: &'static str,
    pub steps: Vec<Step>,
}
```

Most scripts are short, such as a chord held for four frames with the scene focused. One
releases the chord in the order people often do, the modifier first:

```rust
Scenario {
    name: "Primary+S, Primary up first",
    steps: vec![
        focus(View::Scene),
        Step::Press(PRIMARY),
        Step::Frames(1),
        Step::Press(KeyCode::KeyS),
        Step::Frames(3),
        Step::Release(PRIMARY),
        Step::Frames(3),
        Step::Release(KeyCode::KeyS),
        Step::Frames(2),
    ],
},
```

`run` plays a script and returns the commands that ran, from the command log:

```rust
/// Runs a scenario in a fresh app and returns the commands it ran, in order.
pub fn run(
    input: InputCrate,
    scenario: &Scenario,
    require_press: bool,
) -> Vec<CellCommand> {
    let mut app = trial_app(input, require_press);
    for step in &scenario.steps {
        match step {
            Step::Press(key) => send_key(app.world_mut(), *key, ButtonState::Pressed),
            Step::Release(key) => {
                send_key(app.world_mut(), *key, ButtonState::Released)
            }
            Step::Frames(n) => {
                for _ in 0..*n {
                    app.update();
                }
            }
            Step::Focus(focus) => *app.world_mut().resource_mut::<KeyFocus>() = *focus,
            Step::Rebind(id, chords) => {
                let index = SHORTCUTS.iter().position(|s| s.id == *id).unwrap();
                let mut shortcuts = app.world_mut().resource_mut::<Shortcuts>();
                shortcuts.set(index, chords.clone());
            }
        }
    }
    let log = app.world().resource::<CommandLog>();
    log.0.iter().map(|(_, request)| request.command).collect()
}
```

The program `ch05_shortcut_trial` prints the results for three adapters, the enhanced
one and leafwing's with five maps and with one:

```sh
cargo run -p ch05-input-actions --example ch05_shortcut_trial
```

```text
keys                         enhanced_input   leafwing, 5 maps   leafwing, 1 map
Space                        Pause            Pause              Pause
Space, typing in a field     -                -                  -
Primary+S, typing in a field Save             Save               Save
Primary+S, scene             Save             Save, Side view    Save
Primary+Shift+S, scene       Save as          Save as, Side view Save as
Primary+S, Primary up first  Save             Save, Side view    Save
Primary+C, table             Copy             Copy               Copy
Primary+C, scene             -                -                  -
Period held for 1 s          Step x8          Step x8            Step x8
Space, Enter, dialog open    Confirm          Confirm            Confirm
Pause rebound to held P      Pause            Pause              Pause

without RequireKeyPress:
Primary+S, Primary up first  Save, Side view  Save, Side view    Save, Side view
Pause rebound to held P      Pause            Pause x2           Pause x2
```

Focus works in all three. A Space typed into a field reaches no command, Ctrl+S still
saves while typing, Ctrl+C copies in the table and does nothing in the scene, and with a
dialog open, Space does nothing and Enter confirms. Holding the step key for a second
steps eight times in each, `Pulse` and the hand-written repeat alike.

### Chords across contexts

The fourth and fifth rows are the crates' real difference. With bevy_enhanced_input, the
Workbench context is evaluated before the Scene context, Save fires on Ctrl+S and
consumes Ctrl and S, and Side view finds its S taken. Consumption works across contexts
because the contexts are evaluated in one pass, by priority. Within a context, the crate
evaluates actions with more modifiers first, so Save as, on Ctrl+Shift+S, consumes its
keys before Save on Ctrl+S is looked at.

leafwing resolves clashes within one `InputMap`. With a map per context, Save and Side
view are in different maps and both fire. With one map for all contexts, the clash is
resolved, `PrioritizeLongest` keeps Save, and the column is right. One map is how
leafwing is meant to be used here, and the price is small: contexts become disabled
actions instead of entities. It is still a design you have to know to choose, and the
five-map version is the one that mirrors how contexts are usually drawn.

![Ctrl+S with the scene focused. bevy_enhanced_input evaluates the active contexts by priority. The dialog context is off; Workbench's Save fires and consumes Ctrl and S, so the Scene context's Side view reads nothing; the table is off because the scene has the focus; the Operator context sees none of its keys.](../images/ch05-contexts.svg)

### Key states, not key presses

The last two rows show something neither crate does. Released modifier first, Ctrl+S
runs Save and then Side view in every column. The reason is that both crates read the
*state* of the keys, `ButtonInput<KeyCode>`, once per frame: in the frames after Ctrl
comes up, S is still held, alone, and an action bound to S is entitled to start. Text
editors and file managers react to the key *press* instead: no key went down when Ctrl
came up, so nothing happens. People release chords in any order, often the modifier
a few milliseconds first, so a tool that reads states changes the view after some saves
and not after others.

The fix is one rule in the shared request function: a shortcut that does not repeat runs
only in the frame its key went down.

```rust
/// The request the shortcut at `index` makes now that its action
/// started, or `None`.
///
/// Both input crates read the *state* of keys. Release Ctrl+S in the
/// wrong order and an S is left that is held but was never pressed on
/// its own, and Side view starts. With `require_press`, a shortcut runs
/// only in the frame its key went down, as a key press would in any
/// other program. An action that started with no chord held was mocked:
/// a test or a script asked.
pub fn request(
    &self,
    index: usize,
    keys: &ButtonInput<KeyCode>,
    require_press: bool,
) -> Option<CommandRequest> {
    let held = self.0[index].iter().copied().find(|c| c.is_held(keys));
    let via = match held {
        Some(chord) if require_press && !keys.just_pressed(chord.key) => {
            return None;
        }
        Some(chord) => Via::Shortcut(chord),
        None => Via::Script,
    };
    Some(CommandRequest {
        command: SHORTCUTS[index].command,
        via,
    })
}
```

`ButtonInput::just_pressed` is true in exactly the frame of the press. The same rule
covers the last row, where leafwing ran Pause twice: when the adapter rebuilds its map
after a rebinding, the new map finds P held and reports it as just pressed, while
bevy_enhanced_input's `require_reset` waits for the release. The rule is a resource,
`RequireKeyPress`, so that the trial can show the crates without it.

### The verdict

The trial chose **bevy_enhanced_input** for this volume's tools and for the twin
(Chapter 16):

- **Contexts are its model.** Priority, activity and input consumption work across
  contexts in one pass, which is exactly what a workbench of tabs, fields and dialogs
  needs. With leafwing, the same behavior needs one input map for everything.
- **Conditions.** `Pulse` repeats, `Hold` and `Tap` distinguish long from short presses,
  `require_reset` handles rebinding; in leafwing, each is code of your own.
- **It is Bevy-shaped.** Actions are entities, events are observers, contexts can follow
  states (`ActiveInStates`), and mocking is a component on the action
  (`ActionMock`).

leafwing-input-manager remains the better fit for a tool with one context and a fixed
set of actions, where polling one component is simpler than three levels of entities,
and for sending input over a network, where its serializable `ActionState` and
`ActionDiff` are ready. Both released for Bevy 0.20 within a week and followed 0.18 and
0.19 within weeks, and both adapters came to about the same size: 133 and 147 lines of
code, 15 of the latter for the trial's two layouts of maps. The cost of the choice is
`bevy_enhanced_input`'s pace: an API that changes faster means more renaming at each
release, as the note above shows.

## Contexts in a workbench

Which contexts are active depends on who has the keyboard. `KeyFocus` collects it, and
decides:

```rust
/// Who has the keyboard, decided once per frame before any action is read.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyFocus {
    /// The workbench tab the user last clicked into.
    pub tab: Option<View>,
    /// egui wants the keyboard: a widget has its keyboard focus (a text field,
    /// or a button reached with Tab), or a menu is open.
    pub typing: bool,
    /// A modal dialog is open.
    pub modal: bool,
}

impl KeyFocus {
    pub fn is_active(&self, context: Context) -> bool {
        if self.modal {
            return context == Context::Dialog;
        }
        match context {
            Context::Dialog => false,
            Context::Workbench => true,
            Context::Operator => !self.typing,
            Context::Scene => !self.typing && self.tab == Some(View::Scene),
            Context::Table => !self.typing && self.tab == Some(View::Stations),
        }
    }
}
```

Three sources write it. egui says whether it wants the keyboard:

```rust
/// egui decided in the last frame's pass whether it wants the keyboard;
/// bevy_egui stores the answer in `EguiWantsInput` at the end of the frame,
/// so it is ready before this frame's input is read.
pub fn follow_egui(wants: Res<EguiWantsInput>, mut focus: ResMut<KeyFocus>) {
    let typing = wants.wants_any_keyboard_input();
    if focus.typing != typing {
        focus.typing = typing;
    }
}
```

`wants_any_keyboard_input` is true while any widget has egui's keyboard focus, or a
popup, such as an open menu, is shown. The focused widget is usually a text field the
user clicked into, but a button reached with Tab counts too: it turns the Operator,
Scene and Table contexts off until Escape or a click elsewhere takes the focus away. The
timing works out: bevy_egui stores the answer after the egui pass, at the end of the
frame, and the next frame reads it in `PreUpdate` before any action is evaluated, so the
first key typed after clicking into a field is already quiet. Chapter 2 found that
`EguiWantsInput` does not count a docked view as egui for the *pointer*; for the
keyboard there is no such problem, because egui reports a focused widget wherever it is.

The dock knows which tab the user last clicked: `egui_dock` moves its focus to a tab when
the user clicks its title or anywhere in its body. The workbench system reads it after
drawing:

```rust
fn workbench(
    mut contexts: EguiContexts,
    mut dock: ResMut<Dock>,
    mut data: ViewData,
    mut tool: ToolData,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if let Some(text) = tool.clipboard.0.take() {
        ctx.copy_text(text);
    }
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("menu").show(&mut root, |ui| menu_bar(ui, &mut tool));
    egui::Panel::bottom("status").show(&mut root, |ui| status_bar(ui, &data, &tool));
    let style = Style::from_egui(root.style());
    DockArea::new(&mut dock.0).style(style).show_inside(
        &mut root,
        &mut ToolViews {
            data: &mut data,
            tool: &mut tool,
        },
    );
    shortcuts_window(&ctx, &mut tool);

    // The tab the user last clicked into decides the tab's context, and a
    // capture that the window just started is modal from the next frame on.
    let tab = dock.0.find_active_focused().map(|(_, view)| *view);
    let modal = tool.rebind.capture.is_some();
    if tool.focus.tab != tab || tool.focus.modal != modal {
        tool.focus.tab = tab;
        tool.focus.modal = modal;
    }
    Ok(())
}
```

The third source, the modal flag, comes from the rebinding dialog in the next section.
Because the input crates read only `KeyFocus`, the trial sets it by hand and needs no
egui at all. In the window, the status bar shows the result:

![Typing into the alarm filter. The field has egui's keyboard focus, the status bar reports only the Workbench context active, and the cell keeps running: the V and T went into the field instead of the view, and the Space did not pause.](../images/screens/ch05_operator_keys_typing.png)

> [!WARNING]
> bevy_egui can also clear Bevy's keyboard input while egui wants it, with
> `EguiGlobalSettings::enable_absorb_bevy_input_system`. That is all or nothing: Ctrl+S
> would no longer save while the user types, and an open menu would silence every key.
> The absorbing system also runs in `PreUpdate` after Bevy's input systems, unordered
> with the input crates, so a crate may read the keys before or after they are cleared.
> Deciding contexts from the focus, as here, keeps the rules in one place.

egui handles some keys itself. Tab moves its keyboard focus between widgets, and a
widget with the focus takes Space and Enter as a click. In egui 0.36 a mouse click gives
the keyboard focus only to widgets that ask for it, such as text fields, so a Space
after clicking a menu entry or a button does not click it again.

## Rebinding and showing shortcuts

The shortcuts window (F1, or Help > Keyboard shortcuts) lists every shortcut with its
chords and a Change... button. Its state is a resource:

```rust
/// The shortcuts window, and the shortcut being changed in it.
#[derive(Resource, Default)]
pub struct Rebind {
    pub open: bool,
    pub capture: Option<Capture>,
}

/// Waiting for the next chord for `SHORTCUTS[index]`; `conflict` holds the
/// chord and the shortcut that already uses it, until the user decides.
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    pub index: usize,
    pub conflict: Option<(Chord, usize)>,
}
```

While a shortcut is being changed, the next key that goes down is its new chord. That is
a key *press*, so it comes from `KeyboardInput` messages, with the modifiers from
`ButtonInput`:

```rust
/// While capturing, the next key that goes down, with the modifiers held,
/// is the new chord. Modifiers alone are not a chord, and Enter and Esc
/// stay with the dialog.
fn capture_chord(
    mut rebind: ResMut<Rebind>,
    mut reader: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    let Some(capture) = rebind.capture else {
        reader.clear();
        return;
    };
    if capture.conflict.is_some() {
        return;
    }
    for event in reader.read() {
        let key = event.key_code;
        if event.state != ButtonState::Pressed
            || event.repeat
            || is_modifier(key)
            || matches!(key, KeyCode::Enter | KeyCode::Escape)
        {
            continue;
        }
        let chord = Chord {
            key,
            mods: Mods::held(&keys),
        };
        let context = SHORTCUTS[capture.index].context;
        match shortcuts.conflict(chord, context, capture.index) {
            None => {
                shortcuts.set(capture.index, vec![chord]);
                rebind.capture = None;
            }
            Some(other) => {
                rebind.capture = Some(Capture {
                    conflict: Some((chord, other)),
                    ..capture
                });
            }
        }
        return;
    }
}
```

A chord no other active shortcut uses is taken at once. A conflict asks the user, and the
answers are commands of the Dialog context, Enter and Esc, or the dialog's buttons:

```rust
/// Confirm takes the chord from the other shortcut; Cancel keeps both.
fn rebind_commands(
    mut requests: MessageReader<CommandRequest>,
    mut rebind: ResMut<Rebind>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::ShowShortcuts => rebind.open = true,
            CellCommand::Confirm => {
                if let Some(Capture {
                    index,
                    conflict: Some((chord, other)),
                }) = rebind.capture
                {
                    let mut kept = shortcuts.chords(other).to_vec();
                    kept.retain(|c| *c != chord);
                    shortcuts.set(other, kept);
                    shortcuts.set(index, vec![chord]);
                    rebind.capture = None;
                }
            }
            CellCommand::Cancel => rebind.capture = None,
            _ => {}
        }
    }
}

/// Capturing is modal: only the dialog's context has the keyboard.
fn follow_capture(rebind: Res<Rebind>, mut focus: ResMut<KeyFocus>) {
    let modal = rebind.capture.is_some();
    if focus.modal != modal {
        focus.modal = modal;
    }
}
```

Capturing is modal: while it waits, only the Dialog context is active, so the key the
user presses for the new chord runs nothing else. Changing `Shortcuts` makes both
adapters rebuild their bindings in the next frame.

### Keeping the changes

The settings file keeps what the user changed, not every shortcut. A shortcut the file
does not name keeps its defaults, so a later version can change a default the user never
touched:

```rust
/// Applies the user's changes. A shortcut the file does not name keeps
/// its defaults, so a new version can change the defaults the user never
/// touched. Unknown names and broken chords are skipped and reported.
pub fn with_changes(changes: &ShortcutSettings) -> (Self, Vec<String>) {
    let mut shortcuts = Self::default();
    let mut problems = Vec::new();
    for (id, texts) in &changes.changed {
        let Some(index) = SHORTCUTS.iter().position(|s| s.id == id) else {
            problems.push(format!("unknown shortcut {id:?}"));
            continue;
        };
        let mut chords = Vec::new();
        for text in texts {
            match text.parse::<Chord>() {
                Ok(chord) => chords.push(chord),
                Err(e) => problems.push(e),
            }
        }
        shortcuts.set(index, chords);
    }
    (shortcuts, problems)
}

/// The shortcuts that differ from their defaults, for the settings file.
pub fn changes(&self) -> ShortcutSettings {
    let changed = self
        .iter()
        .filter(|(_, spec, chords)| *chords != spec.defaults)
        .map(|(_, spec, chords)| {
            (
                spec.id.to_owned(),
                chords.iter().map(ToString::to_string).collect(),
            )
        })
        .collect();
    ShortcutSettings { changed }
}
```

The changes are a settings group of `bevy_settings` (Volume 1, Chapter 26), loaded at
start and saved half a second after a change:

```rust
/// The user's changes to the default shortcuts, saved by `bevy_settings`
/// (Volume 1, Chapter 26) in `settings.toml`:
///
/// ```toml
/// [shortcuts.changed]
/// step = ["KeyN"]
/// ```
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug, Default)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "shortcuts")]
pub struct ShortcutSettings {
    pub changed: BTreeMap<String, Vec<String>>,
}
```

```rust
/// The user's changes, from the settings loaded at start.
fn load_shortcuts(
    settings: Option<Res<ShortcutSettings>>,
    mut shortcuts: ResMut<Shortcuts>,
) {
    let Some(settings) = settings else {
        return;
    };
    let (loaded, problems) = Shortcuts::with_changes(&settings);
    for problem in problems {
        warn!("settings: {problem}");
    }
    if *shortcuts != loaded {
        *shortcuts = loaded;
    }
}

/// Writes the changes when the shortcuts change, half a second later.
fn save_shortcuts(
    shortcuts: Res<Shortcuts>,
    settings: Option<ResMut<ShortcutSettings>>,
    mut commands: Commands,
) {
    let Some(mut settings) = settings else {
        return;
    };
    if shortcuts.is_changed() {
        let changes = shortcuts.changes();
        if *settings != changes {
            *settings = changes;
            commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
        }
    }
}
```

After Step was moved to N, a check written for this chapter found this
`settings.toml`, and a second app started from it had N for Step:

```toml
[shortcuts.changed]
step = ["KeyN"]
```

### Showing the shortcuts

Menus show each command's shortcut as it is now, so a rebinding shows up in them at
once:

```rust
/// A menu entry that sends a command and shows the command's shortcut, as
/// it is now: rebinding a key changes the menus too.
fn item(ui: &mut egui::Ui, tool: &mut ToolData, text: &str, command: CellCommand) {
    let mut button = egui::Button::new(text);
    if let Some(label) = tool.shortcuts.label(command, &tool.labels) {
        button = button.shortcut_text(label);
    }
    if ui.add(button).clicked() {
        tool.requests.write(CommandRequest {
            command,
            via: Via::Menu,
        });
    }
}
```

The label says Cmd on macOS and Ctrl elsewhere. The key's name is harder than it looks.
A `KeyCode` names a position on the keyboard, not what is printed on it: `KeyZ` is Z on
a US keyboard and Y on a German one, and `BracketRight`, the Faster key, is + on a
German keyboard. Bevy 0.20 cannot ask the keyboard layout what a key prints. It reports
it only when the key is pressed, as the `logical_key` of a `KeyboardInput` message, so
the crate learns the labels as the user types:

```rust
/// What the user's keyboard prints on each key, learned from key presses.
///
/// A `KeyCode` names a position: `KeyCode::KeyZ` is the key that says Z on
/// a US keyboard and Y on a German one. Bevy 0.20 cannot ask the keyboard
/// layout what a key prints; it reports the character only when the key is
/// pressed, as the `logical_key` of a `KeyboardInput` message.
#[derive(Resource, Default)]
pub struct KeyLabels(HashMap<KeyCode, String>);

impl KeyLabels {
    pub fn learn(&mut self, key: KeyCode, label: &str) {
        self.0.insert(key, label.to_uppercase());
    }
}

/// Learns the printed character of every key pressed without modifiers.
pub fn learn_key_labels(
    mut reader: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut labels: ResMut<KeyLabels>,
) {
    let plain = Mods::held(&keys) == Mods::default();
    for event in reader.read() {
        if let (true, Key::Character(text)) = (plain, &event.logical_key)
            && labels.0.get(&event.key_code).map(String::as_str) != Some(text)
        {
            labels.learn(event.key_code, text);
        }
    }
}
```

Until a key has been pressed, its label is the US one. The screenshot below shows the
window during a capture.

![The shortcuts window while Step is being changed: the user pressed S, which is Side view in the Scene context, active together with Step's Operator context. The dialog asks whether to move it; until it is answered, only the Dialog context has the keyboard, as the status bar shows. The log lists every command with the key that ran it.](../images/screens/ch05_operator_keys.png)

## Testing input

The trial is one of three levels of input tests. It sends real key presses as
`KeyboardInput` messages through Bevy's `InputPlugin`, so it covers the bindings, the
contexts and the adapter, and it needs nothing but a headless app. Its results are also
tests, in `tests/trial.rs`:

```rust
#[test]
fn primary_s_saves_without_side_view() {
    for input in BOTH {
        assert_eq!(result(input, "Primary+S, scene", true), [C::SaveAlarms]);
        assert_eq!(
            result(input, "Primary+Shift+S, scene", true),
            [C::SaveAlarmsAs]
        );
        assert_eq!(
            result(input, "Primary+S, Primary up first", true),
            [C::SaveAlarms]
        );
    }
    // leafwing resolves clashes within one input map only.
    assert_eq!(
        result(InputCrate::LeafwingPerContext, "Primary+S, scene", true),
        [C::SaveAlarms, C::SideView]
    );
}
```

The second level skips the keys and drives the actions. bevy_enhanced_input mocks an
action with a component on the action entity:

```rust
#[test]
fn a_mocked_action_runs_its_command_in_bevy_enhanced_input() {
    let mut app = trial_app(InputCrate::Enhanced, true);
    let world = app.world_mut();
    let pause = world
        .query::<(Entity, &ShortcutIndex)>()
        .iter(world)
        .find(|(_, index)| index.0 == pause_index())
        .map(|(entity, _)| entity)
        .unwrap();
    // The action fires for one evaluation, without any key.
    world
        .entity_mut(pause)
        .insert(ActionMock::once(TriggerState::Fired, true));
    app.update();

    assert!(app.world().resource::<RunControl>().paused);
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log[0].1.via, Via::Script);
}
```

leafwing presses an action in its state, in the `ManualControl` set, after the crate has
read the keys and before anyone reads the actions:

```rust
/// Presses the pause action once, after leafwing has read the keys and
/// before the adapter reads the actions.
fn press_pause(
    mut states: Query<&mut ActionState<ShortcutAction>>,
    mut done: Local<bool>,
) {
    if !*done {
        *done = true;
        for mut state in &mut states {
            state.press(&ShortcutAction(pause_index()));
        }
    }
}

#[test]
fn a_pressed_action_runs_its_command_in_leafwing() {
    let mut app = trial_app(InputCrate::Leafwing, true);
    app.add_systems(
        PreUpdate,
        press_pause.in_set(InputManagerSystem::ManualControl),
    );
    app.update();

    assert!(app.world().resource::<RunControl>().paused);
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log[0].1.via, Via::Script);
}
```

In both, no chord is held, and the request arrives as `Via::Script`. The third level
skips the input crates: a test writes a `CommandRequest` and checks the model, which
tests the commands without any input at all. From outside the process, Chapter 6's
`bevy_brp_extras` has a `brp_extras/send_keys` method that presses keys in a running
app through the Bevy Remote Protocol, which tests the tool end to end, bindings
included. The crate's `tests/shortcuts.rs` checks the data: chord texts, the settings
round trip, and the conflict rules:

```rust
#[test]
fn a_chord_conflicts_where_both_contexts_can_be_active() {
    let shortcuts = Shortcuts::default();
    let s = Chord::key(KeyCode::KeyS);
    // The operator's keys are active together with the scene's.
    assert_eq!(
        shortcuts.conflict(s, Context::Operator, index("step")),
        Some(index("side-view"))
    );
    // Only one tab has the focus: the table never sees the scene's S.
    assert_eq!(shortcuts.conflict(s, Context::Table, index("copy")), None);
    // The same chord with a modifier is another chord.
    let primary_s = Chord::primary(KeyCode::KeyS);
    assert_eq!(
        shortcuts.conflict(primary_s, Context::Scene, index("top-view")),
        Some(index("save-alarms"))
    );
}
```

## Putting it together: operator keys

The full program is `code/crates/ch05-input-actions/examples/ch05_operator_keys/`:

```sh
cargo run -p ch05-input-actions --example ch05_operator_keys
cargo run -p ch05-input-actions --example ch05_operator_keys -- --leafwing
```

It is Chapter 2's cell in Chapter 2's dock, with the shortcuts of this chapter, and the
input crate is one plugin:

```rust
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().any(|a| a == name);
    let leafwing = option("--leafwing");
    let defaults = option("--defaults");

    let mut app = App::new();
    app.add_plugins(window_plugins(if leafwing {
        "Operator keys (leafwing-input-manager)"
    } else {
        "Operator keys (bevy_enhanced_input)"
    }));
    if !defaults {
        app.add_plugins(SettingsPlugin::new(APP_NAME));
    }
    app.add_plugins(ToolUiPlugin {
        saved_shortcuts: !defaults,
    });
    // The input crate is one plugin; everything else is the same.
    if leafwing {
        app.add_plugins(LeafwingShortcutsPlugin { maps: Maps::One });
    } else {
        app.add_plugins(EnhancedShortcutsPlugin);
    }
    if option("--demo") {
        app.add_plugins(demo::DemoPlugin);
    }
    app.run();
}
```

Space pauses, `.` steps, `[` and `]` change the speed, A acknowledges the oldest alarm.
With the scene focused, F frames the selected station, T and S give the top and side
views, Home resets the view and the arrows select stations; with the table focused, the
arrows move through the rows and Ctrl+C copies them. Ctrl+S saves the alarms, asking for
a file only the first time:

```rust
/// The commands that need the window: files and quitting. Save alarms asks
/// for a file only the first time.
fn file_commands(
    mut requests: MessageReader<CommandRequest>,
    save_path: Res<SavePath>,
    alarms: Res<Alarms>,
    localization: Res<Localization>,
    mut dialogs: MessageWriter<OpenDialog>,
    mut exit: MessageWriter<AppExit>,
) {
    for request in requests.read() {
        match request.command {
            CellCommand::SaveAlarms => match &save_path.0 {
                Some(path) => {
                    if let Err(e) = write_alarms(path, &alarms.0, &localization) {
                        warn!("alarms not saved: {e}");
                    }
                }
                None => {
                    dialogs.write(OpenDialog(FileRequest::ExportAlarms));
                }
            },
            CellCommand::SaveAlarmsAs => {
                dialogs.write(OpenDialog(FileRequest::ExportAlarms));
            }
            CellCommand::OpenRecording => {
                dialogs.write(OpenDialog(FileRequest::OpenRecording));
            }
            CellCommand::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}
```

The Log tab lists every command with who asked, a key, the menu or a script:

```rust
/// The commands that ran, newest last, with who asked: the same command
/// appears with a key, the menu or a script.
fn command_log(ui: &mut egui::Ui, tool: &ToolData) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            egui::Grid::new("commands").striped(true).show(ui, |ui| {
                for (at_s, request) in &tool.log.0 {
                    ui.monospace(clock_text(*at_s, true));
                    ui.label(request.command.label());
                    ui.weak(match request.via {
                        Via::Shortcut(chord) => chord_label(chord, &tool.labels),
                        Via::Menu => "menu".to_owned(),
                        Via::Script => "script".to_owned(),
                    });
                    ui.end_row();
                }
            });
        });
}
```

and the status bar shows the run state and the active contexts:

```rust
fn status_bar(ui: &mut egui::Ui, data: &ViewData, tool: &ToolData) {
    let run = if tool.run.paused {
        "Paused".to_owned()
    } else {
        format!("Running at {}x", tool.run.factor())
    };
    let active: Vec<String> = Context::ALL
        .into_iter()
        .filter(|c| tool.focus.is_active(*c))
        .map(|c| format!("{c:?}"))
        .collect();
    let waiting = data.alarms.0.len() - tool.acknowledged.0.len();
    ui.horizontal(|ui| {
        ui.monospace(clock_text(data.clock.now_s, true));
        ui.separator();
        ui.label(run);
        ui.separator();
        ui.label(format!("Keys: {}", active.join(", ")));
        if tool.focus.typing {
            ui.weak("(typing)");
        }
        ui.separator();
        ui.label(format!("Alarms to acknowledge: {waiting}"));
    });
}
```

`--defaults` starts with the default shortcuts and does not save; `--demo` plays the
script of key presses behind both screenshots: F with the scene focused, "vt" and a
Space typed into the alarm filter, Space to pause, the step key held, A, F1, and S for
Step's new chord.

## The twin, version 2

The shortcuts are part of `twin2-workbench`, beside the workbench of Chapter 2. They
replace the twin's hard-coded keys, such as `keyboard_pause` in `twin2-viz`, which reads
`KeyCode::Space`, with this chapter's design: a table of shortcuts as data, contexts that
follow who has the keyboard, and the `bevy_enhanced_input` adapter, which builds one
context entity per context and one action per shortcut.

```rust
/// Every shortcut of the workbench. Commands that change the line from a
/// single key live in the Operator context, which is off while the user
/// types; the scene's keys work while its tab has the focus.
pub const SHORTCUTS: &[ShortcutSpec] = &[
    spec(
        "save",
        A::SaveScenario,
        Workbench,
        &[Chord::primary(K::KeyS)],
    ),
    spec(
        "save-as",
        A::SaveScenarioAs,
        Workbench,
        &[Chord::primary(K::KeyS).shift()],
    ),
    spec(
        "open",
        A::OpenScenario,
        Workbench,
        &[Chord::primary(K::KeyO)],
    ),
    spec(
        "load-newest",
        A::LoadNewest,
        Workbench,
        &[Chord::primary(K::KeyL)],
    ),
    spec(
        "export",
        A::ExportAlarms,
        Workbench,
        &[Chord::primary(K::KeyE)],
    ),
    spec(
        "shortcuts",
        A::ShowShortcuts,
        Workbench,
        &[Chord::key(K::F1)],
    ),
    spec("quit", A::Quit, Workbench, &[Chord::primary(K::KeyQ)]),
    spec("pause", A::TogglePause, Operator, &[Chord::key(K::Space)]),
    spec(
        "faster",
        A::Faster,
        Operator,
        &[Chord::key(K::BracketRight), Chord::key(K::NumpadAdd)],
    ),
    spec(
        "slower",
        A::Slower,
        Operator,
        &[Chord::key(K::BracketLeft), Chord::key(K::NumpadSubtract)],
    ),
    spec(
        "acknowledge",
        A::Acknowledge,
        Operator,
        &[Chord::key(K::KeyA)],
    ),
    spec("frame", A::FrameSelection, Scene, &[Chord::key(K::KeyF)]),
    spec("line-view", A::LineView, Scene, &[Chord::key(K::Home)]),
    spec("top-view", A::TopView, Scene, &[Chord::key(K::KeyT)]),
    spec("side-view", A::SideView, Scene, &[Chord::key(K::KeyS)]),
    spec("look", A::ToggleLook, Scene, &[Chord::key(K::KeyV)]),
    spec(
        "scene-next",
        A::NextStation,
        Scene,
        &[Chord::key(K::ArrowRight)],
    ),
    spec(
        "scene-previous",
        A::PreviousStation,
        Scene,
        &[Chord::key(K::ArrowLeft)],
    ),
    spec(
        "scene-clear",
        A::ClearSelection,
        Scene,
        &[Chord::key(K::Escape)],
    ),
    spec(
        "table-next",
        A::NextStation,
        Table,
        &[Chord::key(K::ArrowDown)],
    ),
    spec(
        "table-previous",
        A::PreviousStation,
        Table,
        &[Chord::key(K::ArrowUp)],
    ),
    spec(
        "table-clear",
        A::ClearSelection,
        Table,
        &[Chord::key(K::Escape)],
    ),
];
```

The command layer of this chapter became a crate of its own, `twin2-commands`, because
more than the workbench uses it: Chapter 6's console and BRP methods and Chapter 15's
operators send the same commands, and the headless server, which has no egui, must carry
them out. A shortcut or a menu writes a `WorkbenchAction`; what changes the twin becomes a
`TwinCommand` for the desk, which the authority checks against the user's role and who
controls the line, and the run commands write the line entity's `RunState`, never
`NextState<SimState>` (Volume 2, Chapter 1), so that a paused twin is paused for every
front end and in every saved scenario. What changes only the window (the view, the
selection, a dialog) is carried out at once. Chapter 4's camera keys are the Scene
context's. The twin's workbench has no rebinding dialog yet: its shortcuts are the
defaults, and the settings group of this chapter would carry a user's changes.

## When not to use an input crate

**A demo, a headless tool or three keys.** Volume 1's direct reads of `ButtonInput` are
clearer, and a `CommandRequest`-style message costs nothing if the tool grows.

**Moving between widgets.** Tab and Shift+Tab across a form are the job of the UI:
`TabNavigationPlugin` and `InputFocus` from `bevy_input_focus` for bevy_ui (Volume 1,
Chapter 21), egui's own focus in egui. Rebuilding them with actions duplicates what the
widgets already do.

**Text.** Text fields take their keys from the UI library, with the logical keys, the
layout and the input method. An input crate sees physical keys and nothing else.

**Commands that act on equipment.** Starting a conveyor in a real plant (Volume 2,
Chapters 13 and 19) needs a confirmation, not a single key that can be pressed by
accident. Give such commands a dialog, and no shortcut at all.

## Common pitfalls

- **An `ActionState` that is not a component.** Both preludes export the name; import
  leafwing's explicitly.
- **Ctrl+S also runs S.** In bevy_enhanced_input, set `consume_input` and put chords in
  a context evaluated before the single keys. In leafwing, put actions that can clash in
  one input map, and store plain keys as `KeyCode`s, not one-key chords.
- **Ctrl+S runs S on its second frame.** The saving action had a `Press` condition and
  gave its keys back after one frame. Keep `Down` and react to `Start`.
- **A release in the wrong order runs a command.** Both crates read key states. Let a
  shortcut that does not repeat run only when `just_pressed` is true for its key.
- **A rebound key fires at once.** bevy_enhanced_input: `require_reset`. leafwing: the
  same press rule, or your own memory of held keys.
- **A repeat that stops while paused.** Measure repeats in real time; `Pulse` does by
  default.
- **Shortcuts that fire while typing.** The contexts must follow egui's keyboard focus,
  and the systems that switch them must run before the crate reads the keys.
- **Labels that are wrong in Germany.** A `KeyCode` is a position. Learn the printed
  character from `KeyboardInput::logical_key`, or show US labels and say so.

## Summary

- Keys, actions and commands are three layers. Commands are messages that say what the
  user wants and who asked; shortcuts, menus, scripts and tests send the same ones.
- `leafwing-input-manager` maps inputs to an enum of actions in an `InputMap` component
  and reports their state in an `ActionState` component that systems poll.
- `bevy_enhanced_input` has context components with action entities and binding
  entities, evaluates them by priority with conditions and modifiers, and triggers
  `Start`, `Fire` and `Complete` at the context entity.
- A tool's shortcuts belong to the tool, as data: chords per shortcut and context, with
  a platform-neutral primary modifier, stored as the user's changes to the defaults.
  Both crates' bindings are built from them.
- The keyboard focus (the tab, a text field, a modal dialog) decides the active
  contexts. Chords come first and consume their keys; single keys go quiet while the
  user types.
- The trial chose bevy_enhanced_input: its contexts, consumption, conditions and
  `require_reset` cover a workbench. leafwing needs one input map for all contexts and
  hand-written repeats.
- Both crates fire on key states. A shortcut that does not repeat should run only in the
  frame its key goes down.
- Rebinding waits for a key press, checks conflicts where contexts overlap, and saves
  the change. Menus show the bindings as they are; labels need the user's layout.
- Test input at three levels: key presses through `InputPlugin`, mocked actions, and
  command requests.

## Exercises

1. **Hold to quit.** Make Quit require holding its chord for half a second, and show
   the progress in the status bar.
   *Hint:* a `Hold` condition on Quit's action entity, and a query of its `ActionTime`;
   with `Hold`, react to `Fire`, not `Start`. Decide what the leafwing adapter should
   do.

2. **A command palette.** Ctrl+K opens a text field that lists every command with its
   shortcut, filtered by what the user types; Enter runs the selected one.
   *Hint:* the palette is a modal dialog; it sends `CommandRequest`s with a new `Via`.
   The shortcut labels come from `Shortcuts::label`.

3. **Two chords for one shortcut.** Let the shortcuts window add a second chord instead
   of replacing the first, and reset a single shortcut to its defaults.
   *Hint:* `Shortcuts::set` already takes a list; the capture needs to know whether it
   adds or replaces, and `changes()` already writes lists.

4. **Keys per window.** Open the trends in a second window, and send shortcuts only to
   the window that has the keyboard focus.
   *Hint:* `ButtonInput` is global (Volume 1, Chapter 26). `KeyboardInput` has a
   `window`, and `Window::focused` says which one has the focus; the focus can become
   part of `KeyFocus`.

5. **Measure the release order.** Write a trial script that releases Ctrl one, two and
   five frames before S, and find out how often each adapter runs Side view without
   `RequireKeyPress`.
   *Hint:* scripts are data; add a scenario per delay and print `summary` for each.
