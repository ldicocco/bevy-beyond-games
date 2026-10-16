# Chapter 1 · Inspectors from Reflection

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, first chapter. Builds on Volume 1, Chapters 15
> (reflection, with its hand-written editor function), 23 (bevy_egui, where the
> inspector was built by hand) and 27 (the twin's station inspector), and on Volume 2,
> Chapter 20 (the twin, version 2, which keeps that inspector). Crates:
> `bevy-inspector-egui`, on `bevy_egui` 0.43.1. Bevy 0.20 status: not ready. The newest
> release, 0.37.0, targets Bevy 0.19; the 0.20 port is PR #324, open since 18 September
> with no maintainer review. Plan: Sections 5.1, 9.2 and 10.

You have written an inspector three times. Volume 1, Chapter 15 wrote about forty lines
that print and edit any reflected component of any entity, without naming a single
component type, and closed with a claim: every editor, inspector and scripting bridge in
the Bevy ecosystem is a more polished version of that function. Volume 1, Chapter 23
built a panel of drag values and sliders for a few known components, and learned on the
way why an egui system marks its data as changed in every frame. The twin of Volume 1,
Chapter 27 added a station inspector that formats one station's statistics, and
Volume 2's twin kept it. The first knew no types but spoke only text, printing fields
and parsing edits from RON; the other two drew real widgets, but only for the types they
were written for.

`bevy-inspector-egui` joins the two halves. It walks the type registry exactly like the
function of Volume 1, Chapter 15, and for every field it meets it draws an egui widget,
like the panel of Volume 1, Chapter 23: a drag value for a number, a checkbox for a
`bool`, a combo box for an enum, a list with add and remove buttons for a `Vec`. Add one
plugin and every entity, component, resource and asset of a running application becomes
visible and editable. During development that is the fastest way to find out what a
simulation is really doing. In a tool, the same machinery fits into a panel of your own,
for the one entity the user has selected.

This chapter uses the crate in both ways, then opens it up: how it finds a widget for
a type it has never seen, how it edits a component without breaking change detection,
and how you teach it about your own types. That is also what lets you judge when a
hand-built panel is still the better choice.

**In this chapter you will learn:**
- what a reflection-based inspector adds to the hand-built ones of Volume 1, and what
  it costs
- how to add a world, resource, state or asset inspector with one plugin, and keep it
  out of release builds
- how the crate turns the type registry into widgets, one field at a time
- how to put the inspector into your own panel, for the entity the user selected
- how to give fields ranges and custom widgets
- how the inspector avoids the change-detection pitfall of Volume 1, Chapter 23
- what reflection cannot show, and when a hand-built panel is better

## From a function to a crate

Recall the chain of lookups from Volume 1, Chapter 15: the entity's archetype lists its
`ComponentId`s, each `ComponentInfo` gives a `TypeId`, the type registry turns the
`TypeId` into a registration, and the `ReflectComponent` type data fetches the value
as a `dyn Reflect`. From there, the function walked the value and printed each field.
Editing went through a field path and a RON string.

The crate keeps the first half of that chain unchanged and replaces the second. Instead
of printing a field, it looks in the registry for a widget registered for the field's
type; instead of parsing RON typed into a text box, it lets the widget write the value
directly. Everything Volume 1, Chapter 15 said about visibility still holds: a type
that does not derive `Reflect`, or is not registered, is invisible to the inspector,
just as `Conveyor` was "not a registered component" in that chapter's output.

## One line: the quick plugins

Plan:
- The `quick` module: `WorldInspectorPlugin` (entities, resources and assets in one
  window), `ResourceInspectorPlugin<T>`, `StateInspectorPlugin<T>`,
  `AssetInspectorPlugin<A>` and `FilterQueryInspectorPlugin<F>` (only the entities
  matching a query filter, for example all stations).
- Each has `run_if`, so a run condition shows and hides it; toggle it with a key or a
  command (Chapters 5 and 6).
- Keep it behind a cargo feature of your application, as Volume 1, Chapter 17 did for
  BRP: an inspector in a release build is a remote control without a lock.
- Where the window appears: on the primary egui context (check), so Volume 1,
  Chapter 23's dedicated UI camera applies unchanged.

## How it works

Plan:
- Three layers, as the crate's documentation describes them: `reflect_inspector`
  (any `Reflect` value to egui), `inspector_options` (per-field options) and
  `bevy_inspector` (the world, entities, resources and assets).
- Widgets are type data in the registry. `InspectorEguiImpl` plays the role
  `ReflectComponent` played in Volume 1, Chapter 15: a small table of functions, stored
  per type, that the walker looks up. The crate registers them for the standard
  library, glam and Bevy's own types; structs, enums and lists are walked recursively.
- The `bevy_inspector` functions take `&mut World`, so they run in exclusive systems.
  `RestrictedWorldView` splits that access, so the inspector can edit a component
  while it reads an asset the component refers to.
- Cost: one exclusive system per frame, proportional to what is expanded on screen,
  not to the size of the world (to measure in the example).

## Change detection, done right

In Volume 1, Chapter 23, a slider bound to a `ResMut` marked its resource as changed in
every frame: handing a widget `&mut` goes through `DerefMut`, which sets the change
tick whether or not the widget then writes. The chapter offered three fixes. The inspector uses the second one: it reaches
the value through `bypass_change_detection`, lets the widgets edit it, and calls
`set_changed` only when a widget reports a real change. (This is how 0.37's
`ui_for_resource` and `ui_for_entity` are written; check the 0.20 release.)

The consequence works in both directions. A system that waits for `Changed<Oven>`
stays quiet while the inspector merely shows the oven, and it runs once when you drag
the setpoint. An edit made in the inspector is an ordinary change: observers of the
model, BRP watches (Volume 1, Chapter 17) and the dirty flag that guards unsaved work
(Volume 1, Chapter 26) all see it.

## Your own panel

Plan:
- `bevy_inspector::ui_for_entity(world, entity, ui)` for the selected entity, in an
  exclusive system that also reads the selection (picking as in Volume 1, Chapter 22).
- `ui_for_resource::<R>` for one resource; `ui_for_world_entities_filtered` with a
  query filter for a list of entities; the crate's `Filter` adds a name search.
- Placing it in a side panel now and in a tab of Chapter 2's workbench later.
- Read-only display for values the user must not edit (statistics, timestamps):
  `ui_for_value_readonly` exists for single values (check how to do it per component).

## Ranges, units and custom widgets

Plan:
- `#[derive(InspectorOptions)]` with `#[inspector(min = ..., max = ...)]` on fields,
  registered with `#[reflect(InspectorOptions)]`. The illustrative shape:

```rust
// Illustrative only: limits for an oven's setpoint in the inspector.
#[derive(Component, Reflect, Default, InspectorOptions)]
#[reflect(Component, InspectorOptions)]
struct Oven { #[inspector(min = 20.0, max = 250.0)] setpoint_c: f32 }
```

- `NumberOptions` (`between`, `at_least`, `positive`, `with_speed`) for the common cases.
- A custom widget for a domain type through `InspectorEguiImpl`: a temperature newtype
  shown with its unit and limit band, a station state shown as a colored badge.
- Units: reflection knows types, not units. A newtype per quantity gives the inspector
  something to hang a unit on (the same question as the units of Volume 2, Chapter 6).

## What reflection cannot show

Plan:
- Unregistered types, and fields marked `#[reflect(ignore)]`.
- Entity references: shown as entity ids, not as names (check `EntityOptions`). The
  twin's `WorkSlot::part` and `Carried::part` are such fields.
- Derived values. OEE is a method on the statistics, not a field, so the inspector
  cannot show it. Data is what the model stores; a domain view is what an engineer
  wants to read. The twin keeps both.
- Long histories: collapsed by default; a plot (Chapter 2) is the better view.

## The example

Plan:
- `ch01_world_inspector` (window): a small production cell (an oven, a press, two
  conveyors) with `WorldInspectorPlugin`, `ResourceInspectorPlugin` for the speed
  resource and `StateInspectorPlugin` for the run state, all behind a cargo feature
  and toggled with a key.
- `ch01_station_inspector` (window): click a station to inspect it in a side panel
  built with `ui_for_entity`. Options limit the oven's setpoint, a custom widget shows
  the temperature with its unit, and a counter repeats Volume 1, Chapter 23's proof:
  `Changed<Oven>` fires once per real edit, never while the panel only shows the oven.

## The twin, version 2

Plan:
- Replaces the hand-built inspector panel (Feathers) that Volume 2's twin keeps from
  Volume 1 with `bevy-inspector-egui`, as a tab of the workbench in `twin2-workbench`
  (Chapter 2; plan Section 9.2); Chapter 15 assembles it with the other tools.
- Relies on refactoring 1, made in Volume 2 (plan Section 9.3; Volume 2, Chapter 3):
  the model plugin registers types and reflection without running the simulation, so
  the inspector, scenarios and replication clients share one registration.
- A developer tab with the world inspector, behind the twin's development feature.
- The station's KPI view (OEE, utilization) stays a formatted panel, for the reason
  given above.

## When not to use a reflection inspector

Plan:
- Operator interfaces. An inspector shows every field with its Rust name and lets the
  user change any of them. Operators need a few values, in their own words, with
  limits and permissions: a purpose-built panel (Volume 1, Chapter 21 or 23).
- Anything that writes to real equipment (Volume 2, Chapter 6): never through a
  generic editor.
- Remote or headless inspection: BRP and the tools of Chapter 6, with no egui in the
  application at all.
- Three fields of one component: Volume 1, Chapter 23's hand-built panel is shorter
  than the options and registrations.

> [!IMPORTANT]
> **Open questions.** Verify against the 0.20 release: the quick plugins and their
> `run_if`, whether they add `EguiPlugin` themselves, the `ui_for_*` signatures, the
> change-detection behavior described above, and per-component read-only display.
> `bevy_dev_tools` in 0.20 has an `inspection` module ("front-end/backend
> architecture"); check what it provides, since a built-in inspector would change this
> chapter's framing. Risks: PR #324 has had no maintainer review; the same maintainer
> owns `bevy_mod_debugdump` (Chapter 6), and neither repository has had a push since
> June. On 15 October the PR also depended on a fork of `bevy_egui`. The crate has until
> Volume 3's cutoff in spring 2027 (decision 29). Fallback (plan Section 10): the
> chapter moves to the next edition; until then the workbench of Chapter 2 uses the
> hand-built inspector that Volume 2's twin keeps from Volume 1, and published code
> never depends on the PR branch.
