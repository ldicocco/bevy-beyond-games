//! A tiny slice of 3D geometric algebra: vectors and bivectors.
//!
//! A bivector `B = b23 e23 + b31 e31 + b12 e12` is an oriented plane element.
//! With the pseudoscalar `I = e123`, every bivector is the dual of a vector:
//! `B = I n`, where `n = (b23, b31, b12)` is the plane's normal.

use bevy::math::{Quat, Vec3};

/// The three components of a bivector in the basis `e23, e31, e12`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bivector {
    pub e23: f32,
    pub e31: f32,
    pub e12: f32,
}

impl Bivector {
    /// The outer product `a ^ b` of two vectors.
    pub fn wedge(a: Vec3, b: Vec3) -> Self {
        let c = a.cross(b);
        Self {
            e23: c.x,
            e31: c.y,
            e12: c.z,
        }
    }

    /// The dual vector `n` with `B = I n`: the normal of the plane.
    pub fn dual(self) -> Vec3 {
        Vec3::new(self.e23, self.e31, self.e12)
    }

    /// The magnitude (the area of the plane element).
    pub fn norm(self) -> f32 {
        self.dual().length()
    }
}

/// `a . B` (left contraction): lies in the plane, perpendicular to `a`'s projection.
pub fn inner(a: Vec3, b: Bivector) -> Vec3 {
    b.dual().cross(a)
}

/// `a ^ B`: a trivector, returned as its `e123` coefficient.
pub fn outer(a: Vec3, b: Bivector) -> f32 {
    a.dot(b.dual())
}

// ANCHOR: ga_ops
/// The projection of `a` onto the plane `B`: `(a . B) B^-1`.
pub fn project(a: Vec3, b: Bivector) -> Vec3 {
    let n = b.dual().normalize_or_zero();
    a - a.dot(n) * n
}

/// The rejection of `a` from the plane `B`: `(a ^ B) B^-1`.
pub fn reject(a: Vec3, b: Bivector) -> Vec3 {
    let n = b.dual().normalize_or_zero();
    a.dot(n) * n
}

/// The reflection of `a` in the plane `B`: `-n a n` for the unit normal `n`.
pub fn reflect(a: Vec3, b: Bivector) -> Vec3 {
    project(a, b) - reject(a, b)
}

/// Rotates `a` by `angle` in the plane `B`: `R a ~R` with `R = exp(-B angle / 2)`.
/// The rotor acts like the quaternion that rotates about the dual axis.
pub fn rotate(a: Vec3, b: Bivector, angle: f32) -> Vec3 {
    let axis = b.dual().normalize_or_zero();
    if axis == Vec3::ZERO {
        return a;
    }
    Quat::from_axis_angle(axis, angle) * a
}
// ANCHOR_END: ga_ops
