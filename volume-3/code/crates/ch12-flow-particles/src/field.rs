//! One formula, two back ends.
//!
//! A flow formula is written once, generic over [`FieldMath`]. On the CPU it is
//! evaluated with `f32` ([`Cpu`]); for the GPU, the same code builds a Hanabi
//! expression tree ([`ExprWriter`]), which Hanabi turns into WGSL. The arrows,
//! the model's pathlines and the particles therefore cannot disagree about the
//! field they show.

use std::ops::{Add, Div, Mul, Sub};

use bevy::math::Vec2;
use bevy_hanabi::{ExprWriter, WriterExpr};

// ANCHOR: field_math
/// The arithmetic a flow formula needs.
pub trait FieldMath {
    /// A number: an `f32` on the CPU, an expression for the GPU.
    type Num: Clone
        + Add<Output = Self::Num>
        + Sub<Output = Self::Num>
        + Mul<Output = Self::Num>
        + Div<Output = Self::Num>;

    /// A constant.
    fn lit(&self, value: f32) -> Self::Num;
}

/// Evaluate formulas on the CPU.
pub struct Cpu;

impl FieldMath for Cpu {
    type Num = f32;
    fn lit(&self, value: f32) -> f32 {
        value
    }
}

/// Build formulas as Hanabi expressions, evaluated per particle on the GPU.
impl FieldMath for ExprWriter {
    type Num = WriterExpr;
    fn lit(&self, value: f32) -> WriterExpr {
        ExprWriter::lit(self, value)
    }
}
// ANCHOR_END: field_math

// ANCHOR: cylinder_velocity
/// Potential flow past a cylinder of radius `radius` at the origin, in a
/// uniform stream of speed `u_inf` along +x. Returns the velocity (u, v):
///
///   u = U (1 - R^2 (x^2 - y^2) / r^4),   v = -2 U R^2 x y / r^4
///
/// The formula is the textbook superposition of a uniform stream and a
/// doublet; it holds outside the cylinder (r >= R) only.
pub fn cylinder_velocity<M: FieldMath>(
    m: &M,
    x: M::Num,
    y: M::Num,
    u_inf: M::Num,
    radius: f32,
) -> (M::Num, M::Num) {
    let x2 = x.clone() * x.clone();
    let y2 = y.clone() * y.clone();
    let r2 = x2.clone() + y2.clone();
    // R^2 / r^4
    let k = m.lit(radius * radius) / (r2.clone() * r2);
    let u = u_inf.clone() * (m.lit(1.0) - k.clone() * (x2 - y2));
    let v = m.lit(-2.0) * u_inf * k * x * y;
    (u, v)
}
// ANCHOR_END: cylinder_velocity

// ANCHOR: midpoint_velocity
/// The velocity that turns one explicit Euler step of `dt` into a midpoint
/// step (second-order Runge-Kutta): the field half a step ahead,
/// at p + v(p) dt / 2. Hanabi moves a particle by velocity * dt; given this
/// velocity, its step is the midpoint method's.
pub fn midpoint_velocity<M: FieldMath>(
    m: &M,
    x: M::Num,
    y: M::Num,
    dt: M::Num,
    field: impl Fn(M::Num, M::Num) -> (M::Num, M::Num),
) -> (M::Num, M::Num) {
    let (u, v) = field(x.clone(), y.clone());
    let half = dt * m.lit(0.5);
    field(x + u * half.clone(), y + v * half)
}
// ANCHOR_END: midpoint_velocity

/// The cylinder flow evaluated on the CPU.
pub fn cylinder_velocity_cpu(p: Vec2, u_inf: f32, radius: f32) -> Vec2 {
    let (u, v) = cylinder_velocity(&Cpu, p.x, p.y, u_inf, radius);
    Vec2::new(u, v)
}

/// One step of the classic fourth-order Runge-Kutta method for dx/dt = f(x).
pub fn rk4_step(f: impl Fn(Vec2) -> Vec2, p: Vec2, dt: f32) -> Vec2 {
    let k1 = f(p);
    let k2 = f(p + 0.5 * dt * k1);
    let k3 = f(p + 0.5 * dt * k2);
    let k4 = f(p + dt * k3);
    p + dt / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4)
}
