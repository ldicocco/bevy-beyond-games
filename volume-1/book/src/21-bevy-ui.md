# User Interfaces with bevy_ui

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

```rust,ignore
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
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:text}}
```

and a KPI card built from it:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:kpi}}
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
{{#include ../../code/examples/examples/ch21_dashboard/main.rs:model}}
```

Nothing here knows about UI. `Station` is a component on four model entities;
`LineControl` is what the operator sets; `Kpis` and `AlarmLog` are what the simulation
reports. The simulation is three small systems chained in `FixedUpdate`, which runs at
20 Hz with one simulated second per step, so the line runs twenty times faster than
real time (Chapter 9). The first one updates each station:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/main.rs:simulate}}
```

Each station follows a first-order thermal model and produces at its ideal rate times
the line speed, with a slow deterministic wobble so the numbers look alive. A cold oven
slows down, and the packer jams for 25 seconds every five minutes. The second system
aggregates the stations into the line's KPIs, and the third turns conditions into alarm
messages:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/main.rs:kpis}}
```

A line is as fast as its slowest station. OEE, the standard manufacturing metric, is
availability (here a ten-minute moving average of "the line is producing") times
performance (actual over ideal rate) times quality (a fixed first-pass yield that drops
when the oven is cold). Alarms are logged on the rising and falling edges of each
condition, using a `Local` to remember the previous state. Before the window opens,
`warm_up` runs `FixedUpdate` 600 times by hand, so the trend chart starts with ten
minutes of history:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/main.rs:main}}
```

`(spawn_line, warm_up, ui::spawn_dashboard).chain()` matters: the UI is built from the
station entities, so it must run after they exist.

### The view

`spawn_dashboard` turns the model entities into table rows and spawns the whole UI as
one scene list:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:spawn}}
```

Each row is a list of five grid cells. The cells that show live data carry a
`StationCell` that points at the station *entity*, so they derive `FromTemplate`
(Chapter 15); the `station` field is filled from a plain `Entity` variable using the
field shorthand:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:grid}}
```

The grid container lists header cells and rows as two spliced scene lists,
`{header_cells()} -- {rows}`, and CSS grid auto-placement flows them into five columns.
The utilization column is a bar: a fixed-height rail with an inner node whose `width`
the bindings set as a percentage.

The controls panel shows the widgets. The buttons are `Button` entities with an
`on(...)` observer for `Activate`; the slider and checkbox carry observers for their
`ValueChange` events:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:controls}}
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
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:slider}}
```

The thumb lives in an invisible, absolutely positioned track that is one thumb width
narrower than the slider, so `left: percent(0)` to `percent(100)` covers exactly the
usable range. The batch field is a `TextInput` with an initial `EditableText`, styled
by a bordered container. Note the braces in `max_characters: {Some(16)}`: without them,
BSN would read `Some(16)` as a nested patch of a type named `Some` (Chapter 15):

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:text_input}}
```

The tabs use the headless `TabList`. The initially selected tab is chosen from the
command line, so it is passed through a small scene function that receives all three
`#Name` references and picks one; `SelectedTab` holds an `Option<Entity>`, whose
template is an `OptionTemplate`:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:tabs}}
```

### The bindings

All model-to-view systems are registered in one plugin, each guarded by the change it
depends on:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:plugin}}
```

The view-to-model direction is a handful of observers, attached in the scene with
`on(...)`. Each one writes the model and nothing else:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:observers}}
```

When `LineControl` changes, for whatever reason (a click, a keyboard shortcut, a remote
command), one system brings every control back in line with it. This is where the
slider's proposed value becomes its actual value, and where the Start button gets
disabled while the line runs:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:sync_controls}}
```

Updating the table is a join between UI entities and model entities, through the
`Entity` stored in each cell:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:station_cells}}
```

The visual layer reacts to widget state. The slider thumb moves when `SliderValue`
changes, and the selected tab page is shown with `Display::Flex`, the others hidden with
`Display::None`:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:slider_visuals}}
```

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:show_page}}
```

For hover and press feedback, the dashboard simply recomputes the colors of its few
buttons every frame. With a handful of widgets this is cheaper to write and to reason
about than tracking every `Changed<Hovered>`, `Added<Pressed>` and
`RemovedComponents<Pressed>`; with hundreds of widgets you would switch to the
change-driven form:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:restyle}}
```

Finally, alarms are *appended* rather than rebuilt: the system remembers how many log
entries it has already shown and spawns a scene for each new one, inserting it at the
top of the list. Spawning scenes at run time is just `commands.spawn_scene`:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/bindings.rs:alarm_rows}}
```

The Throughput tab is a bar chart made of nothing but UI nodes: sixty bars in a flex row
aligned to the bottom, whose `height` the bindings set as a percentage of the largest
sample. The bars are built with ordinary Rust as a `Vec` of scenes and spliced into the
row with `Children [ {bars} ]`:

```rust
{{#include ../../code/examples/examples/ch21_dashboard/ui.rs:trend}}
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
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:main}}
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
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:params}}
```

The panel is a Feathers pane composed of smaller scenes. Note how little styling it
contains compared with the dashboard: Feathers widgets bring their own. Each widget
carries its initial value, a `ParamWidget` tag and an observer that writes the proposed
value into `Params`:

```rust
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:panel}}
```

The oscillator settings sit in a Feathers `group()`, which propagates the
`Highest` surface level to its widgets. The two integer fields share the `int_input`
scene function; its observer is a `move` closure that captures which field it edits, so
one function serves both:

```rust
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:oscillators}}
```

The boolean options and the buttons complete the panel. `display_options` returns a
`SceneList` of two entities, which the panel splices into its children with
`{display_options()}`; the buttons replace the whole `Params` resource:

```rust
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:buttons}}
```

The model-to-view direction has a subtlety that the dashboard did not need. When the
phase animates, `Params` changes every frame. Writing *every* widget's value back every
frame would be wasteful, and worse, it would fight a user who is typing a number into
another field. So `sync_widgets` remembers the last synced `Params` in a `Local` and
only writes the fields that actually differ:

```rust
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:sync}}
```

On the first run there is no previous value, so every widget is written once, which
also makes the code that sets initial values in the scene technically redundant; it is
kept so the panel looks right even before the first sync. Reset and the preset button
simply overwrite `Params`, and this one system updates all eight widgets.

The plot is an immediate-mode drawing, recomputed every frame from `Params`; Chapter 19
covers gizmos in depth:

```rust
{{#include ../../code/examples/examples/ch21_feathers_panel.rs:plot}}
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
