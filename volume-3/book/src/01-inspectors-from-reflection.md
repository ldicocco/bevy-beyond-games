# Inspectors from Reflection

You have written an inspector three times. Volume 1, Chapter 15 wrote about forty lines
that print and edit any reflected component of any entity without naming a component
type, and claimed that every editor, inspector and scripting bridge in the Bevy
ecosystem is a more polished version of that function. Volume 1, Chapter 23 built a
panel of drag values and sliders for a few known components, and learned why an egui
system marks its data as changed in every frame. The twin of Volume 1, Chapter 27 added
a station inspector that formats one station's statistics, and Volume 2's twin kept it.
The first knew no types but spoke only text; the other two drew real widgets, but only
for the types they were written for.

`bevy-inspector-egui` joins the two halves. It walks the type registry like Volume 1,
Chapter 15's function, and for every field draws an egui widget, like Volume 1,
Chapter 23's panel: a drag value for a number, a checkbox for a `bool`, a combo box for
an enum, a list with add and remove buttons for a `Vec`. Add one plugin and every
entity, component, resource and asset of a running application becomes visible and
editable: during development, the fastest way to see what a simulation really does. In
a tool, the same machinery fills a panel of your own for the selected machine.

This chapter uses the crate both ways, then opens it up. Along the way, a test harness
drives the inspector without a window, like a user with a mouse and keyboard, and finds
three ways in which a generic editor writes values nobody meant. Those findings, and a
measurement of the inspector's cost per frame, let you judge when a hand-built panel is
still the better choice.

**In this chapter you will learn:**

- what a reflection-based inspector adds to the hand-built ones of Volume 1, and how it
  finds a widget for any reflected type
- how to add a world, resource and state inspector with one plugin each, toggle it with
  a key, and keep it out of release builds
- how the inspector edits components without marking them changed, and how to prove it
  with egui's test harness
- how to build a panel of your own for the selected entity, with read-only components
- how to give fields limits and units, and types widgets of their own
- what an inspector costs per frame, and what reflection cannot show
- when a purpose-built panel is the better tool

## From a function to a crate

Recall Volume 1, Chapter 15's chain of lookups: the entity's archetype lists its
`ComponentId`s, each `ComponentInfo` gives a `TypeId`, the type registry turns the
`TypeId` into a registration, and a piece of type data fetches the component as a
`dyn Reflect`. The function then walked the value and printed each field; editing went
through a field path and a RON string.

The crate keeps the first half of that chain and replaces the second: instead of
printing a field, it looks up the field type's widget in the registry, and the widget
writes the value directly. One detail of the first half differs: Volume 1's function
fetched components through `ReflectComponent`, the type data that
`#[reflect(Component)]` registers, while the crate uses `ReflectFromPtr`, which the
`Reflect` derive registers for every type, so a component that derives `Reflect` but
forgets `#[reflect(Component)]` still appears. A type that does not derive `Reflect`
appears by name only.

![How the inspector shows a component. The lookups of Volume 1, Chapter 15 lead from the entity to a reflected value. For the value and then for each of its fields, the inspector asks the registry for a widget; without one, it lays out the value by its shape and recurses. Per-field options come from the registry too.](../images/ch01-walk.svg)

### The crate and its versions

`bevy-inspector-egui` 0.38.0, the release for Bevy 0.20, was published on 17 October
2026, nine days after Bevy itself, on `bevy_egui` 0.43 and egui 0.36, the versions this
volume's workspace pins (Chapter 2 explains why the egui family must agree). Its changes
from 0.37 are a port: the Bevy 0.20 renames, a few new color spaces and a text field for
`Name`. The chapter's crate is `code/crates/ch01-inspectors/`; its manifest makes the
inspector optional, as the next section explains:

```toml
{{#include ../../code/crates/ch01-inspectors/Cargo.toml:crates}}
```

Of the crate's default features, `bevy` brings widgets for Bevy's mesh, image and camera
types, and the next section's `quick` plugins, which exist only with it. `documentation`
turns on `bevy_reflect`'s `reflect_documentation`, so doc comments travel into the type
registry and the inspector shows them as tooltips: hover over `bake_s` and you read "How
long a part stays in the hot chamber, in seconds." `egui_clipboard` turns on
`bevy_egui`'s clipboard, which `bevy_egui`'s own defaults already enable here.

`cargo tree` confirms that one egui serves the chapter's three egui crates, the third
being a later section's test harness:

```sh
cargo tree -p ch01-inspectors -i egui
```

```text
egui v0.36.2
├── bevy-inspector-egui v0.38.0
│   └── ch01-inspectors v0.1.0 (...)
├── bevy_egui v0.43.1
│   ├── bevy-inspector-egui v0.38.0 (*)
│   └── ch01-inspectors v0.1.0 (...)
└── egui_kittest v0.36.2
    [dev-dependencies]
    └── ch01-inspectors v0.1.0 (...)
```

> [!NOTE]
> **New in 0.20:** `bevy_dev_tools` has an `inspection` module, described as a
> "front-end/backend architecture". It contains one backend piece, label resolution:
> `resolve_label` names an entity by its `Name` or, failing that, by components
> registered as label-defining in a `LabelResolutionRegistry`, and
> `LabelResolutionPlugin` registers Bevy's own (cameras, lights, windows, text, meshes).
> It has no front end, widgets or panel, and nothing in `DefaultPlugins` uses it; it is
> groundwork, whose comments expect each type's plugin to register its labels once the
> work is upstreamed. `bevy-inspector-egui` names entities on its own, in
> `guess_entity_name`: the `Name`, else a fixed list of Bevy component paths (cameras,
> lights, windows, meshes), else "Entity" and the id. Until Bevy ships a front end, the
> inspector is a crate.

## One line: the quick plugins

The chapter's cell is small: an infeed conveyor, an oven, a transfer conveyor and a
press, in `src/cell.rs`. Parts ride the infeed, wait in the oven until it is within ten
degrees of its setpoint and bake, ride on, and are pressed. The model separates what an
operator sets from what the process measures:

```rust
{{#include ../../code/crates/ch01-inspectors/src/cell.rs:oven}}
```

Only users change `Oven`; the simulation writes `OvenTemperature` in every tick, a
separation that matters when we count changes. The view, in `src/view.rs`, draws each
machine as a box colored by its `MachineState`, selectable with a click.

The crate's `quick` module has five plugins, each an egui window:

| Plugin | Shows |
|---|---|
| `WorldInspectorPlugin` | entities, resources and assets, with a search field |
| `ResourceInspectorPlugin<R>` | one resource |
| `StateInspectorPlugin<S>` | a state, as a list of its variants |
| `AssetInspectorPlugin<A>` | every asset of type `A` |
| `FilterQueryInspectorPlugin<F>` | the entities that match a query filter |

The chapter's development inspector, in `src/dev.rs`, adds three, for the world, the
cell's speed and its run state:

```rust
{{#include ../../code/crates/ch01-inspectors/src/dev.rs:dev_plugin}}
```

Each plugin adds one exclusive system to `EguiPrimaryContextPass`, the schedule in which
`bevy_egui` runs the primary context's egui pass (Volume 1, Chapter 23). The system
takes the whole `World` and draws a window into the egui context marked
`PrimaryEguiContext`, so the windows appear wherever the primary context lives: on the
first camera, unless you give egui a camera of its own as Volume 1, Chapter 23 did. Each
plugin also adds `DefaultInspectorConfigPlugin`, which registers the crate's widgets, if
nobody has.

The plugins do not add `EguiPlugin` and refuse to work without it; leave it out and the
application stops at startup:

```text
`WorldInspectorPlugin` needs to be added after `EguiPlugin`:
        .add_plugins(EguiPlugin::default())
        .add_plugins(WorldInspectorPlugin::default())
```

Many examples online add the inspector plugin alone, as does the first example in the
crate's own documentation for 0.38, and panic like this. `DevInspectorPlugin` adds
`EguiPlugin` itself when nobody has, and the test `the_quick_plugins_need_egui_plugin`
in `tests/inspector.rs` keeps the message honest.

### Showing and hiding

Every quick plugin has `run_if`, which boxes any run condition (Volume 1, Chapter 6) and
attaches it to the plugin's system, so a hidden inspector costs nothing: its system does
not run. The crate's documentation suggests Bevy's `input_toggle_active`, a condition
that flips an internal flag when a key is pressed. That works, but each plugin gets its
own copy of the flag, and nothing else in the application can ask whether the inspector
is visible. A resource is better: the conditions read `ShowInspector`, F12 flips it, and
so can a menu entry of Chapter 2's workbench, a shortcut of Chapter 5 or a console
command of Chapter 6.

### Keeping it out of release builds

Volume 1, Chapter 17 advised enabling the Bevy Remote Protocol deliberately, as a cargo
feature or an option, and leaving it off in builds handed to customers: an open BRP port
lets any process that reaches it read and change the world. An inspector is the same
thing with a mouse: it edits any component of any entity, changes states, and offers a
red "Despawn" button next to every entity reference. With Bevy's `track_location`
feature, a right click on a component even offers to open the source file that last
changed it in the user's editor. None of that belongs in an operator's tool, so the
crate's features make the inspector optional:

```toml
{{#include ../../code/crates/ch01-inspectors/Cargo.toml:features}}
```

and the program adds it only when the feature is on:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_world_inspector/main.rs:main}}
```

The feature is on by default here so the chapter's commands work as printed; a shipped
application would make it opt-in, or switch it off in its release build. Without it, the
program compiles and runs without the inspector or egui, as `cargo tree` shows:

```sh
cargo tree -p ch01-inspectors -e normal -i egui --no-default-features
```

```text
warning: nothing to print.
```

A runtime switch, such as a command-line flag, keeps the code in the binary and leaves
the lock to whoever starts the program; a feature removes the code.

### What the window shows

Run the program:

```sh
cargo run -p ch01-inspectors --example ch01_world_inspector
```

![The World Inspector over the running cell. A search for "oven" left one entity, opened here: twenty components in alphabetical order, the model's next to the view's (Aabb, GlobalTransform, Mesh3d, Visibility). The Oven component shows its setpoint with a unit and a limit band, the MachineState a colored badge. Above it, the windows of the CellSpeed resource and the RunState state.](../images/screens/ch01_world_inspector.png)

The screenshot was taken with `--demo`, which searches for "oven", enlarges the World
Inspector and opens two components, as a user would. **Entities** lists the root
entities, those without a `ChildOf`, by name and id, with children inside their parents.
In Bevy 0.20 every resource is an entity too; the list leaves those out, and observers
unless you tick "Observers". **Resources** lists every type registered with
`ReflectResource`, **Assets** every one with `ReflectAsset`.

In the open entity, `PreviousGlobalTransform` is underlined because it does not derive
`Reflect`; its tooltip says it is not in the type registry. `TransformTreeChanged` has
no arrow because it is a marker without fields. The setpoint's unit and band and the
state's badge are widgets this chapter registers later; living in the registry, they
serve every view, the world inspector included. The run-state window lists the variants
of `RunState`; choosing one writes `NextState<RunState>`, and the transition happens as
if code had requested it. Dragging the speed slider changes `CellSpeed`, and a system
that runs on `resource_changed::<CellSpeed>` applies it to the virtual clock.

## How it works

The crate has four layers, and you can enter at any of them:

![The layers of bevy-inspector-egui. The quick plugins draw windows with the bevy_inspector functions, which take the whole World and split it into the value being edited and the rest. reflect_inspector draws any Reflect value; it looks up widgets and per-field options in the type registry.](../images/ch01-layers.svg)

- `reflect_inspector` draws any `Reflect` value. Its `InspectorUi` holds a type
  registry and a context, walks the value, and needs no Bevy world.
- `inspector_options` attaches options to fields: limits for a number, the display of a
  quaternion, how to show an entity reference.
- `bevy_inspector` adds the world: entities, components, resources, states and assets.
  Its functions take `&mut World`, so they run in exclusive systems.
- `quick` wraps a few of those functions in plugins with a window each.

### Widgets are type data

The inspector's widgets work like `ReflectComponent` in Volume 1, Chapter 15: a small
table of function pointers, stored in the registry per type, that lets dynamic code
insert, fetch and remove a component, which a `dyn Reflect` cannot. An
`InspectorEguiImpl` holds three function pointers: one draws a value and may edit it,
one only shows it, and one edits several values at once, for entities selected together.
`DefaultInspectorConfigPlugin` registers one for each type the crate knows: the numbers,
`bool`, `String`, `Duration`, ranges, the glam vectors, matrices and quaternions, Bevy's
colors, `Entity`, `Name`, `Handle<Mesh>` and `Handle<Image>`.

The walk, in `InspectorUi::ui_for_reflect_with_options`, tries three things in order for
every value:

1. If the value's type has an `InspectorEguiImpl`, the widget draws the value and the
   walk ends.
2. If the value is an asset handle, the inspector shows the asset it points to, inline:
   a `MeshMaterial3d<StandardMaterial>` opens to the material's colors and textures.
3. Otherwise the value's shape decides. A struct becomes a grid of field names and
   values, a tuple struct with one field just the field, an enum a combo box of its
   variants with the active variant's fields below, a list rows with buttons to add,
   remove and move elements, and so on for maps, sets and arrays. Each field is walked
   again from step 1.

An opaque value without a widget ends the walk with a message telling you to implement
`InspectorPrimitive` for it, as a later section does. Two details of step 3 matter in
practice. Choosing another variant in an enum's combo box needs a value for each of the
new variant's fields, so a variant is grayed out unless its fields' types have
`ReflectDefault`. A new list element starts as the element type's default or as a copy
of its neighbor.

### A world split in two

The `bevy_inspector` functions need more than one part of the world at a time. Showing a
`MeshMaterial3d` means borrowing the component mutably while reading
`Assets<StandardMaterial>`; a widget for an entity reference reads the referenced
entity's components while the component holding the reference is borrowed. Rust will not
hand out a second `&mut World`, and `World::get_mut` borrows the whole world.
`RestrictedWorldView` solves this as a `ParamSet` does (Volume 1, Chapter 3), by taking
turns, with a runtime check instead of a compile-time one. It wraps an `UnsafeWorldCell`
with a list of what it may access, and `split_off_component` and `split_off_resource`
divide it into the part being edited and the rest. The widgets get the rest through a
`Context`, and structural changes, such as a despawn, go into a `CommandQueue` applied
after the pass. Your own panel will use it directly.

### What it costs

The quick plugins run an exclusive system every frame, and while it runs, no other
system does. The program `ch01_inspector_cost` measures the cost without a window: it
runs egui passes in a plain `egui::Context` and times them, layout and tessellation
included, as `bevy_egui` would. It compares the world inspector's window, the same
number of plain egui headers, and the oven's panel of a later section, in worlds of 100
to 10,000 extra entities:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_inspector_cost.rs:measure}}
```

Then it shows a list of samples expanded, editable and read-only, with
`reflect_inspector`'s `ui_for_value` and `ui_for_value_readonly`:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_inspector_cost.rs:list}}
```

```sh
cargo run -p ch01-inspectors --example ch01_inspector_cost
```

```text
extra entities   world inspector   headers only   oven panel
           100           0.15 ms        0.09 ms      0.05 ms
          1000           1.34 ms        0.73 ms      0.05 ms
         10000          15.35 ms        8.50 ms      0.05 ms

samples in a list   editable   read-only
              100    0.45 ms     0.13 ms
             1000    4.66 ms     1.10 ms
            10000   86.08 ms    16.83 ms
```

The figures are means of 20 passes on an Apple M4 Pro, in the workspace's dev profile,
which optimizes dependencies; they varied by about a fifth between runs, and doubled
while other programs compiled on the same machine. The oven's panel costs the same 0.05
ms whatever the size of the world: it draws one entity. The world inspector, with every
entity collapsed, still lays out one header per root entity in every frame, about 1.5
microseconds each, and at 10,000 entities takes most of a 60 Hz frame. The "headers
only" column shows where the time goes: egui alone, drawing as many collapsed headers in
a scroll area, needs more than half of it, because a scroll area lays out everything
inside it and only clips what it paints. The rest is the crate's work per entity: naming
it and checking the search filter.

Expanded values cost per element: about 4.5 microseconds per editable list element, with
its drag value and four buttons, rising to 8.6 at ten thousand elements, and a quarter
to a fifth of that read-only. A day of one-second samples would take most of a second
per frame. An inspector's cost is proportional to what it draws. For a twin with a few
dozen stations that is nothing; for a scene with ten thousand sensors, filter the list
(a later section) or build a table with `egui_table`, which lays out only the visible
rows (Chapter 2).

## Change detection, done right

In Volume 1, Chapter 23, a slider bound to a `ResMut` marked its resource as changed in
every frame: handing a widget `&mut` goes through `DerefMut`, which sets the change tick
whether or not the widget then writes. The chapter offered three fixes, and the crate
uses the second: reach the value through `bypass_change_detection`, let the widgets
edit it, and call `set_changed` only when a widget reports a change. Here is the heart of
`ui_for_entity`, abridged from the crate's `bevy_inspector/mod.rs`:

```rust,ignore
// For each component of the entity (bevy-inspector-egui 0.38.0, abridged):
match value {
    ReflectBorrow::Mutable(mut value) => {
        let changed = env.ui_for_reflect_with_options(
            value.bypass_change_detection().as_partial_reflect_mut(),
            ui, id, options,
        );
        if changed {
            value.set_changed();
        }
    }
    ReflectBorrow::Immutable(value) => env.ui_for_reflect_readonly_with_options(
        value.as_partial_reflect(), ui, id, options,
    ),
}
```

`value` is a `Mut<dyn Reflect>`, obtained with `get_mut_by_id`, which, like a `Query`
fetch, sets nothing by itself. `ui_for_resource` follows the same pattern, and
`ui_for_state` writes `NextState` only when the user picks a variant.

![Change detection in the inspector. In frame N, the inspector's exclusive system takes the component without setting its tick, lets the widgets edit it through bypass_change_detection, and calls set_changed only if a widget reports a change. In frame N+1, a system with Changed<Oven> runs only if the tick is newer than its last run.](../images/ch01-change.svg)

A system waiting for `Changed<Oven>` stays quiet while the inspector merely shows the
oven, and runs when you edit the setpoint. An inspector edit is an ordinary change, seen
by observers of the model, BRP watches (Volume 1, Chapter 17) and the dirty flag that
guards unsaved work (Volume 1, Chapter 26). In the cell, a system sends every new
setpoint to the oven's controller:

```rust
{{#include ../../code/crates/ch01-inspectors/src/cell.rs:setpoint_writes}}
```

In a real cell that is a write to a device over a protocol (Volume 2, Chapter 13), so a
change nobody made is a write that should not happen.

### Proving it without a window

Volume 1, Chapter 23 proved its fix by running the program unattended and counting; an
edit also needs someone to drag and type. egui's test harness, `egui_kittest` (0.36.2,
released with egui and a dev-dependency of the chapter's crate), runs egui without a
window, builds the AccessKit tree that screen readers use, finds widgets in it by role
or label, and turns clicks, drags and key presses into egui input events. The program
`ch01_change_ticks` gives it a Bevy `App` as its state; each egui pass draws the oven's
panel (the next section builds it), then runs one frame of the app, as a windowed frame
would:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:harness}}
```

The app is headless, with `MinimalPlugins` and a fixed frame time; a system logs every
frame in which `Changed<Oven>` or `Changed<Press>` fired, with the value it saw:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:change_log}}
```

The script acts as a user: `harness.step()` runs one frame per queued input event, so a
click is three frames (move, press, release):

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:script}}
```

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:type_into}}
```

The number fields are found by their AccessKit role, `SpinButton`, in the order the
panel drew them; the oven's setpoint comes first, the press's force too. The script ends
with two values written by code outside their limits and only shown, and, for
comparison, Volume 1's pitfall: a hand-built panel that hands `&mut` to a drag value:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:limits}}
```

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_change_ticks.rs:hand_built}}
```

```sh
cargo run -p ch01-inspectors --example ch01_change_ticks
```

```text
cell spawned, panel created (3 frames): changed 2 times
    Oven 180.0 °C, Press 250 kN
oven panel only shown (120 frames): changed 0 times
setpoint dragged 30 points to the right (7 frames): changed 3 times
    Oven 185.0 °C, Oven 190.0 °C, Oven 195.0 °C
"200" and Enter typed into the setpoint (9 frames): changed 1 time
    Oven 200.0 °C
"200" and Enter typed into the force (11 frames): changed 3 times
    Press 50 kN, Press 50 kN, Press 200 kN
force of 450 kN (limit 400) only shown (1 frame): changed 1 time
    Press 400 kN
setpoint of 300 °C (limit 250) only shown (1 frame): changed 0 times
hand-built panel only shown (120 frames): changed 120 times
```

Spawning counts as a change, once per machine. Showing the oven for 120 frames, with all
its fields, changed nothing, while the hand-built panel at the end changed it in every
one of its 120 frames, as in Volume 1. A drag is a change in each frame in which the
value moved: three moves of ten points, at the setpoint's speed of half a degree per
point, are three writes of 5 degrees each. That is what "once per real edit" means for a
drag, and why a setpoint that goes to a device is better typed than dragged.

The typed values hold the first surprise: the setpoint, with this chapter's widget,
changed once, on Enter, but the press's force, with the crate's own number widget,
changed three times, first to 50 kN. egui's `DragValue` applies a typed value after
every keystroke by default (`update_while_editing`), and the crate's widget clamps it to
the field's limits: "2" became the minimum of 50 kN and went into the model, "20" became
50 again, and only "200" was what the user meant. The second write had the same value as
the first, yet it was a change: in text-editing mode the drag value's
`Response::changed()` is the text field's, true for every keystroke, and the crate
passes it on to `set_changed`.

The second surprise is in the limits block. A force of 450 kN, set by code above
the field's limit of 400 kN, was overwritten with 400 kN the first time the panel showed
it: egui's `DragValue` clamps an existing value into its range by default
(`clamp_existing_to_range`), and the crate's widget clamps again and reports the change.
An inspector with limits writes to the model just by looking at it. The setpoint of
300 °C, shown by this chapter's widget, stayed as it was. `tests/inspector.rs` keeps all
of this as assertions, for example:

```rust
{{#include ../../code/crates/ch01-inspectors/tests/inspector.rs:typing_test}}
```

So the crate's change detection is right, but only as precise as its widgets, and two of
egui's defaults make the number widget report changes more often than a device should
hear about.

## Your own panel

The world inspector is for the developer. A tool needs a panel for the selected machine,
next to the 3D view, and the `bevy_inspector` functions are made for that.
`ch01_station_inspector` selects the oven at start; click the press to inspect it
instead:

```sh
cargo run -p ch01-inspectors --example ch01_station_inspector
```

An exclusive system in `EguiPrimaryContextPass` draws the panel. It clones the primary
egui context out of the world, leaving the world free for the panel, and lays out a
right-hand panel in a background `Ui`, as Volume 1, Chapter 23 did; the 3D camera gets
what is left, and egui has a camera of its own:

```rust
{{#include ../../code/crates/ch01-inspectors/examples/ch01_station_inspector.rs:inspector_ui}}
```

The panel's contents are a function of the world and a `Ui`, in `src/panel.rs`, so the
test harness can draw exactly the same thing:

```rust
{{#include ../../code/crates/ch01-inspectors/src/panel.rs:station_panel}}
```

The shortest version of the panel is the crate's `ui_for_entity(world, entity, ui)`,
behind the checkbox "Every component". It shows what the world inspector showed for the
oven: twenty components, collapsed, the transform and visibility next to the setpoint,
all editable. That suits a developer; in a tool it shows the renderer's state to users
who came to change a setpoint, and lets them edit the statistics the simulation keeps.

### A panel that shows the model

`machine_panel` keeps the crate's machinery and decides two things itself: which
components to show, and which the user may edit. Both are facts about types, so
they belong in the type registry, next to the crate's widgets. The model is told apart by
the crate its types come from, which reflection knows:

```rust
{{#include ../../code/crates/ch01-inspectors/src/panel.rs:is_model}}
```

What must not be edited is marked with type data of our own, which needs no functions:
its presence in a registration is the information:

```rust
{{#include ../../code/crates/ch01-inspectors/src/panel.rs:read_only}}
```

`CreateTypeData` is how the registry builds type data for a type: `#[reflect(ReadOnly)]`
in a derive would call it for that type, and `app.register_type_data::<T,
ReflectReadOnly>()` does the same for a type defined elsewhere, as the cell does. The
panel itself:

```rust
{{#include ../../code/crates/ch01-inspectors/src/panel.rs:machine_panel}}
```

It collects the entity's components as `ui_for_entity` does, keeps the model's, and
sorts them by name. For each, `split_off_component` splits the world into a view of only
that component of that entity and a view of the rest, which goes to the widgets in a
`Context`, with a `CommandQueue` for what they cannot do during the pass. An editable
component is drawn as the crate draws it, with the bypass and `set_changed` of the
previous section; a read-only one with `ui_for_reflect_readonly_with_options`, which
calls the widgets' show functions and never touches the value.
`ReflectBorrow::Immutable` is the third case, and the crate's own: a component Bevy
refuses to hand out mutably.

![The station inspector with the oven selected. The panel shows the model's seven components, open: the machine state as a badge, the statistics, the measured temperature and the routing read-only, the setpoint, the heating mode and the baking time editable. Above them, the utilization, which is a method and not a field, and the count of Changed<Oven>, still at the one change of the spawn.](../images/screens/ch01_station_inspector.png)

### Three ways to be read-only

The panel uses three mechanisms, each answering a different question:

- **Per type, by the widget.** `MachineState` has a widget that draws a badge in both
  modes and never reports a change, so it is read-only wherever it appears, in the world
  inspector too. Use this for types whose values only one system may decide.
- **Per component, by the panel.** `ReflectReadOnly` makes `MachineStats`,
  `OvenTemperature`, `WorkSlot`, `Routing` and `Placement` read-only in this panel only;
  the world inspector, a developer's tool, still edits them.
- **By Bevy.** Immutable components (Volume 1, Chapter 2) have no `&mut`, so
  `get_mut_by_id` fails and the inspector shows them read-only. Every relationship
  component is immutable, so `ChildOf` and the cell's `OnConveyor` on each part cannot
  be edited: changing them takes an insert, which runs the hooks that keep the other
  side of the relationship up to date.

The test `relationships_are_read_only_and_unreflected_types_unknown` checks the third
case with the panel's own call:

```rust
{{#include ../../code/crates/ch01-inspectors/tests/inspector.rs:access_test}}
```

The target side of a relationship, `Load` here and `Children` in a hierarchy, is an
ordinary mutable component, shown as a list of entities with buttons to remove and
reorder them. Those buttons edit the list in place, but component hooks run only on
insert and removal, so the other side does not follow. Mark relationship targets
read-only in your panels.

### Other entry points

The module has a function for each part of a world. `ui_for_resource::<R>(world, ui)`
shows one resource; the test `showing_a_resource_changes_nothing` checks that it, too,
leaves `CellSpeed` unchanged while only showing it. `ui_for_entities_filtered` lists the
entities that match a query filter, with a `Filter` that adds the search field:
`Filter::<With<Part>>::from_ui_fuzzy(ui, id)` gives a searchable list of parts. (Older
code calls `ui_for_world_entities_filtered`, deprecated since 0.28.1.)
`hierarchy::hierarchy_ui` draws an entity tree with selection, kept in
`SelectedEntities`, and `ui_for_entities_shared_components` edits the components several
selected entities share, using the widgets' third function pointer. For values outside
the world, `bevy_inspector::ui_for_value` takes a value and the world, for handles;
`reflect_inspector::ui_for_value` and `ui_for_value_readonly` need only a type registry.

Chapter 2 puts views like this one into tabs of a docked workbench without changing the
panel function: a tab is just another `Ui`.

## Ranges, units and custom widgets

### Options from a derive

Options are per field, and the crate's derive writes them next to the field. The cell's
speed is the only model type that uses it, with the attributes behind the `inspector`
feature:

```rust
{{#include ../../code/crates/ch01-inspectors/src/cell.rs:resources}}
```

`#[derive(InspectorOptions)]` generates a `CreateTypeData` implementation for the
crate's `InspectorOptions` map, and `#[reflect(InspectorOptions)]` stores it in the type's
registration. Each `#[inspector(...)]` assigns fields of the field type's option struct:
for an `f32` that is `NumberOptions<f32>`, with `min`, `max`, `speed`, `prefix`, `suffix`
and `display`, here a slider. Without the feature, `cfg_attr` removes all three
attributes, and the type is a plain reflected resource.

### Options registered at startup

The `cfg_attr` lines are the price of the derive: the model's crate must depend on the
inspector, at least optionally. The twin's model does not, and should not, since it runs
on gateways and in tests without any interface. The crate that has the interface can
instead register the options after the types. The derive's map is keyed by field index;
a small function finds the index by name:

```rust
{{#include ../../code/crates/ch01-inspectors/src/registration.rs:field_options}}
```

`StructInfo::index_of` counts reflected fields only, as the derive does, so a field
marked `#[reflect(ignore)]` before it does not shift the index. The cell's registrations
are one plugin that needs no window or egui context, so the tests and headless programs
use it too:

```rust
{{#include ../../code/crates/ch01-inspectors/src/registration.rs:plugin}}
```

`NumberOptions` has constructors for the usual cases (`between`, `at_least`,
`positive`, `normalized`) and `with_speed`. Its fields are public but the struct is
`#[non_exhaustive]`, so you start from a constructor and set fields, as `with_unit` does.

One line of this plugin was wrong in the first version of this chapter's code.
`NumberOptions::between(20.0, 250.0)`, without the type, is a `NumberOptions<f64>`: the
function takes `impl TypeData`, which does not fix the number type, and Rust's float
literals default to `f64`. The widget of an `f32` field looks for `NumberOptions<f32>`,
finds something else, and silently draws the field without limits. Options are
`dyn Any`; nothing checks that they fit the field.

### A widget of your own

A temperature is an `f32`, but a setpoint is more than a number: it has a unit and an
allowed range, and, as the measurements showed, it should not reach the model at every
keystroke. The cell gives temperatures a type of their own:

```rust
{{#include ../../code/crates/ch01-inspectors/src/cell.rs:celsius}}
```

and the inspector a widget for it, by implementing `InspectorPrimitive`, the trait whose
two methods become the first two function pointers of an `InspectorEguiImpl`:

```rust
{{#include ../../code/crates/ch01-inspectors/src/widgets.rs:celsius_widget}}
```

The widget reads the field's `NumberOptions<f32>`, wherever they came from, and differs
from the crate's number widget in the three ways the measurements asked for. A typed
value is applied on Enter (`update_while_editing(false)`). A value outside the limits is
shown as it is (`clamp_existing_to_range(false)`), with the band in red, while the user
still cannot drag or type past the limits; the test
`our_widget_keeps_typed_values_within_the_limits` types "900" and gets 250 °C. And it
reports a change only when the value differs from the one before the widget ran, instead
of trusting `Response::changed()`. The read-only function shows the same unit and band,
for the measured temperature. The line
`register_type_data::<Celsius, InspectorEguiImpl>()` in `CellInspectorPlugin` registers
the widget, and from then on every inspector shows every `Celsius` field this way.

The machine state's badge is shorter:

```rust
{{#include ../../code/crates/ch01-inspectors/src/widgets.rs:state_badge}}
```

> [!NOTE]
> **Changed in 0.20:** `bevy_reflect`'s `FromType<T>` trait is now
> `CreateTypeData<T, Input = ()>`, with a `create_type_data(input)` function instead of
> `from_type()`. Inspector widgets written as `impl FromType<T> for InspectorEguiImpl`,
> and custom type data such as `ReflectReadOnly`, must be updated;
> `app.register_type_data::<T, InspectorEguiImpl>()` is unchanged.

### Units

Reflection knows types, not units, and a value without a unit is a hazard in any
engineering tool. The chapter puts units in four places, from cheapest to most
thorough:

- **A name.** Volume 2, Chapter 6 weighed typed quantities for its signals and kept the
  unit in the name instead (`oven_c`); this chapter's fields do the same (`bake_s`,
  `force_kn`), and the inspector shows the name. It is free, and only as good as the
  naming discipline.
- **A doc comment.** With the `documentation` feature, the inspector shows it as the
  field's tooltip. It costs a line and is easy to miss.
- **A suffix in the options.** `with_unit(50.0, 400.0, " kN")` shows "250 kN" in the
  field. It must be registered for every field that has the unit.
- **A newtype.** `Celsius` carries its unit wherever it appears, in the setpoint, the
  measured temperature and any type added later, with one widget for all of them.

## What reflection cannot show

An inspector shows only data that reflection can see. Four kinds of things fall outside
it.

**Types that are not registered, and ignored fields.** The infeed's `PartSource` does
not derive `Reflect`, so the inspector can only print its name. The oven controller's
integral term is marked `#[reflect(ignore)]` and invisible to every reflection-based
tool, which is the point: it is internal state, not a setting.

**Entity references.** `Routing::input`, `WorkSlot::part` and the twin's `Carried::part`
hold `Entity` values. By default the crate shows an editable entity field as a
collapsing header with the referenced entity's name, holding that entity's components,
editable too, and a red "Despawn" button. `EntityOptions` changes that: `display`
chooses between the components and the bare id, and `despawnable` removes the button, as
`CellInspectorPlugin` does for `Routing::input`. In a read-only display, however, an
entity is its id, such as `451v0` in the station panel's screenshot, with neither name
nor link; a panel that should say "Infeed" needs a line of its own, written with
`guess_entity_name`.

**Derived values.** The oven's utilization is a method of `MachineStats`, and the twin's
OEE a method of its station statistics. The inspector cannot call a method, so the
station panel adds a hand-written line above the components. Data is what the model
stores; a domain view is what an engineer wants to read, and a tool needs both.

**Long histories.** A list of samples is a list of drag values, at five microseconds or
more each per frame, and reads like a spreadsheet printed on a receipt roll. Keep
histories collapsed, read-only or out of the panel, and plot them (Chapter 2).

## Putting it together: two inspectors for one cell

The crate `code/crates/ch01-inspectors/` has a library, four programs and the tests:

| File | What it does |
|---|---|
| `src/cell.rs` | the model and its simulation, without any inspector |
| `src/view.rs` | the 3D view, colors and selection by click |
| `src/registration.rs` | widgets, options and read-only marks for the cell's types |
| `src/widgets.rs`, `src/panel.rs` | the temperature and state widgets; the station panel |
| `src/dev.rs` | the development inspector, three quick plugins behind F12 |
| `examples/ch01_world_inspector/` | the cell with the development inspector |
| `examples/ch01_station_inspector.rs` | the cell with the station panel |
| `examples/ch01_change_ticks.rs` | the panel driven by `egui_kittest`, changes logged |
| `examples/ch01_inspector_cost.rs` | the cost of a pass, by world size and list length |
| `tests/inspector.rs` | ten tests of the behavior this chapter describes |
| `tests/cell.rs` | the simulation without the inspector: parts, heating, writes, pausing |

The library's modules that need the inspector exist only with the `inspector` feature.
`ch01_world_inspector`, the developer's view, adds only `DevInspectorPlugin` to the
cell. With `--demo` it plays the steps behind the first screenshot as egui input events,
sent through `bevy_egui`'s `EguiInputEvent` message; the windows' positions come from
egui's memory, which knows each window's rectangle. `ch01_station_inspector`, the tool's
view, adds `CellInspectorPlugin` and the panel, with the oven selected at start.

Try the station inspector. The counter at the top goes up once per frame of a drag on
the setpoint and once for a typed setpoint, when you press Enter; left alone, it stays
put while the temperature, statistics and work slot change below it in every tick.
Change the heating mode to `Ramp`: the combo box offers it because `f32` has a default,
and the field `c_per_min` appears below with its default of zero. Tick "Every component"
to see the oven as `ui_for_entity` sees it, and click the press, whose force has the
crate's own number widget: type into it slowly and watch the value pass through 50 kN.

The two headless programs and the tests run the same panel without a window:

```sh
cargo run -p ch01-inspectors --example ch01_change_ticks
cargo run -p ch01-inspectors --example ch01_inspector_cost
cargo test -p ch01-inspectors
```

## The twin, version 2

The inspector is part of `twin2-workbench`, the docked workbench that Volume 3 builds
for the twin (Chapter 2), in the workspace of the twin's pieces, `code/twin/`. It
replaces the station inspector that Volume 2's twin keeps from Volume 1, a Feathers panel
of formatted text, with two tabs.

The **inspector tab** shows the selected station: its name and status, its OEE,
utilization and good parts, and the model's components through the crate's widgets.
Every model type of Volume 2's twin has `#[type_path = "twin"]`, and Volume 3's additions
`"twin3"`, so the panel keeps exactly those, as `machine_panel` keeps this chapter's:

```rust
{{#include ../../code/twin/crates/twin2-workbench/src/inspector.rs:is_model}}
```

The registration plugin, `TwinInspectorPlugin`, gives the parameters and the statistics
their units; the statistics count seconds in `f64`, so their options are
`NumberOptions<f64>`, the earlier mistake the other way round. Unlike this chapter's
panel, the twin's shows every component read-only. What the simulation writes must not be
edited, as here; but what a user may change must not be edited in place either, because
the twin has several front ends and, with Chapter 15, several users. A change goes
through the command layer that Chapters 5, 6 and 15 share, `twin2-commands`, so that it
is checked against the user's role, logged, and the same on every client: the tab's mean
cycle time is a field that an engineer may change, and a change becomes a
`SetCycleTime` command. Pausing is the same. The workbench's run controls send `Pause`
and `Resume`, which write the line entity's `RunState`, as Volume 2, Chapter 1 asks,
never `SimState`.

Refactoring 1 of Volume 2's twin makes this clean: `TwinModelPlugin` registers the
model's types without running the simulation, so the inspector works the same on a
client of Chapter 15, whose world has the model and never its tick. There the components
are replicas that the next update overwrites, and read-only is the only honest way to
show them.

The **developer tab** holds the world inspector, behind the `dev-tools` feature of
`twin2-workbench` and `twin2-studio`; Chapter 6 bundles it with the console and the
remote tools. It is the tab to open when a station behaves strangely.

## When not to use a reflection inspector

**Operator interfaces.** An inspector shows every field with its Rust name and lets the
user change any of them, in any order, at any time. Operators need a few values, in
their own words and units, with limits, confirmations and permissions. Build them a
purpose-made panel with Feathers (Volume 1, Chapter 21) or egui (Volume 1, Chapter 23),
and keep the inspector for the people who wrote the model.

**Anything that writes to real equipment.** The generic editor writes values no one
meant in three ways: every frame of a drag, every keystroke of a typed number, and a
clamp applied to a value that was only shown. Each is harmless for a simulation and
unacceptable for a heater, a press or a robot (Volume 2, Chapters 6, 13 and 19).
Commands to equipment go through purpose-built controls, with an explicit "apply".

**Remote or headless inspection.** A twin on a gateway has no window; BRP (Volume 1,
Chapter 17) and the tools of Chapter 6 inspect it from outside, with no egui in the
application.

**Three fields of one component.** Volume 1, Chapter 23's hand-built panel is shorter
than the options, registrations and widgets it would take to make a generic inspector
show the same three fields well.

**Large worlds.** A world inspector lays out a header for every root entity in every
frame, most of the frame at ten thousand entities. A filtered list, or a table that
draws only its visible rows, scales.

## Common pitfalls

- **The application panics at startup.** The quick plugins need `EguiPlugin`, added
  before them; they do not add it.
- **A type does not appear, or appears by name only.** It does not derive `Reflect`.
  `#[reflect(Component)]` is not needed for the inspector, but it is for scenes, BRP and
  Volume 1's function.
- **Limits are ignored.** The options' type does not match the field's:
  `NumberOptions<f64>` on an `f32`, or options for `Option<T>` given as `T`'s. Write the
  number type.
- **A value changes when you only look at it.** Limits clamp a value outside them as
  soon as the crate's number widget draws it. Widen the limits, or give the type a
  widget with `clamp_existing_to_range(false)`.
- **A typed number passes through other values.** The crate's number widget applies
  every keystroke. For values that go to devices, use a widget with
  `update_while_editing(false)`.
- **The frame rate drops with the world inspector open.** It lays out every root entity.
  Search, filter, or show one entity.
- **A relationship breaks.** The target side, such as `Children`, is an editable list;
  the hooks that keep both sides in sync do not run when it is edited. Mark it read-only.
- **The inspector ships.** Put it behind a cargo feature, not a runtime switch.

## Summary

- `bevy-inspector-egui` walks the type registry like Volume 1, Chapter 15's function and
  draws an egui widget for every field. Widgets are type data, `InspectorEguiImpl`,
  looked up per type; structs, enums and lists are laid out by shape and walked
  recursively.
- The `quick` plugins add a window each for the world, a resource, a state, the assets
  of a type, or the entities matching a filter. They need `EguiPlugin`, draw into the
  primary egui context, take a run condition, and belong behind a cargo feature.
- The `bevy_inspector` functions take `&mut World` in an exclusive system, and
  `RestrictedWorldView` splits the world between the value being edited and the widgets.
- The inspector bypasses change detection and calls `set_changed` only when a widget
  reports a change. Measured with `egui_kittest`: no change in 120 frames of showing, one
  per frame of a drag, and, with the crate's number widget, one per keystroke, including
  clamped intermediate values.
- A panel of your own uses the same pieces and, with type data of your own, decides
  which components to show and edit; immutable components, including relationships, are
  read-only by Bevy's rules.
- Options come from `#[derive(InspectorOptions)]` or from the registry at startup, which
  keeps the model free of interface dependencies. Their type must match the field's.
- A widget of your own, an `InspectorPrimitive`, gives a domain type its unit, its limits
  and the editing rules a device needs.
- The cost is proportional to what is drawn: constant for one entity, linear in the root
  entities for the world inspector, linear in the elements of an expanded list.
- Reflection shows data: not unregistered types, not methods, not names behind read-only
  entity references. A tool needs the inspector and a domain view.

## Exercises

1. **A hierarchy and several machines.** Replace the click selection of
   `ch01_station_inspector` with the crate's entity tree, and let the user select both
   machines to edit what they share.
   *Hint:* `bevy_inspector::hierarchy::hierarchy_ui(world, ui, &mut selected)` with a
   `SelectedEntities` kept in a `Local`; for more than one entity,
   `ui_for_entities_shared_components(world, selected.as_slice(), ui)`.

2. **Read-only by derive.** Define a component in an example with
   `#[reflect(Component, ReadOnly)]`, spawn it on the oven, and check that the panel
   shows it read-only without any call to `register_type_data`.
   *Hint:* the derive looks for a type named `ReflectReadOnly` in scope; import it from
   `ch01_inspectors::panel`. `MODEL_CRATE` decides whether the panel shows the component
   at all.

3. **Apply, then write.** Make setpoints go to the model only when the user presses an
   "Apply" button next to the field, and show the pending value until then.
   *Hint:* keep the draft in egui's memory under the widget's `id` (`ui.data_mut`), and
   return `true` from `ui` only on the button's click. Add a test in the style of
   `tests/inspector.rs` that clicks the button with `get_by_label`.

4. **A list that scales.** Spawn ten thousand parts and show them with a searchable,
   filtered list of your own that lays out only the visible rows. Measure it the way
   `ch01_inspector_cost` does.
   *Hint:* collect the entities `With<Part>` once per frame, then use
   `egui::ScrollArea::show_rows`, which calls you only for the rows on screen, and
   `ui_for_entity` for the one the user opens.

5. **Who changed it?** Enable Bevy's `track_location` feature for the chapter's crate,
   right-click the `MachineState` header in the world inspector, and find the system
   that wrote it last.
   *Hint:* add `track_location = ["bevy/track_location"]` to the crate's features and
   run with `--features track_location`; the crate shows "Last change:" in the header's
   context menu only when the component's `changed_by()` has a location. Expect Bevy to
   recompile for the new feature set.
