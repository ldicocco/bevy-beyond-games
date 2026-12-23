# Chapter 7 · Engineering Geometry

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
/// A fixture for shafts, 300 x 120 mm: a base plate, two V-blocks with a
/// 90-degree groove 30 mm deep, an end stop and two locating pins.
pub fn fixture() -> Vec<(&'static str, &'static str, Vec<Face>)> {
    // The V-block's profile across the shaft (Y, Z), counterclockwise;
    // corner 4 is the bottom of the groove, which sees all the others.
    let v_profile = [
        Vec2::new(-50.0, 15.0),
        Vec2::new(50.0, 15.0),
        Vec2::new(50.0, 75.0),
        Vec2::new(30.0, 75.0),
        Vec2::new(0.0, 45.0),
        Vec2::new(-30.0, 75.0),
        Vec2::new(-50.0, 75.0),
    ];
    let v = Vec3::new;
    let base = cuboid(v(-150.0, -60.0, 0.0), v(150.0, 60.0, 15.0));
    let stop = cuboid(v(130.0, -30.0, 15.0), v(140.0, 30.0, 95.0));
    // Dowel pins, 12 mm across and 20 mm tall, of 16 segments.
    let pin = |x, y| cylinder_z(Vec2::new(x, y), 6.0, 15.0, 35.0, 16);
    vec![
        ("base", "anodized", base),
        ("vblock_1", "steel", along_x(&v_profile, 4, -110.0, -70.0)),
        ("vblock_2", "steel", along_x(&v_profile, 4, 70.0, 110.0)),
        ("stop", "polymer", stop),
        ("pin_1", "steel", pin(-135.0, 45.0)),
        ("pin_2", "steel", pin(135.0, -45.0)),
    ]
}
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
# The parsers. Neither depends on Bevy, so neither waits for a Bevy release:
# the loaders around them are this crate's own (`src/stl.rs`, `src/obj.rs`).
stl_io = "0.11.1"
tobj = "4.0.5"
thiserror = "2.0"
```

Both loaders produce one asset type, a model with named parts, in `src/model.rs`:

```rust
/// A model file, loaded: its parts, and what the load found.
#[derive(Asset, TypePath, Debug)]
pub struct CadModel {
    pub parts: Vec<CadPart>,
    pub stats: ModelStats,
    /// The settings the model was loaded with.
    pub settings: CadSettings,
}

/// One object of the file (an OBJ `o` or `g`, or a whole STL file), with
/// handles to its labeled sub-assets.
#[derive(Debug, Clone)]
pub struct CadPart {
    pub name: String,
    pub mesh: Handle<Mesh>,
    pub material: Option<Handle<StandardMaterial>>,
    pub collider: Option<Handle<PartCollider>>,
    pub triangles: usize,
}

impl CadModel {
    /// The transform for the entity that holds the parts: identity when
    /// the loader converted the coordinates, `to_bevy` otherwise.
    pub fn frame(&self) -> Transform {
        if self.settings.convert {
            Transform::IDENTITY
        } else {
            self.settings.to_bevy()
        }
    }
}
```

The parts' meshes, materials and colliders are labeled sub-assets, and `CadModel` keeps
their handles, the pattern Volume 1, Chapter 16 recommended: load the file, reach every
part through the root, parse once. `CadPlugin`, in `src/lib.rs`, registers the asset,
`StlLoader` for `stl`, `ObjLoader` for `obj`, and the system that spawns loaded models.

![The loaders' pipeline. A parser turns the file into triangles in the file's numbers; equal corners are merged; the settings, from the model's .meta file, convert units and axes; normals are built with sharp edges kept; the mesh, and on request a collider, become labeled sub-assets whose handles the CadModel keeps.](../images/ch07-loader.svg)

### Settings that travel with the file

What a file's numbers mean is a property of the file, so it belongs next to the file:

```rust
/// How to read one model file. The defaults take the numbers as Bevy's
/// (meters, Y up); a `.meta` file next to the model says otherwise.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CadSettings {
    /// The unit of the file's coordinates.
    pub unit: LengthUnit,
    /// The file's up axis.
    pub up: UpAxis,
    /// Convert to Bevy's frame (meters, Y up) while loading. Without it,
    /// the meshes keep the file's numbers, and `CadModel::frame` is the
    /// transform that maps them into the world.
    pub convert: bool,
    /// Faces meeting at a sharper angle than this keep a hard edge;
    /// across gentler edges the normals are smoothed.
    pub crease_angle_deg: f32,
    /// Keep the vertex data in the main world after it is sent to the GPU.
    /// Mesh picking and Avian's mesh colliders read it there.
    pub keep_main_world: bool,
    /// Build a collider for every part, on the loader's thread.
    pub collider: Option<ColliderShape>,
}

impl Default for CadSettings {
    fn default() -> Self {
        Self {
            unit: LengthUnit::Meter,
            up: UpAxis::Y,
            convert: true,
            crease_angle_deg: 30.0,
            keep_main_world: true,
            collider: None,
        }
    }
}
```

`LengthUnit` has `Meter`, `Centimeter`, `Millimeter` and `Inch`, and `UpAxis` has `Y`
and `Z`. Bevy's asset server looks for a `.meta` file next to every file it loads (the
default of `AssetPlugin::meta_check`, `AssetMetaCheck::Always`), and the housing has one:

```ron
(
    meta_format_version: "1.0",
    asset: Load(
        loader: "ch07_engineering_geometry::stl::StlLoader",
        settings: (
            unit: Millimeter,
            up: Z,
            collider: Some(Trimesh),
        ),
    ),
)
```

The meta file names its loader by type path, so a typo there is an error that names the
missing loader, and holds the loader's settings in RON. With `#[serde(default)]` on the
struct, it names only the settings that differ from the defaults. Code can still change
them: `load_builder().with_settings(...)` runs its closure on the settings read from the
meta file, so the closure has the last word. But a load of a path that is already loaded
or loading returns the existing handle, and a test shows that the second load's settings
are then never used:

```rust
#[test]
fn meta_files_set_units_and_one_path_is_one_asset() {
    let mut app = asset_app();
    let server = app.world().resource::<AssetServer>().clone();
    let housing: Handle<CadModel> = server.load("models/housing.stl");
    // A second load of the same path, with other settings, returns the
    // first handle: the settings of the second are never used.
    let again: Handle<CadModel> = server
        .load_builder()
        .with_settings(|s: &mut CadSettings| s.unit = LengthUnit::Meter)
        .load("models/housing.stl");
    assert_eq!(housing, again);
    load(&mut app, &housing);
    let model = app
        .world()
        .resource::<Assets<CadModel>>()
        .get(&housing)
        .unwrap();
    assert_eq!(model.settings.unit, LengthUnit::Millimeter);
    assert!(
        model
            .stats
            .size_m
            .abs_diff_eq(Vec3::new(0.6, 0.62, 0.4), 1e-5)
    );
    // housing.stl.meta also asks for a triangle-mesh collider.
    assert!(model.parts[0].collider.is_some());
}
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
#[test]
fn binary_files_whose_header_starts_with_solid() {
    let corners = triangulate(&samples::bracket());
    // Since 0.11.1, `stl_io` first checks whether the length is exactly
    // that of a binary file, so a header that starts with "solid" no longer
    // passes for ASCII. Before, it read the first line as text: with 10
    // triangles the count's first byte is 0x0A, a newline, and it failed.
    for count in [20, 10] {
        let bytes = binary_stl("solid bracket", &corners[..count]);
        assert!(stl_io::read_stl(&mut Cursor::new(bytes.clone())).is_ok());
        let triangles = u32::try_from(count).unwrap();
        assert_eq!(sniff(&bytes).unwrap(), StlKind::Binary { triangles });
        let (parsed, _, _) = parse_stl(bytes).unwrap();
        assert_eq!(parsed.indices.len(), count);
    }
}

#[test]
fn ascii_files_without_a_solid_name() {
    let text = ascii_stl("bracket", &triangulate(&samples::bracket()));
    let unnamed = text.replacen("solid bracket", "solid", 1).into_bytes();
    assert!(stl_io::read_stl(&mut Cursor::new(unnamed.clone())).is_err());
    let (triangles, _, kind) = parse_stl(unnamed).unwrap();
    assert_eq!((triangles.indices.len(), kind), (20, StlKind::Ascii));
}
```

A binary header is free text, and some exporters begin it with `solid`. Before 0.11.1 the
first line decided alone. Usually a byte of the first float broke the UTF-8 before a
newline byte came, and the guess fell back to binary by luck; a triangle count of 10, 266
or 522 put a newline byte right after the header, and the file failed as bad ASCII. The
other kind still fails: an ASCII file with nothing after `solid`, which the format allows.
The loader decides by the length too, and adjusts the bytes before `stl_io` sees them:

```rust
/// What the first bytes and the length say about an STL file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StlKind {
    Binary { triangles: u32 },
    Ascii,
}

/// Binary STL is an 80-byte header, a triangle count and 50 bytes per
/// triangle; ASCII STL starts with `solid`. Some exporters write binary
/// files whose header also starts with `solid`, so the length decides.
pub fn sniff(bytes: &[u8]) -> Result<StlKind, CadLoadError> {
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
        if 84 + 50 * count as usize == bytes.len() {
            return Ok(StlKind::Binary { triangles: count });
        }
    }
    if bytes.starts_with(b"solid") {
        return Ok(StlKind::Ascii);
    }
    match bytes.len() {
        0..84 => Err(CadLoadError::TooShort(bytes.len())),
        len => {
            let count =
                u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
            Err(CadLoadError::StlSize {
                triangles: count,
                expected: 84 + 50 * count as usize,
                actual: len,
            })
        }
    }
}
```

```rust
/// Reads an STL file into triangles in the file's numbers. `stl_io` tells
/// binary from ASCII by the first word alone, so the header is adjusted
/// to what `sniff` found before the bytes reach it.
pub fn parse_stl(
    mut bytes: Vec<u8>,
) -> Result<(Triangles, usize, StlKind), CadLoadError> {
    let kind = sniff(&bytes)?;
    match kind {
        // A binary header is free text: make sure it does not look ASCII.
        StlKind::Binary { .. } => bytes[..5].fill(b' '),
        // `stl_io` wants a name after `solid`, which the format leaves optional.
        StlKind::Ascii if !bytes.starts_with(b"solid ") => {
            bytes = [b"solid unnamed".as_slice(), &bytes[5..]].concat();
        }
        StlKind::Ascii => {}
    }
    let mut cursor = Cursor::new(bytes);
    let reader = stl_io::create_stl_reader(&mut cursor).map_err(CadLoadError::Stl)?;
    // The facet normals are not used: the corners' order defines them, and
    // many exporters write zeros.
    let mut corners = Vec::new();
    for triangle in reader {
        let triangle = triangle.map_err(CadLoadError::Stl)?;
        corners.push(triangle.vertices.map(|v| Vec3::from_array(v.0)));
    }
    let (triangles, degenerate) = merge_corners(corners);
    Ok((triangles, degenerate, kind))
}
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
/// Merges corners with equal coordinates into one position, and drops
/// triangles whose corners collapse. Equal means equal bits, after
/// turning -0.0 into 0.0 (they compare equal, but their bits differ).
pub fn merge_corners(
    corners: impl IntoIterator<Item = [Vec3; 3]>,
) -> (Triangles, usize) {
    let mut merged = Triangles::default();
    let mut index_of: HashMap<[u32; 3], u32> = HashMap::default();
    let mut degenerate = 0;
    for triangle in corners {
        let indices = triangle.map(|corner| {
            let key = (corner + Vec3::ZERO).to_array().map(f32::to_bits);
            *index_of.entry(key).or_insert_with(|| {
                merged.positions.push(corner);
                merged.positions.len() as u32 - 1
            })
        });
        let [a, b, c] = indices;
        if a == b || b == c || a == c {
            degenerate += 1;
        } else {
            merged.indices.push(indices);
        }
    }
    (merged, degenerate)
}
```

```rust
#[test]
fn merging_treats_minus_zero_as_zero_and_stl_io_does_not() {
    let v = Vec3::new;
    let corners = [
        [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)],
        // The same corner as (0, 1, 0), written by an exporter as -0.0.
        [v(1.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(-0.0, 1.0, 0.0)],
    ];
    let (merged, degenerate) = merge_corners(corners);
    assert_eq!((merged.positions.len(), degenerate), (4, 0));

    let bytes = binary_stl("two triangles", &corners);
    let indexed = stl_io::read_stl(&mut Cursor::new(bytes)).unwrap();
    assert_eq!(indexed.vertices.len(), 5);
}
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
/// Per-corner normals: a corner averages the normals of the triangles
/// around its position that face within the crease angle of its own
/// triangle, weighted by area. Corners of one position that end up with
/// different normals become different vertices.
fn crease_normals(
    positions: &[Vec3],
    triangles: &[[u32; 3]],
    cos_limit: f32,
) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
    // Twice the area, along the normal; and the unit normal.
    let area_normal: Vec<Vec3> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            (b - a).cross(c - a)
        })
        .collect();
    let unit: Vec<Vec3> = area_normal.iter().map(|n| n.normalize_or_zero()).collect();

    // The triangles around each position, as one flat list (CSR).
    let mut start = vec![0usize; positions.len() + 1];
    for &i in triangles.iter().flatten() {
        start[i as usize + 1] += 1;
    }
    for i in 0..positions.len() {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut around = vec![0usize; triangles.len() * 3];
    for (t, triangle) in triangles.iter().enumerate() {
        for &i in triangle {
            around[fill[i as usize]] = t;
            fill[i as usize] += 1;
        }
    }

    let mut vertex_of: HashMap<(u32, [u32; 3]), u32> = HashMap::default();
    let (mut out_positions, mut out_normals) = (Vec::new(), Vec::new());
    let mut indices = Vec::with_capacity(triangles.len() * 3);
    for (t, triangle) in triangles.iter().enumerate() {
        for &i in triangle {
            let neighbors = &around[start[i as usize]..start[i as usize + 1]];
            let normal = neighbors
                .iter()
                .filter(|&&n| unit[n].dot(unit[t]) >= cos_limit)
                .map(|&n| area_normal[n])
                .sum::<Vec3>()
                .normalize_or(unit[t]);
            let key = (i, normal.to_array().map(f32::to_bits));
            let vertex = *vertex_of.entry(key).or_insert_with(|| {
                out_positions.push(positions[i as usize]);
                out_normals.push(normal);
                out_positions.len() as u32 - 1
            });
            indices.push(vertex);
        }
    }
    (out_positions, out_normals, indices)
}
```

A corner whose triangles fall into two groups, as at a box's edge, becomes two or three
vertices with the same position. The default crease angle of 30 degrees keeps every
90-degree edge sharp and smooths a cylinder of more than twelve segments:

```rust
#[test]
fn sharp_edges_split_vertices_and_smooth_ones_do_not() {
    let settings = mm_z_up();
    let count = |faces: &[samples::Face]| {
        let (triangles, _) = merge_corners(triangulate(faces));
        let built = build_mesh(&triangles, None, &settings);
        (built.positions, built.vertices)
    };
    // An extrusion with only sharp edges: three normals at every corner.
    assert_eq!(count(&samples::bracket()), (12, 36));
    // A pin of 16 segments: the side is smooth (22.5 degrees between
    // facets), the rims are sharp, so every position has two normals.
    let pin = samples::fixture().swap_remove(4).2;
    assert_eq!(count(&pin), (32, 64));
}
```

`build_mesh` puts it together: the conversion the settings ask for, the normals, the
mesh's `RenderAssetUsages` (Volume 1, Chapter 20) and 16-bit indices when there are few
enough vertices, through `Mesh::compress_indices`:

```rust
/// Builds the mesh of one part. `normals` are the file's own (OBJ `vn`),
/// one per position; without them, the normals come from the triangles.
pub fn build_mesh(
    triangles: &Triangles,
    normals: Option<&[Vec3]>,
    settings: &CadSettings,
) -> BuiltMesh {
    let (file_min, file_max) = bounds(&triangles.positions);
    // Into Bevy's frame, or not: the frame entity then does it.
    let frame = settings.to_bevy();
    let to_output = |p: Vec3| {
        if settings.convert {
            frame.transform_point(p)
        } else {
            p
        }
    };
    let positions: Vec<Vec3> =
        triangles.positions.iter().map(|&p| to_output(p)).collect();

    let (positions, normals, indices) = match normals {
        Some(normals) => {
            let rotate = |n: Vec3| {
                if settings.convert {
                    frame.rotation * n
                } else {
                    n
                }
            };
            let normals = normals.iter().map(|&n| rotate(n)).collect();
            (positions, normals, triangles.indices.concat())
        }
        None => {
            let cos_limit = settings.crease_angle_deg.to_radians().cos();
            crease_normals(&positions, &triangles.indices, cos_limit)
        }
    };

    let usage = if settings.keep_main_world {
        RenderAssetUsages::default()
    } else {
        RenderAssetUsages::RENDER_WORLD
    };
    let vertices = positions.len();
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, to_arrays(positions))
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, to_arrays(normals))
        .with_inserted_indices(Indices::U32(indices));
    // 16-bit indices when there are few enough vertices.
    mesh.compress_indices();
    let index_bytes = mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
    BuiltMesh {
        gpu_bytes: mesh.get_vertex_buffer_size() + index_bytes,
        mesh,
        triangles: triangles.indices.len(),
        positions: triangles.positions.len(),
        vertices,
        file_min,
        file_max,
    }
}
```

### Reading OBJ

`tobj` parses with options. These ask for what a GPU wants:

```rust
/// Triangles with one index for all attributes, as a GPU wants them;
/// points and lines (`p`, `l`) are not geometry for a mesh.
const OPTIONS: tobj::LoadOptions = tobj::LoadOptions {
    single_index: true,
    triangulate: true,
    ignore_points: true,
    ignore_lines: true,
};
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
async fn load(
    &self,
    reader: &mut dyn Reader,
    settings: &CadSettings,
    load_context: &mut LoadContext<'_>,
) -> Result<CadModel, CadLoadError> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).await?;

    // `tobj` asks for material libraries by name, synchronously, while
    // it parses. Read them first, through the asset server, so that
    // they come from the same source and count as dependencies.
    let mut libraries: HashMap<String, Vec<u8>> = HashMap::default();
    for name in material_libraries(&bytes) {
        let path = load_context.path().resolve_embed_str(&name)?;
        match load_context.read_asset_bytes(&path).await {
            Ok(library) => _ = libraries.insert(name, library),
            Err(error) => {
                warn!("{}: no materials from {path}: {error}", load_context.path())
            }
        }
    }

    let started = Instant::now();
    let (models, materials) =
        tobj::load_obj_buf(&mut bytes.as_slice(), &OPTIONS, |name| {
            let library = libraries.get(name.to_string_lossy().as_ref());
            match library {
                Some(library) => tobj::load_mtl_buf(&mut library.as_slice()),
                None => Err(tobj::LoadError::OpenFileFailed),
            }
        })?;
    let parse_ms = started.elapsed().as_secs_f64() * 1e3;

    // One labeled sub-asset per material, `Material/<name>`. `tobj`
    // reports an error only if no library gave it a material.
    let materials = materials.unwrap_or_else(|error| {
        if !libraries.is_empty() {
            warn!("{}: invalid material library: {error}", load_context.path());
        }
        Vec::new()
    });
    let handles: Vec<Handle<StandardMaterial>> = materials
        .iter()
        .map(|m| {
            load_context.add_labeled_asset(format!("Material/{}", m.name), pbr(m))
        })
        .collect();

    let parts = models
        .into_iter()
        .map(|model| part(model, &handles))
        .collect();
    let mut model = finish_model(parts, settings, load_context, "OBJ")?;
    model.stats.file_bytes = bytes.len();
    model.stats.parse_ms = parse_ms;
    Ok(model)
}
```

`resolve_embed_str` resolves the name next to the OBJ file, in the same asset source, and
`LoadContext::read_asset_bytes` records the MTL file as a dependency of the load. A
missing library is a warning, not an error: the geometry is still worth having. Each
`tobj` model becomes a part; when every vertex has a normal from the file, the loader
trusts them, and otherwise it merges and builds normals as for STL:

```rust
/// One `tobj` model as a part. Normals from the file are used when every
/// vertex has one; otherwise the corners are merged and the normals built
/// like an STL file's.
fn part(model: tobj::Model, materials: &[Handle<StandardMaterial>]) -> ParsedPart {
    let mesh = model.mesh;
    let vectors = |numbers: &[f32]| -> Vec<Vec3> {
        let (triples, _) = numbers.as_chunks::<3>();
        triples.iter().map(|&v| v.into()).collect()
    };
    let positions = vectors(&mesh.positions);
    let indices: Vec<[u32; 3]> = mesh.indices.as_chunks().0.to_vec();
    let material = mesh.material_id.and_then(|id| materials.get(id).cloned());
    if !mesh.normals.is_empty() && mesh.normals.len() == mesh.positions.len() {
        let normals = vectors(&mesh.normals);
        let triangles = Triangles { positions, indices };
        return ParsedPart {
            name: model.name,
            triangles,
            normals: Some(normals),
            material,
        };
    }
    let corners = indices.iter().map(|t| t.map(|i| positions[i as usize]));
    let (triangles, _degenerate) = merge_corners(corners);
    ParsedPart {
        name: model.name,
        triangles,
        normals: None,
        material,
    }
}
```

MTL predates physically based shading. The loader takes the diffuse color `Kd` as sRGB,
the dissolve `d` as alpha, and the PBR extension's roughness `Pr` and metallic `Pm`,
which `tobj` keeps among the parameters it does not know (`fn pbr` in `src/obj.rs`).

### Sub-assets, errors and a sanity check

The step both loaders share builds each part's mesh, and its collider on request, as a
labeled sub-asset:

```rust
/// Builds every part's mesh (and collider) as a labeled sub-asset,
/// `Mesh/<part>` and `Collider/<part>`, and collects the statistics.
pub fn finish_model(
    parts: Vec<ParsedPart>,
    settings: &CadSettings,
    load_context: &mut LoadContext<'_>,
    format: &'static str,
) -> Result<CadModel, CadLoadError> {
    let started = Instant::now();
    let mut stats = ModelStats {
        format,
        ..default()
    };
    let mut model_parts = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::default();
    let mut corners_file = Vec::new();
    for part in parts
        .into_iter()
        .filter(|p| !p.triangles.indices.is_empty())
    {
        // Object names may repeat (one OBJ object with two materials).
        let count = seen.entry(part.name.clone()).or_default();
        *count += 1;
        let name = match *count {
            1 => part.name,
            n => format!("{}-{n}", part.name),
        };
        let built = build_mesh(&part.triangles, part.normals.as_deref(), settings);
        stats.triangles += built.triangles;
        stats.corners += 3 * built.triangles;
        stats.positions += built.positions;
        stats.vertices += built.vertices;
        stats.gpu_bytes += built.gpu_bytes;
        corners_file.extend([built.file_min, built.file_max]);

        let collider = match settings.collider {
            Some(shape) => {
                let collider_started = Instant::now();
                let collider =
                    shape.build(&built.mesh).ok_or(CadLoadError::Collider {
                        part: name.clone(),
                        shape,
                    })?;
                stats.collider_ms += collider_started.elapsed().as_secs_f64() * 1e3;
                let label = format!("Collider/{name}");
                Some(load_context.add_labeled_asset(label, PartCollider(collider)))
            }
            None => None,
        };
        model_parts.push(CadPart {
            mesh: load_context.add_labeled_asset(format!("Mesh/{name}"), built.mesh),
            material: part.material,
            collider,
            triangles: built.triangles,
            name,
        });
    }
    if model_parts.is_empty() {
        return Err(CadLoadError::Empty);
    }
    (stats.file_min, stats.file_max) = bounds(&corners_file);
    stats.size_m = size_in_meters(stats.file_min, stats.file_max, settings);
    stats.build_ms = started.elapsed().as_secs_f64() * 1e3;
    log_model(load_context, &stats, settings);
    Ok(CadModel {
        parts: model_parts,
        stats,
        settings: settings.clone(),
    })
}
```

The labels are `Mesh/<part>`, `Collider/<part>` and, from the OBJ loader,
`Material/<name>`, so `fixture.obj#Mesh/vblock_1` is the first V-block's mesh. Names may
repeat in OBJ, and a repeated one gets a number. The error type follows Volume 1,
Chapter 16, one variant per cause:

```rust
/// Why a model did not load.
#[derive(Debug, thiserror::Error)]
pub enum CadLoadError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} bytes is too short for an STL file")]
    TooShort(usize),
    #[error(
        "binary STL header says {triangles} triangles ({expected} bytes), \
         the file has {actual} bytes"
    )]
    StlSize {
        triangles: u32,
        expected: usize,
        actual: usize,
    },
    #[error("invalid STL: {0}")]
    Stl(std::io::Error),
    #[error("invalid OBJ: {0}")]
    Obj(#[from] tobj::LoadError),
    #[error("invalid path in the file: {0}")]
    Path(#[from] ParseAssetPathError),
    #[error("the file contains no triangles")]
    Empty,
    #[error("Avian could not build a {shape:?} collider for `{part}`")]
    Collider { part: String, shape: ColliderShape },
}
```

And one line of log per model makes a wrong unit visible at once, most of the time:

```rust
/// One line per model, and a warning when its size is implausible for
/// plant equipment: the cheapest check that the unit is right.
fn log_model(
    load_context: &LoadContext<'_>,
    stats: &ModelStats,
    settings: &CadSettings,
) {
    let size = stats.size_m;
    let path = load_context.path();
    info!(
        "{path}: {} triangles, {:.3} x {:.3} x {:.3} m",
        stats.triangles, size.x, size.y, size.z
    );
    let largest = size.max_element();
    if !(0.005..=50.0).contains(&largest) {
        warn!(
            "{path} is {largest} m across: is its unit really {:?}?",
            settings.unit
        );
    }
}
```

### The loader at work

`ch07_custom_loader` loads the three samples with their `.meta` files and four broken
files from a second asset source in memory (Volume 1, Chapter 16 registered a source in a
temporary folder; a `MemoryAssetReader` over a `Dir` serves bytes the program made):

```rust
// Files that go wrong, from memory: a second asset source, `memory://`.
let broken = broken_files();
app.register_asset_source(
    "memory",
    AssetSourceBuilder::new(move || {
        Box::new(MemoryAssetReader {
            root: broken.clone(),
        })
    }),
);
```

```rust
/// Four ways a model file goes wrong.
fn broken_files() -> Dir {
    let dir = Dir::new(PathBuf::new());
    let housing = binary_stl("housing", &triangulate(&samples::housing(24)));
    // Cut short, as by an interrupted download.
    dir.insert_asset(Path::new("truncated.stl"), housing[..10_000].to_vec());
    // Millimeters, without a .meta file: read as meters.
    dir.insert_asset(Path::new("no_meta.stl"), housing);
    dir.insert_asset_text(Path::new("empty.stl"), "solid nothing\nendsolid nothing\n");
    // An OBJ file whose material library is missing loads, without colors.
    let fixture = samples::obj("fixture", "missing.mtl", &samples::fixture());
    dir.insert_asset_text(Path::new("no_mtl.obj"), &fixture);
    dir
}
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
impl CadSettings {
    /// The transform from the file's coordinates to Bevy's: a scale to
    /// meters and, for Z up, -90 degrees about X, which takes the file's Z
    /// to Bevy's Y and the file's Y (away from a viewer in front) to -Z.
    pub fn to_bevy(&self) -> Transform {
        let rotation = match self.up {
            UpAxis::Y => Quat::IDENTITY,
            UpAxis::Z => Quat::from_rotation_x(-FRAC_PI_2),
        };
        Transform::from_rotation(rotation).with_scale(Vec3::splat(self.unit.meters()))
    }
}
```

```rust
#[test]
fn z_up_millimeters_become_y_up_meters() {
    let to_bevy = mm_z_up().to_bevy();
    // The file's X stays X, its Z (up) becomes Y, its Y (away) becomes -Z.
    let p = to_bevy.transform_point(Vec3::new(600.0, 400.0, 620.0));
    assert!(p.abs_diff_eq(Vec3::new(0.6, 0.62, -0.4), 1e-6));
    let inch = CadSettings {
        unit: LengthUnit::Inch,
        ..mm_z_up()
    };
    let p = inch.to_bevy().transform_point(Vec3::new(1.5, 3.0, 2.0));
    assert!(p.abs_diff_eq(Vec3::new(0.0381, 0.0508, -0.0762), 1e-6));
}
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
/// Each part becomes a child with the model's frame as its transform, so
/// a model that kept the file's numbers is still drawn in meters, Y up.
/// A collider the loader built comes along.
fn spawn_parts(
    mut commands: Commands,
    roots: Query<(Entity, &CadModelRoot), Without<PartsSpawned>>,
    asset_server: Res<AssetServer>,
    models: Res<Assets<CadModel>>,
    colliders: Res<Assets<PartCollider>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gray: Local<Option<Handle<StandardMaterial>>>,
) {
    for (entity, root) in &roots {
        if !asset_server.is_loaded_with_dependencies(&root.model) {
            continue;
        }
        let Some(model) = models.get(&root.model) else {
            continue;
        };
        let fallback = root.material.clone().unwrap_or_else(|| {
            gray.get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgb(0.72, 0.74, 0.76),
                    perceptual_roughness: 0.55,
                    ..default()
                })
            })
            .clone()
        });
        commands
            .entity(entity)
            .insert(PartsSpawned)
            .with_children(|parent| {
                for (index, part) in model.parts.iter().enumerate() {
                    let material =
                        part.material.clone().unwrap_or_else(|| fallback.clone());
                    let mut child = parent.spawn((
                        Name::new(part.name.clone()),
                        CadPartIndex(index),
                        Mesh3d(part.mesh.clone()),
                        MeshMaterial3d(material),
                        model.frame(),
                    ));
                    if let Some(collider) =
                        part.collider.as_ref().and_then(|c| colliders.get(c))
                    {
                        child.insert(Collider::clone(&collider.0));
                    }
                }
            });
        commands.trigger(CadModelSpawned { entity });
    }
}
```

The system runs in `PreUpdate`, right after the asset server has stored the newly loaded
assets, so that the parts exist in the frame in which the model arrives; the second half
shows why that matters.

### A viewer in the drawing's numbers

`ch07_cad_viewer` shows the housing and the fixture in their frames. Their `.meta` files
say millimeters and Z up; the viewer asks the loader to keep the numbers:

```rust
/// Both models keep the file's numbers: the `.meta` files say millimeters
/// and Z up, and this load asks the loader not to convert. Each part then
/// stands in the model's frame, scaled and turned into Bevy's.
fn spawn_models(mut commands: Commands, asset_server: Res<AssetServer>) {
    let models = [
        ("models/housing.stl", Vec3::new(-0.65, 0.0, 0.1)),
        ("models/fixture.obj", Vec3::new(0.22, 0.0, 0.25)),
    ];
    for (path, at) in models {
        let model = asset_server
            .load_builder()
            .with_settings(|settings: &mut CadSettings| settings.convert = false)
            .load(path);
        commands.spawn((
            OnView(path),
            CadModelRoot {
                model,
                material: None,
            },
            Transform::from_translation(at),
        ));
    }
}
```

The payoff of the frame is that every number on screen is the drawing's. The axes at each
model's origin are drawn with the part's own transform, so their 100 is 100 mm, and they
show the file's axes, Z up. The point under the pointer, from mesh picking (Volume 1,
Chapter 22), is in world coordinates, and the part's inverted transform takes it back to
the file's:

```rust
/// Mesh picking reports hits in world coordinates; the part's transform,
/// inverted, takes them back to the file's.
fn read_pointer(
    moved: On<PointerMove>,
    parts: Query<(&GlobalTransform, &Name), With<CadPartIndex>>,
    mut pointed: ResMut<Pointed>,
) {
    let (Ok((frame, name)), Some(world)) =
        (parts.get(moved.entity), moved.hit.position)
    else {
        return;
    };
    let in_file = frame.affine().inverse().transform_point3(world);
    pointed.0 = Some((name.to_string(), in_file));
}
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
#[test]
fn a_collider_in_a_scaled_frame_matches_a_converted_one() {
    let mut app = physics_app();
    let world = app.world_mut();
    // In millimeters, under a frame that scales by 0.001 and turns Z up...
    let frame = mm_z_up(false).to_bevy();
    let raw = Collider::trimesh_from_mesh(&vblock(false)).unwrap();
    let child = world.spawn(raw).id();
    world.spawn((RigidBody::Static, frame)).add_child(child);
    // ...and in meters, converted by the loader.
    let converted = Collider::trimesh_from_mesh(&vblock(true)).unwrap();
    let other = world.spawn((RigidBody::Static, converted)).id();
    app.update();
    app.update();

    let world = app.world();
    let aabb = |e| *world.get::<ColliderAabb>(e).unwrap();
    let (a, b) = (aabb(child), aabb(other));
    assert!(a.min.abs_diff_eq(b.min, 1e-6) && a.max.abs_diff_eq(b.max, 1e-6));
    // Avian keeps the shape in millimeters and a scaled copy of it.
    let collider = world.get::<Collider>(child).unwrap();
    assert_eq!(collider.scale(), Vec3::splat(0.001));
    assert!(!Arc::ptr_eq(
        &collider.shape().0,
        &collider.shape_scaled().0
    ));
}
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
# `bevy_obj`, released for Bevy 0.20 on 25 October 2026, next to the
# chapter's OBJ loader in `ch07_bevy_obj` and `ch07_obj_normals`. Only those
# programs and a test use it; the crate's own loaders do not.
bevy_obj = "0.20.0"
```

With both plugins in one app, three loaders claim the extension `obj`:

```rust
// Three loaders for the extension `obj`: the chapter's, then
// `bevy_obj`'s two, one for a `Mesh` and one for a `WorldAsset`.
CadPlugin,
ObjPlugin,
```

Bevy chooses in two steps. A `.meta` file names a loader, and that loader runs whatever
type the handle asks for. Without one, the type decides: a `Handle<Mesh>` gets
`bevy_obj`'s mesh loader, a `Handle<WorldAsset>` its scene loader, a `Handle<CadModel>`
the chapter's, and an untyped load the one registered last. The fixture's `.meta` file
names the chapter's loader, so `ch07_bevy_obj` serves the sample files a second time, from
memory and without their `.meta` files, and asks for the fixture four times:

```rust
// The sample files once more, from memory and without their `.meta`
// files: `memory://models/fixture.obj` names no loader.
let files = Dir::new(PathBuf::new());
for file in sample_files() {
    if !file.path.ends_with(".meta") {
        files.insert_asset(Path::new(file.path), file.bytes);
    }
}
app.register_asset_source(
    "memory",
    AssetSourceBuilder::new(move || {
        Box::new(MemoryAssetReader {
            root: files.clone(),
        })
    }),
);
```

```rust
fn request_loads(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(Requests {
        // The `.meta` file names the chapter's loader, whatever is asked for.
        with_meta: asset_server.load("models/fixture.obj"),
        // Without one, the type asked for picks the loader.
        mesh: asset_server.load("memory://models/fixture.obj"),
        world: asset_server.load("memory://models/fixture.obj"),
        model: asset_server.load("models/fixture.obj"),
    });
}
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
#[test]
fn a_mesh_asked_of_a_file_whose_meta_names_another_loader_never_loads() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        CadPlugin,
        ObjPlugin,
    ))
    .init_asset::<StandardMaterial>();
    // `bevy_obj` has a loader for meshes, but fixture.obj.meta names the
    // chapter's, which loads a `CadModel`.
    let server = app.world().resource::<AssetServer>().clone();
    let mesh: Handle<Mesh> = server.load("models/fixture.obj");
    let model: Handle<CadModel> = server.load("models/fixture.obj");
    let mut frames_after = 0;
    for _ in 0..400 {
        app.update();
        if server.is_loaded_with_dependencies(&model) {
            frames_after += 1;
            if frames_after == 50 {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(frames_after, 50, "the model did not load");
    // Bevy 0.20 logs the mismatch as an error and leaves the handle
    // loading: no `Failed` state, no `AssetLoadFailedEvent`.
    assert!(matches!(server.load_state(&mesh), LoadState::Loading));
}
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
fn spawn_fixtures(mut commands: Commands, asset_server: Res<AssetServer>) {
    // The transform the chapter's loader applies while loading: from
    // millimeters with Z up to meters with Y up.
    let frame = CadSettings {
        unit: LengthUnit::Millimeter,
        up: UpAxis::Z,
        ..default()
    }
    .to_bevy();
    let smooth = asset_server.load("memory://models/fixture.obj");
    commands.spawn((
        WorldAssetRoot(smooth),
        frame.with_translation(Vec3::new(-0.42, 0.0, 0.0)),
    ));
    let flat = asset_server
        .load_builder()
        .with_settings(|settings: &mut ObjSettings| settings.prefer_flat_normals = true)
        .load("memory://models/fixture_flat.obj");
    commands.spawn((WorldAssetRoot(flat), frame));
    // The chapter's loader, chosen by the `.meta` file: already in meters.
    commands.spawn((
        CadModelRoot {
            model: asset_server.load("models/fixture.obj"),
            material: None,
        },
        Transform::from_xyz(0.42, 0.0, 0.0),
    ));
}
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
# Colliders from meshes, with Avian 0.8 from the workspace (default features
# off). `collider-from-mesh` builds colliders from `Mesh` assets,
# `debug-plugin` draws them. Left out: `bevy_scene` (only needed for colliders
# on spawned scenes such as glTF), joints and collider picking.
avian3d = { workspace = true, features = [
    "3d",
    "parry-f32",
    "parallel",
    "collider-from-mesh",
    "debug-plugin",
] }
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
/// Which collider to derive from a part's mesh.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    /// The convex envelope: one convex polyhedron.
    ConvexHull,
    /// Convex pieces from V-HACD, with the parameters that matter most.
    ConvexDecomposition {
        /// Voxels along the longest side of the bounding box (Avian: 64).
        resolution: u32,
        /// Allowed concavity, as a fraction of the hull's volume (0.01).
        concavity: f32,
        /// At most this many pieces (1024).
        max_hulls: u32,
    },
    /// The triangles themselves: exact, hollow.
    Trimesh,
}
```

Convex decomposition is V-HACD, from parry: it voxelizes the mesh, then splits the voxels
with planes until each piece is close enough to its convex hull. Its parameters are
relative, the resolution in voxels along the bounding box and the concavity as a fraction
of the hull's volume, so they do not depend on the unit.

### What they cost to build

`ch07_collider_costs` builds every kind for the fixture's V-block and for the housing,
the decomposition with five parameter sets, in the dev profile (parry at `opt-level` 3):

```rust
let decompositions = [(32, 0.01), (64, 0.01), (128, 0.01), (64, 0.05), (64, 0.002)];
// The first hull pays for one-time setup; build one before timing.
let _ = ColliderShape::ConvexHull.build(&vblock);
for (name, mesh) in [("V-block", &vblock), ("housing", &housing)] {
    println!("{name}, {} triangles:", mesh.triangles().unwrap().count());
    let mut shapes = vec![("convex hull".to_string(), ColliderShape::ConvexHull)];
    shapes.push(("triangle mesh".to_string(), ColliderShape::Trimesh));
    for (resolution, concavity) in decompositions {
        let shape = ColliderShape::ConvexDecomposition {
            resolution,
            concavity,
            max_hulls: 1024,
        };
        shapes.push((format!("decomposition {resolution:>3}, {concavity}"), shape));
    }
    for (label, shape) in shapes {
        let started = Instant::now();
        let collider = shape.build(mesh).expect("Avian could not build it");
        let ms = started.elapsed().as_secs_f64() * 1e3;
        println!("  {label:<26} {ms:>8.2} ms  {}", describe(&collider));
    }
}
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
#[test]
fn a_hull_fills_the_groove_and_a_decomposition_does_not() {
    let mesh = vblock(true);
    // The middle of the groove, 20 mm above its bottom: x -90, z 65 mm in
    // the file, which is Z up; Bevy's Y is up.
    let in_groove = Vec3::new(-0.09, 0.065, 0.0);
    let inside = |shape: ColliderShape| {
        let collider = shape.build(&mesh).unwrap();
        collider.contains_point(Vec3::ZERO, Quat::IDENTITY, in_groove)
    };
    assert!(inside(ColliderShape::ConvexHull));
    assert!(!inside(ColliderShape::DECOMPOSITION));
}

#[test]
fn a_closed_triangle_mesh_has_the_volume_of_the_solid() {
    let mesh = vblock(true);
    let volume =
        |shape: ColliderShape| shape.build(&mesh).unwrap().mass_properties(1.0).mass;
    // The profile, 100 x 60 mm less the 60 x 30 mm groove, 40 mm long.
    let solid = (100.0 * 60.0 - 60.0 * 30.0 / 2.0) * 40.0 * 1e-9;
    assert!((volume(ColliderShape::Trimesh) - solid).abs() < 1e-9);
    assert!(
        (volume(ColliderShape::ConvexHull) - 100.0 * 60.0 * 40.0 * 1e-9).abs() < 1e-9
    );
}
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
#[test]
fn a_hierarchy_skips_parts_whose_mesh_is_not_loaded_yet() {
    let mut app = physics_app();
    let handle = app.world_mut().resource::<Assets<Mesh>>().reserve_handle();
    let part = app.world_mut().spawn(Mesh3d(handle.clone())).id();
    let constructor =
        ColliderConstructorHierarchy::new(ColliderConstructor::ConvexHullFromMesh);
    let root = app.world_mut().spawn(constructor).add_child(part).id();
    app.update();
    // The hierarchy has done its one pass, without the mesh...
    assert!(
        app.world()
            .get::<ColliderConstructorHierarchy>(root)
            .is_none()
    );
    // ...and does not come back when it arrives.
    let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
    meshes.insert(&handle, vblock(true)).unwrap();
    app.update();
    app.update();
    assert!(app.world().get::<Collider>(part).is_none());
}
```

The cache forgets a mesh only when it is removed or unused, not when it changes, so after
a hot reload, a constructor still gets the collider of the old mesh:

```rust
#[test]
fn the_cache_shares_colliders_and_keeps_them_when_the_mesh_changes() {
    let mut app = physics_app();
    let handle = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(vblock(true));
    let spawn = |app: &mut App| {
        let constructor = ColliderConstructor::ConvexHullFromMesh;
        let entity = app
            .world_mut()
            .spawn((constructor, Mesh3d(handle.clone())))
            .id();
        app.update();
        app.world().get::<Collider>(entity).unwrap().clone()
    };
    let first = spawn(&mut app);
    let second = spawn(&mut app);
    assert!(Arc::ptr_eq(&first.shape().0, &second.shape().0));

    // Twice the size, as after a hot reload: the cache still answers with
    // the old hull, because it forgets a mesh only when it is removed.
    let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
    meshes.get_mut(&handle).unwrap().scale_by(Vec3::splat(2.0));
    app.update();
    let third = spawn(&mut app);
    assert!(Arc::ptr_eq(&first.shape().0, &third.shape().0));
}
```

And a constructor needs the vertices in the main world. A mesh with
`RenderAssetUsages::RENDER_WORLD` gives them up when it is extracted, at the end of the
frame in which it arrives, and Avian reads them with the accessors that panic:

```rust
#[test]
fn a_mesh_sent_to_the_gpu_alone_has_no_triangles_for_avian() {
    let mut mesh = vblock(true);
    mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // What extraction does to a mesh that lives in the render world only.
    let _for_the_gpu = mesh.take_gpu_data().unwrap();
    // Mesh picking asks politely, and finds nothing to test...
    assert!(mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).is_err());
    // ...Avian's constructors do not ask, and panic.
    let hull =
        catch_unwind(AssertUnwindSafe(|| Collider::convex_hull_from_mesh(&mesh)));
    let message = *hull.unwrap_err().downcast::<String>().unwrap();
    assert!(message.starts_with("Mesh has been extracted to RenderWorld"));
}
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
/// Which collider a fixture's V-blocks get.
#[derive(Component, Clone, Copy)]
struct VBlockCollider(&'static str, ColliderShape);

/// One second in, when the window and the GPU have settled, so that the
/// frame that builds the colliders can be timed on its own.
fn spawn_fixtures(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    time: Res<Time>,
    mut done: Local<bool>,
) {
    if *done || time.elapsed_secs() < 1.0 {
        return;
    }
    *done = true;
    // Millimeters and Z up, says fixture.obj.meta; the loader converts.
    let fixture = asset_server.load("models/fixture.obj");
    let kinds = [
        ("convex hull", ColliderShape::ConvexHull),
        ("convex decomposition", ColliderShape::DECOMPOSITION),
        ("triangle mesh", ColliderShape::Trimesh),
    ];
    for (i, (name, shape)) in kinds.into_iter().enumerate() {
        commands.spawn((
            VBlockCollider(name, shape),
            CadModelRoot {
                model: fixture.clone(),
                material: None,
            },
            Transform::from_xyz(0.0, 0.0, -0.35 + 0.35 * i as f32),
        ));
    }
}

/// Once a fixture's parts exist, its body and the recipe for its
/// colliders: hulls for every part, except the two V-blocks.
fn add_colliders(
    spawned: On<CadModelSpawned>,
    fixtures: Query<&VBlockCollider>,
    mut commands: Commands,
) {
    let Ok(VBlockCollider(_, shape)) = fixtures.get(spawned.entity) else {
        return;
    };
    let hierarchy =
        ColliderConstructorHierarchy::new(ColliderConstructor::ConvexHullFromMesh)
            .with_constructor_for_name("vblock_1", shape.constructor())
            .with_constructor_for_name("vblock_2", shape.constructor());
    commands
        .entity(spawned.entity)
        .insert((RigidBody::Static, hierarchy));
}
```

The hierarchy's per-name entries are the point of it: hulls for the base, the stop and the
pins, which are convex, and the kind under test for the two V-blocks. When Avian has
built a fixture's colliders, it triggers `ColliderConstructorHierarchyReady`, and an
observer reports what the V-block got:

```rust
/// Avian builds the colliders in `Update`, inside the frame, in one go:
/// the frame in which it does is as long as the decomposition takes.
fn colliders_ready(
    ready: On<ColliderConstructorHierarchyReady>,
    fixtures: Query<(&VBlockCollider, &Children)>,
    parts: Query<(&Name, &Collider)>,
    mut frames: ResMut<Frames>,
) {
    let Ok((VBlockCollider(name, _), children)) = fixtures.get(ready.entity) else {
        return;
    };
    let vblock = children
        .iter()
        .filter_map(|child| parts.get(child).ok())
        .find(|(part, _)| part.as_str() == "vblock_1");
    let made_of = vblock.map_or("no collider".into(), |(_, c)| describe(c));
    println!(
        "{name}: colliders built in frame {}; V-block: {made_of}",
        frames.count
    );
    frames.watch = Some(frames.count);
}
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
# The view of line 1, Volume 3's settings beside Volume 2's line files: a
# model per station type, the type of each station, materials for models
# that bring none, and the light of the presentation look. Paths are
# relative to this file.

[models]
saw = { file = "../models/saw.stl", material = "paint" }
mill = { file = "../models/mill.obj" }
drill = { file = "../models/drill.obj" }
wash = { file = "../models/wash.stl", material = "stainless" }
inspect = { file = "../models/inspect.obj" }

[stations]
Saw = "saw"
Mill = "mill"
Drill = "drill"
Wash = "wash"
Inspect = "inspect"

[materials]
paint = { color = "#C9CCC4", roughness = 0.55 }
stainless = { color = "#B4B8BC", roughness = 0.3, metallic = 1.0 }

# Munich, on the morning of midsummer (10:30 local time); north is the
# hall's -z, so the line runs from west to east.
[lighting]
latitude_deg = 48.14
longitude_deg = 11.58
north_deg = 0.0
time = "2026-06-21T08:30Z"
quality = "medium"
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
