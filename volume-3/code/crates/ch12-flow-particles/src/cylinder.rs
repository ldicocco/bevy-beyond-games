//! The cylinder flow's model: a pipe in a cross flow, as potential flow.
//!
//! Everything the view needs to be honest is computed here, on the CPU: the
//! velocity anywhere, how long a particle takes to cross the panel, and from
//! that the particles' lifetime and spawn rate.

use bevy::prelude::*;

use crate::field::{cylinder_velocity_cpu, rk4_step};

/// Kinematic viscosity of air at 20 degrees C, in m^2/s.
pub const AIR_KINEMATIC_VISCOSITY: f32 = 1.5e-5;

// ANCHOR: cylinder_flow
/// A pipe of radius `radius` in a uniform cross flow of `free_stream` m/s,
/// shown in a square panel of half-width `half_width` around the pipe.
#[derive(Resource, Clone, Copy, Debug)]
pub struct CylinderFlow {
    /// Free-stream speed U, m/s.
    pub free_stream: f32,
    /// Pipe radius R, m.
    pub radius: f32,
    /// Half the panel's width and height, m.
    pub half_width: f32,
    /// Particles per square meter of the panel, the seeding density.
    pub particles_per_m2: f32,
}
// ANCHOR_END: cylinder_flow

impl Default for CylinderFlow {
    fn default() -> Self {
        Self {
            free_stream: 1.0,
            radius: 0.2,
            half_width: 1.2,
            particles_per_m2: 6000.0,
        }
    }
}

impl CylinderFlow {
    /// Velocity at `p` (relative to the pipe's axis), m/s.
    pub fn velocity(&self, p: Vec2) -> Vec2 {
        cylinder_velocity_cpu(p, self.free_stream, self.radius)
    }

    /// The highest speed anywhere: 2 U, at the top and bottom of the pipe.
    pub fn max_speed(&self) -> f32 {
        2.0 * self.free_stream
    }

    /// Reynolds number of the pipe, U D / nu, for air.
    pub fn reynolds(&self) -> f32 {
        self.free_stream * 2.0 * self.radius / AIR_KINEMATIC_VISCOSITY
    }

    // ANCHOR: transit_time
    /// Time a particle released on the inlet edge at height `y0` takes to
    /// reach the outlet edge, by RK4 pathline integration in 1 ms steps;
    /// `None` if it takes longer than `limit` seconds.
    pub fn transit_time(&self, y0: f32, limit: f32) -> Option<f32> {
        let dt = 0.001;
        let mut p = Vec2::new(-self.half_width, y0);
        let mut t = 0.0;
        while p.x < self.half_width {
            if t > limit {
                return None;
            }
            p = rk4_step(|q| self.velocity(q), p, dt);
            t += dt;
        }
        Some(t)
    }
    // ANCHOR_END: transit_time

    // ANCHOR: lifetime
    /// Lifetime that lets every particle released at least `gap` from the
    /// dividing streamline (y = 0) cross the panel, plus 10 %. Closer to the
    /// axis, the transit time grows without bound: those particles stall at
    /// the front stagnation point and die there.
    pub fn lifetime(&self, gap: f32) -> f32 {
        let slowest = self
            .transit_time(gap, 1000.0 / self.free_stream)
            .expect("a particle off the axis gets around the pipe");
        1.1 * slowest
    }

    /// Spawn rate on the inlet edge that keeps `particles_per_m2` in the
    /// panel: the free stream carries U * 2 h square meters per second
    /// through an inlet of height 2 h.
    pub fn spawn_rate(&self) -> f32 {
        self.particles_per_m2 * self.free_stream * 2.0 * self.half_width
    }
    // ANCHOR_END: lifetime
}
