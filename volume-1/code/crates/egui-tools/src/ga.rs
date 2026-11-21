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

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    const EPS: f32 = 1e-5;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.abs_diff_eq(b, EPS)
    }

    /// The plane `B` used by the inspector at startup, and a vector `a` off it.
    fn sample() -> (Vec3, Bivector) {
        let b = Bivector::wedge(Vec3::X, Vec3::new(0.0, 1.0, 0.3));
        (Vec3::new(1.0, 0.8, 1.3), b)
    }

    #[test]
    fn wedge_is_antisymmetric_and_measures_area() {
        let (u, v) = (Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 3.0, 0.0));
        let (uv, vu) = (Bivector::wedge(u, v), Bivector::wedge(v, u));
        assert_eq!(uv.dual(), -vu.dual());
        // The parallelogram spanned by u and v has area 2 x 3 in the e12 plane.
        assert_eq!(
            uv,
            Bivector {
                e23: 0.0,
                e31: 0.0,
                e12: 6.0
            }
        );
        assert_eq!(uv.norm(), 6.0);
        assert_eq!(Bivector::wedge(u, u).norm(), 0.0);
    }

    #[test]
    fn projection_and_rejection_split_a_vector() {
        let (a, b) = sample();
        let (p, r) = (project(a, b), reject(a, b));
        assert!(close(p + r, a));
        // The projection lies in the plane, the rejection along its normal.
        assert!(outer(p, b).abs() < EPS);
        assert!(r.cross(b.dual()).length() < EPS);
        assert!(p.dot(r).abs() < EPS);
    }

    #[test]
    fn inner_and_outer_products() {
        let (a, b) = sample();
        // `a . B` lies in the plane and is perpendicular to `a`.
        let i = inner(a, b);
        assert!(i.dot(b.dual()).abs() < EPS);
        assert!(i.dot(a).abs() < EPS);
        // `a ^ B` vanishes exactly when `a` lies in the plane.
        assert!(outer(project(a, b), b).abs() < EPS);
        assert!(outer(a, b).abs() > 0.1);
    }

    #[test]
    fn reflection_keeps_the_length_and_flips_the_rejection() {
        let (a, b) = sample();
        let m = reflect(a, b);
        assert!((m.length() - a.length()).abs() < EPS);
        assert!(close(project(m, b), project(a, b)));
        assert!(close(reject(m, b), -reject(a, b)));
    }

    #[test]
    fn rotation_in_a_plane() {
        // A quarter turn in the e12 plane takes e1 to e2.
        let e12 = Bivector::wedge(Vec3::X, Vec3::Y);
        assert!(close(rotate(Vec3::X, e12, FRAC_PI_2), Vec3::Y));
        // The part of `a` perpendicular to the plane is not affected.
        let (a, b) = sample();
        let rotated = rotate(a, b, 1.0);
        assert!((rotated.length() - a.length()).abs() < EPS);
        assert!(close(reject(rotated, b), reject(a, b)));
    }

    #[test]
    fn degenerate_planes_leave_vectors_alone() {
        let (a, zero) = (Vec3::new(1.0, 2.0, 3.0), Bivector::default());
        assert_eq!(rotate(a, zero, 1.0), a);
        assert_eq!(project(a, zero), a);
        assert_eq!(reject(a, zero), Vec3::ZERO);
    }
}
