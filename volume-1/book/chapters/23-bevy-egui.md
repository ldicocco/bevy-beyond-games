# Chapter 23 · Immediate-Mode UI with bevy_egui

Chapter 21 built user interfaces the Bevy way: a tree of UI entities that you create
once and then update. That model is excellent for a product's main interface, but
many tool UIs have a different shape. An inspector for a simulation has dozens of
numeric fields that mirror data which changes all the time; a debugging panel appears
for a day and disappears again; a parameter sweep needs a table and a plot *now*, not
after a careful design pass. For this kind of work, a large part of the Rust
ecosystem uses **egui**, an *immediate-mode* GUI library, and **bevy_egui**, the crate
that embeds it into Bevy.

If you maintain a Bevy-based tool, you have probably met both its charm and its
traps. The charm: a slider bound to a resource is one line of code. The trap: that
same line can silently mark the resource as changed in every frame, so a system that
waits for `is_changed()` fires continuously. This chapter explains why that happens
and how to avoid it, together with everything else you need to build serious tool UIs
with egui next to a 3D view.

**In this chapter you will learn:**

- what immediate-mode UI is, how it differs from bevy_ui's retained model, and when
  egui is the better choice for a tool;
- how bevy_egui fits into a Bevy 0.20 app: `EguiPlugin`, `EguiContexts`, the
  `EguiPrimaryContextPass` schedule, and the version situation right after the 0.20
  release;
- how to lay out panels and windows (with egui 0.36's new `Panel` API) and use
  sliders, drag values, checkboxes, text fields, tables and plots;
- how to read and write ECS resources and components from egui systems;
- why a `ResMut` in an egui system is "changed" every frame, and three ways to fix it;
- how to share the mouse and keyboard between egui, Bevy picking and your own camera
  controls, and how to fit a 3D viewport into the space the panels leave free.

## Two ways to build a UI

A **retained-mode** UI, like bevy_ui or the DOM of a web page, is a data structure:
you create widgets, they persist, and you change their properties when your data
changes. The UI and your data are two copies of the truth, and keeping them in sync is
your job. That is what Chapter 21's binding patterns were about.

An **immediate-mode** UI has no persistent widgets. Every frame, a function of yours
*describes* the whole UI from the current data, and the library lays it out, draws it
and tells you, through the return values, what the user did:

```rust
// Runs every frame. `value` is your data; there is no widget object to update.
if ui.add(egui::Slider::new(&mut value, 0.0..=10.0)).changed() {
    println!("the user moved the slider to {value}");
}
```

The slider is not "bound" to `value`; it simply reads `value` this frame, draws
itself, and writes `value` if the user dragged it. Next frame the function runs again
with whatever `value` is then. If a simulation changed it in the meantime, the slider
shows the new value; there is nothing to synchronize because there is only one copy
of the truth.

egui does keep *some* state between frames: the position of windows, scroll offsets,
which collapsing headers are open, the cursor in a text field, the column widths of a
grid. It stores this in its own memory, keyed by widget IDs derived from labels and
explicit `id` arguments. That is why two windows with the same title fight over one
position, and why a `Grid` or `Plot` takes an ID string.

The trade-offs, from a tool builder's point of view:

| | egui (immediate) | bevy_ui (retained) |
|---|---|---|
| Showing live data | trivial: draw what is there | update nodes on change |
| Many numeric fields, tables, plots | built in, compact code | more code, fewer ready widgets |
| UI as ECS data (queries, observers, BSN, reflection) | no, it is a library | yes, UI nodes are entities |
| Styling and layout control | themes, limited layout | full flexbox and grid, any look |
| CPU cost | rebuilds and tessellates every frame | only changed nodes |
| Typical use | inspectors, debug panels, internal tools | product UI, dashboards, HUDs |

For the reader of this book, a reasonable rule is: **egui for the engineer, bevy_ui
for the end user.** An inspector that exposes every component of a geometric-algebra
object, a panel that tunes solver parameters, a plot of a residual: egui. The polished
operator screen of a digital twin (Chapter 27): bevy_ui and Feathers. Nothing stops you
from using both in one application, and bevy_egui supports that explicitly.

## bevy_egui for Bevy 0.20

bevy_egui is a third-party crate, released separately from Bevy, and each release
line supports exactly one Bevy version. For Bevy 0.20 that is the 0.43 line, built on
egui 0.36; it followed Bevy's release within days, after release candidates during
Bevy's own release-candidate phase. The course's crate `code/crates/egui-tools` uses
it like this:

```toml
[package]
name = "egui-tools"
description = "Immediate-mode tool UIs with bevy_egui (Chapter 23)"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
bevy = { workspace = true }
# bevy_egui 0.43 is the release line for Bevy 0.20. egui_plot must use the same
# egui version (0.36) as bevy_egui: that is egui_plot 0.37, not the newer 0.38,
# which is on egui 0.37.
bevy_egui = "0.43.1"
egui_plot = "0.37.0"

[features]
# Only used by the course tooling (tools/screenshot.py).
screenshots = ["bevy/bevy_ci_testing"]
```

Plotting comes from `egui_plot`, which follows each egui release with one of its own,
numbered one ahead: `egui_plot` 0.37 depends on egui 0.36, the same version as
bevy_egui, which is what matters (two egui versions in one build would be two
incompatible libraries). `egui_plot` 0.38, released on 19 October 2026, is on egui
0.37, which bevy_egui 0.43 does not use; `cargo add egui_plot` picks it all the same,
so give the version, as the manifest does. The popular
reflection-based `bevy-inspector-egui` had no release for Bevy 0.20 when this chapter
was written (its 0.37 targets Bevy 0.19 and bevy_egui 0.40), so this chapter builds
inspectors by hand. That turns out to be a good way to understand what such an
inspector does, and Volume 3 starts from the inspector you build here.

> [!NOTE]
> **Changed in egui 0.36:** `SidePanel` and `TopBottomPanel` are gone. Panels are
> created with `egui::Panel::left(id)`, `right`, `top` and `bottom`, and are shown
> *inside a `Ui`* (`.show(&mut ui, ...)`), not on the `Context`. Windows still take the
> context: `egui::Window::new("Title").show(ctx, ...)`. Most egui examples on the web
> use the old types.

bevy_egui's default features are worth knowing: `render` (draw egui with Bevy's
renderer), `picking` (cooperate with `bevy_picking`, see below), `bevy_ui` (control the
draw order relative to bevy_ui), `default_fonts` (egui's built-in fonts, independent of
Bevy's text system), `manage_clipboard` (copy and paste in egui text fields through the
operating system clipboard, independent of Bevy's own `Clipboard` resource discussed in
Chapter 26) and `open_url`.

## Hello, egui

The smallest useful program shows a spinning cube and an egui window that controls it.
It is `code/crates/egui-tools/src/bin/ch23_hello_egui.rs`; run it with
`cargo run -p egui-tools --bin ch23_hello_egui`.

```rust
fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(EguiPlugin::default())
        .init_resource::<SpinSpeed>()
        .add_systems(Startup, setup)
        .add_systems(Update, spin)
        // UI systems go into the schedule that bevy_egui runs for the
        // primary egui context, once per frame, inside `PostUpdate`.
        .add_systems(EguiPrimaryContextPass, controls)
        .run();
}
```

```rust
fn controls(
    mut contexts: EguiContexts,
    mut speed: ResMut<SpinSpeed>,
    cubes: Query<&Transform, With<Spinner>>,
) -> Result {
    // `ctx_mut` fails if there is no primary context (e.g. no camera). With `?`
    // the error goes to Bevy's error handler, which panics by default.
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("Spinner").show(ctx, |ui| {
        ui.add(egui::Slider::new(&mut speed.0, -5.0..=5.0).text("rad/s"));
        if ui.button("Stop").clicked() {
            speed.0 = 0.0;
        }
        for transform in &cubes {
            let (yaw, _, _) = transform.rotation.to_euler(EulerRot::YXZ);
            ui.label(format!("current angle: {:6.1} deg", yaw.to_degrees()));
        }
    });
    Ok(())
}
```

![A minimal bevy_egui program: an egui window with a slider that controls a resource and a label that shows a component.](../images/screens/ch23_hello_egui.png)

Three things happen behind these few lines.

**A context per camera.** egui's central object is the `egui::Context`. bevy_egui
stores one in an `EguiContext` component on a camera entity: by default, the first
camera you spawn gets a `PrimaryEguiContext` (controlled by
`EguiGlobalSettings::auto_create_primary_context`). The context renders on top of what
that camera renders, in that camera's viewport. `EguiContexts` is a system parameter
that finds the primary context; `ctx_mut()` returns a `Result`, because there may be
none (in an app without a camera, for example) or more than one. Inside
`EguiPrimaryContextPass` there is always one, since bevy_egui runs that schedule only
for the primary context. Returning `Result` from the system (Chapter 14) lets you
write `?`, but that does not make a failure harmless: the error goes to the fallback
error handler, which panics by default.

**A schedule for UI code.** Your UI systems go into `EguiPrimaryContextPass`, a
schedule that bevy_egui runs once per frame *inside* its own system in `PostUpdate`:
it starts an egui pass with this frame's input, runs your schedule, ends the pass and
keeps the output for rendering. egui needs the pass bracket because it may run your UI
code more than once per frame ("multi-pass"): a `Grid` that does not yet know its
column widths can request a discard, and the pass is repeated before anything is shown.
Code in `Update` runs outside that bracket. Older tutorials put UI systems in `Update`
and call a `ctx_mut()` that returns the context directly; with current bevy_egui, UI
code belongs in the context's pass schedule.

**Ordinary systems.** Apart from their schedule, UI systems are normal Bevy systems:
`controls` reads a query and writes a resource. The UI is not stored anywhere; next
frame `controls` runs again and draws the window again from the current data. Because
the cube's angle changes every frame, the label is live without any extra code.

Notice the slider: `egui::Slider::new(&mut speed.0, ...)`. It works fine here, because
the `spin` system reads the speed every frame anyway. Keep this line in mind; it is the
subject of a later section.

## Panels, windows and widgets

An egui UI is built from *containers* and *widgets*. The top-level containers are:

- **Panels** stick to an edge of the screen and take space away from what is left:
  `egui::Panel::left("inspector")`, `right`, `top`, `bottom`, plus `CentralPanel`
  for the remainder. Add side panels first, the central panel last. Since egui 0.36,
  panels are shown inside a `Ui`; for top-level panels you create a `Ui` that covers the
  whole window:

  ```rust
  let mut root = egui::Ui::new(
      ctx.clone(),
      "root".into(),
      egui::UiBuilder::new()
          .layer_id(egui::LayerId::background())
          .max_rect(ctx.viewport_rect()),
  );
  egui::Panel::left("inspector").show(&mut root, |ui| { /* widgets */ });
  ```

- **Windows** float above the panels and can be moved, resized and collapsed:
  `egui::Window::new("Title").show(ctx, |ui| ...)`. Options include
  `.default_pos(...)`, `.resizable(...)`, `.open(&mut bool)` for a close button, and
  `.anchor(...)` to pin a window to a corner.

Inside a container, the `Ui` lays widgets out top to bottom; `ui.horizontal(...)`
switches to a row, `egui::CollapsingHeader` makes a foldable section, `ui.separator()`
draws a line. The widgets you need for inspectors:

| Widget | Code | Use for |
|---|---|---|
| label | `ui.label("text")`, `ui.monospace(..)`, `ui.heading(..)` | read-only values |
| button | `if ui.button("Reset").clicked() { .. }` | actions |
| checkbox | `ui.checkbox(&mut flag, "label")` | booleans |
| slider | `ui.add(egui::Slider::new(&mut x, 0.0..=1.0).text("gain"))` | bounded numbers |
| drag value | `ui.add(egui::DragValue::new(&mut x).speed(0.01))` | unbounded numbers, vector components |
| text field | `ui.text_edit_singleline(&mut string)` | names, labels |
| grid | `egui::Grid::new("id").striped(true).show(ui, ..)` | tables (call `ui.end_row()`) |
| plot | `egui_plot::Plot::new("id").show(ui, ..)` | time series, curves |

Every widget call returns an `egui::Response` that describes what happened to it this
frame: `clicked()`, `changed()` (the value was edited), `hovered()`, `dragged()`,
`lost_focus()`, and so on. Responses are how immediate mode reports events; you will
use `changed()` to fix the change-detection pitfall.

## Reading and writing ECS data

Because UI systems are ordinary systems, an inspector is just a system with the right
queries. To display data, take `Res<T>` and `Query<&T>`; to edit it, `ResMut<T>` and
`Query<&mut T>`. There is no reflection, no binding layer and no message passing:

```rust
fn inspector(mut contexts: EguiContexts, mut bodies: Query<(&Name, &mut Velocity)>) -> Result {
    egui::Window::new("Bodies").show(contexts.ctx_mut()?, |ui| {
        for (name, mut velocity) in &mut bodies {
            ui.horizontal(|ui| {
                ui.label(name.as_str());
                ui.add(egui::DragValue::new(&mut velocity.0.x));
            });
        }
    });
    Ok(())
}
```

This is the attraction of egui in Bevy: any query is an inspector away. It is also
exactly the code that contains the trap.

## The change-detection pitfall

Here is a situation from a real tool. A geometric-algebra
visualizer has an egui panel with drag values for the components of a multivector,
stored in a `ResMut`. A system in `Update` rebuilds a mesh whenever those components
change:

```rust
fn rebuild_when_changed(mv: Res<Multivector>, /* ... */) {
    if mv.is_changed() {
        // expensive: regenerate geometry, recompute derived quantities
    }
}
```

The rebuild ran in **every frame**, even when nobody touched the panel.

The cause is the combination of two things you already know. From Chapter 5:
`ResMut<T>` (and `Mut<T>` for components) set the change tick in `DerefMut`, whether
or not you then actually modify anything. `&mut res.field` is a `DerefMut`. And from
immediate mode: the UI function runs every frame, so every frame it hands
`&mut res.field` to a widget. The widget usually does not write, but the tick has
already been set. Because the UI pass runs in `PostUpdate`, the next frame's `Update`
sees a resource that "changed since the last run", every time.

![The pitfall over one frame: the egui pass in PostUpdate dereferences the resource mutably, which sets its change tick; the next frame's Update system sees a change.](../images/ch23-egui-frame.svg)

The `ch23_change_detection` binary makes the problem visible. It edits three resources
with three sliders and counts, in `Update`, how often each one looks changed:

```rust
#[derive(Resource, Clone, Copy, PartialEq)]
struct NaiveGain(f32);

#[derive(Resource, Clone, Copy, PartialEq)]
struct CopyGain(f32);

#[derive(Resource, Clone, Copy, PartialEq)]
struct BypassGain(f32);
```

The naive slider is the one-liner from the hello example:

```rust
// Naive: `&mut naive.0` goes through `ResMut`'s `DerefMut`, which sets
// the change tick unconditionally. egui runs every frame, so the
// resource is "changed" every frame, even if the slider never moves.
ui.add(egui::Slider::new(&mut naive.0, 0.0..=10.0).text("naive ResMut"));
```

Run unattended for 120 frames, without anyone touching a slider, it prints:

```text
120 frames, no slider touched:
  NaiveGain.is_changed()   true in 120 of 120 frames
  NaiveGain != Local copy  true in   1 of 120 frames
  CopyGain.is_changed()    true in   1 of 120 frames
  BypassGain.is_changed()  true in   1 of 120 frames
```

The single "change" of the other rows is the first frame, in which the resources were
inserted: a newly added resource counts as changed for a system's first run.

![The change-detection lab after two seconds: the naive resource looks changed in every frame, the three fixed variants only once.](../images/screens/ch23_change_detection.png)

There are three fixes. Two of them are on the *writer's* side, the egui system; one is
on the *reader's* side.

### Fix 1: edit a copy, write back if different

Read the value (reading through `Deref` does not set the tick), let the widget edit a
local copy, and write it back with `set_if_neq`, which compares first and only then
dereferences mutably:

```rust
// Fix 1: edit a copy; write back only if the value really differs.
// Reading through `ResMut` (`Deref`, not `DerefMut`) does not flag it.
let mut value = *copy;
ui.add(egui::Slider::new(&mut value.0, 0.0..=10.0).text("copy + set_if_neq"));
copy.set_if_neq(value);
```

This is the most general pattern. It works for any `Copy` or `Clone + PartialEq` type,
for a whole struct as well as for a single field, for components (`Mut<T>` has
`set_if_neq` too) and for several widgets that edit the same value. For non-`Copy`
types, clone, edit, and compare: `if edited != *res { *res = edited; }`. The cost is a
copy and a comparison per frame, which is negligible for inspector-sized data.

### Fix 2: bypass change detection, flag real edits

egui tells you when the user changed a value: `Response::changed()`. So let the widget
write through a reference that does not set the tick, and set it yourself when egui
reports an edit:

```rust
// Fix 2: let the widget write without change detection, and flag the
// change ourselves when egui reports that the user changed the value.
let response = ui.add(
    egui::Slider::new(&mut bypass.bypass_change_detection().0, 0.0..=10.0)
        .text("bypass + set_changed"),
);
if response.changed() {
    bypass.set_changed();
}
```

`bypass_change_detection()` returns a plain `&mut T` without touching the tick, and
`set_changed()` sets it explicitly. This avoids the copy, which matters if the value is
large (a whole mesh description, a long vector), and it trusts egui's own notion of
"changed", which is exactly "the user did something". It needs the response of every
widget that edits the value, so it is a little more code when many widgets share one
resource.

### Fix 3: compare on the reader's side

If you cannot change the writer, for instance because the egui code is in a plugin you
do not own, make the reader compare *contents* instead of ticks. A `Local<T>` remembers
the last value the system reacted to:

```rust
fn count_changes(
    naive: Res<NaiveGain>,
    copy: Res<CopyGain>,
    bypass: Res<BypassGain>,
    mut counts: ResMut<ChangeCounts>,
    // The consumer-side workaround: remember the last value we reacted to.
    mut last_naive: Local<Option<NaiveGain>>,
) {
    counts.frames += 1;
    counts.naive += u32::from(naive.is_changed());
    if *last_naive != Some(*naive) {
        *last_naive = Some(*naive);
        counts.naive_compared += 1;
    }
    counts.copy += u32::from(copy.is_changed());
    counts.bypass += u32::from(bypass.is_changed());
    if counts.frames == 120 {
        let frames = counts.frames;
        println!("{frames} frames, no slider touched:");
        println!(
            "  NaiveGain.is_changed()   true in {:3} of {frames} frames",
            counts.naive
        );
        println!(
            "  NaiveGain != Local copy  true in {:3} of {frames} frames",
            counts.naive_compared
        );
        println!(
            "  CopyGain.is_changed()    true in {:3} of {frames} frames",
            counts.copy
        );
        println!(
            "  BypassGain.is_changed()  true in {:3} of {frames} frames",
            counts.bypass
        );
    }
}
```

In this program, the `naive_compared` counter does that for `NaiveGain`, and it stays at
1. This is the fix the original tool used, and it works. It has two drawbacks
compared with fixing the writer: every consumer has to repeat it, and the resource still
*looks* changed to everything else in the app. That includes `Changed<T>` filters you
add later, `resource_changed::<T>` run conditions (Chapter 6), and the settings plugin
of Chapter 26, which saves settings that changed since the last save. Fix the writer
when you can; compare on the reader's side when you must.

> [!IMPORTANT]
> The rule of thumb for egui systems: never pass `&mut res.field` or
> `&mut component.field` straight to a widget if anything in your app relies on change
> detection for that type. Either edit a copy and `set_if_neq` it back, or bypass and
> `set_changed()` on `response.changed()`. And if a UI only *displays* something, take
> `Res<T>` or `&T`, not the mutable version.

## Putting it together: a GA inspector

The main example of this chapter is a small inspector for a geometric-algebra scene: a
vector `a`, a plane given as a bivector `B`, and what follows from them: the projection
of `a` onto the plane, the rejection from it, the reflection in it, and `a` rotated in
the plane by a rotor `R = exp(-B t/2)`. It is
`code/crates/egui-tools/src/bin/ch23_ga_inspector.rs`; run it with
`cargo run -p egui-tools --bin ch23_ga_inspector`.

![The GA inspector: an egui toolbar, inspector panel and plot around a 3D viewport; a window with derived quantities; the plane B in blue, the vector a in white, its projection (blue), rejection (green) and rotated copy (yellow).](../images/screens/ch23_ga_inspector.png)

The window combines everything in this chapter: a toolbar, a side panel with drag
values and sliders, a window with a table, a bottom panel with a live plot, a 3D view
fitted between the panels, a sphere at the tip of `a` that you can drag with the mouse,
and a camera you orbit with the right mouse button.

### The data

The scene data are two components and two resources:

```rust
/// The vector `a`. It lives on the draggable tip entity.
#[derive(Component, Clone, Copy, PartialEq)]
struct VectorA(Vec3);

/// The plane element `B`. It lives on the translucent plane entity.
#[derive(Component, Clone, Copy, PartialEq)]
struct PlaneB(Bivector);

/// The rotor `R = exp(-B angle / 2)` applied to `a`.
#[derive(Resource, Clone, Copy, PartialEq)]
struct Rotor {
    angle_deg: f32,
    speed_deg: f32,
    running: bool,
}

/// Which derived vectors to draw.
#[derive(Resource, Clone, Copy, PartialEq)]
struct Display {
    projection: bool,
    rejection: bool,
    reflection: bool,
    rotated: bool,
}
```

The geometric algebra is deliberately small and lives in the crate's library,
`code/crates/egui-tools/src/ga.rs`. A bivector in 3D has three components on the basis
planes `e23`, `e31`, `e12`, and is the dual of its normal vector (`B = I n` with the
pseudoscalar `I = e123`), which makes the derived quantities short:

```rust
/// The projection of `a` onto the plane `B`: `(a . B) B^-1`.
pub fn project(a: Vec3, b: Bivector) -> Vec3 {
    let n = b.dual().normalize_or_zero();
    a - a.dot(n) * n
}

/// The rejection of `a` from the plane `B`: `(a ^ B) B^-1`.
pub fn reject(a: Vec3, b: Bivector) -> Vec3 {
    let n = b.dual().normalize_or_zero();
    a.dot(n) * n
}

/// The reflection of `a` in the plane `B`: `-n a n` for the unit normal `n`.
pub fn reflect(a: Vec3, b: Bivector) -> Vec3 {
    project(a, b) - reject(a, b)
}

/// Rotates `a` by `angle` in the plane `B`: `R a ~R` with `R = exp(-B angle / 2)`.
/// The rotor acts like the quaternion that rotates about the dual axis.
pub fn rotate(a: Vec3, b: Bivector, angle: f32) -> Vec3 {
    let axis = b.dual().normalize_or_zero();
    if axis == Vec3::ZERO {
        return a;
    }
    Quat::from_axis_angle(axis, angle) * a
}
```

### Two cameras: one for the scene, one for egui

By default, bevy_egui puts its context on the first camera. Here that would be the 3D
camera, and that is a problem: the example wants to shrink the 3D camera's viewport to
the area between the panels, and the egui context renders inside the viewport of its
camera, so the panels would shrink with it. The solution is a dedicated UI camera:

```rust
fn setup(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // By default bevy_egui attaches its context to the first camera. We want a
    // dedicated UI camera instead, so the 3D camera can get a smaller viewport.
    egui_settings.auto_create_primary_context = false;
    commands.spawn((WorldCamera, Camera3d::default(), Transform::default()));
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(), // render no world entities, only egui
        Camera {
            order: 1, // after (on top of) the 3D camera
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
```

The UI camera renders after the 3D camera (`order: 1`) and sees no world entities
(`RenderLayers::none()`). Its two clear-color settings work at two levels: it clears
the intermediate texture it draws into to transparent (`clear_color`), and when it
writes that texture to the window it does not clear what the 3D camera drew (the
`ClearColorConfig::None` in `output_mode`) but blends egui on top. The
`PrimaryEguiContext` marker makes it the home of the primary context; it brings the
other components it needs through required components (Chapter 2).

### Editing components and resources

The UI system has the usual shape: the egui context, the queries and resources it
edits, and the camera whose viewport it adjusts. Here is the inspector panel, which
applies Fix 1 to components:

```rust
// Components: same pattern. Copy, edit the copy, write back if different.
let mut label = name.as_str().to_string();
ui.horizontal(|ui| {
    ui.label("name");
    ui.text_edit_singleline(&mut label);
});
if label != name.as_str() {
    name.set(label);
}
let mut a = vector.0;
egui::CollapsingHeader::new("vector a")
    .default_open(true)
    .show(ui, |ui| {
        for (axis, value) in ["e1", "e2", "e3"].into_iter().zip(a.as_mut())
        {
            ui.add(
                egui::DragValue::new(value)
                    .speed(0.01)
                    .prefix(format!("{axis}: ")),
            );
        }
    });
vector.set_if_neq(VectorA(a));

let mut b = plane.0;
egui::CollapsingHeader::new("bivector B")
    .default_open(true)
    .show(ui, |ui| {
        for (label, value) in [
            ("e23", &mut b.e23),
            ("e31", &mut b.e31),
            ("e12", &mut b.e12),
        ] {
            ui.add(
                egui::DragValue::new(value)
                    .speed(0.01)
                    .prefix(format!("{label}: ")),
            );
        }
        if ui.button("normalize").clicked() {
            let n = b.dual().normalize_or(Vec3::Z);
            b = Bivector {
                e23: n.x,
                e31: n.y,
                e12: n.z,
            };
        }
    });
plane.set_if_neq(PlaneB(b));
```

Each section copies the component, lets the widgets edit the copy, and writes it back
with `set_if_neq`. The text field does the same with `Name`: it compares the edited
string with the current name and calls `Name::set` only if they differ. The toolbar's
checkboxes and the rotor's sliders use the same pattern on the `Display` and `Rotor`
resources.

The proof that it works is in the toolbar: a system in `Update` re-orients the plane
mesh only when `PlaneB` changed, and counts how often it did:

```rust
/// Runs its body only when `PlaneB` changed. With a careless egui system this
/// would be every frame; the counter shows in the UI.
fn orient_plane(
    mut planes: Query<(&PlaneB, &mut Transform), Changed<PlaneB>>,
    mut updates: ResMut<PlaneUpdates>,
) {
    for (plane, mut transform) in &mut planes {
        let normal = plane.0.dual().normalize_or(Vec3::Z);
        transform.rotation = Quat::from_rotation_arc(Vec3::Z, normal);
        // A bivector's magnitude is an area: scale the square's side by its root.
        transform.scale = Vec3::splat(1.6 * plane.0.norm().sqrt().max(0.05));
        updates.0 += 1;
    }
}
```

In the screenshot, after 150 frames, the toolbar reads `Changed<PlaneB> has fired 1
time(s)`: once for the initial spawn, never again, although the inspector panel shows
`PlaneB` with three drag values in every frame. With `ui.add(DragValue::new(&mut
plane.0.e23))` instead, the counter would climb by one every frame.

Immediate mode shows its strength in the other direction. Drag the white sphere in the
3D view, and the drag values for `a` follow the sphere without a single line of
synchronization code: the panel simply draws the current component every frame.

### A table

The "Derived quantities" window is an `egui::Grid`, egui's table layout. Each cell is
an ordinary widget; `end_row()` ends a row; `striped(true)` alternates the row
background:

```rust
let (a, b) = (vector.0, plane.0);
egui::Window::new("Derived quantities")
    // Pinned to the top-right corner (an anchored window cannot be dragged).
    .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 44.0))
    .show(ctx, |ui| {
        egui::Grid::new("quantities")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                let angle =
                    (ga::reject(a, b).length() / a.length()).asin().to_degrees();
                let rows = [
                    ("|a|", format!("{:.3}", a.length())),
                    ("|B|", format!("{:.3}", b.norm())),
                    ("a . B", fmt_vec(ga::inner(a, b))),
                    ("a ^ B", format!("{:.3} e123", ga::outer(a, b))),
                    ("projection", fmt_vec(ga::project(a, b))),
                    ("rejection", fmt_vec(ga::reject(a, b))),
                    ("angle(a, B)", format!("{angle:.1} deg")),
                ];
                for (quantity, value) in rows {
                    ui.label(quantity);
                    ui.monospace(value);
                    ui.end_row();
                }
            });
    });
```

The window is *anchored* to the top-right corner. An anchored window cannot be dragged,
but it never ends up covering the inspector, whatever the window size. For larger
tables, with sortable columns and thousands of rows, the `egui_extras` crate provides a
`TableBuilder` that only lays out visible rows.

### A plot

The bottom panel plots the three components of `R a ~R` over the last six seconds.
`advance_rotor` appends one sample per frame to a `History` ring buffer, and the plot
turns it into three lines:

```rust
egui::Panel::bottom("plot")
    .default_size(190.0)
    .show(&mut root, |ui| {
        ui.label("components of R a ~R over the last seconds");
        let series = |i: usize| -> PlotPoints {
            history.0.iter().map(|s| [s[0], s[i]]).collect()
        };
        Plot::new("rotated")
            .legend(Legend::default())
            .include_y(-2.0)
            .include_y(2.0)
            .allow_scroll(false)
            .show(ui, |plot| {
                plot.line(
                    Line::new("e1", series(1))
                        .color(egui::Color32::from_rgb(230, 90, 90)),
                );
                plot.line(
                    Line::new("e2", series(2))
                        .color(egui::Color32::from_rgb(90, 200, 110)),
                );
                plot.line(
                    Line::new("e3", series(3))
                        .color(egui::Color32::from_rgb(90, 140, 240)),
                );
            });
    });
```

`Line::new` takes a name (for the legend) and a `PlotPoints`, which can be collected
from an iterator of `[f64; 2]`. The plot handles axes, grid, legend, zoom and pan by
itself. It is rebuilt every frame from the history; for a few thousand points that is
cheap. If you only need a quick curve and do not want another dependency, egui's
`Painter` can draw line segments directly into any rectangle of a `Ui`; Chapter 19's
gizmo plots are the alternative inside the 3D scene.

### Fitting the 3D view between the panels

After the panels have taken their space, the `root` `Ui` knows what is left. The system
converts that rectangle from egui *points* (logical pixels) to *physical* pixels and
makes it the 3D camera's viewport:

```rust
// Whatever the panels left free is the 3D viewport (egui points -> pixels).
let free = root.available_rect_before_wrap();
let scale = ctx.pixels_per_point();
let viewport = Viewport {
    physical_position: UVec2::new(
        (free.min.x * scale) as u32,
        (free.min.y * scale) as u32,
    ),
    physical_size: UVec2::new(
        (free.width() * scale) as u32,
        (free.height() * scale) as u32,
    ),
    ..default()
};
if camera
    .viewport
    .as_ref()
    .map(|v| (v.physical_position, v.physical_size))
    != Some((viewport.physical_position, viewport.physical_size))
{
    camera.viewport = Some(viewport);
}
```

`pixels_per_point` is the window's scale factor multiplied by egui's zoom factor, so
the conversion is right on HiDPI screens and when the user zooms egui. As in Chapter
18, the viewport is written only when it differs, so `Camera` does not look changed in
every frame. The result: the scene stays centered in the visible area, and resizing a
panel resizes the 3D view.

## Who gets the mouse?

An egui panel is drawn on top of the 3D view, but Bevy's input resources do not know
that. Without care, dragging a slider also orbits the camera, scrolling a list zooms the
scene, and pressing Space in a text field toggles the animation. bevy_egui offers three
tools.

**Asking egui.** After each pass, bevy_egui writes the `EguiWantsInput` resource:
`is_pointer_over_area()`, `wants_pointer_input()`, `is_using_pointer()`,
`wants_keyboard_input()`, `is_popup_open()`, and the combinations
`wants_any_pointer_input()` and `wants_any_keyboard_input()`. The matching run
conditions make it a one-liner to keep your systems quiet while egui is busy:

```rust
// Camera control must not react while egui uses the mouse
// (dragging a slider), and the shortcut must not fire while you
// type into a text field.
orbit_camera.run_if(not(egui_wants_any_pointer_input)),
toggle_rotation.run_if(not(egui_wants_any_keyboard_input)),
```

The resource is written in `PostUpdate`, so systems in the next frame's `Update` see
the state of the previous frame. That one-frame delay is invisible in practice. A drag
that started *outside* egui is not interrupted when the pointer moves over a panel
(`wants_pointer_input` stays false), which is what users expect.

There is a gap, though, and the inspector shows it. egui counts the pointer as being
over egui above its own areas (the "Derived quantities" window, menus, popups) and
above panels placed in the root `Ui` that egui's `Context::run_ui` provides. bevy_egui
does not hand that root `Ui` to your systems, so the inspector's panels live in a
background `Ui` of its own, and above them `EguiWantsInput` reports only what egui is
actively using. Dragging a slider is caught, but scrolling over a panel still zooms
the scene. If that matters, also check that the cursor is inside the 3D viewport
before you zoom.

**Picking cooperation.** With the default `picking` feature, bevy_egui is also a
picking backend: while egui wants the pointer, it reports a hit on the egui camera's
entity, with an order just above the camera's own (0.6 above it by default, so egui
sorts above bevy_ui's 0.5). That hit blocks everything below it, so `PointerOver`,
`PointerClick` and `PointerDrag` do not reach 3D entities under an egui window. In the
inspector, the draggable tip of `a` is an ordinary picking target (Chapter 22) and
needs no egui-specific code at all:

```rust
/// Dragging the tip moves `a` in the plane facing the camera. egui shows the
/// new values next frame without any extra code: it re-reads them every frame.
fn drag_tip(
    drag: On<PointerDrag>,
    camera: Single<(&Camera, &GlobalTransform), With<WorldCamera>>,
    mut vectors: Query<&mut VectorA>,
) {
    let (camera, camera_transform) = *camera;
    let Ok(mut vector) = vectors.get_mut(drag.entity) else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(camera_transform, drag.pointer.position)
    else {
        return;
    };
    let facing = InfinitePlane3d::new(camera_transform.back());
    if let Some(point) = ray.plane_intersection_point(vector.0, facing) {
        vector.0 = point;
    }
}
```

The drag moves the point in a plane through the tip that faces the camera, using the
ray from `viewport_to_world` and `Ray3d::plane_intersection_point`. Because the pointer
position is in window coordinates and `viewport_to_world` subtracts the viewport's
origin itself, this works unchanged with the fitted viewport. Per context, the
`EguiContextSettings::capture_pointer_input` flag turns the picking cooperation off.

**Absorbing input.** `EguiGlobalSettings::enable_absorb_bevy_input_system` (off by
default) goes one step further and clears `ButtonInput<MouseButton>`,
`ButtonInput<KeyCode>` and the corresponding messages whenever egui wants them. It
spares you the run conditions, but it affects every system in the app, including
third-party ones; the run conditions are more explicit.

## Common pitfalls

- **Change detection fires every frame.** A widget received `&mut res.field` or
  `&mut component.field`. Edit a copy and `set_if_neq`, or bypass and `set_changed()`
  on `response.changed()`.
- **UI code in `Update`.** The primary context's pass happens while bevy_egui runs
  `EguiPrimaryContextPass`; UI code belongs there.
- **Panels shrink with the 3D view.** The egui context lives on the camera whose
  viewport you changed. Give egui its own camera (`PrimaryEguiContext`, higher order,
  `RenderLayers::none()`, no clear).
- **Old panel code does not compile.** egui 0.36 replaced `SidePanel` and
  `TopBottomPanel` with `Panel::left/right/top/bottom(..).show(&mut ui, ..)`.
- **Two windows share a position, or a grid flickers.** egui identifies widgets by IDs
  derived from titles and ID strings. Give each window, grid and plot a unique one.
- **Dragging a slider moves the camera.** Gate camera and shortcut systems with
  `run_if(not(egui_wants_any_pointer_input))` and
  `run_if(not(egui_wants_any_keyboard_input))`.
- **Version mismatches.** bevy_egui, egui and egui_plot must agree on the egui
  version, and bevy_egui must match your Bevy version. `cargo add` takes the newest
  release, which may be on a newer egui than bevy_egui's. `cargo tree -i egui` shows
  duplicates.
- **A warning about bindless textures on macOS.** bevy_egui logs that bindless mode is
  not supported on Metal and falls back; it is harmless.

## Summary

- egui is immediate mode: a function describes the UI from current data every frame,
  and widget responses report what the user did. There is a single copy of the truth,
  which makes live inspectors almost free to write.
- Use egui for engineering tools, inspectors and debug panels; use bevy_ui and Feathers
  for product UI that needs styling, ECS integration and layout control.
- For Bevy 0.20, use bevy_egui 0.43 with egui 0.36 and egui_plot 0.37. Put UI
  systems in `EguiPrimaryContextPass`; get the context with
  `EguiContexts::ctx_mut()?`.
- egui 0.36 shows panels inside a `Ui` via `egui::Panel`; windows still take the
  context.
- UI systems are ordinary systems. Mutably dereferencing a `ResMut` or `Mut` marks it
  changed, and egui does that every frame. Fix it on the writer's side (copy and
  `set_if_neq`, or `bypass_change_detection` plus `set_changed` on
  `response.changed()`), or on the reader's side with a `Local` copy.
- A dedicated egui camera lets you fit the 3D viewport to the area the panels leave
  free.
- `EguiWantsInput` and its run conditions keep camera controls and shortcuts out of
  egui's way; bevy_egui's picking backend blocks pointer events under egui areas.

## Exercises

1. **Undo.** Add an undo button to the GA inspector that restores the previous value of
   `a` and `B`.
   *Hint:* push a snapshot onto a `Vec` in a resource whenever `set_if_neq` returns
   `true` (it reports whether it wrote); throttle it so that one drag does not create
   hundreds of entries, for example by recording on `response.drag_stopped()`.
2. **An inspector for every machine.** Using the production line of Chapter 22's 3D
   example as inspiration, write an egui window that lists all entities with a
   `Machine` component and lets you edit their throughput with drag values, without
   marking any machine as changed unless you edit it.
   *Hint:* iterate a `Query<(&Name, &mut Machine)>`, copy each component, and
   `set_if_neq` it back; use `ui.push_id(entity, ..)` so the rows get distinct IDs.
3. **Plot from the ECS.** Replace the `History` ring buffer by a plot of a quantity
   that another system computes, for example `|a ^ B|` as `a` rotates.
   *Hint:* keep the sampling in an `Update` system and only read the buffer in the UI
   system; the UI should not own simulation data.
4. **A second window with its own context.** Open a second OS window with an egui
   context of its own that shows only the derived-quantities table.
   *Hint:* spawn a `Window`, a camera with `RenderTarget::Window(WindowRef::Entity(..))`
   and `EguiSchedule::new(MyPass)`, where `MyPass` is your own `ScheduleLabel`; add the
   table system to `MyPass`. Each context needs its own schedule.
5. **Measure the cost.** Add `FrameTimeDiagnosticsPlugin` and compare frame times with
   the inspector panel collapsed and expanded, and with a plot of 1,000 versus 100,000
   points.
   *Hint:* egui tessellates every frame; decimate long series before plotting.
