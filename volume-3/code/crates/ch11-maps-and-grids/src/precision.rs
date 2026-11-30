//! How far `f32` reaches, and the remedies that need no crate.

use bevy::math::{DVec3, I64Vec3, Vec3};
use bevy::prelude::Resource;

// ANCHOR: spacing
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
// ANCHOR_END: spacing

// ANCHOR: site_origin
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
// ANCHOR_END: site_origin

// ANCHOR: grid_pos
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
// ANCHOR_END: grid_pos
