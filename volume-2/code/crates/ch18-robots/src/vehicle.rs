//! A vehicle that ROS 2 drives: velocity commands (`Twist`) in, Chapter
//! 12's drive within its limits, and a watchdog that stops the vehicle when
//! the commands stop.

use bevy::prelude::*;
use twin2_physics::vehicles::drive::{Drive, DriveLimits};

use crate::ros::Twist;

// ANCHOR: teleop_vehicle
/// A vehicle on the floor plan that follows velocity commands.
#[derive(Component, Debug, Clone)]
pub struct VelocityControlled {
    pub limits: DriveLimits,
    pub drive: Drive,
    /// Position on the floor plan, in meters, and heading, in radians
    /// counterclockwise from `x`.
    pub position: Vec2,
    pub heading: f32,
    /// A command older than this stops the vehicle.
    pub watchdog_s: f64,
    last_command_s: Option<f64>,
}

impl VelocityControlled {
    pub fn new(limits: DriveLimits, watchdog_s: f64) -> Self {
        Self {
            limits,
            drive: Drive::default(),
            position: Vec2::ZERO,
            heading: 0.0,
            watchdog_s,
            last_command_s: None,
        }
    }

    /// Takes a velocity command: forward speed and turn rate. The drive
    /// goes forward only, and within its limits.
    pub fn command(&mut self, twist: &Twist, now_s: f64) {
        self.drive.command_speed = twist.linear.x as f32;
        self.drive.command_turn = twist.angular.z as f32;
        self.last_command_s = Some(now_s);
    }

    /// Whether the last command is too old to act on.
    pub fn timed_out(&self, now_s: f64) -> bool {
        self.last_command_s
            .is_none_or(|t| now_s - t > self.watchdog_s)
    }

    /// One fixed step: the watchdog, the drive, the pose.
    pub fn step(&mut self, now_s: f64, dt: f32) {
        if self.timed_out(now_s) {
            self.drive.command_speed = 0.0;
            self.drive.command_turn = 0.0;
        }
        self.drive.step(&self.limits, dt);
        self.heading += self.drive.turn_rate * dt;
        self.position += Vec2::from_angle(self.heading) * self.drive.speed * dt;
    }
}
// ANCHOR_END: teleop_vehicle
