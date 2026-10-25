// harness: headless args="--check"
//! Writes the station models of line 1 into `assets/models`: made for the
//! book, so that their license is clear, and written the way CAD tools
//! export, in millimeters with Z up (X along the line, Y away from a viewer
//! in front), with `.meta` files that say so. The Saw and the Wash are
//! binary STL, one solid each; the Mill, the Drill and the Inspect station
//! are OBJ files with named parts and materials, as Chapter 7's fixture is.
//!
//! Run with: `cargo run -p twin2-viz-extras --example twin2_make_models`
//! (`-- --check` compares the files with what it would write, and fails if
//! they differ).

use std::fmt::Write as _;
use std::path::Path;

use bevy::math::{Vec2, Vec3};

/// A planar face, counterclockwise seen from outside; triangulated as a fan.
type Face = Vec<Vec3>;

fn cuboid(min: [f32; 3], max: [f32; 3]) -> Vec<Face> {
    let (a, b) = (Vec3::from(min), Vec3::from(max));
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    vec![
        vec![
            p(a.x, a.y, a.z),
            p(a.x, b.y, a.z),
            p(b.x, b.y, a.z),
            p(b.x, a.y, a.z),
        ],
        vec![
            p(a.x, a.y, b.z),
            p(b.x, a.y, b.z),
            p(b.x, b.y, b.z),
            p(a.x, b.y, b.z),
        ],
        vec![
            p(a.x, a.y, a.z),
            p(b.x, a.y, a.z),
            p(b.x, a.y, b.z),
            p(a.x, a.y, b.z),
        ],
        vec![
            p(a.x, b.y, a.z),
            p(a.x, b.y, b.z),
            p(b.x, b.y, b.z),
            p(b.x, b.y, a.z),
        ],
        vec![
            p(a.x, a.y, a.z),
            p(a.x, a.y, b.z),
            p(a.x, b.y, b.z),
            p(a.x, b.y, a.z),
        ],
        vec![
            p(b.x, a.y, a.z),
            p(b.x, b.y, a.z),
            p(b.x, b.y, b.z),
            p(b.x, a.y, b.z),
        ],
    ]
}

/// A cylinder from `base` along `axis` (a unit vector of the file's axes),
/// with 32 sides.
fn cylinder(base: [f32; 3], axis: Vec3, radius: f32, length: f32) -> Vec<Face> {
    // Two directions across the axis with u x v = axis, so the faces keep
    // their outward winding whichever way the axis points.
    let u = axis.any_orthonormal_vector();
    let v = axis.cross(u);
    let base = Vec3::from(base);
    let ring: Vec<Vec2> = (0..32)
        .map(|i| radius * Vec2::from_angle(std::f32::consts::TAU * i as f32 / 32.0))
        .collect();
    let at = |p: Vec2, t: f32| base + u * p.x + v * p.y + axis * t;
    let mut faces: Vec<Face> = vec![
        ring.iter().map(|p| at(*p, length)).collect(),
        ring.iter().rev().map(|p| at(*p, 0.0)).collect(),
    ];
    for i in 0..ring.len() {
        let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
        faces.push(vec![at(p, 0.0), at(q, 0.0), at(q, length), at(p, length)]);
    }
    faces
}

fn triangles(faces: &[Face]) -> Vec<[Vec3; 3]> {
    faces
        .iter()
        .flat_map(|f| (1..f.len() - 1).map(move |i| [f[0], f[i], f[i + 1]]))
        .collect()
}

// ANCHOR: stations
/// One station: its parts, each with a material of `stations.mtl`.
type Parts = Vec<(&'static str, &'static str, Vec<Face>)>;

fn saw() -> Vec<Face> {
    [
        cuboid([-1200.0, -800.0, 0.0], [1200.0, 800.0, 850.0]),
        cuboid([-1300.0, -300.0, 700.0], [-1200.0, 300.0, 850.0]),
        cuboid([1200.0, -300.0, 700.0], [1300.0, 300.0, 850.0]),
        cuboid([-300.0, 350.0, 850.0], [300.0, 750.0, 1500.0]),
        cuboid([-450.0, -150.0, 1300.0], [450.0, 750.0, 1650.0]),
        cylinder([0.0, -260.0, 1150.0], Vec3::Y, 380.0, 60.0),
        cylinder([450.0, 300.0, 1480.0], Vec3::X, 150.0, 350.0),
    ]
    .concat()
}

fn mill() -> Parts {
    vec![
        (
            "base",
            "paint",
            cuboid([-1150.0, -850.0, 0.0], [1150.0, 850.0, 700.0]),
        ),
        (
            "table",
            "steel",
            cuboid([-800.0, -450.0, 700.0], [800.0, 350.0, 820.0]),
        ),
        (
            "column",
            "paint",
            cuboid([-400.0, 400.0, 700.0], [400.0, 850.0, 1700.0]),
        ),
        (
            "head",
            "paint",
            cuboid([-300.0, -150.0, 1350.0], [300.0, 850.0, 1750.0]),
        ),
        (
            "spindle",
            "steel",
            cylinder([0.0, -50.0, 1350.0], Vec3::NEG_Z, 70.0, 300.0),
        ),
        (
            "guard",
            "glass",
            cuboid([-1100.0, -870.0, 700.0], [1100.0, -850.0, 1500.0]),
        ),
        (
            "panel",
            "dark",
            cuboid([1150.0, -600.0, 800.0], [1300.0, -200.0, 1500.0]),
        ),
    ]
}

fn drill() -> Parts {
    vec![
        (
            "base",
            "paint",
            cuboid([-1000.0, -700.0, 0.0], [1000.0, 700.0, 800.0]),
        ),
        (
            "table",
            "steel",
            cuboid([-500.0, -450.0, 800.0], [500.0, 250.0, 900.0]),
        ),
        (
            "column",
            "steel",
            cylinder([0.0, 500.0, 800.0], Vec3::Z, 130.0, 1000.0),
        ),
        (
            "head",
            "safety",
            cuboid([-250.0, -150.0, 1450.0], [250.0, 650.0, 1800.0]),
        ),
        (
            "spindle",
            "steel",
            cylinder([0.0, 0.0, 1450.0], Vec3::NEG_Z, 40.0, 350.0),
        ),
        (
            "panel",
            "dark",
            cuboid([1000.0, -500.0, 700.0], [1150.0, -150.0, 1300.0]),
        ),
    ]
}

fn wash() -> Vec<Face> {
    [
        cuboid([-1250.0, -1000.0, 0.0], [1250.0, 1000.0, 1400.0]),
        cuboid([-700.0, -500.0, 1400.0], [700.0, 500.0, 1650.0]),
        cylinder([500.0, 0.0, 1650.0], Vec3::Z, 120.0, 150.0),
    ]
    .concat()
}

fn inspect() -> Parts {
    vec![
        (
            "base",
            "dark",
            cuboid([-1100.0, -900.0, 0.0], [1100.0, 900.0, 750.0]),
        ),
        (
            "table",
            "steel",
            cuboid([-700.0, -500.0, 750.0], [700.0, 500.0, 820.0]),
        ),
        (
            "post_left",
            "paint",
            cuboid([-1000.0, -150.0, 750.0], [-850.0, 0.0, 1600.0]),
        ),
        (
            "post_right",
            "paint",
            cuboid([850.0, -150.0, 750.0], [1000.0, 0.0, 1600.0]),
        ),
        (
            "beam",
            "paint",
            cuboid([-1000.0, -150.0, 1600.0], [1000.0, 0.0, 1750.0]),
        ),
        (
            "camera",
            "dark",
            cuboid([-100.0, -250.0, 1400.0], [100.0, -50.0, 1600.0]),
        ),
        (
            "lens",
            "glass",
            cylinder([0.0, -150.0, 1400.0], Vec3::NEG_Z, 50.0, 60.0),
        ),
    ]
}
// ANCHOR_END: stations

/// The materials of the OBJ models, with the PBR extension's `Pr` and `Pm`.
const STATIONS_MTL: &str = "\
# Materials of the station models. Kd is the color (sRGB), d the opacity;
# Pr and Pm, from the PBR extension of MTL, are roughness and metallic.
newmtl paint
Kd 0.79 0.80 0.77
Pr 0.55
Pm 0.0

newmtl steel
Kd 0.62 0.63 0.65
Pr 0.3
Pm 1.0

newmtl dark
Kd 0.16 0.17 0.18
Pr 0.6
Pm 0.0

newmtl safety
Kd 0.96 0.66 0.05
Pr 0.5
Pm 0.0

newmtl glass
Kd 0.55 0.70 0.80
d 0.35
Pr 0.05
Pm 0.0
";

fn binary_stl(header: &str, triangles: &[[Vec3; 3]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(84 + 50 * triangles.len());
    let mut head = [b' '; 80];
    head[..header.len()].copy_from_slice(header.as_bytes());
    bytes.extend_from_slice(&head);
    bytes.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for t in triangles {
        let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        for v in std::iter::once(normal).chain(t.iter().copied()) {
            for c in v.to_array() {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes
}

/// An OBJ file: one `o` per part, its corners shared by its faces.
fn obj(comment: &str, parts: &Parts) -> String {
    let mut text = format!("# {comment}\nmtllib stations.mtl\n");
    let mut written = 0;
    for (name, material, faces) in parts {
        let _ = write!(text, "o {name}\nusemtl {material}\n");
        let mut corners: Vec<Vec3> = Vec::new();
        let mut polygons = Vec::new();
        for face in faces {
            let indices: Vec<usize> = face
                .iter()
                .map(|p| match corners.iter().position(|c| c == p) {
                    Some(i) => i,
                    None => {
                        corners.push(*p);
                        corners.len() - 1
                    }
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

/// A `.meta` file: which loader, and that the file is in millimeters, Z up.
fn meta(loader: &str) -> String {
    format!(
        "(\n    meta_format_version: \"1.0\",\n    asset: Load(\n        \
         loader: \"twin2_viz_extras::cad::{loader}\",\n        settings: (\n            \
         unit: Millimeter,\n            up: Z,\n        ),\n    ),\n)\n"
    )
}

fn files() -> Vec<(&'static str, Vec<u8>)> {
    let credit = "mm, Z up. Bevy Beyond Games, Volume 3";
    let stl = |name: &str, faces: &[Face]| {
        binary_stl(&format!("{name}, {credit}"), &triangles(faces))
    };
    let obj = |name: &str, parts: Parts| {
        obj(&format!("{name}, {credit}"), &parts).into_bytes()
    };
    let stl_meta = meta("stl::StlLoader").into_bytes();
    let obj_meta = meta("obj::ObjLoader").into_bytes();
    vec![
        ("saw.stl", stl("Saw", &saw())),
        ("saw.stl.meta", stl_meta.clone()),
        ("mill.obj", obj("Mill", mill())),
        ("mill.obj.meta", obj_meta.clone()),
        ("drill.obj", obj("Drill", drill())),
        ("drill.obj.meta", obj_meta.clone()),
        ("wash.stl", stl("Wash", &wash())),
        ("wash.stl.meta", stl_meta),
        ("inspect.obj", obj("Inspect", inspect())),
        ("inspect.obj.meta", obj_meta),
        ("stations.mtl", STATIONS_MTL.as_bytes().to_vec()),
    ]
}

fn main() -> Result<(), String> {
    let check = std::env::args().any(|a| a == "--check");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/models");
    let mut stale = Vec::new();
    for (name, bytes) in files() {
        let path = folder.join(name);
        if check {
            if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
                stale.push(name);
            }
        } else {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            std::fs::write(&path, &bytes).map_err(|e| format!("{name}: {e}"))?;
            println!("{name}: {} bytes", bytes.len());
        }
    }
    if !stale.is_empty() {
        return Err(format!("stale or missing: {}", stale.join(", ")));
    }
    if check {
        println!("the models in assets/models are current");
    }
    Ok(())
}
