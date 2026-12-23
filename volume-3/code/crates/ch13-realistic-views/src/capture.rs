//! A stand-in for a scanned hall, made in code.
//!
//! A real capture is a file of a few million Gaussians that a training tool
//! fitted to photographs of a real place. The book cannot ship one of a real
//! plant, so its programs make the same kind of data from a description of a
//! hall: flat Gaussians laid on every surface, colored as a camera would have
//! seen them, with the light baked in, the five machines of the line, the
//! things a twin never models (pallets, a rack, an office, cable trays), a few
//! survey targets, and the floaters that training leaves in the air. Then it
//! moves all of it into a frame of its own, as structure from motion would
//! have delivered it. From there on, the programs treat it like any capture:
//! they find its targets, register it, clean it and crop it.
//!
//! What the stand-in cannot show is what makes splats worth having: detail
//! and reflections that no description of the hall contains.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;
use bevy_gaussian_splatting::{Gaussian3d, SphericalHarmonicCoefficients};

use crate::hall::{
    HALL_HEIGHT, HALL_LENGTH, HALL_WIDTH, LINE1, SKYLIGHT_SIZE, SKYLIGHTS_X,
    STATION_SIZE, luminaire_positions,
};
use crate::register::{ReferencePoint, Similarity};

/// The constant of the first spherical harmonic: a Gaussian's base color is
/// `0.5 + SH_C0 * dc`, so a color `c` is stored as `(c - 0.5) / SH_C0`.
const SH_C0: f32 = 0.282_094_8;

// ANCHOR: capture_frame
/// The frame the stand-in comes in, as structure from motion might have
/// chosen it: one unit is 3.65 m of the hall, the scan's up axis is its -y
/// (COLMAP's convention), tilted by 0.8 degrees, turned 37.2 degrees about the
/// vertical, and its origin is where the first photograph was taken. A real
/// scan's frame is unknown: registration finds it. The programs use this one
/// to make the stand-in, and to check what registration found.
pub fn capture_frame() -> Similarity {
    Similarity {
        scale: 3.65,
        rotation: DQuat::from_rotation_y(37.2_f64.to_radians())
            * DQuat::from_rotation_x(180.8_f64.to_radians()),
        translation: DVec3::new(6.3, 1.45, -4.1),
    }
}
// ANCHOR_END: capture_frame

// ANCHOR: targets
/// A survey target: a checkerboard of 40 cm whose center is surveyed in the
/// hall's coordinates, on the floor or on a column's face.
pub struct Target {
    pub name: &'static str,
    pub hall: Vec3,
    pub normal: Vec3,
}

/// Four targets on the floor around the line, two on columns at eye level.
#[rustfmt::skip]
pub const TARGETS: [Target; 6] = [
    Target { name: "T1 floor west",   hall: Vec3::new(-18.0, 0.0, -6.0), normal: Vec3::Y },
    Target { name: "T2 floor east",   hall: Vec3::new(18.0, 0.0, -6.0),  normal: Vec3::Y },
    Target { name: "T3 floor south",  hall: Vec3::new(18.0, 0.0, 6.5),   normal: Vec3::Y },
    Target { name: "T4 floor south",  hall: Vec3::new(-18.0, 0.0, 6.5),  normal: Vec3::Y },
    Target { name: "T5 column north", hall: Vec3::new(-10.85, 1.6, -11.5), normal: Vec3::Z },
    Target { name: "T6 column south", hall: Vec3::new(10.85, 1.6, 11.5), normal: Vec3::NEG_Z },
];
// ANCHOR_END: targets

/// The targets as someone would pick them in the scan: their surveyed hall
/// positions, off by a picking error of `sigma` meters (normally distributed
/// in each axis), in the scan's frame.
pub fn picked_targets(
    frame: &Similarity,
    sigma: f64,
    seed: u64,
) -> Vec<ReferencePoint> {
    let mut rng = Rng::new(seed);
    let to_scan = frame.inverse();
    TARGETS
        .iter()
        .map(|target| {
            let hall = target.hall.as_dvec3();
            let error = DVec3::new(rng.normal(), rng.normal(), rng.normal()) * sigma;
            ReferencePoint {
                name: target.name,
                scan: to_scan.apply(hall + error),
                hall,
            }
        })
        .collect()
}

/// The stand-in hall in the hall's own coordinates, in meters: one flat
/// Gaussian about every `spacing` meters on every surface the camera saw,
/// and floaters. Its size grows with the inverse square of `spacing`: 6 cm
/// gives about 0.9 million Gaussians.
pub fn stand_in_hall(spacing: f32, seed: u64) -> Vec<Gaussian3d> {
    let mut out = Surfaces {
        gaussians: Vec::new(),
        rng: Rng::new(seed),
        spacing,
    };
    out.shell();
    out.line();
    out.unmodeled();
    for target in &TARGETS {
        out.target(target);
    }
    out.floaters();
    out.gaussians
}

// ANCHOR: move_cloud
/// Moves Gaussians by a similarity transform: their centers, orientations and
/// sizes. Their colors stay: the stand-in has no view-dependent terms.
pub fn transform_gaussians(gaussians: &mut [Gaussian3d], similarity: &Similarity) {
    let rotation = similarity.rotation.as_quat();
    for gaussian in gaussians {
        let p = Vec3::from_array(gaussian.position_visibility.position).as_dvec3();
        gaussian.position_visibility.position =
            similarity.apply(p).as_vec3().to_array();
        let [w, x, y, z] = gaussian.rotation.rotation;
        let turned = rotation * Quat::from_xyzw(x, y, z, w);
        gaussian.rotation.rotation = [turned.w, turned.x, turned.y, turned.z];
        for axis in &mut gaussian.scale_opacity.scale {
            *axis *= similarity.scale as f32;
        }
    }
}
// ANCHOR_END: move_cloud

// ANCHOR: crop
/// Keeps the Gaussians whose centers, mapped into the hall, `keep` accepts,
/// and returns how many it removed. Cleaning and cropping are both this: a
/// question asked in the hall's coordinates about points in the scan's.
pub fn crop(
    gaussians: &mut Vec<Gaussian3d>,
    to_hall: &Similarity,
    keep: impl Fn(Vec3) -> bool,
) -> usize {
    let before = gaussians.len();
    gaussians.retain(|g| {
        let scan = Vec3::from_array(g.position_visibility.position).as_dvec3();
        keep(to_hall.apply(scan).as_vec3())
    });
    before - gaussians.len()
}
// ANCHOR_END: crop

/// Whether a point is inside the hall's walls, floor and roof, with a margin.
pub fn inside_hall(p: Vec3, margin: f32) -> bool {
    p.x.abs() <= HALL_LENGTH / 2.0 + margin
        && p.z.abs() <= HALL_WIDTH / 2.0 + margin
        && p.y >= -margin
        && p.y <= HALL_HEIGHT + margin
}

/// Whether a point is inside the space a station of the line occupies, grown
/// by `margin`: where the twin draws its own machine and the scan's copy of
/// it must go.
pub fn inside_station(p: Vec3, margin: f32) -> bool {
    LINE1.iter().any(|station| {
        let half = STATION_SIZE / 2.0 + Vec3::splat(margin);
        let center = Vec3::new(station.x, STATION_SIZE.y / 2.0, 0.0);
        (p - center).abs().cmple(half).all()
    })
}

/// Whether a point is on the conveyor between the stations, grown by
/// `margin`.
pub fn inside_conveyor(p: Vec3, margin: f32) -> bool {
    p.x.abs() <= 16.0 + margin && p.z.abs() <= 0.37 + margin && p.y <= 0.86 + margin
}

/// The Gaussians being made, and how.
struct Surfaces {
    gaussians: Vec<Gaussian3d>,
    rng: Rng,
    spacing: f32,
}

/// An sRGB color as the camera recorded it.
type Rgb = [f32; 3];

const FLOOR: Rgb = [0.46, 0.49, 0.48];
const CONCRETE: Rgb = [0.70, 0.69, 0.66];
const ROOF: Rgb = [0.78, 0.79, 0.80];
const STRUCTURE: Rgb = [0.12, 0.22, 0.40];
const WINDOW: Rgb = [0.80, 0.87, 0.94];
const SKY: Rgb = [0.92, 0.95, 0.98];
const DIFFUSER: Rgb = [1.0, 1.0, 1.0];
const PAINT: Rgb = [0.95, 0.74, 0.05];
const HOUSING: Rgb = [0.78, 0.79, 0.77];
const ACCENT: Rgb = [0.0, 0.36, 0.62];
const RUBBER: Rgb = [0.05, 0.05, 0.05];
const ALUMINUM: Rgb = [0.80, 0.81, 0.81];
const WOOD: Rgb = [0.62, 0.48, 0.30];
const CARDBOARD: Rgb = [0.66, 0.52, 0.36];
const FILM: Rgb = [0.80, 0.80, 0.78];
const UPRIGHT: Rgb = [0.10, 0.30, 0.62];
const RACK_BEAM: Rgb = [0.92, 0.45, 0.08];
const OFFICE: Rgb = [0.88, 0.88, 0.86];
const GLASS: Rgb = [0.18, 0.22, 0.25];
const TRAY: Rgb = [0.62, 0.64, 0.65];
const BLACK: Rgb = [0.03, 0.03, 0.03];
const WHITE: Rgb = [0.95, 0.95, 0.95];

impl Surfaces {
    /// One flat Gaussian: wide along the surface, thin along its normal.
    /// Returns it, for a caller that shapes it further.
    fn surfel(
        &mut self,
        position: Vec3,
        normal: Vec3,
        size: f32,
        color: Rgb,
    ) -> &mut Gaussian3d {
        let rotation = Quat::from_rotation_arc(Vec3::Z, normal);
        // A little noise, as every pixel of a photograph has.
        let jitter = 1.0 + 0.04 * (self.rng.uniform() - 0.5);
        let mut harmonics = SphericalHarmonicCoefficients::default();
        for (channel, c) in color.iter().enumerate() {
            harmonics.set(channel, ((c * jitter).min(1.0) - 0.5) / SH_C0);
        }
        self.gaussians.push_mut(Gaussian3d {
            position_visibility: [position.x, position.y, position.z, 1.0].into(),
            spherical_harmonic: harmonics,
            rotation: [rotation.w, rotation.x, rotation.y, rotation.z].into(),
            scale_opacity: [size, size, size * 0.05, 0.9 + 0.08 * self.rng.uniform()]
                .into(),
        })
    }

    /// A rectangle from `center`, spanned by the half-extents `u` and `v`,
    /// covered on a jittered grid; `color` may vary across it.
    fn rect(
        &mut self,
        center: Vec3,
        u: Vec3,
        v: Vec3,
        spacing: f32,
        color: impl Fn(Vec3) -> Rgb,
    ) {
        let normal = u.cross(v).normalize();
        let (nu, nv) = (
            (2.0 * u.length() / spacing).ceil().max(1.0) as u32,
            (2.0 * v.length() / spacing).ceil().max(1.0) as u32,
        );
        for i in 0..nu {
            for j in 0..nv {
                let a = (i as f32 + self.rng.uniform()) / nu as f32 * 2.0 - 1.0;
                let b = (j as f32 + self.rng.uniform()) / nv as f32 * 2.0 - 1.0;
                let p = center + a * u + b * v;
                self.surfel(p, normal, 0.6 * spacing, color(p));
            }
        }
    }

    /// The faces of a box a camera can see: all but the one it stands on.
    fn cuboid(&mut self, center: Vec3, size: Vec3, color: Rgb) {
        let h = size / 2.0;
        let s = self.spacing;
        let flat = move |_: Vec3| color;
        self.rect(
            center + Vec3::Y * h.y,
            Vec3::Z * h.z,
            Vec3::X * h.x,
            s,
            flat,
        );
        for sign in [-1.0, 1.0] {
            self.rect(
                center + Vec3::X * h.x * sign,
                Vec3::Y * h.y,
                Vec3::Z * h.z,
                s,
                flat,
            );
            self.rect(
                center + Vec3::Z * h.z * sign,
                Vec3::X * h.x,
                Vec3::Y * h.y,
                s,
                flat,
            );
        }
    }

    /// Floor, walls with the band of windows, columns, beams, the roof with
    /// its skylights, and the luminaires, blown out as a camera sees them.
    fn shell(&mut self) {
        let (l, w, h) = (HALL_LENGTH / 2.0, HALL_WIDTH / 2.0, HALL_HEIGHT);
        let s = self.spacing;
        self.rect(Vec3::ZERO, Vec3::Z * w, Vec3::X * l, s, |p| {
            if (p.z.abs() - 2.6).abs() < 0.05 && p.x.abs() < l - 2.0 {
                PAINT
            } else {
                stained(FLOOR, p)
            }
        });
        // The long walls: the north one closed, the south one with windows
        // between 3 and 5.5 m and piers every 4 m.
        self.rect(
            Vec3::new(0.0, h / 2.0, -w),
            Vec3::X * l,
            Vec3::Y * h / 2.0,
            s,
            |p| stained(CONCRETE, p),
        );
        self.rect(
            Vec3::new(0.0, h / 2.0, w),
            Vec3::Y * h / 2.0,
            Vec3::X * l,
            s,
            |p| {
                let pier =
                    (p.x + l).rem_euclid(4.0) < 0.2 || (p.x + l).rem_euclid(4.0) > 3.8;
                if (3.0..5.5).contains(&p.y) && !pier {
                    WINDOW
                } else {
                    stained(CONCRETE, p)
                }
            },
        );
        // The end walls. (Which way a rectangle's normal points does not
        // matter: a Gaussian looks the same from both sides.)
        for x in [-l, l] {
            let (u, v) = (Vec3::Z * w, Vec3::Y * h / 2.0);
            self.rect(Vec3::new(x, h / 2.0, 0.0), u, v, s, |p| {
                stained(CONCRETE, p)
            });
        }
        // Columns along both long walls, with a beam across on each pair.
        for i in 0..5 {
            let x = -l + 0.3 + (2.0 * l - 0.6) / 4.0 * i as f32;
            for z in [-w + 0.3, w - 0.3] {
                self.cuboid(
                    Vec3::new(x, h / 2.0, z),
                    Vec3::new(0.4, h, 0.4),
                    STRUCTURE,
                );
            }
            self.cuboid(
                Vec3::new(x, h - 0.35, 0.0),
                Vec3::new(0.35, 0.7, 2.0 * w),
                STRUCTURE,
            );
        }
        // The roof's underside, at twice the spacing: nobody looks at it
        // closely, and a capture sees it from far away.
        self.rect(Vec3::Y * h, Vec3::X * l, Vec3::Z * w, 2.0 * s, |p| {
            let skylight = SKYLIGHTS_X.iter().any(|x| {
                (p.x - x).abs() < SKYLIGHT_SIZE.x / 2.0
                    && p.z.abs() < SKYLIGHT_SIZE.y / 2.0
            });
            if skylight { SKY } else { ROOF }
        });
        for position in luminaire_positions() {
            self.rect(
                position - Vec3::Y * 0.04,
                Vec3::X * 0.6,
                Vec3::Z * 0.15,
                s / 2.0,
                |_| DIFFUSER,
            );
        }
        // Cable trays along the hall, beside the luminaires.
        for z in [-5.0, 5.0] {
            self.cuboid(
                Vec3::new(0.0, 6.4, z),
                Vec3::new(2.0 * l - 1.0, 0.1, 0.4),
                TRAY,
            );
        }
    }

    /// The line as the camera saw it: the conveyor and the five machines, with
    /// a blue band at the top. The twin draws its own; cropping removes these.
    fn line(&mut self) {
        self.cuboid(
            Vec3::new(0.0, 0.83, 0.0),
            Vec3::new(32.0, 0.06, 0.6),
            RUBBER,
        );
        for z in [-0.34, 0.34] {
            self.cuboid(
                Vec3::new(0.0, 0.8, z),
                Vec3::new(32.0, 0.14, 0.06),
                ALUMINUM,
            );
        }
        for station in &LINE1 {
            let size = STATION_SIZE;
            self.cuboid(Vec3::new(station.x, size.y / 2.0, 0.0), size, HOUSING);
            let band = Vec3::new(size.x + 0.02, 0.2, size.z + 0.02);
            self.cuboid(Vec3::new(station.x, size.y - 0.3, 0.0), band, ACCENT);
        }
    }

    /// What a twin never models and a scan always contains.
    fn unmodeled(&mut self) {
        // Pallets with cartons along the north wall, some wrapped in film.
        for i in 0..9 {
            let x = -18.0 + 4.5 * i as f32 + if i % 2 == 0 { 0.0 } else { 0.4 };
            let z = -HALL_WIDTH / 2.0 + 1.5;
            self.cuboid(Vec3::new(x, 0.072, z), Vec3::new(1.2, 0.144, 0.8), WOOD);
            let height = 0.6 + 0.2 * (i % 4) as f32;
            let color = if i % 3 == 0 { FILM } else { CARDBOARD };
            self.cuboid(
                Vec3::new(x, 0.144 + height / 2.0, z),
                Vec3::new(1.2, height, 0.8),
                color,
            );
        }
        // A pallet rack against the west wall: three bays, two beam levels.
        let x = -HALL_LENGTH / 2.0 + 0.8;
        for k in 0..4 {
            let z = -4.05 + 2.7 * k as f32;
            for dx in [-0.5, 0.5] {
                self.cuboid(
                    Vec3::new(x + dx, 2.25, z),
                    Vec3::new(0.08, 4.5, 0.08),
                    UPRIGHT,
                );
            }
        }
        for level in [1.5, 3.0] {
            for dx in [-0.5, 0.5] {
                self.cuboid(
                    Vec3::new(x + dx, level, 0.0),
                    Vec3::new(0.06, 0.12, 8.1),
                    RACK_BEAM,
                );
            }
            for bay in 0..3 {
                let z = -2.7 + 2.7 * bay as f32;
                let load = Vec3::new(0.8, 0.9, 1.2);
                self.cuboid(Vec3::new(x, level + 0.06 + 0.45, z), load, CARDBOARD);
            }
        }
        // The shift leader's office in the north-east corner, with a window
        // toward the line.
        let center = Vec3::new(HALL_LENGTH / 2.0 - 3.5, 1.5, -HALL_WIDTH / 2.0 + 1.5);
        self.cuboid(center, Vec3::new(6.0, 3.0, 2.5), OFFICE);
        self.rect(
            center + Vec3::new(0.0, 0.2, 1.26),
            Vec3::X * 1.8,
            Vec3::Y * 0.5,
            self.spacing,
            |_| GLASS,
        );
    }

    /// A checkerboard of four 20 cm squares, finer than the rest so that its
    /// center can be picked.
    fn target(&mut self, target: &Target) {
        let up = if target.normal == Vec3::Y {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let (u, v) = (up.cross(target.normal) * 0.2, up * 0.2);
        let center = target.hall + target.normal * 0.005;
        self.rect(center, u, v, 0.01, move |p| {
            let d = p - center;
            let (a, b) = (d.dot(u) > 0.0, d.dot(v) > 0.0);
            if a == b { BLACK } else { WHITE }
        });
    }

    /// Training leaves faint blobs in the air where few photographs agree,
    /// and beyond the windows, where the camera saw only light: one in a
    /// hundred Gaussians, large and nearly transparent.
    fn floaters(&mut self) {
        let count = self.gaussians.len() / 100;
        for _ in 0..count {
            let p = Vec3::new(
                (self.rng.uniform() - 0.5) * (HALL_LENGTH + 12.0),
                self.rng.uniform() * (HALL_HEIGHT + 4.0) - 1.0,
                (self.rng.uniform() - 0.5) * (HALL_WIDTH + 12.0),
            );
            let gray = 0.4 + 0.5 * self.rng.uniform();
            let size = 0.05 + 0.3 * self.rng.uniform();
            let opacity = 0.02 + 0.2 * self.rng.uniform();
            let normal =
                Vec3::new(self.rng.uniform(), self.rng.uniform(), 0.5).normalize();
            let floater = self.surfel(p, normal, size, [gray, gray, gray]);
            floater.scale_opacity.scale[2] = size;
            floater.scale_opacity.opacity = opacity;
        }
    }
}

/// A color with a little dirt on it: slow variations, as concrete and paint
/// have after a few years.
fn stained(color: Rgb, p: Vec3) -> Rgb {
    let stain = 0.05 * ((0.7 * p.x).sin() * (1.3 * p.z + 0.4 * p.y).sin())
        + 0.03 * ((2.9 * p.x + 1.0).sin() * (0.4 * p.z - 1.7 * p.y).sin());
    color.map(|c| (c * (1.0 + stain)).clamp(0.0, 1.0))
}

/// A small, seeded random number generator (SplitMix64), so that the
/// stand-in is the same on every run and every machine.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn uniform(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Standard normal, by the Box-Muller transform.
    pub fn normal(&mut self) -> f64 {
        let u = ((self.next() >> 11) as f64 + 0.5) / (1u64 << 53) as f64;
        let v = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}
