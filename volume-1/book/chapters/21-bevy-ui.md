# Chapter 21 · User Interfaces with bevy_ui

A simulation without controls is a batch job, and a tool without a panel is a script.
As soon as people sit in front of your application, they want to see numbers update,
drag a slider, flip a switch and click through tabs. This chapter builds that layer
with **bevy_ui**, Bevy's own user interface system, and with **Feathers**, the
editor-style widget set built on top of it.

bevy_ui is a *retained* UI: you create a tree of UI elements once and then change it,
like the DOM of a web page. Because Bevy is an ECS, those UI elements are simply
entities with components, laid out by a CSS-compatible engine. Everything you already
know applies: queries find widgets, change detection drives updates, observers react to
clicks, and BSN (Chapter 15) describes the tree. Chapter 23 shows the other big family,
immediate-mode UI with egui, and compares the two.

**In this chapter you will learn:**

- how UI nodes, layout (flexbox and CSS grid) and units (`px`, `percent`, `vw`, and the
  new `em`/`rem`) work, and what happens between a `Node` and pixels on screen;
- how to style text and boxes: fonts, colors, borders, rounded corners, shadows,
  gradients, scrolling and the new `FixedNode`;
- how to build UI trees with BSN, and why scene functions suit UI so well;
- how the headless widgets of `bevy_ui_widgets` work (`Button`, `Slider`, `Checkbox`,
  `TextInput`, `TabList`, ...), with `Hovered`/`Pressed` instead of the deprecated
  `Interaction`;
- the difference between controlled and self-updating widgets, and a clean pattern for
  binding UI to ECS state in both directions;
- how to use Feathers for editor-style panels with themed sliders, number fields with
  scrubbing, checkboxes and color pickers.

## UI nodes are entities

A UI element in Bevy is an entity with a `Node` component. `Node` is the element's
*style*: how it wants to be laid out (direction, size, padding, alignment, ...). Other
components add appearance and content: `BackgroundColor`, `BorderColor`, `BoxShadow`,
`ImageNode`, `Text`. The tree structure is the ordinary `ChildOf`/`Children`
hierarchy from Chapter 8. A node without a parent is a *root*, laid out against the
viewport of a camera; the UI is drawn on top of what that camera renders, so even a
UI-only application needs a `Camera2d` (or a 3D camera).

If you know web development, the mapping is direct: entities are DOM elements, `Node`
is the element's CSS, `Text` is a text node, and `ComputedNode` (filled in by Bevy)
plays the role of `getBoundingClientRect()`. Every frame, in `PostUpdate`, the
`UiSystems` sets run in order:

1. `Prepare` and `Propagate`: resolve inherited values such as fonts and scale.
2. `Content`: measure content that has an intrinsic size, mainly text and images.
3. `Layout`: hand the tree to **taffy**, a Rust implementation of the CSS flexbox and
   grid algorithms, and write the results into `ComputedNode` (size, padding, border,
   content size) and `UiGlobalTransform` (position).
4. `PostLayout` and `Stack`: clipping, scrolling and the drawing order.

The render world then extracts the nodes and draws them (Chapter 18 explains
extraction). The layout system uses change detection to pass only modified `Node`s,
children lists and content sizes to taffy, which caches its results, so a static panel
is cheap. The practical consequence for you: **you never position UI elements
yourself**. You change `Node` fields, and the next layout pass moves things.

## Layout: flexbox and grid

`Node` has the familiar CSS properties as fields, all with sensible defaults. The
default `display` is `Display::Flex` with `flex_direction: FlexDirection::Row`, like a
`div` with `display: flex`. The fields you will use constantly:

| Purpose | `Node` fields |
|---|---|
| Algorithm | `display` (`Flex`, `Grid`, `Block`, `None`) |
| Size | `width`, `height`, `min_*`, `max_*`, `aspect_ratio`, `flex_basis` |
| Flexbox | `flex_direction`, `flex_grow`, `flex_shrink`, `flex_wrap`, `justify_content`, `align_items`, `align_self` |
| Spacing | `padding`, `margin`, `border` (all `UiRect`), `row_gap`, `column_gap` |
| Grid | `grid_template_columns`, `grid_template_rows`, `grid_column`, `grid_row` |
| Positioning | `position_type` (`Relative`, `Absolute`), `left`, `right`, `top`, `bottom` |
| Clipping | `overflow`, `overflow_clip_margin` |
| Corners | `border_radius` |

Flexbox lays children out along one axis and distributes leftover space with
`flex_grow`; it is the right tool for toolbars, rows of cards and panels that fill the
window. CSS grid lays children into rows and columns and is the right tool for
tables and forms. In the dashboard of this chapter, the window is a flex column
(header, KPI row, main area), the KPI row is a flex row of four cards that each
`flex_grow: 1.0`, and the station table is a grid whose column widths are fractions of
the available space (`GridTrack::fr(2.0)` gets twice the space of `GridTrack::fr(1.0)`).
`Display::None` removes a node from layout entirely, which is how the dashboard hides
inactive tab pages.

`position_type: PositionType::Absolute` takes a node out of the flow and places it
with `left`/`right`/`top`/`bottom` relative to its parent's padding box, exactly like
CSS. The slider in the dashboard uses this to place its thumb.

### Units

Lengths are `Val`s, built with small helper functions that accept integers or floats:

| Helper | Meaning |
|---|---|
| `px(12)` | logical pixels (multiplied by the window scale factor and `UiScale`) |
| `percent(50)` | percentage of the parent's size along the relevant axis |
| `vw(10)`, `vh(10)` | percentage of the viewport width or height (also `vmin`, `vmax`) |
| `rem(2)` | multiples of the root font size, the `RemSize` resource |
| `em(2)` | multiples of this node's own font size, its `EmSize` component |
| `auto()` | let the algorithm decide |

`UiRect` holds four `Val`s for padding, margin and border. Constructors cover the
common cases: `UiRect::all(px(8))`, `UiRect::axes(px(12), px(6))` (horizontal,
vertical), `UiRect::bottom(px(1))`, or the shorthand `px(8).all()`.

Two resources scale whole interfaces. `UiScale` multiplies every pixel value, which is
the simplest way to make an entire UI larger on a high-resolution wall display.
`RemSize` (default 20 pixels) is the base for `rem` units and `FontSize::Rem`. Size
your fonts and spacing in `rem` and you get a single knob for "larger text", which is
an important accessibility feature for tools used all day; the dashboard binds it to
the `+` and `-` keys.

> [!NOTE]
> **New in 0.20:** `Val::Em` and `Val::Rem` (with the `em()` and `rem()` helpers), the
> `EmSize` component that `Node` now requires, and `GridTrack::em`/`rem`. The default
> `TextFont` size changed from `FontSize::Px(20.0)` to `FontSize::Rem(1.0)`; with the
> default `RemSize` of 20 this renders identically, but text now follows `RemSize`.

## Text and fonts

Text is a node with a `Text(String)` component. Its style lives in sibling components:

- `TextFont`: the `font` (a `FontSource`), the `font_size` (a `FontSize`), and the
  `weight`, `width`, `style` and OpenType settings.
- `TextColor`, `TextLayout` (justification and line breaking), `TextShadow`.
- `TextSpan` children for runs of differently styled text inside one block.

`FontSize` is an enum since 0.19: `Px(f32)`, `Rem(f32)`, and viewport-relative `Vw`,
`Vh`, `VMin` and `VMax`. `FontSource` says where the glyphs come from:
`FontSource::Handle(handle)` for a font file you load as an asset, or a family name,
a CSS-style family list, or a generic family (`Generic(GenericFontFamily::SansSerif)`)
resolved through the system's fonts when system font discovery is enabled.

Bevy's built-in default font is a subset of Fira Mono that covers **ASCII only**. A
degree sign or an arrow renders as an empty box. For anything beyond ASCII, and for a
more polished look, ship a font file with your application and load it. The course
examples use the OFL-licensed fonts in `code/examples/assets/fonts/`:

```rust
TextFont {
    font: FontSource::Handle(asset_server.load("fonts/MonaSans-VariableFont.ttf")),
    font_size: FontSize::Px(24.0),
    weight: FontWeight::SEMIBOLD, // variable fonts support any weight from 1 to 1000
    ..default()
}
```

In BSN you do not need the asset server: `FontSource` derives `FromTemplate`, so its
companion `FontSourceTemplate::Handle("fonts/MonaSans-VariableFont.ttf")` takes a path
and loads it at spawn time (Chapter 15, "Templates").

## Styling boxes

| Component or field | Effect |
|---|---|
| `BackgroundColor(color)` | fill |
| `BackgroundGradient(..)` | linear, radial or conic gradients, layered |
| `Node::border` + `BorderColor` | border widths per side, and colors (`BorderColor::all(c)`) |
| `Node::border_radius` | rounded corners: `BorderRadius::all(px(8))`, `::top(..)`, `::MAX` |
| `BoxShadow::new(color, x, y, spread, blur)` | drop shadows, several per node |
| `Outline` | an outline outside the border, often used for focus rings |
| `ZIndex`, `GlobalZIndex` | drawing order among siblings, or globally |

`BorderRadius::MAX` gives a pill shape (or a circle on a square node). Shadows and
gradients are cheap and make flat dashboards much easier to read: the KPI cards use a
soft `BoxShadow` and a colored top border as an accent.

> [!NOTE]
> **Changed in 0.20:** to support elliptical corners, each corner of `BorderRadius` is a
> `CornerRadius` (with separate `x` and `y` radii) instead of a `Val`. Since
> `CornerRadius` implements `From<Val>`, `BorderRadius::all(px(8))` and friends still
> work; code that builds `BorderRadius { top_left: px(8), .. }` literally needs
> `px(8).into()`.

### Overflow and scrolling

By default, children that do not fit overflow their parent visibly. `Overflow::clip()`
clips them; `Overflow::scroll_y()` (or `scroll_x()`, `scroll()`) clips and makes the
content scrollable. The scroll offset is the node's `ScrollPosition` component, which
you can set from code. Wheel and trackpad input is not wired up automatically: add the
`ScrollArea` marker from `bevy_ui_widgets` to the scrolling node, and it handles
`PointerScroll` events for you (add a `Scrollbar` widget if you want a visible bar).

One flexbox rule trips up everybody once: a flex item's minimum size defaults to its
content size, so a scrolling list inside a growing column will happily grow to fit all
its rows instead of scrolling. Give the scroll container (and its growing ancestors)
`min_height: px(0)`, as the alarm list in the dashboard does.

### FixedNode

Sometimes a node is *declared* deep inside a widget but must be *placed* relative to the
window: a tooltip, a toast notification, a hint that belongs to a panel. **New in
0.20**, the `FixedNode` marker does this. A node with `FixedNode` is laid out as if it
were a root: positioned against the camera's viewport, without inheriting its parent's
layout, clipping or transform. It still belongs to its parent in the hierarchy, so it is
despawned with it and can be found by walking the tree.

## Building UI with BSN

UI trees are deep, repetitive and full of small variations: sixty bars that differ
only in an index, four cards that differ in a title and a color, buttons that are all
alike except for their label. This is exactly what BSN (Chapter 15) was designed for;
Feathers and many of Bevy's own UI examples are written in it. Three properties
matter most for UI:

- **Scene functions are components in the React sense.** `kpi_card(title, unit, kpi,
  color)` returns a scene; the dashboard uses it four times. A parameter can even be a
  whole scene or scene list (`@{content}`, `Children [ {rows} ]`).
- **Patching makes styles composable.** A caller can include `@text("Line A", 1.6,
  TEXT)` and then write `TextFont { weight: FontWeight::BOLD }` to change one field of
  the font without restating the rest.
- **Behavior lives next to structure.** `on(...)` attaches an observer to the widget it
  belongs to, and `#Name` references connect widgets to each other (a tab list to its
  initially selected tab) without spawning in a particular order.

Here is the text helper of the dashboard built later in this chapter (in
`code/examples/examples/ch21_dashboard/ui.rs`), which every label goes through:

```rust
/// Text in the bundled font. Sizes are in `rem`, so `RemSize` scales them all.
fn text(label: impl Into<String>, rem: f32, color: Color) -> impl Scene {
    let label = label.into();
    bsn! {
        Text(label)
        TextFont {
            font: FontSourceTemplate::Handle(FONT),
            font_size: FontSize::Rem(rem),
            weight: FontWeight::MEDIUM,
        }
        TextColor(color)
    }
}
```

and a KPI card built from it:

```rust
fn kpi_row() -> impl Scene {
    bsn! {
        Node { column_gap: px(16) }
        Children [
            @kpi_card("THROUGHPUT", "parts / hour", Kpi::Throughput, ACCENT)
            --
            @kpi_card("OEE", "availability x performance x quality", Kpi::Oee, GOOD)
            --
            @kpi_card("PRODUCED", "parts this shift", Kpi::Produced, WARN)
            --
            @kpi_card("OVEN", "degrees Celsius", Kpi::OvenTemperature, BAD)
        ]
    }
}

fn kpi_card(title: &str, unit: &str, kpi: Kpi, accent: Color) -> impl Scene {
    bsn! {
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(18), px(18), px(14), px(16)),
            row_gap: px(2),
            border: UiRect::top(px(3)),
            border_radius: BorderRadius::all(px(12)),
        }
        BackgroundColor(CARD)
        BorderColor::all(accent)
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(0), px(6), px(0), px(14))
        Children [
            @text(title, 0.7, DIM) TextFont { weight: FontWeight::SEMIBOLD }
            --
            kpi @text("-", 2.2, TEXT) TextFont { weight: FontWeight::BOLD }
            --
            @text(unit, 0.7, DIM)
        ]
    }
}
```

Note the `kpi` entry in `kpi_card`: a component value passed in as a variable is
inserted as is (`Kpi::Throughput` and so on), which is how a system later finds the
right text entity to update. Plain marker components like `Kpi`, `StatusText` or
`SpeedLabel` are the standard way to give UI entities an identity that systems can query.

## Interaction: picking, Hovered and Pressed

Pointer input reaches UI nodes through `bevy_picking` (Chapter 22 covers it in depth).
Its UI backend hit-tests the node rectangles and turns raw input into pointer events on
entities: `PointerOver`, `PointerOut`, `PointerPress`, `PointerRelease`, `PointerClick`,
`PointerDrag`, `PointerScroll` and more. They bubble up the hierarchy, and you can
observe them on any node, for example
`on(|click: On<PointerClick>| ...)` inside `bsn!`.

For visual feedback, two components replace the old `Interaction` enum:

- `Hovered(bool)` (in `bevy::picking::hover`): insert it on any entity whose hover
  state you care about. Picking keeps it up to date, and it is `true` while the
  pointer is over the entity *or any of its descendants*, like CSS `:hover`. It only
  changes when the state changes, so `Changed<Hovered>` is meaningful.
- `Pressed` (in `bevy::ui`): a marker inserted by the button-like widgets while they
  are held down, and removed on release.

Alongside them, `bevy::ui` defines the other state markers that widgets share:
`InteractionDisabled` (the widget ignores input; you style it as grayed out),
`Checked` (checkboxes, radio buttons, toggles) and `Selected` (tabs, list rows).

> [!NOTE]
> **Changed in 0.20:** `bevy::ui::Interaction` and the old `bevy::ui::widget::Button`
> (exported by the prelude) are deprecated. Use `bevy::ui_widgets::Button` with the
> `Hovered` and `Pressed` components. Older tutorials match on
> `Interaction::Pressed | Interaction::Hovered | Interaction::None` in a system that
> queries `Changed<Interaction>`.

## Headless widgets

A widget is behavior plus appearance. `bevy_ui_widgets` provides only the behavior:
keyboard and pointer handling, focus, accessibility roles and events. You provide the
nodes and the styling. Web developers know this approach from "headless" component
libraries such as Radix or Headless UI; its advantage is that the same, well-tested
behavior can wear any visual design, from a game menu to a dense engineering panel.
The widget plugins are part of `DefaultPlugins` (`UiWidgetsPlugins`).

| Widget | Components | Emits |
|---|---|---|
| `Button` | `Pressed` while held; `ActivateOnPress` to fire on press | `Activate` |
| `Checkbox` | `Checked` | `ValueChange<bool>` |
| `RadioGroup` + `RadioButton` | `Checked` on the chosen button | `ValueChange<Entity>` |
| `Slider` + `SliderThumb` | `SliderValue`, `SliderRange`, `SliderStep`, `SliderDragState` | `ValueChange<f32>` |
| `TextInput` | `EditableText` (the text and cursor) | `TextEditChange` |
| `TabList` + `Tab` | `SelectedTab` on the list, `Selected` on the tab | `ValueChange<Option<Entity>>` |
| `ScrollArea`, `Scrollbar` | `ScrollPosition` of the target | (scrolls directly) |

There are also menus (`MenuButton`, `MenuPopup`, `MenuItem`), list boxes, popovers and
dialogs. Keyboard navigation needs one more plugin that is *not* in `DefaultPlugins`:
`TabNavigationPlugin`, plus a `TabGroup` on a container and a `TabIndex` on each
focusable widget. Tab and Shift+Tab then move the `InputFocus`, and focused buttons
react to Enter and Space.

`ValueChange<T>` is an entity event with three fields: `source` (the widget, also the
event target), `value` (the proposed new value) and `is_final` (`false` while a slider is
still being dragged, `true` when the interaction ends).

> [!NOTE]
> **Changed in 0.20:** `EditableText` was split in two. `EditableText` (in `bevy::text`)
> now only holds the text, cursor and selection state; the keyboard behavior moved to
> the `TextInput` widget in `bevy::ui_widgets`, which requires `EditableText`. The tab
> widgets (`TabList`, `Tab`, `SelectedTab`) are new in 0.20.

### Controlled and self-updating widgets

Here is the most important design decision of `bevy_ui_widgets`: **widgets do not
change their own value.** Click a checkbox and it does not toggle; it triggers
`ValueChange<bool>` with the value it *would* have, and leaves it to you to insert or
remove `Checked`. Drag a slider and it reports the proposed value; the thumb moves only
if somebody writes a new `SliderValue`.

This is the "controlled component" pattern from React, and it exists because in real
tools a widget is rarely the owner of its data. The line speed lives in the simulation
model; a slider, a number field and a remote command (Chapter 17) may all edit it, and
all of them must show the same value afterwards. With controlled widgets there is one
source of truth, and widgets are views of it.

When a widget really does own its value, attach the matching "self update" observer and
it behaves like a classic, uncontrolled widget: `checkbox_self_update`,
`slider_self_update`, `radio_self_update`, `tablist_self_update`. The dashboard uses
`tablist_self_update` for its tabs (the selected tab is pure UI state) and controlled
handling for everything that belongs to the model. Text inputs are the exception: their
state is large and changes with every keystroke, so `TextInput` edits its
`EditableText` itself and merely announces `TextEditChange`.

## Binding UI to ECS state

Put together, the pattern for a data-bound UI has two directions:

![Model data flows to widget state through change-driven sync systems; user input flows back through widget events and observers that write the model.](../images/ch21-binding-loop.svg)

- **Model to view.** Systems read the model and write widget state and text. Guard them
  with change detection, `run_if(resource_changed::<Kpis>)` or `Changed<T>` filters,
  so a quiet model costs nothing. Widget-state components then drive the visuals in a
  second step (thumb position from `SliderValue`, colors from `Hovered`, `Pressed`,
  `Checked`).
- **View to model.** Observers on widget events (`On<Activate>`, `On<ValueChange<T>>`)
  write the model. They never touch other widgets directly; the sync systems do that.

Several widget-state components, including `SliderValue` and `SliderRange`, are
*immutable components* (Chapter 2): you cannot get `&mut SliderValue`, you insert a new
one. Insertion triggers the observers the widget uses to react (the slider updates its
accessibility node, for example) and keeps "who changed the value" explicit. Inserting
`SliderValue` from code does not emit `ValueChange` (only user interaction does), so
the loop cannot feed back on itself. If you want code to go through the same path as
the user, including clamping to the range and notifying observers, trigger the
`SetSliderValue` event instead; the slider answers it with a `ValueChange`.

## Putting it together: the production-line dashboard

The dashboard (`code/examples/examples/ch21_dashboard/`) watches a simulated line of
four stations. It is split into three files that mirror the pattern above: `main.rs`
holds the model and the simulation, `ui.rs` the BSN view, and `bindings.rs` the systems
and observers that connect them.

![The dashboard at startup: KPI cards, the line controls on the left, and the station table in the first tab.](../images/screens/ch21_dashboard.png)

### The model

```rust
/// A machine on the line. This is the *model*: it knows nothing about the UI.
#[derive(Component)]
pub struct Station {
    pub ideal_pph: f32,
    pub actual_pph: f32,
    pub temperature_c: f32,
    pub down_for_s: f32,
}

/// Marks the one station that has a heater.
#[derive(Component)]
pub struct Oven;

/// What the operator controls. Widgets *write* this; the simulation *reads* it.
#[derive(Resource)]
pub struct LineControl {
    pub running: bool,
    pub speed: f32,
    pub heater_on: bool,
}

/// Derived numbers the dashboard displays. The simulation writes this.
#[derive(Resource, Default)]
pub struct Kpis {
    pub throughput_pph: f32,
    /// Share of time the line was producing, smoothed over ~10 minutes.
    pub availability: f32,
    pub oee: f32,
    pub produced: f32,
    pub oven_c: f32,
    pub history: VecDeque<f32>,
}

/// Timestamped alarm messages, oldest first.
#[derive(Resource, Default)]
pub struct AlarmLog(pub Vec<(f32, String)>);

#[derive(Resource, Default)]
pub struct SimClock(pub f32);

/// The batch being produced, typed by the operator.
#[derive(Resource)]
pub struct BatchId(pub String);
```

Nothing here knows about UI. `Station` is a component on four model entities;
`LineControl` is what the operator sets; `Kpis` and `AlarmLog` are what the simulation
reports. The simulation is three small systems chained in `FixedUpdate`, which runs at
20 Hz with one simulated second per step, so the line runs twenty times faster than
real time (Chapter 9). The first one updates each station:

```rust
/// Physics of each station: temperature, faults and production rate.
fn simulate_stations(
    control: Res<LineControl>,
    mut clock: ResMut<SimClock>,
    mut stations: Query<(&Name, &mut Station, Has<Oven>)>,
    mut log: ResMut<AlarmLog>,
) {
    clock.0 += SIM_DT;
    let t = clock.0;
    for (name, mut station, is_oven) in &mut stations {
        // First-order thermal models: the oven follows its heater, the others
        // warm up a little with speed.
        let (target_c, tau_s) = if is_oven {
            (if control.heater_on { 190.0 } else { 25.0 }, 60.0)
        } else {
            let machine_heat = if control.running {
                12.0 * control.speed
            } else {
                0.0
            };
            (25.0 + machine_heat, 180.0)
        };
        station.temperature_c += (target_c - station.temperature_c) * SIM_DT / tau_s;

        // A scripted fault: the packer jams for 25 s every 5 minutes.
        if name.as_str() == "Packer" && t % 300.0 == 150.0 {
            station.down_for_s = 25.0;
            log.0.push((t, "Packer: jam detected, line blocked".into()));
        }
        // Real machines never run perfectly steadily: a slow, deterministic wobble.
        let wobble = 1.0 - 0.04 * (0.5 + 0.5 * (t / 37.0 + station.ideal_pph).sin());
        let mut rate = if control.running {
            station.ideal_pph * control.speed * wobble
        } else {
            0.0
        };
        if is_oven {
            // A cold oven has to slow the line down to cure the parts.
            rate *= ((station.temperature_c - 25.0) / 135.0).clamp(0.0, 1.0);
        }
        if station.down_for_s > 0.0 {
            station.down_for_s -= SIM_DT;
            rate = 0.0;
            if station.down_for_s <= 0.0 {
                log.0.push((t, format!("{name}: jam cleared")));
            }
        }
        station.actual_pph = rate;
    }
}
```

Each station follows a first-order thermal model and produces at its ideal rate times
the line speed, with a slow deterministic wobble so the numbers look alive. A cold oven
slows down, and the packer jams for 25 seconds every five minutes. The second system
aggregates the stations into the line's KPIs, and the third turns conditions into alarm
messages:

```rust
/// Aggregates the stations into line KPIs and a trend history.
fn compute_kpis(
    stations: Query<(&Station, Has<Oven>)>,
    mut kpis: ResMut<Kpis>,
    mut window: Local<(f32, u32)>,
) {
    // A line is as fast as its slowest station (its bottleneck).
    let line_rate = stations
        .iter()
        .map(|(s, _)| s.actual_pph)
        .fold(f32::INFINITY, f32::min);
    let ideal_rate = stations
        .iter()
        .map(|(s, _)| s.ideal_pph)
        .fold(f32::INFINITY, f32::min);
    let oven_c = stations
        .iter()
        .find(|(_, is_oven)| *is_oven)
        .map_or(0.0, |(s, _)| s.temperature_c);

    // OEE = availability x performance x quality (simplified).
    let producing = if line_rate > 0.0 { 1.0 } else { 0.0 };
    kpis.availability += (producing - kpis.availability) * SIM_DT / 600.0;
    let performance = (line_rate / ideal_rate).min(1.0);
    let quality = if oven_c >= 160.0 { 0.985 } else { 0.90 };
    kpis.throughput_pph = line_rate;
    kpis.oee = kpis.availability * performance * quality;
    kpis.produced += line_rate * SIM_DT / 3600.0;
    kpis.oven_c = oven_c;

    // One trend sample every 10 simulated seconds (the average over that window).
    let (sum, count) = &mut *window;
    *sum += line_rate;
    *count += 1;
    if *count == 10 {
        kpis.history.push_back(*sum / 10.0);
        if kpis.history.len() > HISTORY_LEN {
            kpis.history.pop_front();
        }
        (*sum, *count) = (0.0, 0);
    }
}

/// Logs alarms on the rising and falling edge of each condition.
fn detect_alarms(
    control: Res<LineControl>,
    kpis: Res<Kpis>,
    clock: Res<SimClock>,
    mut log: ResMut<AlarmLog>,
    mut previous: Local<(bool, bool)>,
) {
    let (t, oven_c) = (clock.0, kpis.oven_c);
    let (was_cold, was_overspeed) = &mut *previous;
    let oven_cold = control.running && oven_c < 160.0;
    if oven_cold != *was_cold {
        *was_cold = oven_cold;
        log.0.push(if oven_cold {
            (
                t,
                format!("Oven below 160 C ({oven_c:.0} C): line slowed down"),
            )
        } else {
            (t, "Oven back at process temperature".into())
        });
    }
    let overspeed = control.speed > 1.2;
    if overspeed != *was_overspeed {
        *was_overspeed = overspeed;
        log.0.push(if overspeed {
            (t, "Speed above 120 %: increased wear".into())
        } else {
            (t, "Speed back to 120 % or less".into())
        });
    }
}
```

A line is as fast as its slowest station. OEE, the standard manufacturing metric, is
availability (here a ten-minute moving average of "the line is producing") times
performance (actual over ideal rate) times quality (a fixed first-pass yield that drops
when the oven is cold). Alarms are logged on the rising and falling edges of each
condition, using a `Local` to remember the previous state. Before the window opens,
`warm_up` runs `FixedUpdate` 600 times by hand, so the trend chart starts with ten
minutes of history:

```rust
fn main() {
    let start_page = match std::env::args()
        .skip_while(|a| a != "--tab")
        .nth(1)
        .as_deref()
    {
        Some("throughput") => Page::Throughput,
        Some("alarms") => Page::Alarms,
        _ => Page::Stations,
    };
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Line A - dashboard".into(),
                    resolution: (1280, 760).into(),
                    ..default()
                }),
                ..default()
            }),
            // Tab / Shift+Tab move keyboard focus between widgets.
            TabNavigationPlugin,
        ))
        .insert_resource(Time::<Fixed>::from_hz(20.0))
        .insert_resource(LineControl {
            running: true,
            speed: 1.0,
            heater_on: true,
        })
        .insert_resource(start_page)
        .insert_resource(Kpis {
            availability: 1.0,
            ..default()
        })
        .init_resource::<AlarmLog>()
        .init_resource::<SimClock>()
        .insert_resource(BatchId("B-1042".into()))
        .add_systems(Startup, (spawn_line, warm_up, ui::spawn_dashboard).chain())
        .add_systems(
            FixedUpdate,
            (simulate_stations, compute_kpis, detect_alarms).chain(),
        )
        .add_plugins(bindings::BindingsPlugin)
        .run();
}
```

`(spawn_line, warm_up, ui::spawn_dashboard).chain()` matters: the UI is built from the
station entities, so it must run after they exist.

### The view

`spawn_dashboard` turns the model entities into table rows and spawns the whole UI as
one scene list:

```rust
pub fn spawn_dashboard(
    mut commands: Commands,
    stations: Query<(Entity, &Name), With<Station>>,
    start_page: Res<Page>,
) {
    // One table row (a list of cells) per station entity in the model.
    let mut stations: Vec<_> = stations.iter().collect();
    stations.sort_by_key(|(entity, _)| entity.index_u32()); // spawn order
    let rows: Vec<Box<dyn SceneList>> = stations
        .into_iter()
        .map(|(entity, name)| Box::new(station_row(entity, name.to_string())) as _)
        .collect();
    commands.spawn_scene_list(dashboard(rows, *start_page));
}

fn dashboard(rows: Vec<Box<dyn SceneList>>, start_page: Page) -> impl SceneList {
    bsn_list! {
        Camera2d
        --
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            padding: px(20),
            row_gap: px(16),
        }
        BackgroundColor(BG)
        TabGroup
        Children [
            @header()
            --
            @kpi_row()
            --
            Node { flex_grow: 1.0, min_height: px(0), column_gap: px(16) }
            Children [
                @controls_panel()
                --
                @detail_panel(rows, start_page)
            ]
        ]
    }
}
```

Each row is a list of five grid cells. The cells that show live data carry a
`StationCell` that points at the station *entity*, so they derive `FromTemplate`
(Chapter 15); the `station` field is filled from a plain `Entity` variable using the
field shorthand:

```rust
fn stations_page(rows: Vec<Box<dyn SceneList>>) -> impl Scene {
    bsn! {
        // The page itself is shown and hidden by toggling Display::Flex / None...
        PageView(Page::Stations)
        Node { flex_direction: FlexDirection::Column, flex_grow: 1.0 }
        Children [
            // ...so the grid is a child with its own `display`.
            Node {
                display: Display::Grid,
                width: percent(100),
                grid_template_columns: vec![
                    GridTrack::fr(1.3),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(2.0),
                ],
            }
            Children [
                {header_cells()}
                --
                {rows}
            ]
        ]
    }
}

fn header_cells() -> impl SceneList {
    bsn_list! {
        @cell() Children [ @text("STATION", 0.7, DIM) ]
        --
        @cell() Children [ @text("STATE", 0.7, DIM) ]
        --
        @cell() Children [ @text("RATE (PARTS/H)", 0.7, DIM) ]
        --
        @cell() Children [ @text("TEMP (C)", 0.7, DIM) ]
        --
        @cell() Children [ @text("RATE VS IDEAL", 0.7, DIM) ]
    }
}

fn cell() -> impl Scene {
    bsn! {
        Node {
            padding: UiRect::axes(px(8), px(12)),
            align_items: AlignItems::Center,
            border: UiRect::bottom(px(1)),
        }
        BorderColor::all(BORDER)
    }
}

/// Five grid cells for one station; each live cell points at the station entity.
fn station_row(station: Entity, name: String) -> impl SceneList {
    bsn_list! {
        @cell() Children [ @text(name, 0.9, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::State } @text("-", 0.85, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::Rate } @text("-", 0.9, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::Temperature } @text("-", 0.9, TEXT) ]
        --
        @cell()
        Children [
            Node { width: percent(100), height: px(8), border_radius: BorderRadius::all(px(4)) }
            BackgroundColor(RAIL)
            Children [
                StationCell { station, column: Column::Utilization }
                Node { width: percent(0), height: percent(100), border_radius: BorderRadius::all(px(4)) }
                BackgroundColor(ACCENT)
            ]
        ]
    }
}
```

The grid container lists header cells and rows as two spliced scene lists,
`{header_cells()} -- {rows}`, and CSS grid auto-placement flows them into five columns.
The utilization column is a bar: a fixed-height rail with an inner node whose `width`
the bindings set as a percentage.

The controls panel shows the widgets. The buttons are `Button` entities with an
`on(...)` observer for `Activate`; the slider and checkbox carry observers for their
`ValueChange` events:

```rust
fn controls_panel() -> impl Scene {
    bsn! {
        @panel()
        Node { width: px(300), padding: px(18), row_gap: px(18) }
        Children [
            @text("Line control", 1.0, TEXT) TextFont { weight: FontWeight::SEMIBOLD }
            --
            Node { column_gap: px(10) }
            Children [
                @line_button("Start", LineButton::Start, GOOD)
                on(bindings::start_line)
                --
                @line_button("Stop", LineButton::Stop, BAD)
                on(bindings::stop_line)
            ]
            --
            Node { flex_direction: FlexDirection::Column, row_gap: px(10) }
            Children [
                Node { justify_content: JustifyContent::SpaceBetween }
                Children [
                    @text("Line speed", 0.85, DIM)
                    --
                    SpeedLabel @text("100 %", 0.85, TEXT)
                ]
                --
                @speed_slider()
                on(bindings::set_speed)
            ]
            --
            @heater_checkbox()
            on(bindings::set_heater)
            --
            @batch_input()
            --
            // A FixedNode is laid out against the window, not against this panel.
            // GlobalZIndex draws it above the panels declared after it.
            FixedNode
            GlobalZIndex(10)
            Node {
                position_type: PositionType::Absolute,
                left: px(38),
                bottom: px(38),
                padding: UiRect::axes(px(12), px(6)),
                border_radius: BorderRadius::all(px(6)),
            }
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5))
            Children [ @text("Tab: move focus    +/-: text size", 0.65, DIM) ]
        ]
    }
}

fn line_button(label: &str, kind: LineButton, color: Color) -> impl Scene {
    bsn! {
        Button
        Hovered
        TabIndex(0)
        kind
        ButtonColor(color)
        Node {
            flex_grow: 1.0,
            height: px(40),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(8)),
        }
        BackgroundColor(color)
        Children [ @text(label, 0.9, BG) TextFont { weight: FontWeight::BOLD } ]
    }
}
```

The panel also contains the small hint box near the bottom left corner of the window:
declared here, next to the controls it explains, but placed against the window (38
pixels from its left and bottom edges) thanks to `FixedNode`. As a child of the panel,
it would be drawn under the panels declared after this one; `GlobalZIndex(10)` makes
sure it is drawn above everything else.

The slider is a good example of a headless widget wearing custom clothes. `Slider`
handles dragging, clicking on the track and arrow keys; it finds the thumb by its
`SliderThumb` marker to know where the pointer grabbed it. Everything else is ordinary
nodes:

```rust
fn speed_slider() -> impl Scene {
    bsn! {
        SpeedSlider
        Slider { track_click: TrackClick::Snap }
        SliderValue(1.0)
        SliderRange::new(0.5, 1.5)
        SliderStep(0.05)
        Hovered
        TabIndex(0)
        Node { height: px(24), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center }
        Children [
            // The rail, with a fill that grows from the left.
            Node { height: px(6), border_radius: BorderRadius::all(px(3)) }
            BackgroundColor(RAIL)
            Children [
                SliderFill
                Node { width: percent(50), height: percent(100), border_radius: BorderRadius::all(px(3)) }
                BackgroundColor(ACCENT)
            ]
            --
            // An invisible track, one thumb narrower than the slider, so that
            // `left: percent(..)` maps 0..100 % onto the usable range.
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(18),
                top: px(0),
                bottom: px(0),
            }
            Children [
                SliderThumb
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    top: px(3),
                    width: px(18),
                    height: px(18),
                    border: px(3),
                    border_radius: BorderRadius::MAX,
                }
                BackgroundColor(TEXT)
                BorderColor::all(ACCENT)
            ]
        ]
    }
}
```

The thumb lives in an invisible, absolutely positioned track that is one thumb width
narrower than the slider, so `left: percent(0)` to `percent(100)` covers exactly the
usable range. The batch field is a `TextInput` with an initial `EditableText`, styled
by a bordered container. Note the braces in `max_characters: {Some(16)}`: without them,
BSN would read `Some(16)` as a nested patch of a type named `Some` (Chapter 15):

```rust
/// A one-line text field: `TextInput` is the behavior, `EditableText` the state.
fn batch_input() -> impl Scene {
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(8) }
        Children [
            @text("Batch ID", 0.85, DIM)
            --
            Node {
                padding: UiRect::axes(px(10), px(8)),
                border: px(1),
                border_radius: BorderRadius::all(px(6)),
            }
            BackgroundColor(BG)
            BorderColor::all(BORDER)
            Children [
                TextInput
                EditableText::new("B-1042")
                EditableText { max_characters: {Some(16)}, visible_width: {Some(16.0)} }
                Node { flex_grow: 1.0 }
                TextFont {
                    font: FontSourceTemplate::Handle(FONT),
                    font_size: FontSize::Rem(0.9),
                }
                TextColor(TEXT)
                TabIndex(0)
                on(bindings::set_batch)
            ]
        ]
    }
}
```

The tabs use the headless `TabList`. The initially selected tab is chosen from the
command line, so it is passed through a small scene function that receives all three
`#Name` references and picks one; `SelectedTab` holds an `Option<Entity>`, whose
template is an `OptionTemplate`:

```rust
fn detail_panel(rows: Vec<Box<dyn SceneList>>, start_page: Page) -> impl Scene {
    bsn! {
        @panel()
        Node { flex_grow: 1.0, min_width: px(0) }
        Children [
            TabList
            @initial_tab(start_page, #StationsTab, #ThroughputTab, #AlarmsTab)
            on(tablist_self_update)
            Node { border: UiRect::bottom(px(1)), padding: UiRect::horizontal(px(10)) }
            BorderColor::all(BORDER)
            Children [
                #StationsTab @tab("Stations", Page::Stations)
                --
                #ThroughputTab @tab("Throughput", Page::Throughput)
                --
                #AlarmsTab @tab("Alarms", Page::Alarms)
            ]
            --
            Node { flex_grow: 1.0, min_height: px(0), padding: px(18) }
            Children [
                @stations_page(rows)
                --
                @throughput_page()
                --
                @alarms_page()
            ]
        ]
    }
}

/// Picks the initially selected tab from three `#Name` references.
fn initial_tab(
    start: Page,
    stations: EntityTemplate,
    throughput: EntityTemplate,
    alarms: EntityTemplate,
) -> impl Scene {
    let tab = match start {
        Page::Stations => stations,
        Page::Throughput => throughput,
        Page::Alarms => alarms,
    };
    let selected = OptionTemplate::Some(tab);
    bsn! { SelectedTab({selected}) }
}

fn tab(label: &str, page: Page) -> impl Scene {
    bsn! {
        Tab
        PageTab(page)
        Hovered
        Node {
            padding: UiRect::axes(px(18), px(12)),
            border: UiRect::bottom(px(2)),
        }
        BorderColor::all(Color::NONE)
        Children [ @text(label, 0.85, DIM) ]
    }
}
```

### The bindings

All model-to-view systems are registered in one plugin, each guarded by the change it
depends on:

```rust
impl Plugin for BindingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                // Model -> view. Each system only does work when its source changed.
                update_kpi_cards.run_if(resource_changed::<Kpis>),
                update_station_cells.run_if(resource_changed::<Kpis>),
                update_trend.run_if(resource_changed::<Kpis>),
                update_clock.run_if(resource_changed::<SimClock>),
                update_batch_text.run_if(resource_changed::<BatchId>),
                append_alarm_rows.run_if(resource_changed::<AlarmLog>),
                sync_controls.run_if(resource_changed::<LineControl>),
                // Widget state -> widget visuals.
                position_slider_thumb,
                show_selected_page,
                restyle_buttons,
                restyle_checkbox,
                restyle_tabs,
                adjust_rem_size,
            ),
        );
    }
}
```

The view-to-model direction is a handful of observers, attached in the scene with
`on(...)`. Each one writes the model and nothing else:

```rust
// UI -> model: observers attached in the scene with `on(...)`.

pub fn start_line(
    _activate: On<Activate>,
    mut control: ResMut<LineControl>,
    mut log: ResMut<AlarmLog>,
    clock: Res<SimClock>,
) {
    control.running = true;
    log.0.push((clock.0, "Line started by operator".into()));
}

pub fn stop_line(
    _activate: On<Activate>,
    mut control: ResMut<LineControl>,
    mut log: ResMut<AlarmLog>,
    clock: Res<SimClock>,
) {
    control.running = false;
    log.0.push((clock.0, "Line stopped by operator".into()));
}

/// The slider is a *controlled* widget: it only proposes a value. We store it in
/// the model, and `sync_controls` writes it back into the slider.
pub fn set_speed(change: On<ValueChange<f32>>, mut control: ResMut<LineControl>) {
    control.speed = change.value;
}

pub fn set_heater(change: On<ValueChange<bool>>, mut control: ResMut<LineControl>) {
    control.heater_on = change.value;
}

/// Text inputs manage their own (large) state; we copy the text out after edits.
pub fn set_batch(
    change: On<TextEditChange>,
    inputs: Query<&EditableText>,
    mut batch: ResMut<BatchId>,
) {
    let Ok(input) = inputs.get(change.event_target()) else {
        return;
    };
    let text = input.value().to_string();
    // TextEditChange also fires for cursor moves: only write real changes.
    if batch.0 != text {
        batch.0 = text;
    }
}
```

When `LineControl` changes, for whatever reason (a click, a keyboard shortcut, a remote
command), one system brings every control back in line with it. This is where the
slider's proposed value becomes its actual value, and where the Start button gets
disabled while the line runs:

```rust
/// Model -> widgets: runs only when `LineControl` changed.
fn sync_controls(
    control: Res<LineControl>,
    mut commands: Commands,
    slider: Single<Entity, With<SpeedSlider>>,
    heater: Single<Entity, With<HeaterCheckbox>>,
    buttons: Query<(Entity, &LineButton)>,
    pill: Single<&mut BackgroundColor, With<StatusPill>>,
    status: Single<&mut Text, With<StatusText>>,
) {
    // SliderValue is an immutable component: we replace it instead of mutating it.
    commands.entity(*slider).insert(SliderValue(control.speed));
    if control.heater_on {
        commands.entity(*heater).insert(Checked);
    } else {
        commands.entity(*heater).remove::<Checked>();
    }
    // Only the button that makes sense is enabled.
    for (entity, kind) in &buttons {
        let enabled = match kind {
            LineButton::Start => !control.running,
            LineButton::Stop => control.running,
        };
        if enabled {
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
    }
    let (label, color) = if control.running {
        ("RUNNING", GOOD)
    } else {
        ("STOPPED", BAD)
    };
    pill.into_inner().0 = color;
    status.into_inner().0 = label.to_string();
}
```

Updating the table is a join between UI entities and model entities, through the
`Entity` stored in each cell:

```rust
fn update_station_cells(
    stations: Query<&Station>,
    mut texts: Query<(&StationCell, &mut Text, &mut TextColor)>,
    mut bars: Query<(&StationCell, &mut Node, &mut BackgroundColor), Without<Text>>,
) {
    for (cell, mut text, mut color) in &mut texts {
        let Ok(station) = stations.get(cell.station) else {
            continue;
        };
        let ratio = station.actual_pph / station.ideal_pph;
        (text.0, color.0) = match cell.column {
            Column::State if station.down_for_s > 0.0 => ("JAMMED".into(), BAD),
            Column::State if ratio == 0.0 => ("IDLE".into(), DIM),
            Column::State if ratio < 0.9 => ("SLOW".into(), WARN),
            Column::State => ("RUNNING".into(), GOOD),
            Column::Rate => (format!("{:.0}", station.actual_pph), TEXT),
            Column::Temperature => (format!("{:.0}", station.temperature_c), TEXT),
            Column::Utilization => continue,
        };
    }
    for (cell, mut node, mut color) in &mut bars {
        let Ok(station) = stations.get(cell.station) else {
            continue;
        };
        let ratio = (station.actual_pph / station.ideal_pph).clamp(0.0, 1.5);
        node.width = percent(ratio / 1.5 * 100.0);
        color.0 = if ratio < 0.9 { WARN } else { ACCENT };
    }
}
```

The visual layer reacts to widget state. The slider thumb moves when `SliderValue`
changes, and the selected tab page is shown with `Display::Flex`, the others hidden with
`Display::None`:

```rust
/// Widget state -> visuals: move the thumb whenever the slider's value changed.
fn position_slider_thumb(
    sliders: Query<(Entity, &SliderValue, &SliderRange), Changed<SliderValue>>,
    children: Query<&Children>,
    mut thumbs: Query<&mut Node, (With<SliderThumb>, Without<SliderFill>)>,
    mut fills: Query<&mut Node, (With<SliderFill>, Without<SliderThumb>)>,
    label: Single<&mut Text, With<SpeedLabel>>,
) {
    for (slider, value, range) in &sliders {
        let position = range.thumb_position(value.0) * 100.0;
        for descendant in children.iter_descendants(slider) {
            if let Ok(mut thumb) = thumbs.get_mut(descendant) {
                thumb.left = percent(position);
            }
            if let Ok(mut fill) = fills.get_mut(descendant) {
                fill.width = percent(position);
            }
        }
    }
    if let Some((_, value, _)) = sliders.iter().next() {
        label.into_inner().0 = format!("{:.0} %", value.0 * 100.0);
    }
}
```

```rust
fn show_selected_page(
    tab_lists: Query<&SelectedTab, Changed<SelectedTab>>,
    tabs: Query<&PageTab>,
    mut views: Query<(&PageView, &mut Node)>,
) {
    for selected in &tab_lists {
        let Some(page) = selected.0.and_then(|tab| tabs.get(tab).ok()) else {
            continue;
        };
        for (view, mut node) in &mut views {
            node.display = if view.0 == page.0 {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}
```

For hover and press feedback, the dashboard simply recomputes the colors of its few
buttons every frame. With a handful of widgets this is cheaper to write and to reason
about than tracking every `Changed<Hovered>`, `Added<Pressed>` and
`RemovedComponents<Pressed>`; with hundreds of widgets you would switch to the
change-driven form:

```rust
/// Hover / press / disabled feedback. With a handful of buttons, recomputing
/// every frame is simpler than tracking each state change.
fn restyle_buttons(
    mut buttons: Query<(
        &ButtonColor,
        &Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        &mut BackgroundColor,
    )>,
) {
    for (base, hovered, pressed, disabled, mut background) in &mut buttons {
        background.0 = match (disabled, pressed, hovered.get()) {
            (true, _, _) => RAIL,
            (false, true, _) => base.0.darker(0.12),
            (false, false, true) => base.0.lighter(0.08),
            _ => base.0,
        };
    }
}
```

Finally, alarms are *appended* rather than rebuilt: the system remembers how many log
entries it has already shown and spawns a scene for each new one, inserting it at the
top of the list. Spawning scenes at run time is just `commands.spawn_scene`:

```rust
/// Spawns a row for every alarm that is not on screen yet, newest at the top.
fn append_alarm_rows(
    log: Res<AlarmLog>,
    mut shown: Local<usize>,
    list: Single<Entity, With<AlarmList>>,
    mut commands: Commands,
) {
    for (t, message) in &log.0[*shown..] {
        let color = if message.contains("cleared") || message.contains("back at") {
            GOOD
        } else if message.contains("operator") {
            ACCENT
        } else {
            BAD
        };
        let row = commands
            .spawn_scene(ui::alarm_row(clock_text(*t), message.clone(), color))
            .id();
        commands.entity(*list).insert_child(0, row);
    }
    *shown = log.0.len();
}
```

The Throughput tab is a bar chart made of nothing but UI nodes: sixty bars in a flex row
aligned to the bottom, whose `height` the bindings set as a percentage of the largest
sample. The bars are built with ordinary Rust as a `Vec` of scenes and spliced into the
row with `Children [ {bars} ]`:

```rust
fn throughput_page() -> impl Scene {
    let bars: Vec<_> = (0..HISTORY_LEN)
        .map(|i| {
            bsn! {
                TrendBar(i)
                Node {
                    flex_grow: 1.0,
                    height: percent(0),
                    border_radius: BorderRadius::top(px(3)),
                }
                BackgroundColor(ACCENT)
            }
        })
        .collect();
    bsn! {
        PageView(Page::Throughput)
        Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, row_gap: px(10) }
        Children [
            Node { justify_content: JustifyContent::SpaceBetween }
            Children [
                @text("Line throughput, 10 s averages over the last 10 minutes", 0.85, TEXT)
                --
                TrendMaxLabel @text("-", 0.75, DIM)
            ]
            --
            Node {
                flex_grow: 1.0,
                align_items: AlignItems::FlexEnd,
                column_gap: px(4),
                padding: UiRect::top(px(8)),
                border: UiRect::bottom(px(1)),
            }
            BorderColor::all(BORDER)
            Children [ {bars} ]
        ]
    }
}
```

The other two tabs, captured by starting the example with `-- --tab throughput` and
`-- --tab alarms`:

![The Throughput tab: sixty bar nodes whose heights are percentages; the dips are the two packer jams, and the ramp on the left is the oven warming up.](../images/screens/ch21_dashboard_throughput.png)

![The Alarms tab: a scrolling list of rows spawned at run time from the alarm log, newest first.](../images/screens/ch21_dashboard_alarms.png)

## Feathers: editor-style widgets

Styling every slider by hand is fine for a branded dashboard, but tedious for internal
tools, where you want a consistent, compact, professional look with no design work.
**Feathers** (`bevy::feathers`) is a set of styled, themed widgets built on
`bevy_ui_widgets` and BSN. It is the toolkit of the upcoming Bevy editor, and its
documentation is candid that it is meant for editors and inspectors, not for game
menus. That makes it a good fit for this book's audience.

Feathers needs the `bevy_feathers` cargo feature (enabled for the course examples) and
its own plugin group, which is not part of `DefaultPlugins`:

```rust
fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Harmonograph - Feathers panel".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            // Note the plural: the group adds the core plugin and tab navigation.
            FeathersPlugins,
        ))
        .insert_resource(UiTheme(create_dark_theme()))
        .insert_resource(ClearColor(Color::srgb(0.035, 0.04, 0.05)))
        .init_resource::<Params>()
        .add_systems(Startup, scene.spawn())
        .add_systems(
            Update,
            (
                animate_phase,
                sync_widgets.run_if(resource_changed::<Params>),
                update_formula.run_if(resource_changed::<Params>),
                draw_plot,
            )
                .chain(),
        )
        .run();
}
```

`FeathersPlugins` adds `FeathersCorePlugin` and `TabNavigationPlugin`. `UiTheme`
holds the color theme; `create_dark_theme()` is the built-in one.

### Widgets are scene components

Every Feathers control is a `SceneComponent` with props (Chapter 15), so you include it
with `@` and configure it with `@prop` fields:

| Widget | Props | State and events |
|---|---|---|
| `FeathersButton`, `FeathersToolButton` | `caption`, `variant`, `corners` | `Activate` |
| `FeathersCheckbox`, `FeathersRadio` | `caption` | `Checked`, `ValueChange<bool>` / `<Entity>` |
| `FeathersToggleSwitch` | | `Checked`, `ValueChange<bool>` |
| `FeathersSlider` | `min`, `max` | `SliderValue`, `SliderPrecision`, `ValueChange<f32>` |
| `FeathersNumberInput` | `sigil_color`, `label_text` | `NumberInputValue`, `ValueChange<f32/f64/i32/i64>` |
| `FeathersColorInput` | `opaque_color_percentage` | `ColorInputValue`, `ValueChange<Color>` |
| `FeathersTextInput`, `FeathersSelect`, menus, dialogs, list views | various | various |

Containers and labels are plain scene functions: `pane()`, `pane_header()`,
`pane_body()`, `group()`, `group_header()`, `group_body()`, `subpane()`, `label("..")`,
`caption("..")`. Captions are props of type `Box<dyn SceneList>`, so a button label can
be any scene: `@FeathersButton { @caption: bsn! { @caption("Reset") } }`.

The **number input** deserves special mention, because it is the workhorse of
parameter editing and was overhauled in 0.20 after Blender's numeric fields. Drag it
left or right to *scrub* the value; click without dragging to type a number. It edits
`f32`, `f64`, `i32` or `i64` values (`NumberInputValue::F32(..)` and so on) and is
configured with optional components: `HardLimit` (the absolute range), `SoftLimit` (the
range reachable by dragging; with a soft limit the field draws a bar and behaves like a
slider), `NumberInputPrecision` (decimal places while dragging) and `NumberInputStep`.
The **color input** (new in 0.20) is a swatch button that opens a picker with RGB and
HSL modes, hex entry and a list of recent colors.

Like the headless widgets, Feathers widgets are controlled: a `ValueChange` is a
request, and the widget shows whatever value component it carries. `color_input_self_update`,
`slider_self_update` and `checkbox_self_update` exist for the uncontrolled style.

### Themes and contextual theming

Feathers widgets do not hard-code colors. They name a *design token*
(`tokens::BUTTON_BG`, `tokens::SLIDER_TEXT`, ...) through components such as
`ThemeBackgroundColor(tokens::WINDOW_BG)`, and the theme maps tokens to colors.

> [!NOTE]
> **New in 0.20:** contextual theming. Tokens first map to a smaller set of *semantic*
> tokens, which are then resolved according to the `ThemeContext` of the widget's
> container: `SurfaceLevel::Base`, `Higher`, `Highest` or `Floating`. Containers set it
> for their descendants with a `Propagate<ThemeContext>` component: `pane_body()` uses
> `Higher`, `group()` and subpane headers `Highest`, menus and dialogs `Floating`. A
> widget therefore picks colors that suit the surface it sits on, as in desktop
> toolkits. Custom themes from 0.19 must be reorganized around semantic tokens.

### The parameter panel

The second example of this chapter, `code/examples/examples/ch21_feathers_panel.rs`,
is a small instrument: a harmonograph, the damped cousin of the Lissajous figure,

$$x(t) = A\,e^{-d\,t}\sin(f_x t + 2\pi\varphi), \qquad y(t) = A\,e^{-d\,t}\sin(f_y t),$$

drawn with gizmos (Chapter 19) to the right of a Feathers panel that edits its
parameters.

![The Feathers parameter panel driving a harmonograph drawn with gizmos.](../images/screens/ch21_feathers_panel.png)

The single source of truth is a resource, and each widget is tagged with the parameter
it edits:

```rust
/// The single source of truth. Widgets propose changes; systems and the plot read it.
#[derive(Resource, Clone, PartialEq)]
struct Params {
    freq_x: i32,
    freq_y: i32,
    /// Phase offset of the x oscillator, in turns (0..1).
    phase: f32,
    amplitude: f32,
    /// Exponential decay per turn of the slower oscillator.
    damping: f32,
    animate: bool,
    grid: bool,
    color: Color,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            freq_x: 3,
            freq_y: 2,
            phase: 0.15,
            amplitude: 0.9,
            damping: 0.08,
            animate: true,
            grid: true,
            color: Color::srgb(0.35, 0.75, 1.0),
        }
    }
}

/// Which parameter a widget edits. Used to push model values back into widgets.
#[derive(Component, Clone, Copy, Default, PartialEq)]
enum ParamWidget {
    #[default]
    FreqX,
    FreqY,
    Phase,
    Amplitude,
    Damping,
    Animate,
    Grid,
    Color,
}
```

The panel is a Feathers pane composed of smaller scenes. Note how little styling it
contains compared with the dashboard: Feathers widgets bring their own. Each widget
carries its initial value, a `ParamWidget` tag and an observer that writes the proposed
value into `Params`:

```rust
fn parameter_panel() -> impl Scene {
    bsn! {
        @pane()
        Node { width: px(320), align_self: AlignSelf::Start }
        Children [
            @pane_header()
            Children [ @label("Harmonograph") ]
            --
            @pane_body()
            Node { row_gap: px(10) }
            Children [
                @oscillator_group()
                --
                @row("Amplitude")
                Children [
                    @FeathersNumberInput
                    ParamWidget::Amplitude
                    NumberInputValue::F32(0.9)
                    // A soft limit turns the field into a slider-like scrubber.
                    SoftLimit(NumberInputRange::F32(0.1..=1.0))
                    NumberInputPrecision(2)
                    Node { flex_grow: 1.0 }
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.amplitude = change.value;
                    })
                ]
                --
                @row("Damping")
                Children [
                    @FeathersNumberInput
                    ParamWidget::Damping
                    NumberInputValue::F32(0.08)
                    HardLimit(NumberInputRange::F32(0.0..=1.0))
                    NumberInputPrecision(3)
                    Node { flex_grow: 1.0 }
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.damping = change.value;
                    })
                ]
                --
                @row("Curve color")
                Children [
                    @FeathersColorInput
                    ParamWidget::Color
                    ColorInputValue(Color::srgb(0.35, 0.75, 1.0))
                    on(|change: On<ValueChange<Color>>, mut p: ResMut<Params>| {
                        p.color = change.value;
                    })
                ]
                --
                {display_options()}
                --
                @action_buttons()
            ]
        ]
    }
}

/// A labeled row; the caller adds the editor widget as a child.
fn row(text: &'static str) -> impl Scene {
    bsn! {
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8),
        }
        Children [ @label(text) Node { width: px(110) } ]
    }
}
```

The oscillator settings sit in a Feathers `group()`, which propagates the
`Highest` surface level to its widgets. The two integer fields share the `int_input`
scene function; its observer is a `move` closure that captures which field it edits, so
one function serves both:

```rust
/// A Feathers group: a header plus a body drawn on a higher surface level.
fn oscillator_group() -> impl Scene {
    bsn! {
        @group()
        Children [
            @group_header() Children [ @label("Oscillators") ]
            --
            @group_body()
            Node { row_gap: px(6) }
            Children [
                @row("Frequency x")
                Children [ @int_input(ParamWidget::FreqX, 3) ]
                --
                @row("Frequency y")
                Children [ @int_input(ParamWidget::FreqY, 2) ]
                --
                @row("Phase (turns)")
                Children [
                    @FeathersSlider { @min: 0.0, @max: 1.0 }
                    ParamWidget::Phase
                    SliderValue(0.15)
                    SliderPrecision(2)
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.phase = change.value;
                    })
                ]
            ]
        ]
    }
}

/// An integer field with a hard limit; writes into `Params` through `ParamWidget`.
fn int_input(widget: ParamWidget, value: i32) -> impl Scene {
    bsn! {
        @FeathersNumberInput
        widget
        NumberInputValue::I32(value)
        HardLimit(NumberInputRange::I32(1..=9))
        Node { flex_grow: 1.0 }
        on(move |change: On<ValueChange<i32>>, mut p: ResMut<Params>| match widget {
            ParamWidget::FreqX => p.freq_x = change.value,
            _ => p.freq_y = change.value,
        })
    }
}
```

The boolean options and the buttons complete the panel. `display_options` returns a
`SceneList` of two entities, which the panel splices into its children with
`{display_options()}`; the buttons replace the whole `Params` resource:

```rust
/// Two boolean options: a checkbox and a toggle switch. The panel splices this
/// `SceneList` into its children with `{display_options()}`.
fn display_options() -> impl SceneList {
    bsn_list! {
        @FeathersCheckbox { @caption: bsn! { @caption("Animate phase") } }
        ParamWidget::Animate
        Checked
        on(|change: On<ValueChange<bool>>, mut p: ResMut<Params>| {
            p.animate = change.value;
        })
        --
        @row("Show grid")
        Children [
            @FeathersToggleSwitch
            ParamWidget::Grid
            Checked
            on(|change: On<ValueChange<bool>>, mut p: ResMut<Params>| {
                p.grid = change.value;
            })
        ]
    }
}

fn action_buttons() -> impl Scene {
    bsn! {
        Node { column_gap: px(8), margin: UiRect::top(px(4)) }
        Children [
            @FeathersButton { @caption: bsn! { @caption("Reset") } }
            Node { flex_grow: 1.0 }
            on(|_: On<Activate>, mut p: ResMut<Params>| *p = Params::default())
            --
            @FeathersButton {
                @caption: bsn! { @caption("Preset 5 : 4") },
                @variant: ButtonVariant::Primary,
            }
            Node { flex_grow: 1.0 }
            on(|_: On<Activate>, mut p: ResMut<Params>| {
                *p = Params { freq_x: 5, freq_y: 4, phase: 0.0, damping: 0.03, ..default() };
            })
        ]
    }
}
```

The model-to-view direction has a subtlety that the dashboard did not need. When the
phase animates, `Params` changes every frame. Writing *every* widget's value back every
frame would be wasteful, and worse, it would fight a user who is typing a number into
another field. So `sync_widgets` remembers the last synced `Params` in a `Local` and
only writes the fields that actually differ:

```rust
/// Model -> widgets. Feathers widgets are *controlled*: they show whatever value
/// component they carry, so after each accepted change we write the value back.
/// Only fields that differ from the last sync are written, so a widget the user
/// is currently editing is not disturbed by changes to other fields.
fn sync_widgets(
    params: Res<Params>,
    mut last: Local<Option<Params>>,
    widgets: Query<(Entity, &ParamWidget)>,
    mut commands: Commands,
) {
    let p = &*params;
    let previous = last.replace(p.clone());
    // `true` on the first run, or if the field differs from the last synced value.
    let changed = |same: fn(&Params, &Params) -> bool| {
        previous.as_ref().is_none_or(|o| !same(o, p))
    };
    for (entity, widget) in &widgets {
        let mut entity = commands.entity(entity);
        match widget {
            ParamWidget::FreqX if changed(|o, p| o.freq_x == p.freq_x) => {
                entity.insert(NumberInputValue::I32(p.freq_x));
            }
            ParamWidget::FreqY if changed(|o, p| o.freq_y == p.freq_y) => {
                entity.insert(NumberInputValue::I32(p.freq_y));
            }
            // The phase animates every frame; only sync when the shown value changes.
            ParamWidget::Phase
                if changed(|o, p| round2(o.phase) == round2(p.phase)) =>
            {
                entity.insert(SliderValue(round2(p.phase)));
            }
            ParamWidget::Amplitude if changed(|o, p| o.amplitude == p.amplitude) => {
                entity.insert(NumberInputValue::F32(p.amplitude));
            }
            ParamWidget::Damping if changed(|o, p| o.damping == p.damping) => {
                entity.insert(NumberInputValue::F32(p.damping));
            }
            ParamWidget::Color if changed(|o, p| o.color == p.color) => {
                entity.insert(ColorInputValue(p.color));
            }
            ParamWidget::Animate if changed(|o, p| o.animate == p.animate) => {
                set_checked(&mut entity, p.animate);
            }
            ParamWidget::Grid if changed(|o, p| o.grid == p.grid) => {
                set_checked(&mut entity, p.grid);
            }
            _ => {}
        }
    }
}

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

fn set_checked(entity: &mut EntityCommands, checked: bool) {
    if checked {
        entity.insert(Checked);
    } else {
        entity.remove::<Checked>();
    }
}
```

On the first run there is no previous value, so every widget is written once, which
also makes the code that sets initial values in the scene technically redundant; it is
kept so the panel looks right even before the first sync. Reset and the preset button
simply overwrite `Params`, and this one system updates all eight widgets.

The plot is an immediate-mode drawing, recomputed every frame from `Params`; Chapter 19
covers gizmos in depth:

```rust
fn draw_plot(params: Res<Params>, mut gizmos: Gizmos) {
    if params.grid {
        gizmos
            .grid_2d(
                Isometry2d::from_translation(PLOT_CENTER),
                UVec2::splat(16),
                Vec2::splat(PLOT_RADIUS * 2.0 / 16.0),
                Color::srgb(0.10, 0.11, 0.13),
            )
            .outer_edges();
        let (x, y) = (Vec2::X * PLOT_RADIUS, Vec2::Y * PLOT_RADIUS);
        let axis = Color::srgb(0.25, 0.27, 0.31);
        gizmos.line_2d(PLOT_CENTER - x, PLOT_CENTER + x, axis);
        gizmos.line_2d(PLOT_CENTER - y, PLOT_CENTER + y, axis);
    }
    // Sample the curve over 6 turns of the slower oscillator; fade older parts.
    const SAMPLES: usize = 3000;
    let turns = 6.0;
    let slow = params.freq_x.min(params.freq_y) as f32;
    let t_end = turns * TAU / slow;
    let points = (0..=SAMPLES).map(|i| {
        let s = i as f32 / SAMPLES as f32;
        let t = s * t_end;
        let decay = (-params.damping * t).exp();
        let r = params.amplitude * decay * PLOT_RADIUS;
        let x = (params.freq_x as f32 * t + params.phase * TAU).sin();
        let y = (params.freq_y as f32 * t).sin();
        let color = params.color.with_alpha(1.0 - 0.85 * s);
        (PLOT_CENTER + r * Vec2::new(x, y), color)
    });
    gizmos.linestrip_gradient_2d(points);
}
```

The camera sits at the origin and the panel covers the left part of the window, so the
plot is drawn around `PLOT_CENTER`, shifted to the right. The rest of the UI root is a
transparent node: UI only covers the world where it has a background.

## Common pitfalls

- **No camera, no UI.** UI renders on top of a camera's output. A UI-only app still
  needs `Camera2d`.
- **Lists that grow instead of scrolling.** Flex items default to their content's
  minimum size. Give scroll containers and their growing ancestors
  `min_height: px(0)`, plus `Overflow::scroll_y()` and `ScrollArea` for the wheel.
- **Boxes instead of characters.** The default font is ASCII only. Load a font file for
  degree signs, arrows or non-English text.
- **A slider that snaps back.** Headless and Feathers widgets are controlled. If no
  observer writes the new value back (or no `*_self_update` observer is attached), the
  widget keeps its old value.
- **Mutating immutable state.** `SliderValue` and `SliderRange` cannot be borrowed
  mutably; insert a new value instead.
- **Old interaction code.** `Interaction` and `bevy::ui::widget::Button` are deprecated
  in 0.20. Use `bevy::ui_widgets::Button`, `Hovered` and `Pressed`. Importing the new
  `Button` explicitly shadows the deprecated one from the prelude.
- **Missing keyboard navigation.** `TabNavigationPlugin` is not in `DefaultPlugins`
  (it is in `FeathersPlugins`); without it Tab does nothing.
- **Feathers without its plugins.** Without `FeathersPlugins` (plural), the theme
  resource and the systems and observers that style and drive Feathers widgets are
  missing. The `bevy_feathers` cargo feature must be enabled too.
- **Toggling `display` on a grid.** Showing a page with `Display::Flex` silently turns a
  `Display::Grid` node into a flex row. Toggle visibility on a wrapper node, as the
  dashboard's pages do, or remember each node's own display mode.
- **Treating `TextEditChange` as "text changed".** It also fires for cursor movement.
  Compare the new value with your model before writing.
- **Restyling by polling hundreds of widgets.** Fine for a few buttons; for large UIs
  use `Changed<Hovered>`, `Added<Pressed>` and `RemovedComponents<Pressed>`, or
  lifecycle observers, so idle widgets cost nothing.

## Summary

- A UI element is an entity with a `Node`; `ChildOf`/`Children` form the tree, and a
  camera renders it. taffy computes flexbox and grid layout into `ComputedNode` every
  frame in `PostUpdate`.
- Lengths are `Val`s: `px`, `percent`, `vw`/`vh`, and since 0.20 `em` and `rem`.
  `UiScale` and `RemSize` scale entire interfaces; the default text size follows `RemSize`.
- Text is `Text` + `TextFont` (`FontSource`, `FontSize`, weight) + `TextColor`. The
  default font is ASCII only.
- Boxes are styled with background colors and gradients, borders, `border_radius`
  (with `CornerRadius` corners in 0.20), shadows and outlines. `Overflow::scroll_y()`
  plus `ScrollArea` gives scrolling; `FixedNode` places a node against the window.
- BSN suits UI: scene functions as reusable components, field patches for variants,
  observers and `#Name` references inline.
- `bevy_ui_widgets` provides headless behavior: `Button`, `Checkbox`, `RadioGroup`,
  `Slider`, `TextInput` (with the separate `EditableText` state), `TabList`, scroll
  areas, menus. `Hovered` and `Pressed` replace `Interaction`.
- Widgets are controlled: they emit `Activate` or `ValueChange<T>` and wait for you to
  update their state, unless you attach a `*_self_update` observer.
- Bind UI to ECS state with change-driven sync systems (model to view) and observers
  (view to model), keeping a single source of truth.
- Feathers offers themed, editor-style widgets as scene components with props,
  including scrubbing number fields and a color picker, with contextual theming in 0.20.

## Exercises

1. **A pause overlay.** When the line is stopped, show a semi-transparent overlay over
   the KPI row that says "Line stopped", without changing the layout of anything else.
   *Hint:* an absolutely positioned child with `width: percent(100)`, `height:
   percent(100)` and `Display::None` toggled by `sync_controls`.
2. **A radio group for the product.** Add three radio buttons ("Small", "Medium",
   "Large") that change the ideal rate of every station, as a controlled widget.
   *Hint:* `RadioGroup` on the container, `RadioButton` on each option, an observer for
   `ValueChange<Entity>` that maps the entity to a product; `sync_controls` moves
   `Checked`.
3. **Sortable table.** Clicking a column header sorts the station rows by that column.
   *Hint:* in a grid, the visual order is the child order; reorder the cells with
   `insert_children`, or set `grid_row` on each cell.
4. **Feathers inspector.** Replace the dashboard's hand-styled controls panel with a
   Feathers pane: a `FeathersSlider` for speed, a `FeathersCheckbox` for the heater and a
   `FeathersNumberInput` with a soft limit for a new "target oven temperature".
   *Hint:* keep `LineControl` as the source of truth and reuse the pattern of
   `sync_widgets`.
5. **Responsive layout.** When the window is narrower than 900 pixels, stack the controls
   panel above the detail panel instead of beside it.
   *Hint:* read the window size from `Single<&Window>` and switch the main area's
   `flex_direction` between `Row` and `Column`.
