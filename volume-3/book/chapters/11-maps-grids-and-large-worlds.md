# Chapter 11 · Maps, Grids and Large Worlds

> [!NOTE]
> **Partly written, 22 October 2026.** Part II, fifth chapter. Written: how `f32`
> runs out, the three remedies (a local origin and double precision in full, the
> floating origin as an idea), map tiles (their arithmetic on 22 October, the tiles
> themselves with `bevy_slippy_tiles` 0.13, its first release for Bevy 0.20, on 23
> December), and grids as tile entities with `bevy_ecs_tilemap` 0.20, released for
> Bevy 0.20 on 21 October. Still planned, in sketch form: `big_space`, which has only a
> release candidate built against Bevy's 0.20.0-rc.2 and a draft port (PR #83), and
> Avian's `f64` feature next to it. Each is written when its crate has a Bevy 0.20 release or a port
> merged on its default branch (plan, Section 10). At Volume 3's cutoff in spring 2027,
> a section whose crate is still missing is dropped; the sections written here need no
> other crate. Builds on Volume 1, Chapters 11 (the SIR grid), 18 (coordinates and
> transforms), 20 (fields as meshes) and 25 (fields on the GPU), and on Chapter 12's
> offscreen benchmark; the planned sections build on Chapter 8 (shapes) and Volume 2,
> Chapter 7 (Avian).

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

This chapter is about space at three scales. At the largest, it measures how `f32`
runs out and what to do about it: a local origin, double precision in the model, and
the idea of a floating origin, which `big_space` implements. In the middle, map tiles
put a plant where it really is, at the right scale. At the smallest, `bevy_ecs_tilemap`
handles small regular spaces: cellular models and floor plans drawn as grids whose
cells are entities that you can query, inspect and click.

**In this chapter you will learn:**

- how `f32` precision falls with distance from the origin, and how to see the error in
  Bevy's own transforms
- three remedies, a local origin, double precision and a floating origin, and which one
  a plant needs
- how Web Mercator map tiles are addressed, and why a plant drawn on them must be scaled
- how to fetch map tiles the way a tile server's usage policy asks, and place them
  around a local origin with `bevy_slippy_tiles`
- how `bevy_ecs_tilemap` keeps a map and every one of its cells as entities, and draws
  them in chunks
- how to turn a click into a tile, since Bevy's picking does not see tiles
- what a changed tile costs, measured against a texture, and when a texture wins

## How f32 runs out

The spacing between neighboring `f32` values doubles with every power of two. The
standard library gives the next representable value, `f32::next_up`, so the spacing
at any coordinate is one subtraction away. The chapter's crate,
`code/crates/ch11-maps-and-grids/`, computes it in `f64`, where the difference is exact:

```rust
/// The gap between `x` and the next larger `f32`: the finest step that a
/// coordinate near `x` can take. Computed in `f64`, where the gap is exact.
pub fn f32_spacing(x: f32) -> f64 {
    f64::from(x.next_up()) - f64::from(x)
}

/// The same for `f64`.
pub fn f64_spacing(x: f64) -> f64 {
    x.next_up() - x
}

/// What a move by `step` meters at coordinate `x` becomes when both ends
/// are stored as `f32`: the distance between the two stored values.
pub fn f32_move(x: f64, step: f64) -> f64 {
    let from = x as f32;
    let to = (x + step) as f32;
    f64::from(to) - f64::from(from)
}
```

`f32_move` asks the practical question: a point moves by some step, and both its old
and its new coordinate are stored as `f32`; how far does it move in the stored values?
The first part of `ch11_precision` prints both at five distances:

```sh
cargo run -p ch11-maps-and-grids --example ch11_precision
```

```text
distance    f32 spacing   f64 spacing   a 1 mm move, stored as f32
1 m            0.119 um     2.2e-16 m   1.000 mm
100 m          7.629 um     1.4e-14 m   999.451 um
10 km        976.562 um     1.8e-12 m   976.562 um
100 km         7.812 mm     1.5e-11 m   0
5,335 km     500.000 mm     9.3e-10 m   0
```

At a meter from the origin, an `f32` resolves a tenth of a micrometer, far finer than
any machine needs. At a hundred meters, the far end of a hall, it still resolves eight
micrometers, and a millimeter move is stored as 0.999 mm. At ten kilometers, the other
end of an industrial park, the spacing is almost a millimeter, and every millimeter move
is stored as exactly one step. At a hundred kilometers, along a pipeline, a millimeter
move vanishes: both ends round to the same value. And at 5,335 km, the northing of a hall
near Munich in UTM zone 32, the spacing is half a meter. In `f64` the same northing is
resolved to a nanometer.

These are the best cases. A position passes through several operations on its way to
the screen, transform propagation, the view matrix and the projection, and each rounds
again. What matters for rendering is the error *near the camera*: a millimeter is
invisible on a site map and obvious in a close-up of a gripper.

The second part of the program puts the half meter in motion. A vehicle drives north at
1 m/s past the hall, and a 60 Hz view samples its position. Stored straight in a
`Transform`, in Bevy's axes, where north is -Z:

```rust
/// A vehicle drives north at 1 m/s, sampled at 60 Hz. Its northing as an
/// `f32` world coordinate, and as an `f32` offset from a local origin.
fn vehicle() {
    let origin = SiteOrigin(HALL);
    println!("\nA vehicle at 1 m/s, sampled at 60 Hz, at northing 5,335,000 m:");
    println!("frame   true (m)   f32 world (m)   f32 local (m)");
    let (mut world_values, mut local_values) = (Vec::new(), Vec::new());
    for frame in 0..=120 {
        let north = HALL.y + f64::from(frame) / 60.0;
        let map = DVec3::new(HALL.x, north, HALL.z);
        // Straight into a Transform, in Bevy's axes (north is -Z).
        let world = -(north as f32);
        // Through the local origin.
        let local = origin.to_local(map).z;
        world_values.push(world);
        local_values.push(local);
        if frame % 15 == 0 {
            println!(
                "{frame:>5} {:>10.4} {:>15.4} {:>15.4}",
                north - HALL.y,
                -f64::from(world) - HALL.y,
                f64::from(-local),
            );
        }
    }
    world_values.dedup();
    local_values.dedup();
    println!(
        "distinct positions in 121 frames: {} in world coordinates, {} local",
        world_values.len(),
        local_values.len()
    );
}
```

```text
A vehicle at 1 m/s, sampled at 60 Hz, at northing 5,335,000 m:
frame   true (m)   f32 world (m)   f32 local (m)
    0     0.0000          0.0000          0.0000
   15     0.2500          0.0000          0.2500
   30     0.5000          0.5000          0.5000
   45     0.7500          1.0000          0.7500
   60     1.0000          1.0000          1.0000
   75     1.2500          1.0000          1.2500
   90     1.5000          1.5000          1.5000
  105     1.7500          2.0000          1.7500
  120     2.0000          2.0000          2.0000
distinct positions in 121 frames: 5 in world coordinates, 121 local
```

In two seconds the vehicle takes five positions on the screen. It stands still for half
a second, jumps half a meter, and stands still again; a camera that follows it shakes
the whole scene with it. The third column comes from the first remedy.

## Three remedies

There are three ways to keep large coordinates out of `f32`, and they work at different
places: before the data enters Bevy, in the model's own types, and in the transforms
themselves.

### A local origin

The simplest remedy is to choose a reference point near the data, subtract it once when
the data is loaded, and keep it for converting back. Everything within a few kilometers
of the reference stays precise. The reference belongs in the model, in `f64`:

```rust
/// A site's reference point, in projected map coordinates: easting, northing
/// and height in meters (UTM, for example), kept in `f64`. Bevy gets `f32`
/// offsets from it, in its own axes: east is +X, up is +Y, north is -Z.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SiteOrigin(pub DVec3);

impl SiteOrigin {
    /// Map coordinates (east, north, up) to a translation for Bevy.
    pub fn to_local(&self, map: DVec3) -> Vec3 {
        let d = map - self.0;
        DVec3::new(d.x, d.z, -d.y).as_vec3()
    }

    /// A Bevy translation back to map coordinates.
    pub fn to_map(&self, local: Vec3) -> DVec3 {
        let d = local.as_dvec3();
        self.0 + DVec3::new(d.x, -d.z, d.y)
    }
}
```

The conversion is also where the axes change. Survey and GIS data come as east, north
and up; Bevy's 3D convention is +X right, +Y up and -Z forward, so east becomes +X,
up becomes +Y, and north becomes -Z. Doing the swap in the one function that converts
coordinates keeps it out of every other system. A survey that gives a point as (691,001,
5,335,002, 523) becomes `Vec3::new(1.0, 3.0, -2.0)` with the hall's corner as origin,
which `tests/precision.rs` checks.

How much does it matter in a real scene? The third part of the program builds one twice.
A hall is an entity whose `Transform` places it; a gripper is its child, 12.345 m east,
3.456 m north and 1.2 m up from the hall's corner, as a CAD model would give it; and a
camera stands 4 m away. Bevy propagates the transforms, and the program computes what
the renderer computes, the gripper in the camera's space:

```rust
for (label, origin) in [
    ("UTM coordinates", SiteOrigin(DVec3::ZERO)),
    ("a local origin", SiteOrigin(HALL)),
] {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    let world = app.world_mut();
    // The hall is placed by its origin; the gripper is a child at its
    // position in the hall, which a CAD model gives exactly.
    let hall = world
        .spawn(Transform::from_translation(origin.to_local(HALL)))
        .with_child(Transform::from_translation(
            corner.to_local(HALL + gripper_in_hall),
        ))
        .id();
    let camera = world
        .spawn(Transform::from_translation(
            origin.to_local(HALL + camera_in_hall),
        ))
        .id();
    app.update();
    // What the renderer computes: the gripper in the camera's space.
    let world = app.world_mut();
    let gripper = world.entity(hall).get::<Children>().unwrap()[0];
    let at = world.get::<GlobalTransform>(gripper).unwrap().translation();
    let view = world
        .get::<GlobalTransform>(camera)
        .unwrap()
        .affine()
        .inverse();
    let seen = view.transform_point3(at);
    println!(
        "{label:<20} {:>21.4}   {}",
        seen.length(),
        length(f64::from((seen - exact).length()))
    );
}
```

With `SiteOrigin(DVec3::ZERO)` the hall's `Transform` holds its raw UTM coordinates;
with the hall's corner as origin it holds zeros. Everything else is the same code:

```text
A gripper seen from a camera 4.0399 m away:
hall placed at       camera to gripper (m)   error
UTM coordinates                     4.0473   53.254 mm
a local origin                      4.0399   0
cells and offsets                   4.0399   12.210 um
  the gripper: cell [691, 5335, 0], offset [12.345, 3.456, 521.200]
```

The gripper is 53 mm off with UTM coordinates in the transforms. Its child offset is
exact, but `GlobalTransform` adds it to the hall's translation in `f32`: the easting
691,012.345 rounds to 691,012.375 on a grid of 1/16 m, and the northing 5,335,003.456
to 5,335,003.5 on a grid of half a meter. The camera's coordinates happen to fall on the
grid, so the error here is the gripper's alone; elsewhere it can reach a quarter of a
meter north and south. With the local origin, the same propagation works with numbers
below twenty, and the result is the exact vector, rounded to an `f32` of that size.

`GlobalTransform` is an `Affine3A` of `f32` values, and the GPU renders in `f32` as well.
No setting of Bevy changes that: the remedy has to keep large numbers away from both.

### Double precision in the model

The first remedy already uses `f64`, in the reference point. More generally, the model
can keep every position in `f64` (`DVec3` from `bevy::math`), as a GIS or a survey tool
does, and convert to `f32` only for the view. At the hall's northing an `f64` resolves a
nanometer, so the model never notices the size of its numbers. The view still needs
small numbers, so double precision in the model is combined with one of the other two
remedies, never a replacement for them.

Physics is the case where the model's own arithmetic must be in double precision, since
a simulation integrates positions step after step and every step rounds. Avian has
features for it, `f64` and `parry-f64`; the planned section below covers them.

### A floating origin

A local origin is fixed. It works when the data clusters around one point, and fails
for a pipeline sixty kilometers long, where some part of the scene is always far from
it. A *floating origin* moves with the camera: positions are stored so that they stay
precise anywhere, and the scene is rendered relative to a reference near the camera.

The usual way to store such positions is an integer cell of a coarse grid plus a small
`f32` offset within the cell. The offset never grows beyond the cell's edge, so it stays
precise wherever the cell is, and differences between nearby positions are computed from
small integers and small offsets:

```rust
/// Edge of a cell of the coarse grid, in meters.
pub const CELL_EDGE: f32 = 1000.0;

/// A position as an integer cell plus an `f32` offset within it: the idea a
/// floating origin builds on. Offsets stay below `CELL_EDGE`, where `f32`
/// resolves 61 µm, wherever the cell is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPos {
    pub cell: I64Vec3,
    pub offset: Vec3,
}

impl GridPos {
    /// From map coordinates in `f64`, as a survey or a CAD file gives them.
    pub fn from_map(map: DVec3) -> Self {
        let edge = f64::from(CELL_EDGE);
        let cell = (map / edge).floor();
        Self {
            cell: cell.as_i64vec3(),
            offset: (map - cell * edge).as_vec3(),
        }
    }

    /// This position relative to `origin`, in `f32`. Cell differences are
    /// small integers near the origin, so the result is as precise as the
    /// offsets wherever the two cells are.
    pub fn relative_to(&self, origin: &GridPos) -> Vec3 {
        (self.cell - origin.cell).as_vec3() * CELL_EDGE + (self.offset - origin.offset)
    }
}
```

```rust
let gripper = GridPos::from_map(HALL + gripper_in_hall);
let camera = GridPos::from_map(HALL + camera_in_hall);
// In map axes; the exact vector in map axes is the difference above.
let seen = gripper.relative_to(&camera);
let error = (seen.as_dvec3() - (gripper_in_hall - camera_in_hall)).length();
println!(
    "{:<20} {:>21.4}   {}",
    "cells and offsets",
    seen.length(),
    length(error),
);
println!(
    "  the gripper: cell {}, offset {:.3}",
    gripper.cell, gripper.offset
);
```

The last two lines of the output above come from it: the gripper is cell (691, 5335, 0)
and offset (12.345, 3.456, 521.2), and seen from the camera it is 12 µm off, the
spacing of an `f32` near 521, the height inside its kilometer cell. `big_space` builds
a full floating origin on this idea: grids that nest, a `GlobalTransform` computed
relative to the floating origin, and spatial lookup per cell. Its section is planned
below.

### Which one a plant needs

- **One plant, one hall, one site of a few kilometers:** a local origin. The model keeps
  the reference in `f64`, the transforms hold meters from it, and nothing else changes.
  This is enough for the twin.
- **Data in map coordinates:** double precision in the model wherever coordinates are
  loaded, stored or exchanged, with a local origin for the view.
- **A region, a pipeline, several sites in one scene:** a floating origin, because no
  fixed reference is near everything the camera can reach.

## big_space

> [!NOTE]
> Planned: `big_space` has no Bevy 0.20 release yet. On 22 October 2026 its newest
> version is 0.14.0-rc.0, a release candidate built against Bevy 0.20.0-rc.2, and its
> port is a draft (PR #83, unchanged since 8 October).

Plan:
- Concepts, with names from 0.13 (check in 0.14): a `BigSpace` root; `Grid`, which sets
  the cell size and can be nested; `CellCoord`, an entity's integer cell;
  `FloatingOrigin`, the entity whose cell is the reference, often the camera;
  `BigSpaceDefaultPlugins`.
- What changes: inside a big space, `Transform` stays the familiar local transform
  within a cell ("uses `Transform`, making it compatible with most of the Bevy
  ecosystem", from the README), and the crate computes `GlobalTransform` relative to the
  floating origin; check how this replaces or coexists with Bevy's propagation, which
  the gripper above went through (Volume 1, Chapter 18).
- `ch11_precision` gains a fourth row for the gripper: the hall in a `big_space` grid,
  next to the hand-built cells and offsets.
- Nested grids: a site grid with kilometer cells, each plant a grid of its own.
- Spatial hashing and neighbor lookup per cell (`CellLookup`), compared with Volume 1,
  Chapter 12's hand-built spatial hash.
- Cameras: the controllers of Chapter 4 with a floating origin (check).
- `ch11_site_map` at several zoom levels: the camera flies from the region to a single
  station, steady thanks to the floating origin, with the tiles on a coarse grid of a
  `big_space` and the plant on a fine one.

## Avian's f64 next to big_space

> [!NOTE]
> Planned, with `big_space`. Avian 0.8, its release for Bevy 0.20, has the features:
> `f64` switches its math to double precision, and `parry-f64` adds the double-precision
> collision library.

Plan:
- What `f64` changes in Avian's types (positions, rotations, `Scalar`), and what stays
  `f32` (`Transform`, rendering).
- With `big_space`, transforms are relative to a cell, and a body can cross a cell
  boundary. Whether Avian's synchronization with `Transform` handles that is the plan's
  open check (Section 7.2).
- The practical answer for plants: a local origin and `f32` physics. `f64` only where
  bodies move over kilometers, such as vehicles on a large site.

## Map tiles

Web maps are cut into **slippy tiles**: square images of 256 pixels in the Web Mercator
projection, addressed by a zoom level $z$ and a column $x$ and row $y$. At zoom level $z$
the world is $2^z$ tiles wide, the columns count east from the 180th meridian and the
rows south from about 85 degrees north. A point at longitude $\lambda$ and latitude
$\varphi$ is in tile

$$x = \left\lfloor \frac{\lambda + 180°}{360°}\, 2^z \right\rfloor, \qquad
y = \left\lfloor \frac{1}{2}\left(1 - \frac{\ln(\tan\varphi + \sec\varphi)}{\pi}\right) 2^z \right\rfloor$$

so the center of Munich, at 48.14° N and 11.58° E, is tile (17438, 11371) at zoom 15.
One pixel covers $156{,}543.03 \cdot \cos\varphi / 2^z$ meters of ground: 0.80 m at
zoom 17 in Munich, against 1.19 m at the equator.

That cosine is the most common mistake when a plant layout in true meters is placed on a
map. Web Mercator stretches the map by $1/\cos\varphi$ to keep shapes right, so a
distance in its units is longer than the same distance on the ground: by 1.50 in Munich,
1.56 at 50 degrees north and 1.68 in Hamburg. A layout drawn in meters on top of the
tiles without that factor comes out a third too small. The factor changes with latitude,
so it is computed for the plant's own reference point, which a local origin already
provides; across a hall a hundred meters long it changes by less than 0.002 percent.

The tiles come from a tile server, which renders them from map data and serves each one
under its own URL: `https://tile.openstreetmap.org/17/69740/45491.png` is the tile at
zoom 17, column 69740, row 45491, a piece of the Theresienwiese in Munich. Fetching them
in a Bevy application is the job of `bevy_slippy_tiles`, whose 0.13.0 of 22 December
2026 is its first release for Bevy 0.20:

```toml
# Map tiles: bevy_slippy_tiles 0.13, its first release for Bevy 0.20 (22
# December 2026). Without its default feature, `display`, which draws each tile
# as a sprite: `ch11_site_map` places the tiles itself.
bevy_slippy_tiles = { version = "0.13.0", default-features = false }
# The HTTP client bevy_slippy_tiles uses, so that the site map can fetch tiles
# under its own name (Chapter 11, "Map tiles"), and the channel that brings
# each answer back from ehttp's thread.
ehttp = "0.7.3"
async-channel = "2.5.0"
```

### Requests, a cache and two messages

The crate works like a small download service on a message bus. `SlippyTilesPlugin`
adds two messages and the systems between them. You write a
`DownloadSlippyTilesMessage`, which names a coordinate (a latitude and longitude, or a
tile's column and row), a zoom level, a tile size and a radius: `Radius(0)` asks for the
tile under the coordinate alone, `Radius(1)` for it and the eight around it, `Radius(2)`
for 25 tiles. For each tile the crate first looks in its cache, a folder in the assets
directory; with `use_cache: true`, a tile found there is not downloaded again. A missing
tile is downloaded on Bevy's IO task pool (Volume 1, Chapter 13) and written to the
cache. Either way the crate answers with a `SlippyTileDownloadedMessage`, which carries
the tile's coordinates and its path in the assets folder, ready for `AssetServer::load`.
`SlippyTilesSettings`, a resource, holds the server's URL (`endpoint`), the cache folder
(`tiles_directory`, `tiles/` by default) and the limits of the downloads: four at a time,
three tries, at most ten requests a second.

With its default feature, `display`, the crate also draws: every tile it reports becomes
a sprite, placed relative to a reference latitude and longitude from the settings. This
chapter's program turns the feature off and places the tiles itself, for two reasons.
One is the local origin, which the program keeps under its own control, as the first
half of the chapter recommends. The other is a detail of 0.13: the crate puts each
sprite's center on the tile's north-west corner, so its map sits half a tile, 128
pixels, west and north of where the same arithmetic puts anything else. A layout drawn on
top of it would be off by half a tile.

### The tile usage policy

Before a program asks OpenStreetMap for tiles, read the OpenStreetMap Foundation's tile
usage policy (<https://operations.osmfoundation.org/policies/tiles/>). The tile servers
are a shared resource without any guarantee of service, and the policy says what a
client must do to use them. In December 2026 it asks, among other things, for:

- **The URL `https://tile.openstreetmap.org/{z}/{x}/{y}.png`,** better configurable
  than written into the program.
- **A User-Agent that names the application,** with a contact if you like. The default
  User-Agents of HTTP libraries are blocked, and so is pretending to be another
  application or a browser. A native application sends no Referer.
- **Caching:** honor the server's caching headers or, if your cache cannot read them,
  keep every tile for at least seven days.
- **No bulk downloading:** only the tiles a user is looking at. Downloading an area in
  advance, prefetching in the background and offline use are not permitted on these
  servers.
- **Attribution on the map,** typically in its bottom-right corner: "© OpenStreetMap
  contributors", linking to <https://www.openstreetmap.org/copyright>. Where a link is
  not possible, as in print, the full URL goes next to the credit.

A tool that a team uses every day is heavier use than the policy has in mind; it calls
for a tile server of your own or a commercial provider, and the end of this section
comes back to that.

`bevy_slippy_tiles` 0.13 handles the URL, the cache and the rate, but not the
User-Agent. Its downloads send one that is a constant in the crate,
`bevy_slippy_tiles/0.7.0 (https://github.com/edouardpoitras/bevy_slippy_tiles)`, the
same for every application that uses it, and no setting changes it. That is the library
default the policy refuses, and a blocked client fares no better with the crate's
retries, which repeat a failed request at once, up to three times.

So `ch11_site_map` downloads the tiles itself, under its own name, and leaves the rest
to the crate: it writes each tile into the crate's cache, then asks the crate for exactly
that tile, and the crate answers from the cache. The crate's own endpoint points at a
port where nothing listens. Should it ever miss a tile in its cache, its download fails
instead of reaching a server under the crate's name:

```rust
.insert_resource(SlippyTilesSettings {
    // The crate's own downloads go nowhere: should it miss a tile in
    // its cache, it fails instead of asking a server under its name.
    endpoint: "http://127.0.0.1:9".into(),
    tiles_directory: "tiles/osm/".into(),
    ..default()
})
.add_plugins(SlippyTilesPlugin)
.insert_resource(TileSource {
    endpoint,
    user_agent: "bevy-beyond-games-ch11-site-map/0.1".into(),
})
```

The `endpoint` comes from `TILE_ENDPOINT` if that is set, and is OpenStreetMap's URL
otherwise. Once the crate lets an application set its User-Agent, the program's fetcher
can go, and the crate downloads by itself.

### Fetching under your own name

A `TileSource` holds the URL and the name, and turns a tile into a request:

```rust
/// Where tiles come from, and the name the application gives when it asks.
/// OpenStreetMap's tile usage policy wants a User-Agent that names the
/// application, and blocks the default ones of HTTP libraries.
#[derive(Resource, Clone, Debug)]
pub struct TileSource {
    /// The server's URL up to the zoom level: `https://tile.openstreetmap.org`.
    pub endpoint: String,
    /// The application's name and version, with a contact if it has one.
    pub user_agent: String,
}

impl TileSource {
    /// The request for one tile: its URL, the User-Agent, and no Referer
    /// (a native application must not send one).
    pub fn request(
        &self,
        zoom: ZoomLevel,
        tile: SlippyTileCoordinates,
    ) -> ehttp::Request {
        let url = format!(
            "{}/{}/{}/{}.png",
            self.endpoint,
            zoom.to_u8(),
            tile.x,
            tile.y
        );
        let headers = [
            ("User-Agent", self.user_agent.as_str()),
            ("Accept", "image/png"),
        ];
        ehttp::Request::new(ehttp::Method::GET, url, &headers)
    }

    /// Fetches one tile's PNG. Every status but 200 is an error: a client that
    /// the server blocks gets 403 or 429, and must not try again at once.
    pub async fn fetch(
        &self,
        zoom: ZoomLevel,
        tile: SlippyTileCoordinates,
    ) -> Result<Vec<u8>, FetchError> {
        // ehttp runs the request on a thread of its own and hands the answer
        // over through a channel. Its `fetch_async` unwraps that send, which
        // panics if the program has quit while a tile was on its way; here a
        // closed channel only means that nobody waits for the tile any more.
        let (answer, received) = async_channel::bounded(1);
        ehttp::fetch(self.request(zoom, tile), move |result| {
            let _ = answer.send_blocking(result);
        });
        let response = received
            .recv()
            .await
            .map_err(|closed| FetchError::Network(closed.to_string()))?
            .map_err(FetchError::Network)?;
        match response.status {
            200 => Ok(response.bytes),
            status => Err(FetchError::Status(status, response.status_text)),
        }
    }
}
```

`ehttp`, the HTTP client the crate uses too, sends the headers it is given: one
User-Agent, the application's, which takes the place of the library's own, and no
Referer. `fetch` treats every answer but 200 as an error, so that a 403 or a 429, the
answers of a server that refuses, never lands in the cache as a tile. The answer comes
back from `ehttp`'s own thread through a channel; `ehttp::fetch_async` does the same, but
panics in that thread when nobody waits for the answer any more, as when the window
closes while a tile is on its way, so `fetch` keeps a channel of its own. Two tests in
`tests/site_map.rs` run a fetch against a server on the loopback interface and read what
it receives: the request line, a single User-Agent with the application's name, no
Referer; and a refusal comes back as `FetchError::Status(403, "Forbidden")`.

The cache is the crate's folder in the assets directory, and the file names are the
crate's too: zoom, column, row and tile size, as in `17.69740.45491.256.tile.png`. The
crate does not export the function that builds them, so the program repeats it:

```rust
/// The file in which bevy_slippy_tiles looks for a tile, relative to the
/// assets folder: its tiles directory, then `zoom.x.y.pixels.tile.png`. The
/// crate does not export this name, so it is repeated here, and the tests
/// check that the crate finds a tile stored under it.
pub fn cache_file(
    settings: &SlippyTilesSettings,
    zoom: ZoomLevel,
    tile: SlippyTileCoordinates,
) -> PathBuf {
    let name = format!(
        "{}.{}.{}.{}.tile.png",
        zoom.to_u8(),
        tile.x,
        tile.y,
        TileSize::Normal.to_pixels()
    );
    PathBuf::from(format!("{}{name}", settings.get_tiles_directory_string()))
}
```

A copied convention breaks silently when the original changes, so a test checks it the
way that counts: it puts a file under that name into a temporary assets folder, asks the
crate for the tile, and expects the crate's answer with that path, with no connection to
the tile server the crate was given.

The program keeps a little state of its own: the tiles it has asked for, those waiting
for a download slot, and the downloads under way. A tile joins the queue the first time
it comes into view, and never again:

```rust
/// The program's side of the tile cache: the tiles it has asked for, those
/// waiting for a download slot, and those on their way.
#[derive(Resource, Default)]
struct Fetches {
    requested: HashSet<SlippyTileCoordinates>,
    waiting: VecDeque<SlippyTileCoordinates>,
    running: Vec<(SlippyTileCoordinates, Task<Result<Fetched, FetchFailed>>)>,
    from_cache: usize,
    downloaded: usize,
    failed: usize,
}

/// How a tile got into the cache.
enum Fetched {
    AlreadyThere,
    Downloaded,
}

type FetchFailed = Box<dyn Error + Send + Sync>;

/// Every tile the camera sees, once: a tile goes to the queue the first time
/// it comes into view, and never again.
fn request_tiles_in_view(
    origin: Res<MapOrigin>,
    camera: Single<(&Transform, &Camera)>,
    mut fetches: ResMut<Fetches>,
) {
    let (transform, camera) = *camera;
    let Some(view) = camera.logical_viewport_size() else {
        return;
    };
    for tile in origin.tiles_in_view(transform.translation.truncate(), view) {
        if fetches.requested.insert(tile) {
            fetches.waiting.push_back(tile);
        }
    }
}
```

Two downloads run at a time, each a task on the IO task pool. The policy names no
number; two is modest:

```rust
fn start_fetches(
    mut fetches: ResMut<Fetches>,
    source: Res<TileSource>,
    settings: Res<SlippyTilesSettings>,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    while fetches.running.len() < DOWNLOADS_AT_A_TIME
        && let Some(tile) = fetches.waiting.pop_front()
    {
        let path = cache_file(&settings, origin.zoom, tile);
        let fetch = fetch_into_cache(
            source.clone(),
            asset_server.clone(),
            origin.zoom,
            tile,
            path,
        );
        fetches.running.push((tile, IoTaskPool::get().spawn(fetch)));
    }
}

/// Puts one tile into bevy_slippy_tiles' cache, unless it is there already,
/// through the assets folder's own reader and writer.
async fn fetch_into_cache(
    source: TileSource,
    assets: AssetServer,
    zoom: ZoomLevel,
    tile: SlippyTileCoordinates,
    path: PathBuf,
) -> Result<Fetched, FetchFailed> {
    let files = assets.get_source(AssetSourceId::Default)?;
    if files.reader().read(&path).await.is_ok() {
        return Ok(Fetched::AlreadyThere);
    }
    let png = source.fetch(zoom, tile).await?;
    files.writer()?.write_bytes(&path, &png).await?;
    Ok(Fetched::Downloaded)
}
```

`fetch_into_cache` uses the reader and the writer of the assets folder, which the
`AssetServer` hands out per asset source (Volume 1, Chapter 16), not `std::fs`: they know
where the folder is (next to the crate's manifest when Cargo runs the program), and the
crate reads its cache through the same reader. A tile already in the cache is not
downloaded again. The cache never expires, which satisfies the seven days; a tool used
for months would revalidate old tiles with the `ETag` the server sends, which is an
exercise below.

When a task finishes, its tile is in the cache, and the program asks the crate for it,
with a radius of 0:

```rust
/// A tile in the cache goes to bevy_slippy_tiles as a request for that one
/// tile, which the crate answers from its cache. A tile that failed is not
/// asked for again: a server that refuses is not to be hammered.
fn finish_fetches(
    mut fetches: ResMut<Fetches>,
    origin: Res<MapOrigin>,
    mut requests: MessageWriter<DownloadSlippyTilesMessage>,
) {
    let Fetches {
        running,
        from_cache,
        downloaded,
        failed,
        ..
    } = &mut *fetches;
    running.retain_mut(|(tile, task)| {
        let Some(result) = future::block_on(future::poll_once(task)) else {
            return true;
        };
        match result {
            Ok(fetched) => {
                match fetched {
                    Fetched::AlreadyThere => *from_cache += 1,
                    Fetched::Downloaded => *downloaded += 1,
                }
                requests.write(DownloadSlippyTilesMessage {
                    tile_size: TileSize::Normal,
                    zoom_level: origin.zoom,
                    coordinates: Coordinates::SlippyTile(*tile),
                    radius: Radius(0),
                    use_cache: true,
                });
            }
            Err(error) => {
                *failed += 1;
                warn!("tile {}/{}: {error}", tile.x, tile.y);
            }
        }
        false
    });
}
```

### Tiles around a local origin

At zoom 17 the world is $2^{17}$ tiles of 256 pixels wide, 33,554,432 pixels, and the
tiles around Munich have their corners near pixel 17,853,440. That is the first half of
this chapter again. Between $2^{24}$ and $2^{25}$ neighboring `f32` values are 2 apart,
so in transforms holding world pixels the tile corners would still be exact, being
multiples of 256, but everything between them, the plant's corners and the camera, would
snap to every other pixel, and the camera would jitter as it pans. The remedy is a local
origin, here a reference point kept in `f64` world pixels:

```rust
/// The site map's local origin: a reference point, kept in world pixels as
/// `f64`, and the zoom level of the tiles. At zoom 17 the world is 33,554,432
/// pixels wide; the view gets `f32` offsets from the reference point instead,
/// in Bevy's 2D axes (x east, y north), one unit per map pixel.
#[derive(Resource, Clone, Copy, Debug)]
pub struct MapOrigin {
    pub zoom: ZoomLevel,
    latitude: f64,
    pixel: DVec2,
}

impl MapOrigin {
    pub fn new(latitude: f64, longitude: f64, zoom: ZoomLevel) -> Self {
        let pixel = world_pixel(latitude, longitude, zoom);
        Self {
            zoom,
            latitude,
            pixel,
        }
    }

    /// The top-left corner of `tile`, relative to the reference point.
    pub fn tile_corner(&self, tile: SlippyTileCoordinates) -> Vec2 {
        let corner = DVec2::new(f64::from(tile.x), f64::from(tile.y)) * TILE_PIXELS;
        self.to_local(corner)
    }

    /// The point `east` and `north` meters from the reference point.
    pub fn meters(&self, east: f64, north: f64) -> Vec2 {
        let per_pixel = ground_resolution(self.latitude, self.zoom);
        (DVec2::new(east, north) / per_pixel).as_vec2()
    }

    /// The same point, computed as if map units were meters: the common
    /// mistake, which forgets Web Mercator's stretch.
    pub fn meters_as_map_units(&self, east: f64, north: f64) -> Vec2 {
        let per_pixel = ground_resolution(0.0, self.zoom);
        (DVec2::new(east, north) / per_pixel).as_vec2()
    }

    /// A world pixel (y south) as an offset from the reference point (y north).
    fn to_local(self, world: DVec2) -> Vec2 {
        let d = world - self.pixel;
        DVec2::new(d.x, -d.y).as_vec2()
    }
}
```

`world_pixel` is the tile formula above without the floor, multiplied by 256.
`tile_corner` turns a tile's column and row into its top-left corner and subtracts the
reference point in `f64`; only the small difference becomes `f32`. Map pixels count rows
downward and Bevy's 2D world counts upward, so `to_local` flips the sign, in that one
place, as `SiteOrigin` swaps the axes in the first half. `meters` divides by the ground
resolution at the reference point's latitude, which is where $\cos\varphi$ comes in:

```rust
/// Meters of ground per pixel at the equator at zoom 0: the equator's
/// 40,075,016.686 m over the 256 pixels of the single tile.
pub const EQUATOR_METERS_PER_PIXEL: f64 = 40_075_016.686 / TILE_PIXELS;

/// Meters of ground one map pixel covers at `latitude` (degrees), zoom `zoom`.
pub fn ground_resolution(latitude: f64, zoom: ZoomLevel) -> f64 {
    EQUATOR_METERS_PER_PIXEL * latitude.to_radians().cos()
        / f64::from(1_u32 << zoom.to_u8())
}

/// How much Web Mercator stretches a length at `latitude`: 1 / cos(latitude).
pub fn mercator_stretch(latitude: f64) -> f64 {
    latitude.to_radians().cos().recip()
}
```

`meters_as_map_units` makes the common mistake on purpose. Web Mercator's coordinates
are called meters, but they are meters only at the equator; dividing by the equator's
resolution is what a layout in meters drawn as if map units were meters amounts to.

Each tile the crate reports becomes a sprite whose top-left corner sits on the tile's
corner. `Anchor::TOP_LEFT` says so, where the crate's own display keeps the default
center:

```rust
/// Each tile the crate reports becomes a sprite whose top-left corner sits
/// where the tile's corner is, relative to the reference point.
fn place_tiles(
    mut commands: Commands,
    mut ready: MessageReader<SlippyTileDownloadedMessage>,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    for tile in ready.read() {
        let corner = origin.tile_corner(tile.get_slippy_tile_coordinates());
        commands.spawn((
            Sprite::from_image(asset_server.load(tile.path.clone())),
            Anchor::TOP_LEFT,
            Transform::from_translation(corner.extend(0.0)),
        ));
    }
}
```

Which tiles are needed follows from the camera. The view is the window's size in pixels
around the camera's position, and `tiles_in_view` turns its corners into a range of
columns and rows, the policy's tiles a user is looking at:

```rust
impl MapOrigin {
    /// The tiles a view of `size` pixels, centered on `center` (relative to
    /// the reference point), shows at least in part.
    pub fn tiles_in_view(
        &self,
        center: Vec2,
        size: Vec2,
    ) -> impl Iterator<Item = SlippyTileCoordinates> + use<> {
        let half = (size / 2.0).as_dvec2();
        let center = DVec2::new(f64::from(center.x), -f64::from(center.y));
        let last = f64::from((1_u32 << self.zoom.to_u8()) - 1);
        // Tile indices of the view's top-left and bottom-right corners.
        let index = |pixel: DVec2| {
            (pixel / TILE_PIXELS)
                .floor()
                .clamp(DVec2::ZERO, DVec2::splat(last))
        };
        let min = index(self.pixel + center - half);
        let max = index(self.pixel + center + half);
        let (x0, x1) = (min.x as u32, max.x as u32);
        let (y0, y1) = (min.y as u32, max.y as u32);
        (y0..=y1)
            .flat_map(move |y| (x0..=x1).map(move |x| SlippyTileCoordinates { x, y }))
    }
}
```

A window of 1280 x 720 pixels shows parts of six columns and four rows, 24 tiles, and a
test checks the count and that each of them overlaps the view. Panning brings new tiles
into view, and only those are fetched.

### The site map

`examples/ch11_site_map.rs` puts it together: an invented plant of three halls, each 100
by 40 meters, on the open ground of the Theresienwiese, the fairground of Munich's
Oktoberfest, where it covers nothing:

```rust
/// The plant's south-west corner, the site map's reference point.
const LATITUDE: f64 = 48.1307;
const LONGITUDE: f64 = 11.5492;
/// 0.80 m of ground per pixel here.
const ZOOM: ZoomLevel = ZoomLevel::L17;
/// Three halls of 100 x 40 m, 20 m apart: east and north of the corner,
/// width and depth, in meters.
const HALLS: [[f64; 4]; 3] = [
    [0.0, 0.0, 100.0, 40.0],
    [0.0, 60.0, 100.0, 40.0],
    [0.0, 120.0, 100.0, 40.0],
];
```

```sh
cargo run -p ch11-maps-and-grids --example ch11_site_map
```

It needs the internet once. After that the tiles come from `assets/tiles/osm/` in the
crate, which `.gitignore` keeps out of the repository, since the policy does not allow
tiles to be shipped. The layout is drawn twice with gizmos, once through `meters` and
once through `meters_as_map_units`:

```rust
/// The halls, once at the ground resolution and once with meters as map units.
fn draw_layout(mut gizmos: Gizmos, origin: Res<MapOrigin>) {
    for [east, north, width, depth] in HALLS {
        let right = (
            origin.meters(east, north),
            origin.meters(east + width, north + depth),
        );
        let wrong = (
            origin.meters_as_map_units(east, north),
            origin.meters_as_map_units(east + width, north + depth),
        );
        for ((min, max), color) in [(right, RIGHT_SIZE), (wrong, WRONG_SIZE)] {
            gizmos.rect_2d((min + max) / 2.0, max - min, color);
        }
    }
}
```

![The site map at zoom 17: three invented halls of 100 by 40 meters on the Theresienwiese in Munich, in blue at the map's ground resolution, in orange with meters taken as map units, two thirds of the size. The scale bar is 100 m, 125 pixels here; of the 24 tiles in view, 20 came from the cache of an earlier run. Map data © OpenStreetMap contributors, https://www.openstreetmap.org/copyright.](../images/screens/ch11_site_map.png)

The credit is in the caption because the attribution guidelines ask, for printed works,
for the credit beside the map and the full URL. The window carries its own, in the
corner the policy names:

```rust
fn setup(
    mut commands: Commands,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    // The camera looks at the middle of the plant.
    let middle = origin.meters(50.0, 80.0);
    commands.spawn((Camera2d, Transform::from_translation(middle.extend(0.0))));
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
        font_size: FontSize::Px(14.0),
        ..default()
    };
    // The policy's attribution, on the map in its bottom-right corner.
    commands.spawn((
        Text::new("© OpenStreetMap contributors"),
        font.clone(),
        TextColor(INK),
        BackgroundColor(PAPER),
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            bottom: px(0),
            padding: UiRect::axes(px(6), px(3)),
            ..default()
        },
    ));
```

The difference between blue and orange is the stretch of the map, 1.50 at this latitude.
Drawn in orange, the plant seems to fit where the blue one would not; the real halls
are half again as long as the orange ones on the map.

### Plants without internet access

Many plant networks have no route to the internet, on purpose. OpenStreetMap's tile
servers cannot fill a cache for them: downloading an area in advance and offline use are
what the policy rules out. The data is another matter. It is open, under the Open
Database License, and so is the software that renders the standard tiles; the
switch2osm project (<https://switch2osm.org>) describes how to run a tile server of
your own. A server inside the plant network, or a commercial provider whose terms allow
offline use, can fill the cache in advance for the site and its surroundings, at the
zoom levels the tool uses. `TILE_ENDPOINT` points the site map at such a server, and a
cache folder that ships with the configuration works without any network, because the
program looks in the cache before it asks. The credit stays with the map either way:
tiles rendered from OpenStreetMap's data are attributed to OpenStreetMap.

## Grids as tile entities

Volume 1 drew grids three ways. The SIR model's grid stayed in the world and went out
as CSV (Volume 1, Chapter 11), the heat-diffusion field became a mesh surface (Volume 1,
Chapter 20), and the Gray-Scott field lived in a texture on the GPU (Volume 1, Chapter
25). `bevy_ecs_tilemap` adds a fourth: "a tile per entity", in the words of its README,
"split into chunks that each have their own mesh". That is the right choice when cells
have identity and data: a storage location with its contents, a floor zone with access
rules, a cell of a cellular model you want to click and inspect. The crate's release
for Bevy 0.20 came out on 21 October 2026, two weeks after Bevy's:

```toml
# Tilemaps: a tile per entity, drawn in chunks. 0.20 is its release for Bevy
# 0.20 (21 October 2026). Only this crate uses it, so it is not in the
# workspace. Its default feature, `render`, draws the maps; it asks Bevy for
# `bevy_core_pipeline`, `bevy_render`, `bevy_asset`, `bevy_sprite_render` and
# `bevy_log`, which the workspace's Bevy already has.
bevy_ecs_tilemap = "0.20.0"
```

### A map is an entity, and so is every tile

A tilemap is an entity with the components that describe the grid: its size in tiles
(`TilemapSize`), the size of a tile's texture in pixels (`TilemapTileSize`), the
distance between tile centers (`TilemapGridSize`, usually the same), the kind of grid
(`TilemapType`), the texture (`TilemapTexture`), where the map sits relative to its
`Transform` (`TilemapAnchor`), and `TileStorage`, which maps each cell to its tile
entity. `TilemapBundle` groups them with the transform, the visibility components, the
chunk size and the material; it is a bundle, not a set of required components, so a map
spawned without it is missing pieces.

A tile is an entity too, with `TileBundle`: its position (`TilePos`, two `u32`
counting from the bottom-left), its texture index, color, visibility and flip, and
`TilemapId`, the map it belongs to. Spawning a map is therefore a little circular:
every tile names the map, and the map's storage names every tile. The usual order is to
spawn the map entity empty, spawn the tiles with its id, and insert the bundle with the
filled storage last. The epidemic of this chapter's example has a tile per cell, and the
cell's counts on the tile:

```rust
fn spawn_epidemic_map(
    commands: &mut Commands,
    texture: Handle<Image>,
    model: &Epidemic,
) {
    let size = TilemapSize::new(model.params.width, model.params.height);
    // The map entity first: every tile names it in its `TilemapId`.
    let map = commands.spawn(EpidemicMap).id();
    let mut storage = TileStorage::empty(size);
    for y in 0..size.y {
        for x in 0..size.x {
            let position = TilePos::new(x, y);
            let counts = model.counts(x, y);
            let tile = commands
                .spawn((
                    TileBundle {
                        position,
                        tilemap_id: TilemapId(map),
                        color: TileColor(cell_color(&counts)),
                        ..default()
                    },
                    // The cell's data, on the tile.
                    counts,
                    ChildOf(map),
                ))
                .id();
            storage.set(&position, tile);
        }
    }
    let tile_size = TilemapTileSize::new(5.0, 5.0);
    commands.entity(map).insert(TilemapBundle {
        size,
        storage,
        tile_size,
        grid_size: tile_size.into(),
        map_type: TilemapType::Square,
        texture: TilemapTexture::Single(texture),
        anchor: TilemapAnchor::Center,
        transform: Transform::from_xyz(-385.0, 0.0, 0.0),
        ..default()
    });
}
```

The link from a tile to its map is a plain `Entity` in a component, not a Bevy
relationship (Volume 1, Chapter 8): nothing keeps it valid, and despawning a map leaves
its tiles behind. That is worse than a leak. The crate's extraction looks up the map of
every tile that changed and unwraps the result, so a tile that outlives its map and
changes once more panics in the render world: a probe written for this chapter
despawned a map, changed one of its tiles a frame later, and stopped at
`called Result::unwrap() on an Err value: NotSpawned` in the crate's `extract.rs`. Make
the tiles children of the map, as the example does with `ChildOf(map)` and as the
crate's own `fill_tilemap` helper does; then despawning the map despawns its tiles.

![The tilemap's data in the two worlds. The map entity indexes its tile entities through TileStorage, and each tile names its map in TilemapId. Your systems write tile components; the extraction copies only the tiles that changed into the render world, where each marks its chunk dirty, and a dirty chunk's mesh is rebuilt.](../images/ch11-tilemap.svg)

### Grids of three shapes

`TilemapType` has three variants. `Square` is the familiar grid. `Isometric` draws a
square grid at an angle, in two layouts (`IsoCoordSystem::Diamond` and `Staggered`),
which suits a floor plan seen at an angle rather than any model. `Hexagon` takes a
`HexCoordSystem`, which says how a cell's two integers map to hexagons: in rows or in
columns, as offset coordinates whose odd or even rows are shifted (`RowOdd`, `RowEven`,
`ColumnOdd`, `ColumnEven`), or as axial coordinates (`Row`, `Column`).

Hexagons matter for cellular models. On a square grid, the eight neighbors of a cell are
at two distances: the four sides at 1, the four corners at $\sqrt 2$. A rule that treats
them alike, such as the epidemic's walk to any cell of the 3 x 3 neighborhood, spreads
faster along the diagonals and turns circles into squares; a rule that uses only the
four sides spreads as diamonds. On a hexagonal grid all six neighbors are equally far,
and fronts stay round. `TilePos::center_in_world` and `TilePos::from_world_pos` handle
every type, and the crate has neighbor helpers for both kinds of grid
(`Neighbors::get_square_neighboring_positions` and
`HexNeighbors::get_neighboring_positions`). The helpers stop at the map's edge; a model
whose grid wraps around, as the epidemic's does, computes its own neighbors and uses the
map only to show them.

### How a map is drawn

The crate draws each tile as a textured quad, and its color is the texture sample
multiplied by the tile's `TileColor`. The texture comes from `TilemapTexture`: one image
cut into tiles of `TilemapTileSize`, a list of images, or a texture array. A grid whose
cells are colors needs no artwork at all. One white image, made in code, takes any color
a tile gives it:

```rust
/// A white square tile of `size` pixels with a transparent margin of
/// `margin` pixels. The map draws texture times `TileColor`, so a white tile
/// takes the tile's color; the shader discards transparent pixels, so the
/// margins show the background as grid lines.
pub fn tile_image(size: u32, margin: u32) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[255, 255, 255, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    for y in 0..size {
        for x in 0..size {
            let inside = (margin..size - margin).contains(&x)
                && (margin..size - margin).contains(&y);
            if !inside {
                image.set_color_at(x, y, Color::NONE).unwrap();
            }
        }
    }
    image
}
```

The shader discards pixels whose alpha is below 0.001, so a transparent margin leaves a
gap between neighboring tiles, and the floor plan below gets its grid lines from it.
Without the crate's `atlas` feature, which is off by default, the image is copied into a
texture array, one layer per tile. That copy needs the image's `COPY_SRC` usage, which
the crate adds itself: a system in `Update` sets it, every frame, on every image a map
uses.

The tiles are not drawn one by one. The render world groups them into chunks of
`TilemapRenderSettings::render_chunk_size` tiles, 64 x 64 by default, and each chunk is
one mesh, culled against the camera's frustum as a whole. Two details of the extraction
decide what a map costs from frame to frame:

- **Only changed tiles are extracted.** The extraction queries tiles with
  `Changed<TilePos>`, `Changed<TileColor>`, `Changed<TileTextureIndex>`,
  `Changed<TileVisible>`, `Changed<TileFlip>` or `Changed<AnimatedTile>`. A map whose
  tiles do not change is not extracted again; what is left is the drawing and a check
  of every tile's change ticks, measured below.
- **A changed tile rebuilds its whole chunk.** In the render world, a tile that arrives
  marks its chunk dirty, and a dirty chunk rebuilds its mesh, all 4,096 tiles of it, and
  uploads it again.

So the cost of a map follows the number of tiles that change, and of chunks they touch,
not the number of tiles. Bevy's change detection (Volume 1, Chapter 5) fires on any
mutable access, even one that writes the same value, so a system that writes every
tile's color every frame, "just in case", rebuilds every chunk every frame. `TileColor`
does not implement `PartialEq`, so `set_if_neq` is not available on it; write it only
when the data behind it changed.

### Cells that carry data

The epidemic is the agent-based SIR model of Volume 1, Chapter 11, written again in
plain Rust in `src/epidemic.rs`, with the same rules: every day each agent walks to a
random cell of its 3 x 3 neighborhood on a grid that wraps around, a susceptible agent
that shares a cell with $k$ infected agents is infected with probability $1 - (1-p)^k$,
and an infected agent recovers with probability $1/8$ a day. It runs denser than Volume
1's, 30,000 agents on 10,000 cells with $p = 0.15$, so that each cell has three agents
on average and the colors mix. Its day is one function:

```rust
/// One day: move, then recover and infect from the state after the move.
pub fn step(&mut self) {
    let (w, h) = (i64::from(self.params.width), i64::from(self.params.height));
    for agent in &mut self.agents {
        // A random cell of the 3 x 3 neighborhood; the grid wraps around.
        let dx = self.rng.random_range(-1..=1i64);
        let dy = self.rng.random_range(-1..=1i64);
        agent.x = (i64::from(agent.x) + dx).rem_euclid(w) as u32;
        agent.y = (i64::from(agent.y) + dy).rem_euclid(h) as u32;
    }
    // The infectious agents per cell at the start of the day.
    let mut infectious = vec![0u32; self.counts.len()];
    for agent in &self.agents {
        if agent.health == Health::Infected {
            infectious[(agent.y * self.params.width + agent.x) as usize] += 1;
        }
    }
    let recover = 1.0 / self.params.infectious_days;
    let escape = 1.0 - self.params.transmission;
    for agent in &mut self.agents {
        let k = infectious[(agent.y * self.params.width + agent.x) as usize];
        agent.health = match agent.health {
            Health::Infected if self.rng.random_bool(recover) => Health::Recovered,
            Health::Susceptible
                if k > 0 && self.rng.random_bool(1.0 - escape.powi(k as i32)) =>
            {
                Health::Infected
            }
            health => health,
        };
    }
    self.day += 1;
    self.count();
}
```

The model knows nothing about tiles. Each tile carries a copy of its cell's counts as a
component, so that any system can query the cells like any other entities:

```rust
/// How many agents of each compartment are in one cell. A component, because
/// each tile of the map carries the counts of its cell.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellCounts {
    pub susceptible: u16,
    pub infected: u16,
    pub recovered: u16,
}

impl CellCounts {
    pub fn total(&self) -> u16 {
        self.susceptible + self.infected + self.recovered
    }
}
```

After each day, one system copies the model's counts into the tiles, and colors a tile
only when its counts changed:

```rust
/// Copies the model's counts into the tiles, touching only the tiles whose
/// cell changed: the map re-extracts a tile, and rebuilds its chunk's mesh,
/// whenever one of its tile components is changed, even to the same value.
fn show_counts(
    model: Res<Model>,
    mut tiles: Query<(&TilePos, &mut CellCounts, &mut TileColor)>,
    mut writes: ResMut<TileWrites>,
) {
    if !model.is_changed() {
        return;
    }
    let mut written = 0;
    for (position, mut counts, mut color) in &mut tiles {
        let now = model.0.counts(position.x, position.y);
        if counts.set_if_neq(now) {
            color.0 = cell_color(&now);
            written += 1;
        }
    }
    writes.0 = written;
}
```

`set_if_neq` compares before it writes, so an unchanged cell does not trigger change
detection, and the color is written only after a real change. The color mixes the
compartments by their counts, pale blue for susceptible, red for infected and dark green
for recovered:

```rust
/// A cell's color: the mix of its agents' compartments, susceptible in pale
/// blue, infected in red, recovered in dark green; an empty cell is dark.
pub fn cell_color(counts: &CellCounts) -> Color {
    let n = f32::from(counts.total());
    if n == 0.0 {
        return Color::srgb(0.10, 0.11, 0.13);
    }
    let s =
        LinearRgba::from(Color::srgb(0.62, 0.72, 0.85)) * f32::from(counts.susceptible);
    let i =
        LinearRgba::from(Color::srgb(0.90, 0.16, 0.12)) * f32::from(counts.infected);
    let r =
        LinearRgba::from(Color::srgb(0.16, 0.42, 0.25)) * f32::from(counts.recovered);
    Color::from((s + i + r) * (1.0 / n))
}
```

How many tiles change in a day? The example's panel counts them: on day 60, 8,518 of the
10,000. An agent-based model moves every agent every day, so almost every cell's counts
change, wherever the epidemic is. The rule above saves little here, and a lot for the
floor plan, whose tiles change only when stock moves. Which of the two a grid is decides
whether tiles are the right way to draw it, as the measurement below shows.

The floor plan is the other kind of grid. It is text in `src/floor.rs`, one character per
square meter, read top row first:

```rust
/// The floor, top row first, one meter per character. A space, or a row that
/// ends early, is outside the building: no floor, and no tile.
pub const LAYOUT: &[&str] = &[
    "##############################",
    "#DDDD..DDDD..DDDD............#",
    "#............................#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR..##########",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....SSSSSSS#",
    "#..................................SSS#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..............................PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR...........#",
    "#.....................................#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR.....OOOOOO#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR.....OOOOOO#",
    "#...............................OOOOOO#",
    "#..XXXXX....CCCC................OOOOOO#",
    "#..XXXXX..............................#",
    "#######################################",
];
```

The building is L-shaped: the top three rows end at the thirtieth character, and a row
that ends early, or a space, is outside. Every cell inside gets a `Zone`, whose methods
give the panel a name and an access rule, and only rack locations get a `Location`, with
a code such as `C07` and their stock:

```rust
/// What a square meter of the floor is for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    Wall,
    Aisle,
    Receiving,
    Rack,
    Picking,
    Shipping,
    Charging,
    Restricted,
    Office,
}
```

```rust
/// A rack location: its code and how many of its pallet places are full.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub code: String,
    pub pallets: u8,
    pub capacity: u8,
}
```

```rust
fn spawn_floor_map(commands: &mut Commands, texture: Handle<Image>, plan: &FloorPlan) {
    let size = TilemapSize::new(plan.width, plan.height);
    let map = commands.spawn(FloorMap).id();
    let mut storage = TileStorage::empty(size);
    // Only the cells inside the building get a tile; the storage keeps
    // `None` for the others.
    for cell in &plan.cells {
        let position = TilePos::new(cell.x, cell.y);
        let mut tile = commands.spawn((
            TileBundle {
                position,
                tilemap_id: TilemapId(map),
                color: TileColor(zone_color(cell.zone, cell.location.as_ref())),
                ..default()
            },
            cell.zone,
            ChildOf(map),
        ));
        // Only rack locations have a `Location`.
        if let Some(location) = &cell.location {
            tile.insert(location.clone());
        }
        storage.set(&position, tile.id());
    }
    let tile_size = TilemapTileSize::new(11.0, 11.0);
    commands.entity(map).insert(TilemapBundle {
        size,
        storage,
        tile_size,
        grid_size: tile_size.into(),
        texture: TilemapTexture::Single(texture),
        anchor: TilemapAnchor::TopLeft,
        transform: Transform::from_xyz(-104.5, 250.0, 0.0),
        ..default()
    });
}
```

Outside the building there are no tiles at all: `TileStorage` holds `None` for those
cells, and the map draws nothing there. Inside, the components are as sparse as the
data: 176 of the 675 tiles are rack locations with a `Location`. A stock report is a
query over `&Location`, the zones a query over `&Zone`, and a system that moves pallets
writes `Location` and the tile's color together. The floor is data in the ECS, and the
tilemap is only how it is drawn.

### Picking a tile

Bevy's picking (Volume 1, Chapter 22) has backends for meshes, sprites and UI nodes. A
tile is none of these: it is an entity with a `TilePos`, drawn as part of a chunk's mesh
that only the render world knows. Picking a tile is therefore a computation, in three
steps. The camera turns the cursor into a point in world space
(`Camera::viewport_to_world_2d`); the map's inverse `GlobalTransform` turns that into
the map's own space; and the crate's `TilePos::from_world_pos` turns that into a cell,
or `None` outside the map:

```rust
/// The tile under `world`, a point in world space (from
/// `Camera::viewport_to_world_2d`, for example), on the map whose
/// `GlobalTransform` is `map`. The crate's `TilePos::from_world_pos` expects
/// a point in the map's own space, so the map's transform is undone first.
pub fn tile_at(
    world: Vec2,
    map: &GlobalTransform,
    size: &TilemapSize,
    grid: &TilemapGridSize,
    tile: &TilemapTileSize,
    map_type: &TilemapType,
    anchor: &TilemapAnchor,
) -> Option<TilePos> {
    let local = map.affine().inverse().transform_point3(world.extend(0.0));
    TilePos::from_world_pos(&local.truncate(), size, grid, tile, map_type, anchor)
}
```

The middle step is the one that is easy to miss. `from_world_pos` takes the anchor into
account, but not the map's transform: it expects a point in the map's space, despite its
name. Given a world point on a map that has been moved, it returns a different tile, or
none, as a test in `tests/picking.rs` shows:

```rust
/// The crate's own conversion expects a point in the map's space. Given a
/// point in world space, it is wrong as soon as the map is moved.
#[test]
fn from_world_pos_ignores_the_maps_transform() {
    let m = map(
        Transform::from_xyz(-104.5, 250.0, 0.0),
        TilemapAnchor::TopLeft,
    );
    let world = center(&m, TilePos::new(9, 11));
    let direct = TilePos::from_world_pos(
        &world,
        &m.size,
        &m.grid,
        &m.tile,
        &m.map_type,
        &m.anchor,
    );
    assert_ne!(direct, Some(TilePos::new(9, 11)));
    assert_eq!(at(&m, world), Some(TilePos::new(9, 11)));
}
```

The crate's own `mouse_to_tile` example undoes the map's `Transform`. That is right for a
map at the top of the hierarchy and wrong for a map that is the child of anything else;
`GlobalTransform` is right for both. A second test, `every_tile_center_maps_back_to_its_tile`,
runs `tile_center` and `tile_at` against each other for every tile of the floor plan,
moved, scaled and rotated, with three anchors.

The example asks every map in turn. The six components that place a map's tiles are one
query item, so that systems can write `Query<MapShape>` and ask it about tiles:

```rust
/// The components that place a map's tiles in the world, as one query item,
/// so that systems can write `Query<MapShape>` and ask it about tiles.
#[derive(QueryData)]
pub struct MapShape {
    pub transform: &'static GlobalTransform,
    pub size: &'static TilemapSize,
    pub grid: &'static TilemapGridSize,
    pub tile: &'static TilemapTileSize,
    pub map_type: &'static TilemapType,
    pub anchor: &'static TilemapAnchor,
}

impl MapShapeItem<'_, '_> {
    /// The tile under a point in world space, if the map has a cell there.
    pub fn tile_at(&self, world: Vec2) -> Option<TilePos> {
        tile_at(
            world,
            self.transform,
            self.size,
            self.grid,
            self.tile,
            self.map_type,
            self.anchor,
        )
    }

    /// The center of a tile in world space.
    pub fn tile_center(&self, pos: &TilePos) -> Vec2 {
        tile_center(
            pos,
            self.transform,
            self.size,
            self.grid,
            self.tile,
            self.map_type,
            self.anchor,
        )
    }
}
```

Two systems use it. One finds the tile under the cursor, and the other selects it on a
click, with a marker component:

```rust
/// The tile under the cursor, in either map.
fn hover_tile(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    egui: Res<EguiWantsInput>,
    maps: Query<(Entity, &TileStorage, MapShape)>,
    mut hover: ResMut<Hover>,
) {
    hover.0 = None;
    // Tiles are not meshes or sprites: Bevy's picking does not see them, and
    // the maps are asked directly. The panel takes the pointer first.
    if egui.wants_any_pointer_input() {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(world) = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok())
    else {
        return;
    };
    for (map, storage, shape) in &maps {
        // Inside the map's rectangle, but maybe a cell without a tile.
        if let Some(position) = shape.tile_at(world)
            && let Some(tile) = storage.get(&position)
        {
            hover.0 = Some(Hovered {
                map,
                position,
                tile,
            });
        }
    }
}

/// A click selects the hovered tile, in place of its map's previous one.
fn select_tile(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    hover: Res<Hover>,
    selected: Query<(Entity, &TilemapId), With<Selected>>,
) {
    let Some(hovered) = hover.0 else {
        return;
    };
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    for (previous, map) in &selected {
        if map.0 == hovered.map {
            commands.entity(previous).remove::<Selected>();
        }
    }
    commands.entity(hovered.tile).insert(Selected);
}
```

A point can be inside a map's rectangle and still have no tile, outside the L-shaped
building, so the storage has the last word. The inspector panel is egui (Chapter 2), and
egui sees the pointer first: `EguiWantsInput::wants_any_pointer_input` keeps a click on
the panel from selecting the tile behind it. Each map keeps at most one `Selected` tile,
and the panel reads the selected tiles' components with ordinary queries.

### What a changed tile costs

How far does a tile per entity go? `ch11_tile_budget` measures it, with the method of
Chapter 12's particle budget: no window, an offscreen image of 1280 x 720 pixels, and a
render-world system that waits for the GPU at the end of every frame, so that a frame's
time includes the GPU's work. For square grids of 100 to 1000 cells a side, it measures
the frame that spawns the tilemap, then the frame time in five cases: no tile changes;
every tile changes color every frame; 1 % of the tiles do, a different 1 % each frame,
either spread over the map or together in a band of rows; and the same grid is a
texture whose every pixel is written every frame and uploaded again:

```rust
match bench.case {
    Case::Static => {}
    Case::AllTiles => {
        for (position, mut color) in &mut tiles {
            let [r, g, b] = wave(position.x, position.y, frame);
            color.0 = Color::srgb(r, g, b);
        }
    }
    Case::OnePercent => {
        // One tile in a hundred, a different one each frame: every chunk
        // has some.
        for (position, mut color) in &mut tiles {
            if (position.x + position.y * side) % 100 == frame % 100 {
                let [r, g, b] = wave(position.x, position.y, frame);
                color.0 = Color::srgb(r, g, b);
            }
        }
    }
    Case::OneBand => {
        // The same number of tiles as a band of rows, which moves each
        // frame: one or two rows of chunks.
        let rows = side / 100;
        let first = (frame * rows) % side;
        for (position, mut color) in &mut tiles {
            if (first..first + rows).contains(&position.y) {
                let [r, g, b] = wave(position.x, position.y, frame);
                color.0 = Color::srgb(r, g, b);
            }
        }
    }
    Case::Texture => {
        // `get_mut` marks the image as modified: the whole texture is
        // uploaded again.
        let handle = bench.texture.clone().unwrap();
        if let Some(mut image) = images.get_mut(&handle)
            && let Some(data) = image.data.as_mut()
        {
            for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % side, i as u32 / side);
                let [r, g, b] = wave(x, y, frame);
                pixel[..3].copy_from_slice(&[
                    (r * 255.0) as u8,
                    (g * 255.0) as u8,
                    (b * 255.0) as u8,
                ]);
            }
        }
    }
}
```

```sh
cargo run -p ch11-maps-and-grids --example ch11_tile_budget
```

```text
cells         spawn    no change  every tile  1 %, spread  1 %, a band  texture
 100 x 100      18 ms     1.42 ms     4.14 ms      1.84 ms      1.85 ms  1.35 ms
 250 x 250      36 ms     1.77 ms    20.61 ms      8.08 ms      3.18 ms  1.33 ms
 500 x 500     149 ms     3.38 ms    84.92 ms     19.62 ms      6.99 ms  1.85 ms
1000 x 1000    632 ms     7.82 ms   377.21 ms     75.54 ms     17.32 ms  5.31 ms
1400 frames in 47.6 s
```

Each number is the median of 60 frames, which other programs on the machine disturb
less than the mean, in the dev profile (Bevy and the tilemap optimized, as the workspace
builds them), on the Apple M4 Pro of Chapter 12. As there, the numbers do not carry over
to another machine, but their proportions do. Four things stand out.

**A tile that changes costs about 0.37 µs a frame**, almost all of it in the crate's
extraction and the chunk rebuilds. A million changing tiles take 377 ms a frame, and a
60 Hz frame of 16.7 ms holds roughly 40,000 of them, a grid of 200 x 200 that changes
everywhere. The epidemic's 10,000 cells, 85 percent of which change each day, cost about
4 ms, well inside a frame.

**Chunks multiply the cost of scattered changes.** The two 1 % columns change the same
10,000 tiles out of a million. Spread one in a hundred, they touch all 256 chunks, and
every chunk rebuilds its mesh of 4,096 tiles: 75.5 ms. In a band of ten rows they touch
one row of chunks, 16 of them, sometimes two rows, and the frame takes 17.3 ms. The same
10,000 tiles as a whole grid of 100 x 100, in four chunks, take 4.1 ms. Where changes
cluster, the chunk size is a setting worth trying (Exercise 4).

**A map that does not change is cheap, not free.** A million static tiles take 7.8 ms a
frame against 1.4 ms for ten thousand: every frame, the crate checks the change ticks of
every tile, and the GPU draws a million quads. Spawning them takes 0.63 s: a million
entities, their twins in the render world (`SyncToRenderWorld`, part of `TileBundle`),
and the first extraction of every tile.

**A texture is in another league.** Writing all million pixels of an image every frame
and uploading it again takes 5.3 ms, seventy times less than changing a million tiles,
and less than keeping a million static tiles on the screen. A texture has no entities to
query and no cells to click, so a tool that needs both draws the field as a texture and
computes the cell under the cursor itself, which is Exercise 3.

The rule that follows: tiles for grids whose cells carry data and change a few at a
time, such as floors, storage locations and zones, and for dense models up to some tens
of thousands of cells; a texture, and a shader if the model can run there (Volume 1,
Chapter 25), for fields that change everywhere every step.

## Putting it together: two grids

The full program is `code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/`:

```sh
cargo run -p ch11-maps-and-grids --example ch11_cell_grid
```

On the left, the epidemic runs at ten days a second, from 20 infected agents in the
cell at the center. On the right, the warehouse floor: its zones in colors, its rack
locations shaded from empty to full, nothing outside the building, and a legend made of
sprites and text under it. A click on a cell of either map outlines it and shows it in
the panel; Space pauses the epidemic. `--demo` selects a cell of each map at start, for
the screenshot below:

![Day 60 of the epidemic. The front, red with the infected, moves outward through the pale blue of the susceptible, leaving the dark green of the recovered behind it; empty cells are dark. The selected cell (76, 49), outlined in yellow, is on the front, and the panel lists its eight agents. On the right, the warehouse floor, with rack location C07 selected: two of its four pallet places are full.](../images/screens/ch11_cell_grid.png)

The panel reads the selected tiles, a cell's counts from its `CellCounts`, a floor
cell's zone and location from its components, and the rest from the model:

```rust
fn panel(
    mut contexts: EguiContexts,
    model: Res<Model>,
    writes: Res<TileWrites>,
    time: Res<Time<Virtual>>,
    cells: Query<(&TilePos, &CellCounts), With<Selected>>,
    floor: Query<(&TilePos, &Zone, Option<&Location>), With<Selected>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::right("inspector")
        .exact_size(300.0)
        .show(&mut root, |ui| {
            let model = &model.0;
            ui.heading("Epidemic");
            let totals = model.totals();
            ui.label(format!(
                "day {}{}",
                model.day,
                if time.is_paused() { " (paused)" } else { "" }
            ));
            ui.label(format!(
                "{} susceptible, {} infected, {} recovered",
                totals.susceptible, totals.infected, totals.recovered
            ));
            ui.colored_label(
                MUTED,
                format!("tiles changed by the last day: {} of 10000", writes.0),
            );
            ui.separator();
            match cells.single() {
                Ok((position, counts)) => {
                    ui.strong(format!("Cell ({}, {})", position.x, position.y));
                    ui.label(format!(
                        "{} susceptible, {} infected, {} recovered",
                        counts.susceptible, counts.infected, counts.recovered
                    ));
                    let first = model.first_infected(position.x, position.y);
                    ui.label(match first {
                        Some(day) => format!("first infection here: day {day}"),
                        None => "no infection here yet".into(),
                    });
                    let agents = model.agents_in(position.x, position.y);
                    let list: Vec<String> = agents
                        .iter()
                        .map(|&i| {
                            let state = match model.agents[i].health {
                                Health::Susceptible => "S",
                                Health::Infected => "I",
                                Health::Recovered => "R",
                            };
                            format!("#{i} {state}")
                        })
                        .collect();
                    ui.label(format!("agents: {}", list.join(", ")));
                }
                Err(_) => {
                    ui.colored_label(MUTED, "Click a cell of the epidemic.");
                }
            }
            ui.separator();
            ui.heading("Warehouse floor");
            match floor.single() {
                Ok((position, zone, location)) => {
                    match location {
                        Some(l) => ui.strong(format!("{}, {}", l.code, zone.name())),
                        None => ui.strong(zone.name()),
                    };
                    ui.label(format!(
                        "cell ({}, {}), 1 m x 1 m",
                        position.x, position.y
                    ));
                    if let Some(l) = location {
                        ui.label(format!("pallets: {} of {}", l.pallets, l.capacity));
                    }
                    ui.label(format!("access: {}", zone.access()));
                }
                Err(_) => {
                    ui.colored_label(MUTED, "Click a cell of the floor.");
                }
            }
            ui.separator();
            ui.colored_label(MUTED, "Click a cell to inspect it. Space pauses.");
        });
    Ok(())
}
```

Clicking along a row shows something about the model, too. The day each cell first saw
an infected agent grows by about two days per cell: along row 50, from day 18 at column
60 to day 58 at column 79. The front moves half a cell a day. The agents walk at most
one cell a day, so the front can never move faster than that, and a test checks the
bound for every cell:

```rust
/// Agents move at most one cell a day, so the infection cannot reach a cell
/// earlier than its distance from the first case, in cells.
#[test]
fn the_front_never_outruns_the_agents() {
    let mut model = Epidemic::new(EpidemicParams::default());
    for _ in 0..60 {
        model.step();
    }
    let ring = |a: u32, b: u32| a.abs_diff(b).min(100 - a.abs_diff(b));
    for y in 0..100 {
        for x in 0..100 {
            if let Some(day) = model.first_infected(x, y) {
                assert!(
                    day >= ring(x, 50).max(ring(y, 50)),
                    "({x}, {y}) on day {day}"
                );
            }
        }
    }
}
```

The crate's other tests check that a seed gives the same epidemic every time, that every
agent is counted in exactly one cell every day, that the floor plan parses into the
right cells with unique location codes, and the spacing and the local origin of the
first part of the chapter.

## The twin, version 2

Plan:
- Optional piece of the capstone (Chapter 16; plan, Section 9.5): the plant on a site
  map, as `ch11_site_map` draws one, and with `big_space` once it is released.
- The view configuration (Chapter 7) gains a geographic reference point for the plant,
  a `SiteOrigin` in `f64`; the factor of the map tiles follows from it.
  `twin2-core` does not change: the plant's coordinates stay local, as the first remedy
  recommends, and only the view places them on the map.
- A floor plan of the hall as a tilemap is possible, but the twin's hall has few zones
  and no rack locations; it pays off for a warehouse or an AGV fleet, where cells carry
  data.

## When not to use these crates

**One plant in one hall.** A local origin is the whole answer: `f64` for the reference,
`f32` meters from it everywhere else, and no crate. `big_space` pays off only when no
single reference is near everything the camera reaches.

**Precision in the model, not on the screen.** Keep the model's own types in `f64`, as
GIS and survey tools do, and convert at the boundary to Bevy.

**GIS work.** Projections, shapefiles, routing on road networks and coordinate
reference systems are the job of GIS libraries such as `geo` and `proj`, with Bevy only
for the view. A tile pyramid is for looking at, not for computing on.

**A fixed site plan.** One georeferenced image, placed with its corner coordinates
through a local origin, is simpler than tiles that need a server.

**Dense fields that change every step.** A diffusion field, a CFD result or an
agent-based model with millions of cells belongs in a texture and a shader (Volume 1,
Chapter 25). The measurement above shows where tiles stop.

**A grid nobody clicks.** If the cells have no identity and no data beyond a value, a
mesh with vertex colors (Volume 1, Chapter 20) or a texture draws it without an entity
per cell.

## Common pitfalls

- **Map coordinates in a `Transform`.** A UTM northing in an `f32` is rounded to half a
  meter, and every child inherits the error. Subtract a local origin in `f64` first.
- **Axes.** Survey data is east, north, up; Bevy's 3D is +X, +Y up, -Z forward. Convert
  in one function, not in every system.
- **`from_world_pos` given a world point.** It expects the map's own space. Apply the
  inverse of the map's `GlobalTransform` first; the map's `Transform` is wrong as soon as
  the map has a parent.
- **Tiles that outlive their map.** `TilemapId` is not a relationship. A changed tile of
  a despawned map panics in the crate's extraction. Make tiles children of the map.
- **Writing every tile every frame.** Change detection fires on any mutable access, and
  each changed tile rebuilds its 64 x 64 chunk. Write a tile only when its data changed;
  `TileColor` has no `PartialEq`, so compare the data behind it.
- **Expecting Bevy's picking to see tiles.** It sees meshes, sprites and UI. Compute the
  tile from the cursor, and let egui or the UI take the pointer first.
- **Neighbor helpers on a torus.** The crate's helpers stop at the edges of the map. A
  model whose grid wraps around computes its own neighbors.
- **A library's User-Agent on someone else's tile server.** OpenStreetMap blocks the
  default User-Agents of HTTP libraries, and `bevy_slippy_tiles` 0.13 sends a fixed one
  of its own. Send your application's name, and no Referer from a native application.
- **Downloading an area in advance.** Only the tiles in view may come from
  OpenStreetMap's servers. A cache filled in advance needs a tile server of your own or
  a provider that allows it.
- **Sprites centered on a tile's corner.** A sprite's anchor is its center by default; a
  tile placed by its corner needs `Anchor::TOP_LEFT`, or the map is half a tile off.

## Summary

- An `f32` has 24 bits of significand: about 0.1 µm of resolution at 1 m, 1 mm at 10 km
  and half a meter at a UTM northing. Bevy's `Transform`, `GlobalTransform` and the GPU
  all work in `f32`.
- The error shows near the camera, and it is silent: positions snap, and a camera that
  follows a moving object jitters.
- A local origin, kept in `f64` and subtracted at the boundary, keeps a plant or a site
  precise; it is also where map axes become Bevy's.
- Double precision belongs in the model wherever coordinates are stored or exchanged; it
  does not replace a local or floating origin for the view.
- A floating origin stores positions as integer cells and small offsets and renders
  relative to a reference near the camera; `big_space` implements it (planned section).
- Web Mercator stretches distances by $1/\cos\varphi$: a layout in true meters on map
  tiles must be scaled by that factor, 1.5 in central Europe.
- `bevy_slippy_tiles` turns a request for the tiles around a coordinate into tiles in
  a cache folder and a message per tile. OpenStreetMap's tile servers want a User-Agent
  that names your application, a cache, only the tiles in view and the credit on the
  map; with 0.13, the application fetches the tiles itself and lets the crate read them
  from its cache.
- At zoom 17 a map is 33.5 million pixels wide: tile positions go through a local origin
  in `f64`, like any other map coordinate.
- `bevy_ecs_tilemap` makes every cell an entity, linked to its map by `TilemapId` and
  indexed by the map's `TileStorage`. Your own components on the tiles make the grid
  queryable data. Tiles should be children of their map.
- The map is drawn in chunks of 64 x 64 tiles; only changed tiles are extracted, and each
  rebuilds its chunk. The cost follows the tiles that change, not the tiles that exist.
- Picking a tile is a computation: cursor to world, world to the map's space through its
  `GlobalTransform`, and `TilePos::from_world_pos`.
- Tiles suit grids whose cells carry data and change sparsely; a texture suits dense
  fields that change everywhere every step.

## Exercises

1. **A hexagonal epidemic.** Run the model on a hexagonal grid, moving each agent to one
   of its six neighbors or keeping it in place, and compare the shape of the front with
   the square grid's.
   *Hint:* `TilemapType::Hexagon(HexCoordSystem::RowOdd)`, and a pointy-top hexagon as
   the tile image's opaque area; the model's offsets depend on whether the row is odd.
   `tile_at` already handles hexagons.

2. **A stock report.** Add a table to the panel with the number of full pallet places per
   rack row (A to H), and let a click on a row's line select its first location.
   *Hint:* a query over `&Location`; the row is the code's first character. Selecting is
   inserting `Selected` on the tile, as `pick` does.

3. **The epidemic as a texture.** Draw the epidemic into an `Image` of 100 x 100 pixels
   on a sprite instead of tiles, and keep clicking a cell working.
   *Hint:* picking a cell of a texture is the same arithmetic without the crate: the
   cursor in the sprite's space, divided by the cell size, floored. The counts move to a
   resource or stay in the model.

4. **Chunk sizes.** Run `ch11_tile_budget` with `render_chunk_size` of 16 x 16 and 256 x
   256 and compare the case where 1 % of the tiles change.
   *Hint:* `TilemapRenderSettings` is one of the bundle's fields. Smaller chunks rebuild
   less per changed tile but draw more meshes.

5. **Fresh tiles.** Store each tile's `ETag` and the time it was fetched next to it in
   the cache, and when a tile older than its `Cache-Control: max-age` comes into view,
   ask the server again with `If-None-Match`, keeping the cached file on a 304.
   *Hint:* `ehttp::Response::headers` has the server's headers, and a request takes more
   headers with `with_header`. A small RON file per tile, or one for the cache, holds
   the dates.

6. **Stations from a survey.** Read station positions in UTM from a CSV file, place them
   in a scene through a `SiteOrigin`, and show each station's UTM coordinates in a panel
   when it is clicked.
   *Hint:* `SiteOrigin::to_map` converts back; keep the survey values in `f64` in a
   component, and compare them with what `to_map` returns.
