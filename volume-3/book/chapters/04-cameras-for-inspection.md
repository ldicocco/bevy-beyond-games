# Chapter 4 · Cameras for Inspection

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, fourth chapter. Builds on Volume 1, Chapters 20
> (the built-in `PanOrbitCamera` and its mouse-only input plugin), 22 (picking, touch
> pointers) and 23 (sharing the pointer with egui), and on Chapter 2. Crates: none for
> the built-in camera (`bevy_camera_controller`, cargo feature `pan_orbit_camera`);
> `bevy_panorbit_camera` for the turntable. Bevy 0.20 status: the built-in camera ships
> with Bevy 0.20; `bevy_panorbit_camera` 0.35.1 targets Bevy 0.19 and shows no 0.20
> work (no PR, issue or branch; last push 5 September). Plan: Section 11, and 9.2.

Volume 1, Chapter 20 introduced the camera controller that is new in Bevy 0.20,
`PanOrbitCamera`, and found that it moves only when told to: it ships with no input
mapping at all. The same chapter wrote a 140-line plugin that maps the mouse, with the
right button orbiting, the left panning and the wheel zooming. That is enough on a
desktop. It is not enough on a tablet next to a production line or a phone in a
laboratory, where there is no mouse and two fingers have to do what two buttons and a
wheel did.

There is a second complication. The ecosystem has had a crate called
`bevy_panorbit_camera` for years, and its main type is also called `PanOrbitCamera`.
The two share a name and little else. Bevy's controller is an upstreamed version of
`bevy_editor_cam`: a CAD camera that orbits, pans and zooms around whatever is under
the pointer. The crate is a *turntable*: it orbits a fixed focus, keeps yaw, pitch and
radius as its state, and comes with mouse, trackpad and touch input built in. Neither
is a better version of the other. They answer different questions.

This chapter gives the built-in camera the touch input it lacks, compares the two
models in detail, and shows how to choose: a CAD camera for a scene you explore, a
turntable for one object you turn in your hands. It ends with what it takes to move a
viewer from one to the other.

**In this chapter you will learn:**
- how a CAD camera and a turntable camera differ, and why the difference is not cosmetic
- how to map one-finger and two-finger gestures onto the built-in controller
- how to give the built-in camera a fixed pivot when a turntable feel is wanted
- why zoom limits are pixel sizes in one camera and radii in the other, and how to
  convert between them
- how to set a view from code in each model
- how to choose between them, and how to migrate a viewer from the crate to the
  built-in camera

## Two cameras behind one name

A turntable camera has a model of its own. It stores a focus point, two angles and a
distance; every gesture changes those four numbers, and the camera's `Transform` is
computed from them. That makes some things trivial: limiting the pitch is clamping a
number, and "show the front view" is setting the yaw.

A CAD camera has no such model. Its only state is its `Transform`. Every motion starts
with an *anchor*, the point under the pointer converted to the camera's view space,
and moves the camera relative to it: panning keeps the grabbed point under your
finger, zooming moves toward what you point at, orbiting turns around the point you
touched. There is no focus to return to and no pitch to clamp. In exchange, the camera
behaves well in scenes where interesting things sit at very different depths, such as
a production hall, a point cloud or a long conveyor, and works with orthographic views
and floating origins (Chapter 11).

## The comparison

| Aspect | Built-in (Bevy 0.20) | `bevy_panorbit_camera` 0.35 |
|---|---|---|
| Model | anchor under the pointer; state is the `Transform` | fixed `focus`; `yaw`, `pitch`, `radius`, with animated `target_*` fields |
| Input mapping | none; you call `start_orbit`, `start_pan`, `start_zoom`, `send_screenspace_input`, `send_zoom_input`, `end_move` | mouse buttons and modifier keys, trackpad behaviors, touch (`TouchControls`) |
| Zoom limits | `ZoomLimits`: world size of one pixel at the anchor | `zoom_lower_limit`, `zoom_upper_limit` on the radius |
| Angle limits | `OrbitConstraint::Fixed` (no flipping over the top) or `Free` | yaw and pitch limits, `allow_upside_down` |
| Focus bounds | none | `focus_bounds_origin`, `focus_bounds_shape` |
| Views from code | set the `Transform`; `LookToTrigger` animates to a direction | set `target_yaw` and the others; `force_update` |
| egui | your input plugin skips pointers over egui | a `bevy_egui` cargo feature |

Plan:
- Only in the built-in camera: zoom toward the pointer, momentum and smoothing, a
  smooth switch between perspective and orthographic (`DollyZoomTrigger`), `f64`
  maths, and any `bevy_picking` pointer (touch, pen, several viewports) once mapped.

## Touch input for the built-in camera

Plan:
- The controller's protocol from Volume 1, Chapter 20: start a motion with an anchor,
  feed it screen-space deltas or zoom amounts, end it.
- Gestures from raw touches (`Touches`): one finger orbits; with two fingers, the
  change in their distance zooms and the movement of their midpoint pans.
- The anchor comes from picking, which already tracks each finger as a
  `PointerId::Touch` (Volume 1, Chapter 22); the midpoint of two fingers needs its own
  ray (check against the controller's anchor handling).
- Transitions: a second finger arriving mid-orbit ends the orbit and starts pan and
  zoom; lifting one finger must not make the camera jump.
- Tap or drag: picking selects a station on a tap; a drag of more than a few pixels
  cancels the selection so the camera can orbit (the rule plan Section 11.3 describes).
- Bevy's gesture messages cover only some platforms (check: their 0.20 documentation
  says macOS and iOS), so the plugin builds its gestures from touches everywhere.
- Touches over egui are left to egui (`EguiWantsInput`, Volume 1, Chapter 23).
- Testing without a device: scripted touch input, as Volume 1, Chapter 22 scripted a
  virtual pointer (check which messages to write).

## A fixed pivot

Plan:
- Without help, the built-in camera orbits around the point you touched on an object's
  surface, not its center. For one object on a turntable, pass the object's center,
  converted to view space, as the anchor of `start_orbit` and `start_zoom`.
- A toggle between "orbit what I touch" and "orbit the object" in the example.

## Limits in two units

The two cameras limit zoom in different units. The turntable limits its radius: never
closer than 0.12 m, never farther than 1 m. The built-in camera limits the size, in
world units, of one screen pixel at the anchor. For a perspective camera at distance
*d* with a vertical field of view *fov*, a viewport *h* physical pixels high shows
one pixel as

```text
size per pixel = 2 · d · tan(fov / 2) / h
```

With a field of view of 45 degrees and a window 800 pixels high, the radius limits
0.12 m and 1 m become about 0.12 mm and 1.0 mm per pixel. At 1,600 pixels they halve.
The same pixel-size limit is therefore a different distance on a different screen,
and on the web, where the canvas follows the size of the browser window, the effective
distance limits change while the user resizes it.

Plan:
- When pixel sizes are the right unit (a CAD view should stop where a pixel covers a
  micrometer, whatever the screen) and when distances are (a turntable kiosk).
- No pitch limits in the built-in camera: `OrbitConstraint::Fixed` prevents flipping
  over the top, not looking up from below a table (check whether clamping after the
  controller is stable).

## Views from code

Plan:
- Built-in: compute the `Transform` from yaw, pitch and radius around a focus
  yourself, set it while no motion is active, and set `last_anchor_depth` to the
  radius so the next gesture starts at the right depth. `LookToTrigger` for "view along
  X, Y, Z" (Volume 1, Chapter 20).
- Turntable: set `target_yaw`, `target_pitch`, `target_radius`, `target_focus`, and the
  camera animates; `force_update` for a frame that must be right immediately, such as
  a screenshot (Volume 1, Chapter 24).

## Choosing, and moving between them

Plan:
- A scene to explore (the twin, a hall, a point cloud, a large world with `big_space`):
  the built-in camera. One object to turn (a part, a sample, a device on a web page):
  `bevy_panorbit_camera`.
- The crate's `bevy_egui` feature pins a `bevy_egui` version (0.40 in 0.35.1); it must
  match the workbench's (Chapter 2).
- Migrating a turntable viewer to the built-in camera, in plan Section 11.4's steps: an
  input plugin with touch (the largest part), a fixed pivot, zoom limits converted to
  pixel sizes, no pitch limits, and views from code as above.

## The example

Plan:
- `ch04_touch_orbit` (window, also built for the web as in Volume 1, Chapter 28): the
  built-in camera around a machine part on a table, with an input plugin for mouse and
  touch that extends Volume 1's, the fixed-pivot toggle, view buttons in egui, and a
  scripted two-finger demo for screenshots and tests.
- `ch04_turntable` (window): the same part with `bevy_panorbit_camera`: radius and
  pitch limits, focus bounds, preset views animated through `target_*`, touch built in.
- `ch04_view_math` (headless): converts radius limits into pixel-size limits for
  several window heights and checks that a view set from yaw, pitch and radius survives
  a round trip through the `Transform`; prints the table used in the chapter.

## The twin, version 2

Plan:
- Replaces the mouse-only mapping that Volume 2's twin keeps from Volume 1 (plan
  Section 9.2). The twin is a scene, not one object, so it keeps the built-in camera
  and gains touch input, which lets it run on a tablet beside the line. This is
  Volume 3's change to the twin (decision 23), in `twin2-viz-extras`; Chapter 15
  assembles it with the other tools.
- The camera listens only when the pointer is over the scene tab of the workbench
  (Chapter 2); view buttons for top and side views.
- Chapter 5 later moves the camera's buttons and modifiers into input actions.

## When not to use a pan-orbit camera

Plan:
- Walking through a plant hall: `FreeCamera` (Volume 1, Chapter 20).
- 2D schematics: `PanCamera` (Volume 1, Chapter 20; Chapters 8 and 9).
- An operator screen with three fixed viewpoints: no controller, just switch views.
- A desktop-only tool: Volume 1's mouse plugin is enough.

> [!IMPORTANT]
> **Open questions.** Verify with the 0.20 sources: how the controller takes an anchor
> for a two-finger midpoint, whether picking reports touch hits early enough in the
> frame, which touch messages a scripted test should write, and whether pitch can be
> clamped after the controller without fighting it. Test touch on the web (iOS Safari,
> Android Chrome) and on a Windows touch screen. Correct Volume 1's Appendix E sentence
> on `bevy_panorbit_camera` (plan Section 12). Risk: `bevy_panorbit_camera` has no 0.20
> work at all; it has until Volume 3's cutoff in spring 2027 (decision 29). Fallback
> (plan Section 10): the built-in camera only, with touch input; the turntable becomes a
> section on the migration steps, and the comparison stays as text.
