//! The application's side of the ROS 2 programs: a simulated arm and a
//! vehicle, stepped at a fixed rate, as a twin simulates the robots that
//! are not there. The programs add the transport: what goes out to ROS 2
//! and what comes in.

use bevy::prelude::*;
use twin2_physics::vehicles::drive::DriveLimits;

use crate::arm::{ArmController, JOINTS};
use crate::ros::{self, Header, JointState, Twist};
use crate::vehicle::VelocityControlled;

/// The rate of the simulation, and of the joint states sent to ROS 2.
pub const RATE_HZ: f64 = 50.0;

// ANCHOR: simulated_robots
/// The robots the twin simulates for ROS 2.
#[derive(Resource)]
pub struct SimulatedRobots {
    pub arm: ArmController,
    pub vehicle: VelocityControlled,
    /// Velocity commands received.
    pub commands: u32,
    /// Whether the vehicle moved in the last step.
    moving: bool,
}

impl Default for SimulatedRobots {
    fn default() -> Self {
        Self {
            arm: ArmController::new(),
            // A tote carrier of Chapter 12, which stops when the commands
            // are half a second old.
            vehicle: VelocityControlled::new(DriveLimits::TOTE_CARRIER, 0.5),
            commands: 0,
            moving: false,
        }
    }
}

/// The arm's joints, as ROS 2's `sensor_msgs/JointState`.
pub fn joint_state(arm: &ArmController) -> JointState {
    JointState {
        header: Header {
            stamp: ros::Time::now(),
            frame_id: String::new(),
        },
        name: JOINTS.iter().map(ToString::to_string).collect(),
        position: arm.positions.iter().map(|&p| f64::from(p)).collect(),
        velocity: arm.velocities.iter().map(|&v| f64::from(v)).collect(),
        effort: Vec::new(),
    }
}
// ANCHOR_END: simulated_robots

/// Steps both robots at [`RATE_HZ`] in `FixedUpdate`, and prints what the
/// vehicle does. A program adds its transport around `SimulationSystems`.
pub struct SimulatedRobotsPlugin;

/// Where the robots step, for the transports to order themselves around.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimulationSystems;

impl Plugin for SimulatedRobotsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimulatedRobots>()
            .insert_resource(Time::<Fixed>::from_hz(RATE_HZ))
            .add_systems(FixedUpdate, step_robots.in_set(SimulationSystems));
    }
}

fn step_robots(mut robots: ResMut<SimulatedRobots>, time: Res<Time>) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs_f64();
    robots.arm.step(dt);
    robots.vehicle.step(now, dt);
    let moving =
        robots.vehicle.drive.speed > 0.0 || robots.vehicle.drive.turn_rate != 0.0;
    if moving != robots.moving {
        robots.moving = moving;
        let v = &robots.vehicle;
        let what = if moving { "starts" } else { "stands" };
        println!(
            "{now:5.2} s  vehicle {what} at ({:.2}, {:.2}) m, heading {:.0} deg",
            v.position.x,
            v.position.y,
            v.heading.to_degrees()
        );
    }
}

/// Takes a velocity command for the vehicle, and prints the first.
pub fn command_vehicle(robots: &mut SimulatedRobots, twist: &Twist, now_s: f64) {
    if robots.commands == 0 {
        println!(
            "{now_s:5.2} s  /cmd_vel: first command, {:.2} m/s and {:.2} rad/s",
            twist.linear.x, twist.angular.z
        );
    }
    robots.commands += 1;
    robots.vehicle.command(twist, now_s);
}
