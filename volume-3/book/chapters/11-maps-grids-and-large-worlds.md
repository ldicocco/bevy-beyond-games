# Chapter 11 · Maps, Grids and Large Worlds

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, fifth chapter. Builds on Volume 1, Chapters
> 11 (the SIR grid), 18 (coordinates and transforms), 20 (fields as meshes) and 25
> (fields on the GPU), on Chapter 8 (shapes), and on Volume 2, Chapters 7 (Avian) and
> 12 (2D floor plans). Crates: `big_space`, `bevy_slippy_tiles`, `bevy_ecs_tilemap`;
> Avian's `f64` feature. Bevy 0.20 status: `big_space` 0.14.0-rc.0 is a release
> candidate built against Bevy 0.20.0-rc.2; `bevy_slippy_tiles` is on 0.19 (0.12.0)
> with no 0.20 work found; `bevy_ecs_tilemap` is on 0.19 (0.19.0) with PR #642. Plan:
> Sections 2.1 (decision 6), 5.2, 7.1, 7.2, 9.5 and 10.

A production line fits in a hall a hundred meters long, and Volume 1's coordinates
handle it without a second thought. Widen the view and that changes. A company with
plants in several cities wants them on one map. A water utility wants its pumping
stations along a sixty-kilometer pipeline. A port wants every crane and container
stack, and a logistics planner wants the trucks between them. Positions now arrive as
latitude and longitude, or as eastings and northings in meters, and the numbers are
large: a UTM northing in central Europe is about five and a half million meters.

Volume 1, Chapter 18 put every position in a `Transform`, whose translation is a
`Vec3` of `f32` values. An `f32` has 24 bits of significand, so its precision is
relative: the farther from the origin, the farther apart two neighboring values are.
Between about 4.2 and 8.4 million, neighboring values are half a meter apart. Store a
northing in a transform and every object in the scene snaps to a half-meter grid; a
camera that follows a vehicle at that distance jitters visibly. Nothing breaks with an
error message. The picture becomes wrong.

This chapter is about space at three scales. `big_space` keeps precision across
any distance with integer grid cells and a floating origin. `bevy_slippy_tiles` puts
map tiles under a scene, so a plant appears where it really is. And
`bevy_ecs_tilemap` handles the opposite case, small regular spaces: cellular models
and floor plans drawn as grids whose cells are entities. Next to them, Avian's `f64`
feature does for physics what `big_space` does for transforms, and whether the two
work together is one of the chapter's open checks.

**In this chapter you will learn:**
- how `f32` precision falls with distance from the origin, and when it matters
- three remedies: a local origin, a floating origin with integer grids, and double
  precision
- how `big_space` structures a world into grids, cells and a floating origin
- how map tiles are addressed, and how to place a plant on a map at the right scale
- how to draw cellular models and floor plans as tile entities, and when a texture is
  better
- what Avian's `f64` feature solves next to `big_space`, and what it does not

## How f32 runs out

The spacing between neighboring `f32` values doubles with every power of two:

| Distance from the origin | Spacing of `f32` values | At that distance you find |
|---|---|---|
| 1 m | about 0.12 µm | a part on a fixture |
| 100 m | about 7.6 µm | the far end of a hall |
| 10 km | about 1 mm | the other end of an industrial park |
| 100 km | about 7.8 mm | a pipeline, a region |
| 5,500 km | 0.5 m | a raw UTM northing |

These are the best cases. Every transform multiplication and every subtraction of
nearby large numbers adds error, so the visible error is larger. What matters for
rendering is the error *near the camera*: a millimeter is invisible on a site map and
obvious in a close-up of a gripper.

## Three remedies

Plan:
- **A local origin.** Subtract a site reference point when loading data, keep the
  reference in a resource for converting back. Everything within a few kilometers
  stays precise. This is enough for one plant, and enough for the twin.
- **A floating origin with integer grids** (`big_space`): a position is an integer
  cell plus a small `f32` offset within it, and transforms are computed relative to a
  reference entity near the camera.
- **Double precision** (`f64`): right for the model and for physics far from the
  origin (Avian's `f64` feature), but the GPU still renders in `f32`, so the display
  needs one of the other two.

## big_space

Plan:
- Concepts, with names from 0.13 (check in 0.14): a `BigSpace` root; `Grid`, which
  sets the cell size and can be nested; `CellCoord`, an entity's integer cell;
  `FloatingOrigin`, the entity whose cell is the reference, often the camera;
  `BigSpaceDefaultPlugins`.
- What changes: inside a big space, `Transform` stays the familiar local transform
  within a cell ("uses `Transform`, making it compatible with most of the Bevy
  ecosystem", from the README), and the crate computes `GlobalTransform` relative to
  the floating origin (check how this replaces or coexists with Bevy's propagation,
  Volume 1, Chapter 18).
- Nested grids: a site grid with kilometer cells, each plant a grid of its own.
- Spatial hashing and neighbor lookup per cell (`CellLookup`), compared with Volume 1,
  Chapter 12's hand-built spatial hash.
- Cameras: the controllers of Chapter 4 with a floating origin (check).

## Avian's f64 next to big_space

Plan:
- Avian's `f64` and `parry-f64` features run physics math and positions in double
  precision (plan, Section 7.1).
- With `big_space`, transforms are relative to a cell, and a body can cross a cell
  boundary. Whether Avian's synchronization with `Transform` handles that is the
  plan's open check (Section 7.2).
- The practical answer for plants: a local origin and `f32` physics. `f64` only where
  bodies move over kilometers, such as vehicles on a large site.

## Map tiles

Web maps are cut into **slippy tiles**: square images of 256 pixels in the Web
Mercator projection, addressed by zoom level and column and row. At zoom level *z* the
world is 2^z tiles wide, and one pixel at the equator covers about 156,543 / 2^z
meters. Away from the equator a pixel covers less ground, by the cosine of the
latitude. That is the most common mistake when a plant layout in true meters is
placed on a map: Web Mercator's units are stretched by 1 / cos(latitude), about 1.56
at 50 degrees north, so an unscaled layout comes out a third too small.

Plan:
- `SlippyTilesPlugin`; `SlippyTilesSettings` (endpoint, cache directory, rate limits
  and retries); `DownloadSlippyTilesMessage` to request the tiles around a
  coordinate; `SlippyTileDownloadedMessage` with the cached file (names from 0.12;
  check).
- Tile usage policy: OpenStreetMap's public tile servers are for light use, with
  attribution. A tool used every day needs its own tile server or a commercial
  provider (check the current policy before writing).
- Plants without internet access: a cache filled in advance and shipped with the
  configuration.
- Tiles on a coarse grid of a `big_space`, the plant on a fine one.

## Grids as tile entities

Volume 1 drew grids three ways: the SIR model's grid stayed in the World and went out
as CSV (Volume 1, Chapter 11), the heat-diffusion field became a mesh surface
(Volume 1, Chapter 20), and the Gray-Scott field lived in a texture on the GPU
(Volume 1, Chapter 25). `bevy_ecs_tilemap` adds a fourth: "a tile per entity",
rendered in chunks that each have their own mesh (from the README). That is the right
choice when cells have identity and data: a storage location with its contents, a
floor zone with access rules, a cell of a cellular model you want to click and
inspect.

Plan:
- Map types: square, isometric and hexagonal; hexagonal grids for cellular models
  where all neighbors should be equally far.
- The components of a map and its tiles: position, texture index, color (check names
  in the 0.20 port, PR #642).
- Volume 1's SIR model as a tilemap: 100 × 100 tiles colored by compartment counts,
  picked to inspect a cell's agents.
- Floor plans: zones, aisles and storage locations, under the AGV routes of
  Volume 2, Chapter 12.
- When a texture wins: a million cells changing every step belong in a texture and a
  shader (Volume 1, Chapter 25), not in a million entities.

## The example

Plan:
- `ch11_precision` (headless): moves a point by 1 mm at increasing distances from the
  origin in `f32` and `f64`, prints the spacing and the error, then repeats with a
  local origin and with a `big_space` cell and offset.
- `ch11_site_map` (window): three plants on an OpenStreetMap background, each layout
  drawn at the correct scale with lyon outlines (Chapter 8); the camera flies from
  the region to a single station, steady thanks to the floating origin.
- `ch11_cell_grid` (window): Volume 1's SIR model as a tilemap with clickable cells,
  and a warehouse floor plan with zones as a second map.

## The twin, version 2

Plan:
- Optional piece of the capstone (Chapter 15; plan, Section 9.5): the plant on a site
  map, with `big_space` and `bevy_slippy_tiles`.
- The view configuration (Chapter 7) gains a geographic reference point for the
  plant.
  `twin2-core` does not change: the plant's coordinates stay local, and only the view
  places them on the map.

## When not to use these crates

Plan:
- One plant in one hall: a local origin, no `big_space`.
- Precision needed in the model but not on screen: `f64` in the model's own types.
- GIS work (projections, shapefiles, routing on road networks): GIS libraries such
  as `geo` and `proj`, with Bevy only for the view.
- Dense fields: textures and shaders (Volume 1, Chapter 25).
- A fixed site plan: one georeferenced image instead of a tile pyramid.

> [!IMPORTANT]
> **Open questions.** `big_space` has a release candidate for 0.20 built against
> Bevy's rc.2: wait for the final release and recheck the type names. Check whether
> Avian's `f64` feature and `big_space` work together (plan, Section 7.2), and how
> `big_space` interacts with Bevy's transform propagation. `bevy_slippy_tiles` has no
> 0.20 work yet; `bevy_ecs_tilemap` has PR #642. Read OpenStreetMap's tile usage
> policy and attribution rules before shipping an example that downloads tiles.
> Fallback (plan, Section 10): drop the section of any crate that misses the cutoff;
> the precision sections need no crate at all.
