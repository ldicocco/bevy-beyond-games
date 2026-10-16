# Chapter 2 · A Tool Workbench

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, second chapter. Builds on Volume 1, Chapters 23
> (bevy_egui) and 26 (desktop applications), on Chapter 1, and on Volume 2, Chapters 1
> and 3 (the configurations and scenarios it opens), 5 (async) and 6 (device time).
> Crates: `egui_dock` 0.21 or `egui_tiles` 0.17, `egui_table` 0.10, `egui_plot` 0.37,
> `egui_extras` 0.36, all on egui 0.36 like `bevy_egui` 0.43.1; `rfd` 0.17 (no Bevy
> dependency); `bevy_fluent` for the localization section. Bevy 0.20 status: the egui
> crates and `rfd` are ready, so the chapter can be written now; `bevy_fluent` 0.15
> still targets Bevy 0.19 (PR #61 open). Plan: Sections 5.1, 6.2, 9.2 and 10.

Volume 1, Chapter 23 ended with the window most tools start from: a toolbar, an
inspector on the left, a plot at the bottom, and a 3D view fitted into whatever space
the panels left. The code decided that layout. It works until the tool has a second
user. One wants the plot larger, another wants two plots and no 3D view, a third wants
the alarm list next to whatever else is open. Engineering software answers
this with a *workbench*: a set of views (the scene, tables, trends, an inspector, a
log) that the user arranges into tabs and splits, and that the application remembers
the next time it starts.

The egui ecosystem has the parts. Two docking crates, `egui_dock` and `egui_tiles`,
manage the arrangement; `egui_table` shows large tables; `egui_plot`, which you know
from Volume 1, draws the trends; `egui_extras` adds smaller helpers. `rfd` provides the
native file dialogs that Volume 1, Chapter 26 only pointed to. None of these crates
knows about Bevy; they depend on egui alone. This chapter is about putting them
together inside a Bevy application: where the layout lives, how a Bevy camera renders
into a tab, how a table shows ten thousand rows from a query without copying them, and
how a tool speaks the language of the people who use it.

One rule runs through the whole chapter. Every egui crate in the build must use the
same egui version as `bevy_egui`, because two versions of egui are two incompatible
libraries. Volume 1 met the rule with `egui_plot`; a workbench has five such crates,
and they move together or not at all.

**In this chapter you will learn:**
- how to think of a workbench as views plus a layout, and why the two are kept apart
- how `egui_dock` and `egui_tiles` model a layout, and how to choose between them
- how to render a Bevy camera into a tab, and route input to it
- how to show large tables from ECS data with `egui_table`
- how to draw long trends with `egui_plot` without redrawing every sample
- how to open and save files with native dialogs from `rfd`, without blocking a frame
- how to save and restore the layout, and localize a tool with Fluent
- how to keep the egui crates of a workspace on one version

## Views and layouts

A workbench has two kinds of state that are easy to mix up. A *view* is a function
that draws one kind of content from the world: the 3D scene, the station table, the
trend of one signal, the alarm list. A *layout* is the arrangement of views on the
screen: which views are open, which share a tab group, how wide each split is. Views
belong to the application and change when its code changes. Layouts belong to the
user and change when they drag a tab.

Keep them apart, and the rest follows. The layout becomes plain data over a small enum
of view identifiers, so it can be saved, reset, or shipped as a default; the views
become ordinary functions that draw into whatever area they are given. A saved layout
that names a view the application no longer has is then a small, local problem, not a
crash.

## egui_dock or egui_tiles

| Question | `egui_dock` 0.21 | `egui_tiles` 0.17 |
|---|---|---|
| Layout model | a binary tree of splits and tab groups, per surface | a tree of tiles: `Linear`, `Tabs` and `Grid` containers |
| What you implement | `TabViewer`: the `Tab` type, `title` and `ui` | `Behavior`: `pane_ui` and `tab_title_for_pane` |
| Floating windows | yes, as extra surfaces (`add_window`) | (check) |
| Saving | optional `serde` dependency (check the feature) | optional serde for the whole `Tree` |

Plan:
- Both are generic over your tab or pane type, which is where the view enum goes.
- `egui_tiles` divides space by relative shares and can simplify the tree after a
  drag (`SimplificationOptions`); `egui_dock` has a main surface plus floating ones.
- The chapter picks one for the example and the twin and shows the other in a section
  (see the open questions).

## The 3D view as a tab

Plan:
- The tab's rectangle becomes the camera's viewport, converted from egui points to
  physical pixels, exactly as Volume 1, Chapter 23 fitted the view between panels; egui
  keeps its own UI camera.
- Input: the scene tab is itself an egui area, so egui "wants" the pointer over it and
  the run conditions of Volume 1, Chapter 23 would silence the camera. The tab reports
  that the pointer is over the scene (a resource written by the view; check the
  cleanest way), and the camera of Chapter 4 listens only then.
- A hidden tab turns its camera off, so a closed scene costs no GPU time.
- Several scene views (top, side, perspective) are several cameras, one per tab.
- The alternative: render to a texture (Volume 1, Chapter 24) and show it as an egui
  image. Simpler routing, one more copy; when each is the better choice.

## Tables that scale

Plan:
- Small tables: `egui::Grid`, as in Volume 1; `egui_extras`'s `TableBuilder` for a
  fixed header and a scrolling body.
- `egui_table`: implement `TableDelegate` (`header_cell_ui`, `cell_ui`). Its `prepare`
  call reports the visible rows and columns before drawing, so the view fetches only
  those rows from a query. Several header rows (`HeaderRow`) and a fixed left column
  (`SplitScroll`) suit a station list with grouped measurements.
- Sorting and filtering are yours: keep a sorted list of entities in a resource and
  rebuild it when the sort key changes (`Changed<...>`), not every frame.

## Trends with egui_plot

Plan:
- A trend is Volume 1, Chapter 23's plot over a long history. A day of one-second
  samples is 86,400 points for perhaps 800 pixels: hand egui a minimum and a maximum per
  pixel column instead.
- Time on the x axis is the device time of Volume 2, Chapter 6, not the frame time.
- Several trends with one shared time axis (check the linking API in `egui_plot` 0.37).

## Files with rfd

Plan:
- Volume 1, Chapter 26 opened files by drag and drop. Users also expect "Open..." and
  "Save As...": `rfd::FileDialog` with `add_filter`, `pick_file` and `save_file`.
- `FileDialog` blocks until the user closes it, which freezes the frame loop.
  `AsyncFileDialog` returns a future; run it as a task and receive the path through a
  channel (Volume 1, Chapter 13; Volume 2, Chapter 5).
- Platform rules: dialogs on the main thread (check macOS with Bevy 0.20);
  `set_parent` attaches the dialog to its window (check the window handle in 0.20).
- `MessageDialog` for "discard unsaved changes?" (Volume 1, Chapter 26's close
  confirmation); recent files in `bevy_settings`.

## Remembering the layout

Plan:
- The layout tree, serialized with serde, stored with the user's settings (Volume 1,
  Chapter 26) or in a file of its own (decide in the example).
- A version number; unknown views are dropped, new views get a default place; a
  "reset layout" command (Chapter 5).

## Localizing a tool

Tools in plants and laboratories are used by people who do not all read English, and
an operator who misreads a label is not a cosmetic problem. Localization is more than
replacing strings. Messages have variables ("3 stations blocked") and plural rules that
differ between languages; numbers use a decimal comma in much of Europe; some words
must not be translated at all, such as signal tags and unit symbols.

Plan:
- Project Fluent's `.ftl` files: one message per id, with variables and plurals.
- `bevy_fluent`: `FluentPlugin` loads Fluent files as assets; a `Locale` resource and a
  `Localization` built with `LocalizationBuilder` from `BundleAsset`s; a fallback
  chain from the requested locale to a default (check the 0.20 version's flow).
- Views look up message ids instead of literals; switching language at run time.
- Pseudo-localization (longer, accented strings) to find clipped labels.

## One egui version

Plan:
- `bevy_egui`, `egui_plot`, the docking crate, `egui_table`, `egui_extras` and
  `egui-snarl` (Chapter 3) pinned together in the workspace (plan Section 10);
  `cargo tree --duplicates` shows a second egui.
- A lagging crate, such as `bevy-inspector-egui` (Chapter 1), holds back the workbench.

## The example

Plan:
- `ch02_workbench` (window): a production cell in a docked workbench with five views:
  scene, station table, trends, alarm list, log. The layout is saved on exit and
  restored on start; "Open recording..." loads a CSV of sensor readings (the sample of
  Volume 1, Chapter 26) through an asynchronous `rfd` dialog; `--lang de` switches to
  German.
- `ch02_big_table` (window): ten thousand sensor entities in an `egui_table`, sorted
  by any column, only the visible rows fetched in `prepare`, frame time on screen.
- `ch02_layout_roundtrip` (headless): restores a saved layout, and one from an "older
  version" that names a view the current one lacks; a test, not a demo.

## The twin, version 2

Plan:
- `twin2-workbench` (plan Sections 9.2 and 9.6) replaces the KPI dashboard and alarm
  list (Feathers and BSN) that Volume 2's twin keeps from Volume 1 with a docked egui
  workbench: the 3D view, `egui_plot` trends of throughput, work in progress and
  buffer levels, `egui_table` station and alarm lists, and the inspector tab of
  Chapter 1 (Volume 1's hand-built inspector until that crate is released).
  Chapter 15 assembles it with the other tools.
- Relies on refactoring 7, made in Volume 2 (plan Section 9.3): the 3D scene and the
  UI as separate plugins.
- A File menu opens line configurations (Volume 2, Chapter 1) and scenarios (Volume 2,
  Chapter 3) with `rfd`; English and German texts.

## When not to build a workbench

Plan:
- An operator screen with a fixed purpose: a fixed layout in `bevy_ui` and Feathers
  (Volume 1, Chapter 21) cannot be rearranged until the alarm list is hidden.
- Touch-first tools: dragging tabs with a finger is awkward; fixed screens work better.
- One plot and three sliders: Volume 1, Chapter 23's panels are enough.
- A single-language team: skip Fluent, but still keep texts in one place.

> [!IMPORTANT]
> **Open questions.** Choose between `egui_dock` and `egui_tiles` with a trial in the
> example (decision 22): check floating windows in `egui_tiles`, the serde features of
> both, and which handles a Bevy viewport tab more cleanly. Check how to route pointer
> input to a scene tab, `rfd`'s main-thread rules on macOS with Bevy 0.20, and how
> `egui_plot` 0.37 links axes. Risks: the localization section depends on `bevy_fluent`,
> still on Bevy 0.19 (PR #61), and has until Volume 3's cutoff in spring 2027 (decision
> 29); the fallback (plan Section 10) is `fluent-bundle` through a small asset loader,
> or dropping the section. The egui crates must all move to the next egui version
> together.
