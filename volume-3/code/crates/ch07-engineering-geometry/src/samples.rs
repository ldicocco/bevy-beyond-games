//! The chapter's sample models, made for the book so that their license is
//! clear, and written the way CAD tools export: millimeters (the bracket in
//! inches, as from a supplier), Z up, X to the right, Y away from a viewer
//! in front. `ch07_make_models` writes them into `assets/models`.

use std::f32::consts::TAU;
use std::fmt::Write as _;

use bevy::math::{Vec2, Vec3};

/// A planar face, counterclockwise seen from outside. A face is
/// triangulated as a fan from its first corner, which must see all others.
pub type Face = Vec<Vec3>;

// ANCHOR: prism
/// A profile swept along an axis: `to3` places a profile point at a
/// distance along it. The profile is counterclockwise; `apex` is a corner
/// that sees every other one, where the end caps' fans start.
fn prism(
    profile: &[Vec2],
    apex: usize,
    from: f32,
    to: f32,
    to3: impl Fn(Vec2, f32) -> Vec3,
) -> Vec<Face> {
    let n = profile.len();
    let corner = |i: usize, t: f32| to3(profile[(apex + i) % n], t);
    let top: Face = (0..n).map(|i| corner(i, to)).collect();
    // The other cap faces the other way: the same corners, reversed,
    // still starting at the apex.
    let bottom: Face = (0..n).map(|i| corner((n - i) % n, from)).collect();
    // A side face for every edge of the profile, the last one closing it.
    let next = profile.iter().cycle().skip(1);
    let sides = profile
        .iter()
        .zip(next)
        .map(|(&p, &q)| vec![to3(p, from), to3(q, from), to3(q, to), to3(p, to)]);
    [top, bottom].into_iter().chain(sides).collect()
}
// ANCHOR_END: prism

/// A profile in the YZ plane, swept along X.
fn along_x(profile: &[Vec2], apex: usize, x0: f32, x1: f32) -> Vec<Face> {
    prism(profile, apex, x0, x1, |p, t| Vec3::new(t, p.x, p.y))
}

fn cuboid(min: Vec3, max: Vec3) -> Vec<Face> {
    let profile = [
        Vec2::new(min.y, min.z),
        Vec2::new(max.y, min.z),
        Vec2::new(max.y, max.z),
        Vec2::new(min.y, max.z),
    ];
    along_x(&profile, 0, min.x, max.x)
}

fn cylinder_z(
    center: Vec2,
    radius: f32,
    z0: f32,
    z1: f32,
    segments: usize,
) -> Vec<Face> {
    let profile: Vec<Vec2> = (0..segments)
        .map(|i| center + radius * Vec2::from_angle(TAU * i as f32 / segments as f32))
        .collect();
    prism(&profile, 0, z0, z1, |p, t| Vec3::new(p.x, p.y, t))
}

// ANCHOR: cells
/// A solid made of the cells of a grid: every cell whose center `filled`
/// accepts. Only faces between a filled and an empty cell are written, so
/// the surface is closed, and neighbors share their edges exactly.
fn cell_solid(grid: [&[f32]; 3], filled: impl Fn(Vec3) -> bool) -> Vec<Face> {
    let size = grid.map(|lines| lines.len() as isize - 1);
    let inside = |cell: [isize; 3]| {
        (0..3).all(|a| (0..size[a]).contains(&cell[a]))
            && filled(Vec3::from_array(std::array::from_fn(|a| {
                let i = cell[a] as usize;
                (grid[a][i] + grid[a][i + 1]) / 2.0
            })))
    };
    let mut faces = Vec::new();
    for i in 0..size[0] {
        for j in 0..size[1] {
            for k in 0..size[2] {
                let cell = [i, j, k];
                if !inside(cell) {
                    continue;
                }
                for axis in 0..3 {
                    for step in [-1, 1] {
                        let mut neighbor = cell;
                        neighbor[axis] += step;
                        if !inside(neighbor) {
                            faces.push(cell_face(grid, cell, axis, step));
                        }
                    }
                }
            }
        }
    }
    faces
}

/// The face of a cell on one side, counterclockwise seen from outside:
/// for the axis a, the other two (u, v) follow in right-handed order.
fn cell_face(grid: [&[f32]; 3], cell: [isize; 3], axis: usize, step: isize) -> Face {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let line = |a: usize, offset: isize| grid[a][(cell[a] + offset) as usize];
    let plane = line(axis, isize::from(step > 0));
    let point = |du: isize, dv: isize| {
        let mut p = [0.0; 3];
        p[axis] = plane;
        p[u] = line(u, du);
        p[v] = line(v, dv);
        Vec3::from_array(p)
    };
    let mut face = vec![point(0, 0), point(1, 0), point(1, 1), point(0, 1)];
    if step < 0 {
        face.reverse();
    }
    face
}
// ANCHOR_END: cells

fn in_box(p: Vec3, min: Vec3, max: Vec3) -> bool {
    p.cmpgt(min).all() && p.cmplt(max).all()
}

// ANCHOR: housing
/// A station housing, 600 x 400 x 500 mm: base, roof, two side walls and
/// a back wall of 20 mm, open at the front, with a cable slot in the back
/// wall, a vent in the roof and a stack light on top.
pub fn housing(light_segments: usize) -> Vec<Face> {
    let mut faces = housing_shell();
    faces.extend(stack_light(light_segments));
    faces
}

/// The housing without its stack light.
fn housing_shell() -> Vec<Face> {
    let xs = [0.0, 20.0, 200.0, 250.0, 350.0, 400.0, 580.0, 600.0];
    let ys = [0.0, 150.0, 250.0, 380.0, 400.0];
    let zs = [0.0, 20.0, 60.0, 100.0, 480.0, 500.0];
    let v = Vec3::new;
    let walls = [
        (v(0.0, 0.0, 0.0), v(600.0, 400.0, 20.0)), // base
        (v(0.0, 0.0, 480.0), v(600.0, 400.0, 500.0)), // roof
        (v(0.0, 0.0, 20.0), v(20.0, 400.0, 480.0)), // left wall
        (v(580.0, 0.0, 20.0), v(600.0, 400.0, 480.0)), // right wall
        (v(20.0, 380.0, 20.0), v(580.0, 400.0, 480.0)), // back wall
    ];
    let openings = [
        (v(250.0, 380.0, 60.0), v(350.0, 400.0, 100.0)), // cable slot
        (v(200.0, 150.0, 480.0), v(400.0, 250.0, 500.0)), // vent
    ];
    cell_solid([&xs, &ys, &zs], |p| {
        walls.iter().any(|&(lo, hi)| in_box(p, lo, hi))
            && !openings.iter().any(|&(lo, hi)| in_box(p, lo, hi))
    })
}

/// The stack light: a second shell, standing on the roof.
fn stack_light(segments: usize) -> Vec<Face> {
    cylinder_z(Vec2::new(520.0, 320.0), 30.0, 500.0, 620.0, segments)
}
// ANCHOR_END: housing

// ANCHOR: fixture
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
// ANCHOR_END: fixture

/// The V-groove's geometry, for the programs that check where a shaft
/// comes to rest: the groove's bottom and top, in millimeters.
pub const GROOVE_BOTTOM_MM: f32 = 45.0;
pub const GROOVE_TOP_MM: f32 = 75.0;

/// A light-barrier bracket, an angle of 3 by 2 inches, 1/4 inch thick and
/// 1.5 inches wide.
pub fn bracket() -> Vec<Face> {
    let profile = [
        Vec2::new(0.0, 0.0),
        Vec2::new(3.0, 0.0),
        Vec2::new(3.0, 0.25),
        Vec2::new(0.25, 0.25),
        Vec2::new(0.25, 2.0),
        Vec2::new(0.0, 2.0),
    ];
    along_x(&profile, 3, 0.0, 1.5)
}

/// Triangles as fans from each face's first corner.
pub fn triangulate(faces: &[Face]) -> Vec<[Vec3; 3]> {
    faces
        .iter()
        .flat_map(|face| (1..face.len() - 1).map(|i| [face[0], face[i], face[i + 1]]))
        .collect()
}

// ANCHOR: heavy
/// The housing as a detailed export would deliver it: every face of the
/// shell split into `k` x `k` pairs of triangles, and a stack light of
/// `32 k` segments.
pub fn heavy_housing(k: usize) -> Vec<[Vec3; 3]> {
    let mut triangles = Vec::new();
    for face in housing_shell() {
        let (a, b, d) = (face[0], face[1], face[3]);
        let at = |i: usize, j: usize| {
            a + (b - a) * (i as f32 / k as f32) + (d - a) * (j as f32 / k as f32)
        };
        for i in 0..k {
            for j in 0..k {
                let (p, q, r, s) =
                    (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                triangles.extend([[p, q, r], [p, r, s]]);
            }
        }
    }
    triangles.extend(triangulate(&stack_light(32 * k)));
    triangles
}
// ANCHOR_END: heavy

/// The unit normal of a triangle, from the order of its corners.
pub fn normal(t: &[Vec3; 3]) -> Vec3 {
    (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()
}

// ANCHOR: binary_stl
/// A binary STL file: an 80-byte header of free text, the triangle count,
/// then per triangle a normal, three corners and two unused bytes.
pub fn binary_stl(header: &str, triangles: &[[Vec3; 3]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(84 + 50 * triangles.len());
    let mut head = [b' '; 80];
    head[..header.len()].copy_from_slice(header.as_bytes());
    bytes.extend_from_slice(&head);
    let count = u32::try_from(triangles.len()).expect("too many triangles for STL");
    bytes.extend_from_slice(&count.to_le_bytes());
    for t in triangles {
        for v in std::iter::once(normal(t)).chain(t.iter().copied()) {
            for c in v.to_array() {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes
}
// ANCHOR_END: binary_stl

pub fn ascii_stl(name: &str, triangles: &[[Vec3; 3]]) -> String {
    let mut text = format!("solid {name}\n");
    for t in triangles {
        let n = normal(t);
        let _ = writeln!(text, "  facet normal {} {} {}", n.x, n.y, n.z);
        text.push_str("    outer loop\n");
        for v in t {
            let _ = writeln!(text, "      vertex {} {} {}", v.x, v.y, v.z);
        }
        text.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(text, "endsolid {name}");
    text
}

// ANCHOR: obj
/// An OBJ file: one `o` per object, its corners as `v` lines shared by
/// its faces, and the faces as polygons that index them (from 1).
pub fn obj(
    comment: &str,
    library: &str,
    objects: &[(&str, &str, Vec<Face>)],
) -> String {
    let mut text = format!("# {comment}\nmtllib {library}\n");
    let mut written = 0;
    for (name, material, faces) in objects {
        let _ = write!(text, "o {name}\nusemtl {material}\n");
        let mut corners: Vec<Vec3> = Vec::new();
        let mut polygons = Vec::new();
        for face in faces {
            let indices: Vec<usize> = face
                .iter()
                .map(|p| {
                    corners.iter().position(|c| c == p).unwrap_or_else(|| {
                        corners.push(*p);
                        corners.len() - 1
                    })
                })
                .collect();
            polygons.push(indices);
        }
        for c in &corners {
            let _ = writeln!(text, "v {} {} {}", c.x, c.y, c.z);
        }
        for polygon in polygons {
            text.push('f');
            for i in polygon {
                let _ = write!(text, " {}", written + i + 1);
            }
            text.push('\n');
        }
        written += corners.len();
    }
    text
}
// ANCHOR_END: obj

/// The fixture's materials, with the PBR extension's `Pr` and `Pm`.
pub const FIXTURE_MTL: &str = "\
# Materials of fixture.obj. Kd is the color; Pr and Pm, from the PBR
# extension of MTL, are roughness and metallic.
newmtl anodized
Kd 0.33 0.42 0.58
Pr 0.45
Pm 0.6

newmtl steel
Kd 0.62 0.63 0.65
Pr 0.3
Pm 1.0

newmtl polymer
Kd 0.85 0.42 0.08
Pr 0.7
Pm 0.0
";

/// A `.meta` file for a model: which loader, and with which settings.
pub fn meta(loader: &str, settings: &str) -> String {
    format!(
        "(\n    meta_format_version: \"1.0\",\n    asset: Load(\n        \
         loader: \"{loader}\",\n        settings: (\n{settings}        ),\n    ),\n)\n"
    )
}

/// One file of the sample set, relative to the crate's `assets` folder.
pub struct SampleFile {
    pub path: &'static str,
    pub bytes: Vec<u8>,
}

// ANCHOR: sample_files
/// Every sample file, with the `.meta` files that state the units.
pub fn sample_files() -> Vec<SampleFile> {
    const STL: &str = "ch07_engineering_geometry::stl::StlLoader";
    const OBJ: &str = "ch07_engineering_geometry::obj::ObjLoader";
    let file = |path, bytes| SampleFile { path, bytes };
    let housing = triangulate(&housing(24));
    let header = "Station housing, mm, Z up. Bevy Beyond Games, Volume 3, Chapter 7";
    let comment = "Shaft fixture, mm, Z up. Bevy Beyond Games, Volume 3, Chapter 7";
    vec![
        file("models/housing.stl", binary_stl(header, &housing)),
        file(
            "models/housing.stl.meta",
            meta(
                STL,
                "            unit: Millimeter,\n            up: Z,\n            \
                 collider: Some(Trimesh),\n",
            )
            .into_bytes(),
        ),
        file(
            "models/fixture.obj",
            obj(comment, "fixture.mtl", &fixture()).into_bytes(),
        ),
        file("models/fixture.mtl", FIXTURE_MTL.as_bytes().to_vec()),
        file(
            "models/fixture.obj.meta",
            meta(OBJ, "            unit: Millimeter,\n            up: Z,\n")
                .into_bytes(),
        ),
        file(
            "models/bracket.stl",
            ascii_stl("bracket", &triangulate(&bracket())).into_bytes(),
        ),
        file(
            "models/bracket.stl.meta",
            meta(STL, "            unit: Inch,\n            up: Z,\n").into_bytes(),
        ),
    ]
}
// ANCHOR_END: sample_files
