//! Registering a scan: the similarity transform that maps a capture's own
//! coordinates onto the hall's, from reference points known in both.
//!
//! Structure from motion recovers the cameras and the scene only up to a
//! rotation, a translation and one scale factor: its frame is wherever the
//! first photographs put it, and its unit is whatever the software chose. A
//! few marks that can be found in the scan and whose positions in the hall are
//! known (survey targets, column corners, floor markings) fix all seven
//! numbers. With more marks than the minimum of three, the fit is a least
//! squares one, and what is left over at each mark says how far to trust it.
//!
//! The rotation is Horn's closed form (B. K. P. Horn, "Closed-form solution of
//! absolute orientation using unit quaternions", 1987), the scale Umeyama's
//! (S. Umeyama, "Least-squares estimation of transformation parameters between
//! two point patterns", 1991): together they minimize the sum of squared
//! distances in the hall, the error that matters for the view.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

// ANCHOR: similarity
/// A similarity transform: `hall = scale * rotation * scan + translation`. It
/// keeps angles and shapes, and multiplies every length by `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Similarity {
    /// Hall meters per scan unit.
    pub scale: f64,
    pub rotation: DQuat,
    pub translation: DVec3,
}

impl Similarity {
    pub const IDENTITY: Similarity = Similarity {
        scale: 1.0,
        rotation: DQuat::IDENTITY,
        translation: DVec3::ZERO,
    };

    pub fn apply(&self, scan: DVec3) -> DVec3 {
        self.scale * (self.rotation * scan) + self.translation
    }

    /// The transform from the hall back to the scan.
    pub fn inverse(&self) -> Similarity {
        let rotation = self.rotation.inverse();
        Similarity {
            scale: 1.0 / self.scale,
            rotation,
            translation: -(rotation * self.translation) / self.scale,
        }
    }

    /// The transform of the entity that holds the scan: Bevy applies scale,
    /// then rotation, then translation, the same order.
    pub fn transform(&self) -> Transform {
        Transform {
            translation: self.translation.as_vec3(),
            rotation: self.rotation.as_quat(),
            scale: Vec3::splat(self.scale as f32),
        }
    }
}
// ANCHOR_END: similarity

// ANCHOR: reference_point
/// A mark found in both: where it is in the scan, in the scan's units, and
/// where it is in the hall, in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferencePoint {
    pub name: &'static str,
    pub scan: DVec3,
    pub hall: DVec3,
}
// ANCHOR_END: reference_point

/// A fitted transform, with what is left at each reference point.
#[derive(Clone, Debug, PartialEq)]
pub struct Registration {
    pub similarity: Similarity,
    /// The distance, in meters, between each point's known position in the
    /// hall and where the transform puts its position in the scan.
    pub residuals: Vec<f64>,
}

impl Registration {
    /// The root mean square of the residuals.
    pub fn rms(&self) -> f64 {
        let sum: f64 = self.residuals.iter().map(|r| r * r).sum();
        (sum / self.residuals.len() as f64).sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationError {
    /// Three points are the minimum; fewer leave the transform open.
    TooFewPoints(usize),
    /// Points on one line leave the rotation about that line open.
    Collinear,
}

impl std::fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewPoints(n) => {
                write!(f, "a registration needs 3 reference points, not {n}")
            }
            Self::Collinear => f.write_str("the reference points lie on one line"),
        }
    }
}

impl std::error::Error for RegistrationError {}

// ANCHOR: register
/// Fits the similarity transform that maps the points' scan positions onto
/// their hall positions, by least squares in the hall.
pub fn register(points: &[ReferencePoint]) -> Result<Registration, RegistrationError> {
    if points.len() < 3 {
        return Err(RegistrationError::TooFewPoints(points.len()));
    }
    let n = points.len() as f64;
    let scan_center = points.iter().map(|p| p.scan).sum::<DVec3>() / n;
    let hall_center = points.iter().map(|p| p.hall).sum::<DVec3>() / n;
    // Each set relative to its own centroid: what is left is rotation and
    // scale only.
    let a: Vec<DVec3> = points.iter().map(|p| p.scan - scan_center).collect();
    let b: Vec<DVec3> = points.iter().map(|p| p.hall - hall_center).collect();
    if is_collinear(&a) {
        return Err(RegistrationError::Collinear);
    }

    let rotation = horn_rotation(&a, &b);
    // The scale that best maps the rotated scan onto the hall.
    let along: f64 = a.iter().zip(&b).map(|(a, b)| b.dot(rotation * *a)).sum();
    let spread: f64 = a.iter().map(|a| a.length_squared()).sum();
    let scale = along / spread;
    let translation = hall_center - scale * (rotation * scan_center);

    let similarity = Similarity {
        scale,
        rotation,
        translation,
    };
    let residuals = points
        .iter()
        .map(|p| p.hall.distance(similarity.apply(p.scan)))
        .collect();
    Ok(Registration {
        similarity,
        residuals,
    })
}
// ANCHOR_END: register

// ANCHOR: leave_one_out
/// For each point, the fit of all the others, and how far it misses this
/// one. A residual of the full fit hides a bad point: the fit leans toward it
/// and spreads its error over the rest. Left out, the bad point stands out.
pub fn leave_one_out(points: &[ReferencePoint]) -> Result<Vec<f64>, RegistrationError> {
    (0..points.len())
        .map(|i| {
            let others: Vec<ReferencePoint> = points
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, p)| *p)
                .collect();
            let fit = register(&others)?;
            Ok(points[i]
                .hall
                .distance(fit.similarity.apply(points[i].scan)))
        })
        .collect()
}
// ANCHOR_END: leave_one_out

/// Horn's quaternion: the eigenvector of the largest eigenvalue of a 4 x 4
/// matrix built from the cross-covariance of the two centered sets. It is
/// always a rotation, never a mirror image.
fn horn_rotation(a: &[DVec3], b: &[DVec3]) -> DQuat {
    // s[i][j] = sum of a_i * b_j over the points.
    let mut s = [[0.0; 3]; 3];
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (a.to_array(), b.to_array());
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += a[i] * b[j];
            }
        }
    }
    let [[sxx, sxy, sxz], [syx, syy, syz], [szx, szy, szz]] = s;
    #[rustfmt::skip]
    let n = [
        [sxx + syy + szz, syz - szy,        szx - sxz,        sxy - syx],
        [syz - szy,       sxx - syy - szz,  sxy + syx,        szx + sxz],
        [szx - sxz,       sxy + syx,        -sxx + syy - szz, syz + szy],
        [sxy - syx,       szx + sxz,        syz + szy,        -sxx - syy + szz],
    ];
    let (values, vectors) = symmetric_eigen(n);
    let k = (0..4)
        .max_by(|&i, &j| values[i].total_cmp(&values[j]))
        .unwrap();
    // The eigenvector is (w, x, y, z).
    DQuat::from_xyzw(vectors[1][k], vectors[2][k], vectors[3][k], vectors[0][k])
        .normalize()
}

/// Whether centered points lie on one line: the second largest eigenvalue of
/// their scatter matrix vanishes next to the largest.
fn is_collinear(points: &[DVec3]) -> bool {
    let mut m = [[0.0; 3]; 3];
    for p in points {
        let p = p.to_array();
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += p[i] * p[j];
            }
        }
    }
    let (mut values, _) = symmetric_eigen(m);
    values.sort_by(|x, y| y.total_cmp(x));
    values[1] <= values[0] * 1e-10
}

/// Eigenvalues and eigenvectors (the columns of the second matrix) of a
/// symmetric matrix, by Jacobi rotations: each one zeroes an off-diagonal
/// element, and the sweeps repeat until all of them are negligible.
fn symmetric_eigen<const N: usize>(mut a: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut v = [[0.0; N]; N];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _sweep in 0..64 {
        let off: f64 = (0..N)
            .flat_map(|i| (0..N).filter(move |&j| j != i).map(move |j| (i, j)))
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        let diagonal: f64 = (0..N).map(|i| a[i][i] * a[i][i]).sum();
        if off <= diagonal * 1e-30 || off == 0.0 {
            break;
        }
        for p in 0..N {
            for q in p + 1..N {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                // a = J^T a J, v = v J, with J the rotation in the (p, q)
                // plane.
                for row in &mut a {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
                let (row_p, row_q) = (a[p], a[q]);
                a[p] = std::array::from_fn(|k| c * row_p[k] - s * row_q[k]);
                a[q] = std::array::from_fn(|k| s * row_p[k] + c * row_q[k]);
                for row in &mut v {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
            }
        }
    }
    (std::array::from_fn(|i| a[i][i]), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacobi_finds_the_eigenpairs_of_a_symmetric_matrix() {
        #[rustfmt::skip]
        let a = [
            [4.0, 1.0, -2.0, 0.5],
            [1.0, 3.0, 0.0, 1.5],
            [-2.0, 0.0, 5.0, -1.0],
            [0.5, 1.5, -1.0, 2.0],
        ];
        let (values, vectors) = symmetric_eigen(a);
        let column = |k: usize| -> [f64; 4] { std::array::from_fn(|i| vectors[i][k]) };
        for (k, value) in values.iter().enumerate() {
            let v = column(k);
            for (row, vi) in a.iter().zip(v) {
                let av: f64 = row.iter().zip(v).map(|(a, v)| a * v).sum();
                assert!((av - value * vi).abs() < 1e-9, "pair {k}");
            }
            for j in 0..4 {
                let dot: f64 = v.iter().zip(column(j)).map(|(a, b)| a * b).sum();
                let expected = if j == k { 1.0 } else { 0.0 };
                assert!((dot - expected).abs() < 1e-9, "columns {k} and {j}");
            }
        }
        // The eigenvalues add up to the trace.
        assert!((values.iter().sum::<f64>() - 14.0).abs() < 1e-9);
    }

    #[test]
    fn horn_finds_a_pure_rotation() {
        let turn = DQuat::from_euler(EulerRot::YXZ, 0.7, -0.3, 1.1);
        let a = [
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 2.0, 0.0),
            DVec3::new(0.0, 0.0, 3.0),
            DVec3::new(-1.0, -2.0, -3.0),
        ];
        let b = a.map(|p| turn * p);
        let found = horn_rotation(&a, &b);
        for p in a {
            assert!((found * p).distance(turn * p) < 1e-9);
        }
    }

    #[test]
    fn collinear_means_on_one_line_only() {
        let line = [
            DVec3::new(-2.0, -1.0, 0.5),
            DVec3::ZERO,
            DVec3::new(2.0, 1.0, -0.5),
        ];
        assert!(is_collinear(&line));
        let triangle = [
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::Y,
        ];
        assert!(!is_collinear(&triangle));
    }
}
