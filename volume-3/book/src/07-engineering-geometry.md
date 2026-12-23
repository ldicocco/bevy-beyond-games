# Engineering Geometry

Plant equipment is designed in CAD, and its geometry reaches you as files: a station
housing exported as STL for a 3D printer, a fixture as OBJ from a design review, a
bracket from a supplier's download page. Bevy loads glTF natively, and when a CAD tool
can export glTF you should use it. Often it cannot, or the files were made long ago:
STL and OBJ are the formats engineering geometry actually arrives in. Volume 1's
Appendix E named two crates that load them, `bevy_obj` and `bevy_stl`, and added that
for anything more exotic a custom loader is usually straightforward.

Neither crate had a release for Bevy 0.20 when this chapter was written, so the chapter
writes its own loaders, over the parser crates `stl_io` and `tobj`. `bevy_obj` followed
on 25 October 2026, and the chapter runs it next to its own loader; `bevy_stl` is
described from its last release. The custom loader is not a consolation. The real
problems of a CAD file are not in parsing it but in what the file leaves out: a unit it
does not state, an up axis that is not Bevy's, corners stored once per triangle. A loader
of your own is the place where those questions get answered, once, for every file.

The second half turns geometry you can see into geometry you can touch. Volume 2's twin
gave every station a box collider placed by hand (Volume 2, Chapter 10), and its parts
ride past light barriers (Volume 2, Chapter 8) and into grippers (Volume 2, Chapter 9)
among boxes. A model loaded from CAD needs colliders that fit it, and Avian builds them
from meshes in three ways that differ by orders of magnitude in what they cost and in how
well they fit.

**In this chapter you will learn:**

- what STL and OBJ files contain, and what they leave out
- how to write asset loaders for both, with units and axes in `.meta` files, labeled
  sub-assets and typed errors
- why the corners of a CAD mesh must be merged, and how to build normals that keep its
  edges sharp
- how to bring millimeters and Z up into Bevy's frame, in the loader or in a frame
  entity
- what `bevy_obj` makes of a CAD file next to a loader of your own, how Bevy chooses
  between two loaders of one extension, and what `bevy_stl` does, read from its source
- what a heavy CAD mesh costs, and where to simplify it
- how Avian derives convex hulls, convex decompositions and triangle meshes from
  meshes, when it builds them, and which part needs which

## What CAD files carry

| Format | Geometry | Units | Also carries |
|---|---|---|---|
| STL, binary or ASCII | separate triangles, each with a normal | not stated | nothing standard |
| OBJ | positions, normals, texture coordinates, polygons | not stated | objects, groups; MTL materials |
| glTF | indexed meshes in a node hierarchy | meters, Y up | materials, hierarchy, animation |
| STEP, IGES | exact surfaces, not triangles | stated | assemblies; tessellated outside Bevy |

A binary STL file is an 80-byte header of free text, a 32-bit triangle count and then 50
bytes per triangle: a normal, three corners as 32-bit floats, and two bytes nobody uses.
The ASCII form spells the same out, `facet normal`, `outer loop`, three `vertex` lines,
`endloop` and `endfacet` for each triangle, between `solid <name>` and `endsolid`. Either
way, a corner shared by six triangles is stored six times, and nothing says whether its
numbers are meters, millimeters or inches. An OBJ file is text: `v` lines for positions
(`vn` and `vt` for normals and texture coordinates), `f` lines for polygons that index
them from 1, `o` and `g` lines that name objects and groups, and `mtllib` and `usemtl`
lines that name a material library, an MTL file, and pick a material from it.

Three problems follow. Corners must be merged before triangles can share vertices, and
before a mesh can have smooth normals. The unit must come from somewhere else: CAD tools
often write millimeters, and a 600 mm housing read as meters is a 600 m building. And
many CAD tools put Z up, where Bevy, like glTF, puts Y.

## The sample models

The chapter's crate is `code/crates/ch07-engineering-geometry/`. Its models are made for
the book, by code, so that their license is clear and anyone can make them again:
`ch07_make_models` writes them into the crate's `assets/models`, and without arguments
checks that the committed files are exactly what it makes. They are written as CAD
exports are, in millimeters with Z up, X to the right and Y away from a viewer in front:

- `housing.stl`, binary: a station housing of 600 by 400 by 500 mm with 20 mm walls,
  open at the front, with a cable slot in the back wall, a vent in the roof and a stack
  light on top; 528 triangles.
- `fixture.obj` with `fixture.mtl`: a fixture for shafts, a base plate with two
  V-blocks, an end stop and two locating pins; six objects in three materials.
- `bracket.stl`, ASCII: a light-barrier bracket from an imagined American supplier, in
  inches.

The fixture is the second half's test piece. Its V-blocks have a 90-degree groove 30 mm
deep, a concavity of exactly the kind a convex hull cannot represent:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/samples.rs:fixture}}
```

Every solid is a profile swept along an axis or, for the housing, the filled cells of a
grid (`src/samples.rs`). A test checks with `stl_io`'s `validate` that every shell is
closed and consistently wound, as a good CAD export is.

## A loader of your own

Volume 1, Chapter 16 wrote a loader for CSV files, with settings, a typed error and
labeled sub-assets; Volume 1, Chapter 20 built meshes from arrays. A CAD loader is the
two together, behind a parser. `stl_io` 0.11 reads STL and `tobj` 4.0 reads OBJ and MTL;
neither depends on Bevy, so neither waits for a Bevy release:

```toml
{{#include ../../code/crates/ch07-engineering-geometry/Cargo.toml:parsers}}
```

Both loaders produce one asset type, a model with named parts, in `src/model.rs`:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/model.rs:model}}
```

The parts' meshes, materials and colliders are labeled sub-assets, and `CadModel` keeps
their handles, the pattern Volume 1, Chapter 16 recommended: load the file, reach every
part through the root, parse once. `CadPlugin`, in `src/lib.rs`, registers the asset,
`StlLoader` for `stl`, `ObjLoader` for `obj`, and the system that spawns loaded models.

![The loaders' pipeline. A parser turns the file into triangles in the file's numbers; equal corners are merged; the settings, from the model's .meta file, convert units and axes; normals are built with sharp edges kept; the mesh, and on request a collider, become labeled sub-assets whose handles the CadModel keeps.](../images/ch07-loader.svg)

### Settings that travel with the file

What a file's numbers mean is a property of the file, so it belongs next to the file:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/model.rs:settings}}
```

`LengthUnit` has `Meter`, `Centimeter`, `Millimeter` and `Inch`, and `UpAxis` has `Y`
and `Z`. Bevy's asset server looks for a `.meta` file next to every file it loads (the
default of `AssetPlugin::meta_check`, `AssetMetaCheck::Always`), and the housing has one:

```ron
{{#include ../../code/crates/ch07-engineering-geometry/assets/models/housing.stl.meta}}
```

The meta file names its loader by type path, so a typo there is an error that names the
missing loader, and holds the loader's settings in RON. With `#[serde(default)]` on the
struct, it names only the settings that differ from the defaults. Code can still change
them: `load_builder().with_settings(...)` runs its closure on the settings read from the
meta file, so the closure has the last word. But a load of a path that is already loaded
or loading returns the existing handle, and a test shows that the second load's settings
are then never used:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/loaders.rs:meta_test}}
```

Settings are per file, not per use: a file cannot be loaded as millimeters in one place
and as meters in another.

### Reading STL

`stl_io::read_stl` reads either form into an `IndexedMesh` with merged vertices;
`create_stl_reader` iterates the triangles as stored. Both first check whether the length
is exactly that of a binary file, 84 bytes and 50 for each triangle the header counts, and
read the file as binary if it is. Otherwise they look at the first line, as text up to the
first newline byte: if it is valid UTF-8 and starts with `solid `, the file is ASCII. The
length check is new in 0.11.1, and the tests show what it changed:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/loaders.rs:header_test}}
```

A binary header is free text, and some exporters begin it with `solid`. Before 0.11.1 the
first line decided alone. Usually a byte of the first float broke the UTF-8 before a
newline byte came, and the guess fell back to binary by luck; a triangle count of 10, 266
or 522 put a newline byte right after the header, and the file failed as bad ASCII. The
other kind still fails: an ASCII file with nothing after `solid`, which the format allows.
The loader decides by the length too, and adjusts the bytes before `stl_io` sees them:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/stl.rs:sniff}}
```

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/stl.rs:parse}}
```

The length check also turns a truncated download into an error that says what is
missing. The facet normals are dropped: the order of the corners defines a triangle's
normal, and exporters are allowed to write zeros there. The rest of `StlLoader` (in
`src/stl.rs`) reads the bytes, calls `parse_stl`, names the one part after the file and
hands it to the code both loaders share.

### Merging corners

`stl_io` merges corners whose coordinates have equal bits. That is nearly the right test
for STL, where a tessellator writes a shared corner with the same digits every time.
Nearly, because 0.0 and -0.0 compare equal but have different bits, and an exporter that
computes coordinates can produce either. The merge in `src/geometry.rs` adds 0.0 first, which
turns -0.0 into 0.0 and leaves every other number alone:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/geometry.rs:merge}}
```

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/loaders.rs:merge_test}}
```

Real files from older tools sometimes need more, a merge within a tolerance; Exercise 1
builds one.

### Normals that keep edges sharp

Merged positions are not yet a mesh to draw. Volume 1, Chapter 20's two ways of computing
normals both fail on CAD geometry: flat normals facet every cylinder, and smooth normals,
averaged over all triangles at a merged position, round off every edge of the housing as
if it were made of rubber. CAD viewers use a crease angle: across an edge where two faces
meet at a gentle angle, the normals are averaged; across a sharp one, each face keeps its
own:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/geometry.rs:crease_normals}}
```

A corner whose triangles fall into two groups, as at a box's edge, becomes two or three
vertices with the same position. The default crease angle of 30 degrees keeps every
90-degree edge sharp and smooths a cylinder of more than twelve segments:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/loaders.rs:normals_test}}
```

`build_mesh` puts it together: the conversion the settings ask for, the normals, the
mesh's `RenderAssetUsages` (Volume 1, Chapter 20) and 16-bit indices when there are few
enough vertices, through `Mesh::compress_indices`:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/geometry.rs:build_mesh}}
```

### Reading OBJ

`tobj` parses with options. These ask for what a GPU wants:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/obj.rs:options}}
```

With `single_index`, every distinct combination of position, texture coordinate and
normal indices becomes one vertex. With `triangulate`, a polygon becomes a fan of
triangles from its first corner, which `tobj`'s documentation says works only for
polygons that are "trivially convertible to triangle fans": a concave face comes out
wrong unless its first corner sees all the others. `tobj` treats `o` and `g` alike, so
each starts a new model with that name, and a `usemtl` in the middle of an object starts
another model with the same name.

Materials need care. `tobj` asks for a material library through a closure, synchronously,
when it meets the `mtllib` line, and resolves each `usemtl` against the materials it has
by then. An asset loader cannot block on a file, so `ObjLoader` reads the libraries
first:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/obj.rs:load}}
```

`resolve_embed_str` resolves the name next to the OBJ file, in the same asset source, and
`LoadContext::read_asset_bytes` records the MTL file as a dependency of the load. A
missing library is a warning, not an error: the geometry is still worth having. Each
`tobj` model becomes a part; when every vertex has a normal from the file, the loader
trusts them, and otherwise it merges and builds normals as for STL:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/obj.rs:part}}
```

MTL predates physically based shading. The loader takes the diffuse color `Kd` as sRGB,
the dissolve `d` as alpha, and the PBR extension's roughness `Pr` and metallic `Pm`,
which `tobj` keeps among the parameters it does not know (`fn pbr` in `src/obj.rs`).

### Sub-assets, errors and a sanity check

The step both loaders share builds each part's mesh, and its collider on request, as a
labeled sub-asset:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/loader.rs:finish_model}}
```

The labels are `Mesh/<part>`, `Collider/<part>` and, from the OBJ loader,
`Material/<name>`, so `fixture.obj#Mesh/vblock_1` is the first V-block's mesh. Names may
repeat in OBJ, and a repeated one gets a number. The error type follows Volume 1,
Chapter 16, one variant per cause:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/loader.rs:error}}
```

And one line of log per model makes a wrong unit visible at once, most of the time:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/loader.rs:log_model}}
```

### The loader at work

`ch07_custom_loader` loads the three samples with their `.meta` files and four broken
files from a second asset source in memory (Volume 1, Chapter 16 registered a source in a
temporary folder; a `MemoryAssetReader` over a `Dir` serves bytes the program made):

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_custom_loader.rs:memory_source}}
```

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_custom_loader.rs:broken_files}}
```

The app is Volume 1, Chapter 16's headless one, `MinimalPlugins` with `AssetPlugin`,
plus `MeshPlugin` and `init_asset::<StandardMaterial>()`, because the sub-assets need
their storage, and `CadPlugin`.

```sh
cargo run -p ch07-engineering-geometry --example ch07_custom_loader
```

```text
 WARN ch07_engineering_geometry::obj: memory://no_mtl.obj: no materials from memory://missing.mtl: Path not found: missing.mtl
 WARN ch07_engineering_geometry::loader: memory://no_meta.stl is 620 m across: is its unit really Meter?
FAILED memory://empty.stl: the file contains no triangles
FAILED memory://truncated.stl: binary STL header says 528 triangles (26484 bytes), the file has 10000 bytes
 WARN ch07_engineering_geometry::loader: memory://no_mtl.obj is 300 m across: is its unit really Meter?
models/housing.stl: binary STL, 26484 bytes, 528 triangles
  corners 1584 -> positions 264 -> vertices 468; 14.4 KB for the GPU
  in the file: x 0..600, y 0..400, z 0..620 mm
  in Bevy: 0.6000 x 0.6200 x 0.4000 m (x, y up, z)
  parsed in 0.05 ms, built in 0.44 ms
  #Collider/housing: 528 triangles, built by the loader in 0.31 ms
models/fixture.obj: OBJ, 3264 bytes, 192 triangles
  corners 576 -> positions 108 -> vertices 260; 7.4 KB for the GPU
  in the file: x -150..150, y -60..60, z 0..95 mm
  in Bevy: 0.3000 x 0.0950 x 0.1200 m (x, y up, z)
  parsed in 0.06 ms, built in 0.06 ms
  meshes: #Mesh/base, #Mesh/vblock_1, #Mesh/vblock_2, #Mesh/stop, #Mesh/pin_1, #Mesh/pin_2
  materials: #Material/anodized, #Material/steel, #Material/polymer
models/bracket.stl: ASCII STL, 2557 bytes, 20 triangles
  corners 60 -> positions 12 -> vertices 36; 1.0 KB for the GPU
  in the file: x 0..1.5, y 0..3, z 0..2 in
  in Bevy: 0.0381 x 0.0508 x 0.0762 m (x, y up, z)
  parsed in 0.04 ms, built in 0.02 ms
memory://no_meta.stl: loaded, 600 x 400 x 620 m, 1 parts, 0 with a material
memory://no_mtl.obj: loaded, 300 x 120 x 95 m, 6 parts, 0 with a material
all settled 2 ms after the requests
```

The housing's 1,584 corners are 264 positions; the crease normals make 468 vertices of
them, still a third of the corners. The STL file stores 50 bytes per triangle; the GPU
gets 27, from 24 bytes per vertex for position and normal and 16-bit indices.
The bracket's inches became 38 by 51 by 76 mm, with the file's Z up as Bevy's Y. The
failures arrive as `AssetLoadFailedEvent<CadModel>` messages, and the loader's own error
comes back with a downcast, as in Volume 1, Chapter 16.

The plausibility warning caught both files without a `.meta` file, which the loader read
as meters, but it would not catch the bracket read as meters: a bracket of 1.5 by 3 by
2 m is implausible only to someone who knows it is a bracket. A warning is a net, not a
check. The check is the `.meta` file, written once, when the file enters the project.

## Units and frames

There are two places to convert a model into Bevy's frame. The loader can do it, so
that meshes, and colliders built from them, are in meters with Y up from the start. Or the
meshes keep the file's numbers, and a parent entity's transform maps them into the world,
the data frame of Volume 1, Chapter 20's Lorenz attractor. Both use the same transform:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/model.rs:frame}}
```

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/loaders.rs:axes_test}}
```

A rotation of -90 degrees about X is proper, so the winding of every triangle, and with
it which side is the front, survives; a swap of Y and Z would be a mirror, and turn every
face inside out. A second test checks that the two places give the same positions and
normals.

### A model in the world

`CadModelRoot` places a model the way Volume 1, Chapter 15's `WorldAssetRoot` places a
glTF scene: an entity names the model, and its parts become children once it is loaded.
Each part's transform is the model's frame, the identity for a converted model:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/spawn.rs:spawn_parts}}
```

The system runs in `PreUpdate`, right after the asset server has stored the newly loaded
assets, so that the parts exist in the frame in which the model arrives; the second half
shows why that matters.

### A viewer in the drawing's numbers

`ch07_cad_viewer` shows the housing and the fixture in their frames. Their `.meta` files
say millimeters and Z up; the viewer asks the loader to keep the numbers:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_cad_viewer.rs:spawn_models}}
```

The payoff of the frame is that every number on screen is the drawing's. The axes at each
model's origin are drawn with the part's own transform, so their 100 is 100 mm, and they
show the file's axes, Z up. The point under the pointer, from mesh picking (Volume 1,
Chapter 22), is in world coordinates, and the part's inverted transform takes it back to
the file's:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_cad_viewer.rs:read_pointer}}
```

An engineer with the drawing open next to the viewer can read off a hole's position and
compare. The camera is Bevy's built-in `PanOrbitCamera` with Chapter 4's input (the crate
depends on `ch04-cameras` for its programs), and W toggles the wireframe of Volume 1,
Chapter 20, which shows what an STL file is made of:

```sh
cargo run -p ch07-engineering-geometry --example ch07_cad_viewer -- --wireframe
```

![The CAD viewer with the wireframe on. The housing (left) and the fixture (right) stand in their own frames; the arrows at each origin are the file's axes, 100 mm long, with Z (blue) up. The panel lists each model's format, parts, triangles, vertices and size in millimeters, and the load time.](../images/screens/ch07_cad_viewer.png)

### Colliders in a scaled frame

Before the frame can be recommended for physics, a question: what does Avian do with a
collider under a scaled transform? The right thing, for uniform scales. A collider's
`ColliderTransform` carries the global scale, the product of its ancestors' scales, and
Avian scales the shape with it:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/colliders.rs:frame_test}}
```

Two details follow from Avian's source. A collider keeps its shape and a scaled copy of
it, so a scale other than one doubles its memory, and every change of scale rebuilds the
copy. And the scales are multiplied component by component, ignoring rotations, which is
exact for a uniform scale such as 0.001 and an approximation for others.

So both places work. The loader is the better default for everything physics, queries and
the twin touch: meters from the start, no scaled copies, and ray hits that need no
conversion. The frame is the better choice for a viewer where the numbers must match the
drawing. Pick one per project and write it down; the twin converts in the loader.

## bevy_obj and bevy_stl

On 19 October 2026, when this chapter was first written, `bevy_obj`'s last release was
0.19.0, of 19 June 2026, and `bevy_stl`'s 0.18.0, of 16 January 2026, for Bevy 0.18: it
skipped Bevy 0.19, and its one open pull request dates from June 2025. By the rule of
Volume 1, Appendix E, `bevy_obj`, which had followed Bevy 0.18 and 0.19 within days, was
likely to follow 0.20, and `bevy_stl` was not. Both guesses held: after its maintainer
offered to release a port, a contributor wrote one, and `bevy_obj` 0.20.0 came out on 25
October, seventeen days after Bevy 0.20, with the code of 0.19.0. `bevy_stl` still has
none, and is read from its source.

### bevy_obj next to the chapter's loader

`bevy_obj` parses with `wobj` 0.3 and has two loaders for `obj`, chosen by the asset type
you ask for. As a `Mesh`, the whole file is one mesh, every object merged. As a
`WorldAsset`, spawned with `WorldAssetRoot`, every object becomes an entity with a `Name`
from its `o` line, a `MeshGroups` component listing its `g` groups, and a material from the
MTL file: `Kd` as sRGB base color, `Ks`, `Ke`, the PBR extension's `Pr`, `Pm`, clearcoat
and anisotropy, and texture maps, but not the dissolve value `d`. (Its README still shows
Bevy 0.19's names, `Scene` and `SceneRoot`.) `wobj` starts a new mesh at every `o`, `g`,
`s`, `usemtl` and `mtllib`, and makes one vertex per distinct combination of indices.
Normals come from the file when every vertex has one; otherwise `compute_normals` smooths
them across every edge, or, with the setting `prefer_flat_normals`, every triangle gets
its own. Polygons become fans from their first corner, as in `tobj`.

Only the chapter's programs use it, so it is a development dependency:

```toml
{{#include ../../code/crates/ch07-engineering-geometry/Cargo.toml:bevy_obj}}
```

With both plugins in one app, three loaders claim the extension `obj`:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_bevy_obj.rs:plugins}}
```

Bevy chooses in two steps. A `.meta` file names a loader, and that loader runs whatever
type the handle asks for. Without one, the type decides: a `Handle<Mesh>` gets
`bevy_obj`'s mesh loader, a `Handle<WorldAsset>` its scene loader, a `Handle<CadModel>`
the chapter's, and an untyped load the one registered last. The fixture's `.meta` file
names the chapter's loader, so `ch07_bevy_obj` serves the sample files a second time, from
memory and without their `.meta` files, and asks for the fixture four times:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_bevy_obj.rs:without_meta}}
```

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_bevy_obj.rs:request}}
```

```sh
cargo run -p ch07-engineering-geometry --example ch07_bevy_obj
```

```text
ERROR bevy_asset::server: Expected TypeId(0x296ac8ce81708c34c685595ca98c127c), got TypeId(0xfb7a0e7217007e6c4bdd49423fce5ab1)
ERROR bevy_asset::server: Requested handle of type TypeId(0x296ac8ce81708c34c685595ca98c127c) for asset 'models/fixture.obj' does not match actual asset type 'ch07_engineering_geometry::model::CadModel', which used loader 'ch07_engineering_geometry::obj::ObjLoader'
models/fixture.obj as Mesh: Loading, after every other load finished
memory://models/fixture.obj, the same files without .meta files:
as Mesh, bevy_obj::mesh::ObjLoader: one mesh, 192 triangles, 108 vertices
  x -150..150, y -60..60, z 0..95: the file's millimeters, read as meters, Z up
  normals computed, smooth: up to 72.5 deg from their faces
  with prefer_flat_normals: 576 vertices, normals up to 0.0 deg
as WorldAsset, bevy_obj::scene::ObjLoader: 6 entities
  base      #Mesh0  #Material0    8 vertices, normals up to 54.7 deg
  vblock_1  #Mesh1  #Material1   14 vertices, normals up to 72.5 deg
  vblock_2  #Mesh2  #Material1   14 vertices, normals up to 72.5 deg
  stop      #Mesh3  #Material2    8 vertices, normals up to 54.7 deg
  pin_1     #Mesh4  #Material1   32 vertices, normals up to 48.3 deg
  pin_2     #Mesh5  #Material1   32 vertices, normals up to 48.3 deg
  #Material0: Kd 0.33 0.42 0.58, Pr 0.45, Pm 0.60
  #Material1: Kd 0.62 0.63 0.65, Pr 0.30, Pm 1.00
  #Material2: Kd 0.85 0.42 0.08, Pr 0.70, Pm 0.00
models/fixture.obj as CadModel, this chapter's loader: 6 parts, 260 vertices
  0.300 x 0.095 x 0.120 m (x, y up, z), from its .meta file
  base      #Mesh/base       #Material/anodized  24 vertices, normals up to  0.0 deg
  vblock_1  #Mesh/vblock_1   #Material/steel     42 vertices, normals up to  0.0 deg
  vblock_2  #Mesh/vblock_2   #Material/steel     42 vertices, normals up to  0.0 deg
  stop      #Mesh/stop       #Material/polymer   24 vertices, normals up to  0.0 deg
  pin_1     #Mesh/pin_1      #Material/steel     64 vertices, normals up to 15.0 deg
  pin_2     #Mesh/pin_2      #Material/steel     64 vertices, normals up to 15.0 deg
```

The first request never finishes. The `.meta` file sends it to the chapter's loader, and
Bevy 0.20, finding that a `CadModel` is not the `Mesh` asked for, logs the two errors at
the top (the type ids vary by build) and leaves the handle in `LoadState::Loading`, with
no `AssetLoadFailedEvent`. A system waiting for it waits forever, so the program waits
for the other three only. A test records the behavior, and will fail when Bevy changes
it:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/bevy_obj.rs:meta_names_the_loader}}
```

The other three loads read the same file and differ in everything else. `bevy_obj` keeps
the file's numbers: a fixture 300 m long, lying on its side, since Bevy's up is Y. It
makes 108 vertices, one per `v` line, because the file has neither normals nor texture
coordinates to tell vertices apart, and computes normals over them: at a corner of the
base plate one normal serves three faces and leans 54.7 degrees from each, at the
V-blocks' edges 72.5 degrees. `prefer_flat_normals` makes every edge sharp at the price
of three vertices per triangle, 576, and of pins that show their 16 facets. The chapter's
loader, with 260 vertices, shades the flat faces exactly and lets the pins' normals lean
up to 15 degrees, smooth across their facets, which is what makes them look round. Its
labels are names, `#Mesh/vblock_1` and `#Material/steel`; `bevy_obj`'s are numbers,
meshes in the file's order and materials in the order a hash set returns them, here by
chance the file's. The materials themselves agree: both read `Kd`, `Pr` and `Pm` alike.

`ch07_obj_normals` puts the three side by side, `bevy_obj`'s in frame entities with the
transform the chapter's loader applies while it loads:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_obj_normals.rs:spawn_fixtures}}
```

![The shaft fixture three times. On the left, `bevy_obj`'s default normals round off the V-blocks and spread a highlight across the base plate; in the middle, `prefer_flat_normals` gives every face its own normal; on the right, the chapter's loader keeps the edges sharp and the pins smooth.](../images/screens/ch07_obj_normals.png)

`bevy_obj` suits OBJ files that bring what it does not make: meters and Y up (or a frame
entity, as above), normals of their own, and materials nobody needs to find by name. CAD
exports without normals are common, and for them a crease angle is worth the loader.

### bevy_stl, read from its source

`bevy_stl` reads with `stl_io` 0.10's `read_stl`, which merges corners, and then undoes
the merge: every triangle gets three vertices of its own, with the file's facet normal and
texture coordinates of zero, and an index buffer that counts from 0 to the number of
corners. Its default feature `wireframe` adds a line mesh, `#wireframe`, with every
shared edge twice. It has no settings, and its one error, `StlError::Io`, displays as
"Failed to load STL" whatever went wrong. Since it calls `read_stl`, it makes the same
guess about binary and ASCII that 0.11.1 corrected: a binary file with 10 triangles and a
header that starts with `solid` fails to load.

| | `bevy_obj` 0.20.0 | `bevy_stl` 0.18.0 | this chapter's loaders |
|---|---|---|---|
| Output | one `Mesh`, or a `WorldAsset` | one `Mesh` | `CadModel` with named parts |
| Units, up axis | no | no | settings, in `.meta` files |
| Vertices | per index combination | three per triangle | merged, split at creases |
| Normals | file's, or computed: smooth across every edge, or flat | file's facet normals | file's (OBJ), or crease |
| Sub-assets | `Mesh0`, `Material0` | `#wireframe` | `Mesh/<part>`, `Material/<name>`, `Collider/<part>` |

For the housing, `bevy_stl`'s mesh would have 1,584 vertices of 32 bytes and 1,584
32-bit indices, about 57 KB, against the 14.4 KB above, and its normals would be whatever
the exporter wrote. Neither crate converts units or axes, which is the reason to write the
loader even now that `bevy_obj` has released for 0.20.

## Heavy meshes

A detailed station export has hundreds of thousands of triangles: fillets, threads,
countersinks, the lettering on a nameplate. `ch07_make_models --heavy 34 DIR` writes such
a housing, every face of the sample's shell split into 34 by 34 pairs of triangles and a
stack light of 1,088 segments, not committed but made on demand, and
`ch07_custom_loader --heavy DIR` loads it:

```text
heavy://housing_heavy.stl: binary STL, 25418284 bytes, 508364 triangles
  corners 1525092 -> positions 254592 -> vertices 261134; 12.4 MB for the GPU
  in the file: x 0..600, y 0..400, z 0..620 mm
  in Bevy: 0.6000 x 0.6200 x 0.4000 m (x, y up, z)
  parsed in 31.87 ms, built in 68.01 ms
all settled 107 ms after the requests
```

That is the dev profile on an Apple M4 Pro. In three runs, parsing took 32 to 37 ms,
with `stl_io` at the dependencies' `opt-level` of 3, and building 68 to 80 ms, with this
crate's code at its `opt-level` of 1; a release build took 26 and 48 ms. Loading runs on
the IO task pool, so the frames go on meanwhile. The 25 MB file becomes 12.4 MB for the
GPU, and as much again
in the main world, because the loader keeps the vertex data there by default. A line of
thirty different stations of this size would hold 370 MB in each.

`keep_main_world: false` (Volume 1, Chapter 20's `RenderAssetUsages::RENDER_WORLD`) halves
that, at a price: mesh picking then finds no triangles to test, and Avian's mesh colliders
cannot be built after the data has gone, as the next section shows. Collider picking
(Volume 2, Chapter 10) is the way to pick such models: that chapter measured 162
microseconds for one ray against a part of 81,920 triangles, and 80 nanoseconds against
its collider.

Drawing them is the smaller problem on this machine. `ch07_cad_viewer --heavy 34` puts
thirty of these housings in a row, one mesh asset shared by thirty entities as a line of
stations of one type would, 15.3 million triangles, asks for frames without the
display's synchronization (`PresentMode::AutoNoVsync`) and times frames 100 to 400;
`--heavy 1` does the same with thirty housings of 560 triangles:

```text
heavy housing: 508364 triangles, 261134 vertices, 12.4 MB for the GPU, 30 copies
frames 100 to 400: mean 5.16 ms, median 3.45 ms, 95th percentile 14.56 ms
```

`AutoNoVsync` asks for frames that do not wait for the display, but cannot insist: in
about half of a dozen runs, of either kind, macOS still delivered them at the display's
60 Hz. In the others, the median frame was 3.5 to 4.7 ms with the detailed housings and
3.5 to 4.9 ms with the light ones. Within that noise, the GPU of an M4 Pro draws the 15
million triangles in no measurable extra time: on this machine, a heavy mesh costs its
load time and its memory, not its frames. A smaller GPU will differ, and the same flag
measures it.

What Bevy does not have is a mesh simplifier. Simplification belongs before Bevy, in two
places. The first is the CAD tool's export settings: the chord height and angle
tolerance of its tessellator decide how many triangles a fillet gets, and a twin rarely
needs fillets and threads at all. The second is an offline step in the asset pipeline, a
decimation of the kind meshoptimizer's simplifier performs. In Rust, the `meshopt` crate
(0.7.0, October 2026) binds meshoptimizer's C++ and builds it with a C++ compiler; the
pure-Rust port `meshopt-rs` has not been updated since November 2022. Neither earns a
place in an application that loads models; both can serve in a converter that writes the
files the application loads.

## Colliders from meshes

A collider is not a copy of the visual mesh. The physics engine asks it different
questions: do two shapes overlap, where do they touch, what is the volume and mass of a
body. Convex shapes answer quickly and robustly; a soup of triangles answers slowly, and
only about its surface. Avian derives colliders from meshes with the
`collider-from-mesh` feature:

```toml
{{#include ../../code/crates/ch07-engineering-geometry/Cargo.toml:avian}}
```

There are three main kinds, as direct functions and as components:

| Collider | Functions | `ColliderConstructor` |
|---|---|---|
| Convex hull | `Collider::convex_hull_from_mesh` | `ConvexHullFromMesh` |
| Convex decomposition | `convex_decomposition_from_mesh`, `..._with_config` | `ConvexDecompositionFromMesh`, `...WithConfig(VhacdParameters)` |
| Triangle mesh | `trimesh_from_mesh`, `trimesh_from_mesh_with_config` | `TrimeshFromMesh`, `TrimeshFromMeshWithConfig(TrimeshFlags)` |

A fourth, `VoxelizedTrimeshFromMesh`, fills the mesh with voxels. The functions return
`None` when a mesh has no positions or indices; `trimesh_from_mesh` merges duplicate
vertices first, so the crease normals' split vertices cost the collider nothing.
`ColliderConstructor` is a component that becomes a `Collider` once the entity's mesh is
loaded; `ColliderConstructorHierarchy` does the same for every descendant with a mesh,
with a default constructor and others by `Name`. `ColliderCachePlugin` builds each
combination of mesh and constructor once; it is part of `PhysicsPlugins`, so it is on
without being added. The crate wraps the three kinds in a setting of its own, which a
loader can store, with `constructor`, which returns the component, and `build`, which
builds the collider at once by handing that component to `Collider::try_from_constructor`:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/src/collider.rs:shape}}
```

Convex decomposition is V-HACD, from parry: it voxelizes the mesh, then splits the voxels
with planes until each piece is close enough to its convex hull. Its parameters are
relative, the resolution in voxels along the bounding box and the concavity as a fraction
of the hull's volume, so they do not depend on the unit.

### What they cost to build

`ch07_collider_costs` builds every kind for the fixture's V-block and for the housing,
the decomposition with five parameter sets, in the dev profile (parry at `opt-level` 3):

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_collider_costs.rs:build_costs}}
```

```text
V-block, 24 triangles:
  convex hull                    0.02 ms  1 hull of 8 points
  triangle mesh                  0.12 ms  24 triangles
  decomposition  32, 0.01       10.73 ms  3 convex pieces
  decomposition  64, 0.01       23.87 ms  2 convex pieces
  decomposition 128, 0.01      105.03 ms  2 convex pieces
  decomposition  64, 0.05       17.55 ms  2 convex pieces
  decomposition  64, 0.002      29.04 ms  4 convex pieces
housing, 528 triangles:
  convex hull                    0.07 ms  1 hull of 32 points
  triangle mesh                  0.13 ms  528 triangles
  decomposition  32, 0.01       31.07 ms  18 convex pieces
  decomposition  64, 0.01      168.72 ms  39 convex pieces
  decomposition 128, 0.01      532.45 ms  20 convex pieces
  decomposition  64, 0.05      123.76 ms  17 convex pieces
  decomposition  64, 0.002     184.22 ms  58 convex pieces
```

Hulls and triangle meshes take a fraction of a millisecond. A decomposition takes tens to
hundreds of milliseconds, even for 24 triangles, because its cost follows the voxels, not
the triangles: doubling the resolution multiplied the time by two to five. The pieces do
not follow the parameters simply. A lower concavity (0.002) cut more, but the housing at
resolution 128 came out in 20 pieces where 64 made 39. Look at the result, with Avian's
debug rendering, rather than predicting it.

### How they fit

The same program then drops a shaft, 30 mm across and 200 mm long, onto each of 16
fixtures whose V-blocks have one kind of collider and whose other parts have hulls, in
`drop_shaft`. Two simulated seconds later, the shaft's axis lies at:

```text
16 shafts dropped into V-blocks (exact: 66.2 mm, on a hull: 90.0 mm):
  convex hull    rests at 90.0 mm; narrow phase 0.016 ms per step
  decomposition  rests at 67.2 mm; narrow phase 0.004 ms per step
  triangle mesh  rests at 66.2 mm; narrow phase 0.005 ms per step
```

The hull fills the groove, and the shaft rests on top of it, 24 mm too high, held by
nothing. The decomposition's two pieces leave the groove open, 1 mm off at 64 voxels
across the block, about 1.6 mm per voxel. The triangle mesh is exact. A test checks the fit
directly, with a point in the groove:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/colliders.rs:fit_test}}
```

A closed triangle mesh also has the right volume, and so the right mass: parry computes
it from the signed volume of the tetrahedra between the triangles and a point. For a
mesh with holes that number means nothing.

### Triangle meshes on moving bodies

Avian lets a dynamic body have a triangle-mesh collider, and its documentation advises
against it: a triangle mesh "will be hollow and have no interior", which "makes it more
prone to tunneling", and "especially for dynamic rigid bodies, compound shape colliders
should be preferred". The last part of `ch07_collider_costs` gives the shaft such a
collider, from Bevy's `Cylinder` mesh:

```text
a triangle-mesh shaft (124 triangles): 140.5 cm3, the cylinder 141.4 cm3
  onto decomposition  rests at 67.1 mm; narrow phase 0.017 ms per step
  onto triangle mesh  rests at 54.8 mm; narrow phase 1.475 ms per step
```

The mass is right to the tessellation, and on the decomposition the shaft comes to rest
where the cylinder did. On the triangle mesh it does not: it stops 11 mm too low, the
block's faces cut into its own, and the narrow phase costs about three hundred times
what the cylinder costs in the same groove. That is the tunneling the documentation
warns of. The shaft arrives at about 1 m/s, 16 mm a step at 64 Hz, more than half its
radius, and that is where Avian 0.8 starts to sweep a cylinder: it traces the body from
one step's position to the next and stops it at the time of impact (Volume 2, Chapter
7). A triangle-mesh body is never swept, because Avian 0.8 leaves triangle meshes,
polylines and height fields out of its sweeps. The two hollow surfaces pass into each
other between two steps, and neither has an inside to be pushed out of. For moving
parts, use a primitive, a hull or a decomposition.

### When and where they are built

Avian's two constructor systems are ordinary systems in `Update`. They run every frame
until their meshes are loaded and then build every collider they can in one go, inside
the frame: a decomposition built there makes a frame as long as the decomposition. `ColliderConstructorHierarchy` makes
one pass and removes itself; a part whose mesh is not loaded yet at that moment gets no
collider, ever:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/colliders.rs:hierarchy_test}}
```

The cache forgets a mesh only when it is removed or unused, not when it changes, so after
a hot reload, a constructor still gets the collider of the old mesh:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/colliders.rs:cache_test}}
```

And a constructor needs the vertices in the main world. A mesh with
`RenderAssetUsages::RENDER_WORLD` gives them up when it is extracted, at the end of the
frame in which it arrives, and Avian reads them with the accessors that panic:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/tests/colliders.rs:extracted_test}}
```

![The frame in which a model arrives. The asset server stores the model and its meshes in PreUpdate, the model's parts are spawned right after, an observer adds the collider constructors, and Avian builds the colliders in Update. Extraction at the end of the frame takes the vertices of meshes kept in the render world only; a constructor added one frame later panics.](../images/ch07-arrival.svg)

That is why `spawn_parts` runs in `PreUpdate`: an observer of `CadModelSpawned` can add
constructors that Avian serves in the same frame's `Update`, before extraction. With the
system moved to `PostUpdate`, the mesh-colliders program below, loading its fixtures
with `keep_main_world: false`, panicked: "Mesh has been extracted to RenderWorld. To
access vertex attributes, the mesh `asset_usage` must include `MAIN_WORLD`".

The loader avoids all three: with `collider` in its settings, it builds the collider on the
IO task pool, from the mesh it has just made, before the mesh goes anywhere, and builds a
new one whenever the file is loaded again. The collider is a sub-asset like the mesh, and
`spawn_parts` inserts a copy. The housing's `.meta` file asks for a triangle mesh, which
`ch07_custom_loader` reported above as built in 0.31 ms.

## Putting it together: the mesh colliders

`ch07_mesh_colliders` puts the fixture into a window three times, with the V-blocks'
colliders made in the three ways, and drops a shaft onto each. The fixtures arrive a
second in, so that the frame that builds their colliders can be timed on its own, and
each gets its body and a recipe for its colliders when its parts exist:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_mesh_colliders.rs:fixtures}}
```

The hierarchy's per-name entries are the point of it: hulls for the base, the stop and the
pins, which are convex, and the kind under test for the two V-blocks. When Avian has
built a fixture's colliders, it triggers `ColliderConstructorHierarchyReady`, and an
observer reports what the V-block got:

```rust
{{#include ../../code/crates/ch07-engineering-geometry/examples/ch07_mesh_colliders.rs:ready}}
```

```sh
cargo run -p ch07-engineering-geometry --example ch07_mesh_colliders
```

```text
convex hull: colliders built in frame 60; V-block: 1 hull of 8 points
convex decomposition: colliders built in frame 60; V-block: 2 convex pieces
triangle mesh: colliders built in frame 60; V-block: 24 triangles
that frame took 56.0 ms; the frames before, 16.7 ms (median)
convex hull: the shaft rests at 89.9 mm (0.020 m/s)
convex decomposition: the shaft rests at 67.2 mm (0.000 m/s)
triangle mesh: the shaft rests at 66.2 mm (0.000 m/s)
```

The two decompositions, one per V-block of the second fixture, made a frame of 56.0 ms
out of frames of 16.7 ms, the display's 60 Hz: more than three frames' time, a stall
anyone watching sees (57.8 ms in a second run). The cache did not help,
because the two V-blocks are two meshes; it did help the hulls of the parts the three fixtures share.
Three seconds after the drop, the shaft on the hulls is still moving: nothing holds it on
the hulls' flat tops.

![Three fixtures with Avian's debug rendering. On the left, the V-blocks' hulls fill the grooves and the shaft lies on top; in the middle, the decomposition's pieces and the shaft in the groove; on the right, the triangle mesh's edges and the shaft in the groove.](../images/screens/ch07_mesh_colliders.png)

## One collider per purpose

The visual mesh is for people, the collider for the solver. Derive the second from the
first only when the result is good enough, and look at it with Avian's debug rendering
(Volume 2, Chapter 7) before trusting it.

- **Housings, frames, the floor:** static bodies with triangle-mesh colliders, cheap to
  build and exact; or a few boxes placed by hand, when the parts never go inside.
- **Parts on belts (Volume 2, Chapter 8):** a primitive, box or cylinder, or a hull. They
  move, touch something every step, and must be cheap.
- **Fixtures and grippers (Volume 2, Chapter 9):** a convex decomposition, built in the
  loader or offline, or primitives placed by hand along the surfaces that matter, as the
  twin's vacuum cup is a cylinder.
- **Sensors:** never from visual meshes. A light barrier's shape and place come from the
  layout (Volume 2, Chapter 1) and the device it stands for (Volume 2, Chapters 6 and 8).

## The twin, version 2

The station models are in `twin2-viz-extras`, the crate of additions to Volume 2's 3D
view, beside Chapter 4's touch input. Volume 2's line configuration stays as released, so
Volume 3 has a view configuration of its own, a TOML asset that names a model per station
type, assigns the types to stations, and gives the models that bring no materials one:

```toml
{{#include ../../code/twin/crates/twin2-viz-extras/assets/views/line1.view.toml:view}}
```

The models are line 1's five stations, written by `twin2_make_models` the way CAD tools
export, in millimeters with Z up: the Saw and the Wash as STL files, the others as OBJ
files with named parts and materials. The loaders are this chapter's, with one collider
shape: the loader builds a triangle mesh for every part, on its own thread. A station
stands where Volume 2's layout puts it, its model centered on the footprint, and a
station without a model, or whose model is still loading, stays a box.

The plan was for these colliders to take the place of Volume 2's boxes in two roles:
picking, and the station bodies and fixtures of the physical mode. Only the first is
done. The physical mode's bodies are Volume 2's, and replacing them would change its
results; the models' colliders are in a collision layer of their own that filters no
other, so picking finds them and no part ever touches them. A test runs the physical mode
for four simulated minutes with and without them and compares every part's position, bit
for bit; with the colliders in the default layer, the same test fails.

## When not to write a loader

**The CAD tool exports glTF.** Use Bevy's loader, which brings materials, hierarchy and
meters by specification.

**A single model.** Convert it once to glTF, offline, and keep the converted file; a
loader pays off when files keep arriving.

**A part that is a box.** Give it a box. Mesh-derived colliders are for shapes that are
not.

## Common pitfalls

- **A model 1,000 times too large.** The file was in millimeters and read as meters. Put
  a `.meta` file next to every model, and log each model's size.
- **Faces inside out after an axis change.** Swapping Y and Z mirrors the model; rotate by
  -90 degrees about X instead.
- **A binary STL read as ASCII.** `stl_io` before 0.11.1, and so `bevy_stl`, guesses from
  the first line; decide by the file's length, as `sniff` and `stl_io` 0.11.1 do.
- **Rounded edges on a box.** Smooth normals over merged positions, as `bevy_obj`
  computes them for a file without normals; use a crease angle.
- **A load that never finishes.** A `.meta` file names its loader whatever type the handle
  asks for; when that loader makes another type, Bevy 0.20 logs an error and leaves the
  handle loading. Ask for the type the named loader makes.
- **A second load with other settings.** It returns the first handle, and its settings
  are never used.
- **A part without a collider.** `ColliderConstructorHierarchy` makes one pass; add it
  once the meshes are loaded.
- **A panic after `RENDER_WORLD`.** Build colliders before the mesh is extracted, in the
  frame it arrives, or in the loader.
- **A stale collider after a hot reload.** Avian's cache keys on the mesh's id and keeps
  its entry when the mesh changes; a loader builds a new collider with every load.
- **A frame of hundreds of milliseconds.** A decomposition built by a constructor runs
  inside the frame; build it in the loader or offline.
- **A triangle mesh on a moving body.** Avian 0.8 never sweeps it, and two hollow meshes
  that meet fast pass into each other. Give moving parts a primitive, a hull or a
  decomposition.

## Summary

- STL stores separate triangles and OBJ indexed polygons; neither states a unit, and many
  CAD tools put Z up.
- A loader of your own over `stl_io` or `tobj` is a few hundred lines, and answers the
  questions the files leave open, in settings that live in `.meta` files next to them.
- Merge equal corners (with -0.0 as 0.0), then build normals with a crease angle, so that
  cylinders are smooth and edges sharp.
- Convert in the loader for everything physics and the twin touch; keep the file's
  numbers in a frame entity when they must match a drawing. Avian handles uniform scales
  correctly, with a scaled copy of every collider.
- `bevy_obj` 0.20 loads an OBJ file as one `Mesh` or as a `WorldAsset`, in the file's
  numbers, with numbered labels, and smooths normals across every edge when the file has
  none; `bevy_stl` 0.18 has no 0.20 release. Neither converts units or axes. A `.meta`
  file decides which of several loaders reads its file.
- Bevy has no simplifier: simplify in the CAD export or offline. Keep the main-world copy
  only where picking or colliders need it.
- A hull is cheap and fills every concavity, a decomposition fits and costs tens to
  hundreds of milliseconds, a triangle mesh is exact but hollow, and never swept on a
  moving body. Avian builds them in `Update`, once per pass, from main-world vertices; a
  loader can build them on the IO pool instead.

## Exercises

1. **Merging within a tolerance.** Extend `merge_corners` to merge corners closer than a
   setting `merge_tolerance`, and find out how many positions the heavy housing loses at
   0.01 mm.
   *Hint:* quantize to a grid of the tolerance, and look up the cell and its 26
   neighbors, so that two corners on either side of a cell boundary still meet.

2. **Decomposition per part.** Give `CadSettings` a list of part names with their own
   `ColliderShape`, so that the fixture's `.meta` file can ask for decompositions for the
   V-blocks and hulls for the rest.
   *Hint:* a `Vec<(String, ColliderShape)>` serializes as a RON list of tuples; look a
   part up before falling back to `collider`.

3. **A decomposition outside the frame.** Make `ch07_mesh_colliders` build the
   decompositions on `AsyncComputeTaskPool` and insert them when they are ready, and
   compare the longest frame.
   *Hint:* spawn a task per V-block with a clone of its `Mesh`, keep the `Task` in a
   component, and poll it with `check_ready`, as in Volume 1, Chapter 13.

4. **Edges, not triangles.** Add a sub-asset `Edges/<part>`, a `LineList` mesh of the
   sharp edges only, the outline a CAD viewer draws, and show it in the viewer instead of
   the wireframe.
   *Hint:* an edge is sharp when the normals of its two triangles differ by more than the
   crease angle, or when it has only one triangle.
