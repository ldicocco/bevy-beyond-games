# Chapter 7 · Engineering Geometry

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, first chapter. Builds on Volume 1, Chapters 16
> (asset loaders) and 20 (meshes, normals, `RenderAssetUsages`, data in its own
> frame), and on Volume 2, Chapters 1 (the configuration), 7 (the physics step),
> 8 (material flow), 9 (mechanisms) and 10 (spatial queries, collider picking).
> Crates: `bevy_obj`, `bevy_stl`; Avian's `collider-from-mesh` feature; `tobj` and
> `stl_io` for the custom loaders. Bevy 0.20 status: no 0.20 work on either loader
> (`bevy_obj` 0.19.0 targets Bevy 0.19, `bevy_stl` 0.18.0 targets 0.18); Avian's
> 0.20 release is promised for 17–18 October. Plan: Sections 5.1, 7.1, 7.2 and 10.

Plant equipment is designed in CAD, and its geometry reaches you as files: a station
housing exported as STL for a 3D printer, a fixture as OBJ from a design review, a
conveyor module from a supplier's download page. Bevy loads glTF natively, and when a
CAD tool can export glTF you should use it. Often it cannot, or the files were made
long ago: STL and OBJ are the formats engineering geometry actually arrives in.
Volume 1's Appendix E named two crates that load them, `bevy_obj` and `bevy_stl`, and
added that for anything more exotic a custom loader is usually straightforward.

This chapter takes both routes: the crates, and a custom loader built from Volume 1,
Chapters 16 and 20. Today the custom loader is also the plan's fallback, since
neither crate has started on Bevy 0.20. The comparison pays off either way, because
the real problems of a CAD file are not in parsing it: units the file does not state,
an up axis that is not Bevy's, and millions of triangles where a few thousand would
do.

Then the second half. A station you can see is not yet a station you can touch.
Volume 2 gave the twin a physical mode: parts ride on belts past light barriers
(Volume 2, Chapter 8), grippers take hold of them (Volume 2, Chapter 9), and the
pointer picks stations by their colliders (Volume 2, Chapter 10). There every station
was a box, with a box collider placed by hand. A station loaded from CAD needs
collision shapes that fit it, and Avian can build them from the loaded meshes in three
ways that differ by orders of magnitude in cost and in fit.

**In this chapter you will learn:**
- what STL and OBJ files contain, and what they leave out
- how `bevy_obj` and `bevy_stl` load them, and how a custom loader over `tobj` or
  `stl_io` compares
- how to bring CAD coordinates, often millimeters with Z up, into Bevy's frame
- what heavy CAD meshes cost, and where to simplify them
- how Avian builds colliders from meshes: convex hulls, convex decomposition and
  triangle meshes
- which kind of collider a housing, a fixture and a moving part need

## What CAD files carry

| Format | Geometry | Units | Also carries |
|---|---|---|---|
| STL (binary or ASCII) | separate triangles with facet normals | not stated | nothing standard |
| OBJ | vertices, normals, texture coordinates, polygon faces | not stated | groups and objects; materials in a separate MTL file |
| glTF | indexed meshes in a scene hierarchy | meters, by specification | materials, hierarchy, animation |
| STEP, IGES | exact surfaces, not triangles | stated | assemblies; must be tessellated outside Bevy |

The table explains most of what follows. A binary STL file is a list of triangles,
each with its own three corners, so a corner shared by six triangles is stored six
times: before smooth normals or a compact mesh are possible, the corners must be
merged. Neither STL nor OBJ states its units. CAD tools often write millimeters, so a
600 mm housing loads as a 600 m building. And many CAD tools treat Z as up, where
Bevy uses Y.

## Loading with the crates

Plan:
- `bevy_obj`: `ObjPlugin` with `ObjSettings`, and a `mesh` and a `scene` module
  (check whether scene loading reads MTL materials and keeps groups as entities); it
  parses with `wobj`.
- `bevy_stl`: `StlPlugin` and `StlLoader`, based on `stl_io`; check whether it merges
  vertices and which normals it produces.
- Both deliver `Mesh` assets (check for `bevy_obj`'s scene mode), spawned with
  `Mesh3d` and a material as in Volume 1, Chapter 18.
- Appendix E's advice, applied: `bevy_obj` released for 0.19 within days of Bevy;
  `bevy_stl` skipped 0.19 entirely.

## A custom loader

The fallback is less work than it sounds, because two of its three parts exist. Volume
1, Chapter 16 wrote `AssetLoader`s with settings, typed errors and labeled sub-assets;
Volume 1, Chapter 20 built `Mesh`es from arrays and computed their normals. A parser
crate supplies the third part: `stl_io` reads STL into vertices and indexed triangles,
and `tobj` reads OBJ into position, normal and index arrays per object. The loader
converts, merges, computes normals, and returns a mesh.

Writing it yourself also buys things the crates may not offer. Settings for the unit
scale and the up axis can live in a `.meta` file next to each model, so the
conversion travels with the file. Each OBJ object can become a labeled sub-asset, so
the gripper of a robot model is an entity of its own. And the loader can log the
triangle count and bounding box of everything it loads, which makes a wrong unit
obvious at once.

Plan:
- One conversion module shared by both formats; settings `unit_scale` and `up_axis`
  (names to settle); `RenderAssetUsages` chosen per use (Volume 1, Chapter 20).
- Errors as a `thiserror` enum, as in Volume 1's CSV loader.

## Units and frames

Volume 1, Chapter 20 put the Lorenz attractor in a frame of its own: a parent entity
whose transform maps data space to world space, so that the data stays as the
textbook writes it. CAD models deserve the same treatment. A parent with a scale of
0.001 and a rotation of -90 degrees about X turns a millimeter, Z-up model into a
meter, Y-up one, while the model's own coordinates still match the drawing an
engineer has open next to the application.

Plan:
- In the frame or in the loader: the frame keeps the file's coordinates, which helps
  when comparing with drawings; loader settings give meshes, and colliders built from
  them, in meters from the start. Check how Avian treats colliders under a scaled
  transform before recommending the frame.
- One choice per project, written down. The twin converts at load time.

## Heavy meshes

Plan:
- A detailed station export can have hundreds of thousands of triangles, and a line of
  thirty stations multiplies that. The example reports memory, load time and frame
  time.
- `RenderAssetUsages::RENDER_WORLD` frees the main-world copy of static meshes
  (Volume 1, Chapter 20), but mesh picking then has no triangles to test; collider
  picking (Volume 2, Chapter 10) tests a simpler shape instead. Colliders must be
  built before the main-world copy goes (check the order).
- Simplify before Bevy: in the CAD tool's export settings (the chord tolerance) or in
  a mesh tool. A twin rarely needs fillets and threads.

## Colliders from meshes

A collider is not a copy of the visual mesh. The physics engine asks different
questions of it: do two shapes overlap, where do they touch, what is the volume and
mass of a body. Convex shapes answer these quickly and robustly; an arbitrary soup of
triangles does not. Avian derives a collider from a mesh in three main ways, which
differ in what they fit, what they cost to build and what they cost in every step
after.

| Collider | Fits the shape | Cost to build | Use it for |
|---|---|---|---|
| Convex hull | the outer envelope; fills every slot and cavity | low | moving parts, simple housings |
| Convex decomposition | closely, as a set of convex pieces | high: seconds for a detailed mesh | concave moving bodies: fixtures, grippers |
| Triangle mesh | exactly, but as a surface without volume | low | static geometry: housings, frames, the floor |

Plan:
- Avian's constructors (names from Avian 0.7; check in 0.20):
  `ColliderConstructor::ConvexHullFromMesh`, `ConvexDecompositionFromMesh`,
  `ConvexDecompositionFromMeshWithConfig` with `VhacdParameters`, `TrimeshFromMesh`;
  `ColliderConstructorHierarchy` for every mesh under a loaded scene; the direct
  functions such as `Collider::convex_hull_from_mesh`; `ColliderCachePlugin`, so the
  same mesh is not processed twice.
- Decomposition is slow: build once, at load time or offline, and cache the result;
  measure how its parameters trade piece count against time.
- Triangle meshes on dynamic bodies: check Avian's support and why it is discouraged.

## One collider per purpose

Plan:
- Housings and frames: static bodies with triangle-mesh colliders, or a few boxes
  placed by hand.
- Parts on belts (Volume 2, Chapter 8): a primitive (box, cylinder) or a convex hull;
  they move, collide often and must be cheap.
- Fixtures and grippers (Volume 2, Chapter 9): a convex decomposition, or primitives
  placed by hand.
- Sensors: never from visual meshes. A light barrier's shape and place come from the
  layout (Volume 2, Chapter 1) and the device it stands for (Volume 2, Chapters 6
  and 8).
- The rule: the visual mesh is for people, the collider for the solver. Derive the
  second from the first only when the result is good enough, and look at it with
  Avian's debug rendering (Volume 2, Chapter 7).

## The example

Plan:
- `ch07_cad_viewer` (window): an STL housing and an OBJ fixture, both authored in
  millimeters with Z up, shown in a CAD frame; triangle counts, bounding boxes and
  load times printed; a wireframe toggle (Volume 1, Chapter 20). It uses the crates if
  they reach 0.20, the custom loaders otherwise.
- `ch07_custom_loader` (headless): the custom STL and OBJ loaders with unit and axis
  settings in `.meta` files; prints statistics and the OBJ file's labeled sub-assets.
- `ch07_mesh_colliders` (window, Avian): the same fixture three times, with a hull, a
  decomposition and a triangle mesh; parts dropped onto each show the difference, and
  the console reports build times and piece counts.

## The twin, version 2

Plan:
- Station models from OBJ or STL files, with colliders, replace the boxes that
  Volume 2's twin kept from Volume 1 (Section 9.2), in `twin2-viz-extras`; Chapter 15
  assembles it. A view configuration of Volume 3's own, a TOML asset loaded like the
  line configuration (Volume 2, Chapter 1), names a model per station type, and the
  layout places it; a station without a model stays a box. Volume 2's line
  configuration stays as released (decision 30).
- The colliders take the place of the hand-placed boxes in collider picking
  (Volume 2, Chapter 10) and in the physical mode (Volume 2, Chapters 8 and 9).
- The models are made for the book, a small set of simple housings and fixtures, so
  their license is clear.

## When not to use the crates

Plan:
- The CAD tool exports glTF: use Bevy's loader, with materials and hierarchy.
- You need unit and axis settings, sub-assets or load statistics: write the loader,
  even when the crates are available.
- A single model: convert it once to glTF, offline, and keep the converted file.
- Colliders: when a part is a box, give it a box. Mesh-derived colliders are for
  shapes that are not.

> [!IMPORTANT]
> **Open questions.** Neither loader has 0.20 work on 15 October: draft the custom
> loader first, and keep the crate sections short until the crates move. Check
> `bevy_obj`'s scene mode, whether `bevy_stl` and `stl_io` merge vertices, and which
> normals each produces. Check Avian 0.20's constructor names, the collider cache,
> colliders under scaled transforms and triangle meshes on dynamic bodies; measure
> decomposition times. Make the sample models. Risks: the loaders; `bevy_stl` has
> skipped a Bevy release before. Avian comes with Volume 2. Fallback (Section 10):
> custom asset loaders over `tobj` and `stl_io` (not Bevy crates), as in Volume 1,
> Chapter 16; if Avian misses Volume 2's cutoff, the collider half moves to the next
> edition with Volume 2's Part II (Physics with Avian).
