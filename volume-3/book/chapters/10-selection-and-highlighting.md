# Chapter 10 · Selection and Highlighting

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, fourth chapter. Builds on Volume 1, Chapters
> 22 (picking, selection as a marker component) and 27 (the twin's selection box), on
> Chapters 7 (CAD meshes and their colliders) and 8 (the schematic), and on Volume 2,
> Chapter 10 (collider picking). Crates: `bevy_mod_outline`; `avian3d` for collider
> picking. Bevy 0.20 status: `bevy_mod_outline` is on 0.19 (0.13.0) with no 0.20 work
> found; Avian's release is promised for 17–18 October (PR #1070). Plan: Sections
> 5.1, 7.1, 7.2, 9.2 and 10.

Selecting something has two halves. The first is finding out what the pointer is
over, which Volume 1, Chapter 22 answered with `bevy_picking`: backends report hits,
the hover map decides, observers react. The second is showing the answer. The user
must see at a glance, and without doubt, which machine is under the pointer, which
ones are selected, and which one is raising an alarm. Volume 1 showed it with what it
had: the hovered machine glowed through its material's emissive color, a gizmo ring
on the floor marked the selection, and the twin drew a gizmo box around the selected
station.

Those work for boxes. They work less well for the meshes Chapter 7 loads from CAD
files. Tinting a material changes every part that shares it and competes with the
status colors that already mean something. A bounding box around an L-shaped fixture
says little about its shape and overlaps its neighbors. An **outline** traces the
silhouette, leaves the surface colors free to mean what they mean, and stays readable
over a busy background. `bevy_mod_outline` draws outlines around meshes, with two
techniques this chapter compares.

The chapter also returns to the first half. Bevy's mesh picking tests the pointer's
ray against triangles, and a station model with a few hundred thousand triangles
makes every hover test expensive. Avian's picking backend, which Volume 2, Chapter 10
used on the twin's station boxes, tests against colliders instead: cheaper on
detailed CAD meshes, but it needs colliders, and it hits the collider rather than the
visible surface (plan, Section 7.2). Knowing which to use, and when to combine them,
is part of building a 3D tool that stays responsive.

**In this chapter you will learn:**
- what makes a highlight readable, and why color alone is not enough
- how `bevy_mod_outline` draws outlines, by vertex extrusion or by jump flood
- how to outline composite objects and models loaded from files
- how to show hover, selection and alarm at the same time without conflicts
- how Avian's collider picking compares with mesh picking on CAD meshes
- how one selection can drive the 3D view, the schematic and the inspector

## What a highlight must do

An engineering tool has more states to show than a web page. **Hover** is transient
and follows the pointer. **Selection** is persistent, may include several objects,
and survives a camera move. **Status** comes from the model: running, idle, blocked,
down. **Alarm** demands attention until someone acknowledges it. If all four use the
surface color, they overwrite each other: a selected station that breaks down either
loses its selection color or hides its failure.

The way out is to give each state its own visual channel. Surface color carries
status, as in Volume 1's twin. Outlines carry interaction: thin for hover, thick for
selection. Alarms get a channel that moves or blinks, or a label. Channels that differ
in thickness, style or motion, not only in hue, also keep the view usable for the
many operators who cannot tell red from green.

## Outlines with bevy_mod_outline

Plan:
- `OutlinePlugin`; components `OutlineVolume` (the visible outline: color and
  width), `OutlineStencil` (masks the object's interior) and `OutlineMode` (the
  technique per entity), with `GlobalOutlineMode` as the default. Names from 0.13;
  check the 0.20 port.
- Vertex extrusion: the mesh is drawn again with its vertices pushed outward along
  *outline normals*. Cheap, but it needs smooth outline normals, generated with
  `generate_outline_normals` (from `OutlineMeshExt`) or for every mesh with
  `AutoGenerateOutlineNormalsPlugin`. Without them, hard-edged CAD meshes crack at
  their edges.
- Jump flood: a screen-space technique, robust for thick outlines; it needs about
  log2 of the thickness in pixels passes over the outline's bounding box (from the
  crate's documentation).
- Outlines are drawn in a pass of their own after the main 3D pass, with their own
  depth (check): whether an outline shows through the machine in front of it, and
  how to choose.

## Composite objects and loaded models

Plan:
- A machine made of child meshes (Volume 1, Chapter 22) should get one outline
  around the whole, not one per part: `InheritOutline` on the children,
  `PropagateOutline` to set it for a whole subtree, `StopPropagateOutline` to exclude
  a part (check names and semantics).
- Models spawned from a loaded scene, such as a glTF file: `AsyncWorldInheritOutline`
  applies the outline once the instance exists (the 0.13 name; check). The station
  models of Chapter 7 are not scenes: `CadModelRoot` spawns their parts as children
  and triggers `CadModelSpawned`, whose observer can add the outline components.
- Chapter 7's loader merges an STL file's corners, then splits them again where its
  crease angle keeps an edge sharp, so a box's corner is two or three vertices with one
  position and different normals; check what `generate_outline_normals` does with them.

## Hover, selection and alarm together

Plan:
- State as components: `Hovered` from `bevy_picking` and a `Selected` marker, as in
  Volume 1, Chapter 22; alarms from the model or the signal layer (Volume 2,
  Chapter 6).
- One system derives the outline from the state with a fixed precedence (alarm over
  selection over hover), running only on `Changed` components.
- Multiple selection with a modifier key (input actions, Chapter 5) and box selection
  with a rectangle dragged on screen.
- One selection, several views: `Selected` sits on the model's entity, so the 3D
  view outlines it, the schematic swaps its stroke (Chapter 8), and the inspector
  shows it (Chapter 1).

## Mesh picking or collider picking

Volume 1's mesh backend answers the picking question exactly: it casts the pointer's
ray against the triangles of the meshes in view and reports the nearest hit on the
visible surface, with its normal. The price is that work grows with the triangles
under the pointer. Avian's `PhysicsPickingPlugin` (Volume 2, Chapter 10) answers a
slightly different question: which *collider* does the ray hit? A station represented
by a box or a convex hull is one cheap test, whatever its mesh looks like.

| | Mesh picking (Volume 1, Ch. 22) | Collider picking (Volume 2, Ch. 10) |
|---|---|---|
| Tests against | the triangles of meshes in view | colliders |
| Cost grows with | triangle count | collider complexity |
| Hit lies on | the visible surface | the collider's surface |
| Needs | `MeshPickingPlugin` | Avian, and a collider on each pickable entity |
| Notes | `SimplifiedMesh` as a cheaper proxy | in 3D, only the closest hit is reported |

Plan:
- Recalled from Volume 2, Chapter 10: opt-in picking with
  `PhysicsPickingSettings::require_markers` and the `PhysicsPickable` marker;
  per-camera filtering with `PhysicsPickingFilter` (names from Avian 0.7; check in the
  0.20 release).
- Both backends at once: the hover map merges their hits (Volume 1, Chapter 22).
  Use markers so that each entity is picked by one backend, not two.
- Colliders for picking only: whether the discrete mode of the twin, which runs no
  physics, can keep colliders up to date for queries without running the solver
  (check with Volume 2, Chapter 10).
- Measure: the cost of picking per frame on a CAD mesh with both backends.

## Highlighting without outlines

Plan:
- Material tint (emissive), a gizmo bounding box, a billboarded marker drawn with
  `bevy_vector_shapes` (Chapter 8): what each costs and where each fails.
- This section is also the fallback: if `bevy_mod_outline` misses the cutoff, these
  techniques carry the chapter's highlighting, and the rest of the chapter stands
  without outlines.

## The example

Plan:
- `ch10_select_cell` (window): a robot cell with detailed machine meshes. Hover draws
  a thin outline, a click selects with a thick one, a machine in alarm gets a pulsing
  outline color. A key switches between mesh picking and collider picking, and a
  readout shows the time spent in picking per frame.
- `ch10_outline_modes` (window): the same machine outlined by vertex extrusion and by
  jump flood side by side, with and without generated outline normals, at several
  widths.
- `ch10_pick_cost` (headless): many rays cast against the same geometry with
  `MeshRayCast` (visibility checks off, since no camera renders) and with Avian's ray
  casts (Volume 2, Chapter 10), with timings per mesh size.

## The twin, version 2

Plan:
- Plan, Section 9.2: Volume 2's twin already picks its station boxes by their
  colliders (Volume 2, Chapter 10); this chapter adds outlines from
  `bevy_mod_outline`, in `twin2-viz-extras`. Chapter 15 assembles it.
- In `twin2-viz-extras`, the station models of Chapter 7 are picked by their colliders;
  hover and selection are outlines, status stays in the surface color, alarms pulse.
- The selection is shared with the schematic (Chapter 8) and the workbench
  (Chapter 2); in a multi-user session (Chapter 14), each operator's selection is
  local, not replicated.

## When not to use outlines or collider picking

Plan:
- 2D views: change the stroke of lyon's shapes (Chapter 8).
- A few simple boxes: a material tint or a gizmo box, as in Volume 1.
- Highlighting thousands of objects at once, such as every part of one lot: a color
  change scales better than outlines (check the cost model).
- No Avian in the application, or simple meshes: mesh picking is enough.
- Measuring tools that need the exact point on the surface: mesh picking.

> [!IMPORTANT]
> **Open questions.** `bevy_mod_outline` has no 0.20 work yet. Check after its port:
> the component names, the propagation components, outline normals on STL meshes, and
> how outlines handle occlusion. Collider picking comes from Volume 2, Chapter 10:
> take Avian's picking API from there, and check with it whether colliders can serve
> picking in the discrete mode without running physics. Measure both backends on a
> real CAD mesh before claiming a difference in cost. Fallback (plan, Section 10):
> the chapter stays, with highlighting by materials, gizmos and markers ("Highlighting
> without outlines") in place of outlines; collider picking itself stays in Volume 2,
> Chapter 10.
