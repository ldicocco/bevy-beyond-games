# Maps, Grids and Large Worlds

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
{{#include ../../code/crates/ch11-maps-and-grids/src/precision.rs:spacing}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_precision.rs:vehicle}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/precision.rs:site_origin}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_precision.rs:two_transforms}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/precision.rs:grid_pos}}
```

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_precision.rs:grid_pos}}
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
{{#include ../../code/crates/ch11-maps-and-grids/Cargo.toml:slippy}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:plugin}}
```

The `endpoint` comes from `TILE_ENDPOINT` if that is set, and is OpenStreetMap's URL
otherwise. Once the crate lets an application set its User-Agent, the program's fetcher
can go, and the crate downloads by itself.

### Fetching under your own name

A `TileSource` holds the URL and the name, and turns a tile into a request:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/site_map.rs:tile_source}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/site_map.rs:cache_file}}
```

A copied convention breaks silently when the original changes, so a test checks it the
way that counts: it puts a file under that name into a temporary assets folder, asks the
crate for the tile, and expects the crate's answer with that path, with no connection to
the tile server the crate was given.

The program keeps a little state of its own: the tiles it has asked for, those waiting
for a download slot, and the downloads under way. A tile joins the queue the first time
it comes into view, and never again:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:fetches}}
```

Two downloads run at a time, each a task on the IO task pool. The policy names no
number; two is modest:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:start_fetches}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:finish_fetches}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/site_map.rs:map_origin}}
```

`world_pixel` is the tile formula above without the floor, multiplied by 256.
`tile_corner` turns a tile's column and row into its top-left corner and subtracts the
reference point in `f64`; only the small difference becomes `f32`. Map pixels count rows
downward and Bevy's 2D world counts upward, so `to_local` flips the sign, in that one
place, as `SiteOrigin` swaps the axes in the first half. `meters` divides by the ground
resolution at the reference point's latitude, which is where $\cos\varphi$ comes in:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/site_map.rs:scale}}
```

`meters_as_map_units` makes the common mistake on purpose. Web Mercator's coordinates
are called meters, but they are meters only at the equator; dividing by the equator's
resolution is what a layout in meters drawn as if map units were meters amounts to.

Each tile the crate reports becomes a sprite whose top-left corner sits on the tile's
corner. `Anchor::TOP_LEFT` says so, where the crate's own display keeps the default
center:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:place_tiles}}
```

Which tiles are needed follows from the camera. The view is the window's size in pixels
around the camera's position, and `tiles_in_view` turns its corners into a range of
columns and rows, the policy's tiles a user is looking at:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/site_map.rs:tiles_in_view}}
```

A window of 1280 x 720 pixels shows parts of six columns and four rows, 24 tiles, and a
test checks the count and that each of them overlaps the view. Panning brings new tiles
into view, and only those are fetched.

### The site map

`examples/ch11_site_map.rs` puts it together: an invented plant of three halls, each 100
by 40 meters, on the open ground of the Theresienwiese, the fairground of Munich's
Oktoberfest, where it covers nothing:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:site}}
```

```sh
cargo run -p ch11-maps-and-grids --example ch11_site_map
```

It needs the internet once. After that the tiles come from `assets/tiles/osm/` in the
crate, which `.gitignore` keeps out of the repository, since the policy does not allow
tiles to be shipped. The layout is drawn twice with gizmos, once through `meters` and
once through `meters_as_map_units`:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:draw_layout}}
```

![The site map at zoom 17: three invented halls of 100 by 40 meters on the Theresienwiese in Munich, in blue at the map's ground resolution, in orange with meters taken as map units, two thirds of the size. The scale bar is 100 m, 125 pixels here; of the 24 tiles in view, 20 came from the cache of an earlier run. Map data © OpenStreetMap contributors, https://www.openstreetmap.org/copyright.](../images/screens/ch11_site_map.png)

The credit is in the caption because the attribution guidelines ask, for printed works,
for the credit beside the map and the full URL. The window carries its own, in the
corner the policy names:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_site_map.rs:attribution}}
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
{{#include ../../code/crates/ch11-maps-and-grids/Cargo.toml:crates}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/main.rs:spawn_epidemic}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/tiles.rs:tile_image}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/epidemic.rs:step}}
```

The model knows nothing about tiles. Each tile carries a copy of its cell's counts as a
component, so that any system can query the cells like any other entities:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/epidemic.rs:cell_counts}}
```

After each day, one system copies the model's counts into the tiles, and colors a tile
only when its counts changed:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/main.rs:show_counts}}
```

`set_if_neq` compares before it writes, so an unchanged cell does not trigger change
detection, and the color is written only after a real change. The color mixes the
compartments by their counts, pale blue for susceptible, red for infected and dark green
for recovered:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/tiles.rs:cell_color}}
```

How many tiles change in a day? The example's panel counts them: on day 60, 8,518 of the
10,000. An agent-based model moves every agent every day, so almost every cell's counts
change, wherever the epidemic is. The rule above saves little here, and a lot for the
floor plan, whose tiles change only when stock moves. Which of the two a grid is decides
whether tiles are the right way to draw it, as the measurement below shows.

The floor plan is the other kind of grid. It is text in `src/floor.rs`, one character per
square meter, read top row first:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/floor.rs:layout}}
```

The building is L-shaped: the top three rows end at the thirtieth character, and a row
that ends early, or a space, is outside. Every cell inside gets a `Zone`, whose methods
give the panel a name and an access rule, and only rack locations get a `Location`, with
a code such as `C07` and their stock:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/floor.rs:zone}}
```

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/floor.rs:location}}
```

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/main.rs:spawn_floor}}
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
{{#include ../../code/crates/ch11-maps-and-grids/src/tiles.rs:tile_at}}
```

The middle step is the one that is easy to miss. `from_world_pos` takes the anchor into
account, but not the map's transform: it expects a point in the map's space, despite its
name. Given a world point on a map that has been moved, it returns a different tile, or
none, as a test in `tests/picking.rs` shows:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/tests/picking.rs:trap_test}}
```

The crate's own `mouse_to_tile` example undoes the map's `Transform`. That is right for a
map at the top of the hierarchy and wrong for a map that is the child of anything else;
`GlobalTransform` is right for both. A second test, `every_tile_center_maps_back_to_its_tile`,
runs `tile_center` and `tile_at` against each other for every tile of the floor plan,
moved, scaled and rotated, with three anchors.

The example asks every map in turn. The six components that place a map's tiles are one
query item, so that systems can write `Query<MapShape>` and ask it about tiles:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/src/tiles.rs:map_shape}}
```

Two systems use it. One finds the tile under the cursor, and the other selects it on a
click, with a marker component:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/main.rs:pick}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_tile_budget.rs:change}}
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
{{#include ../../code/crates/ch11-maps-and-grids/examples/ch11_cell_grid/panel.rs:panel}}
```

Clicking along a row shows something about the model, too. The day each cell first saw
an infected agent grows by about two days per cell: along row 50, from day 18 at column
60 to day 58 at column 79. The front moves half a cell a day. The agents walk at most
one cell a day, so the front can never move faster than that, and a test checks the
bound for every cell:

```rust
{{#include ../../code/crates/ch11-maps-and-grids/tests/epidemic.rs:front_test}}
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
