//! The robot's own software: a pick-and-place program for the SCARA arm of
//! Chapter 9, as its controller runs it.
//!
//! This is the other side of the cable. The controller knows nothing of
//! Bevy: it steps its program, reports its joints, and accepts or refuses
//! the goals it is sent. The arm has the dimensions and axis limits of
//! Chapter 9's arm, and moves the way it does there: both axes along one
//! trapezoidal profile, the quill at the speed of its cylinder.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use twin2_physics::mechanisms::{Elbow, Trapezoid, inverse_kinematics};

/// The links of Chapter 9's arm: upper arm and forearm, in meters.
pub const UPPER_M: f32 = 0.40;
pub const FORE_M: f32 = 0.35;
/// The forearm hangs this far below the upper arm.
pub const FORE_DROP_M: f32 = 0.10;
/// The quill's stroke, and the speed of its cylinder.
pub const STROKE_M: f32 = 0.11;
const QUILL_SPEED: f32 = 0.4;
/// Speed and acceleration limits of shoulder and elbow, rad/s and rad/s².
const AXIS_SPEED: [f32; 2] = [3.0, 4.0];
const AXIS_ACCELERATION: [f32; 2] = [12.0, 16.0];
/// How long the cup takes to grip or release.
const VACUUM_S: f32 = 0.1;
/// The pick and the place spot, in the arm's plane: 55 cm from the
/// shoulder's axis, a quarter turn apart.
const REACH_M: f32 = 0.55;

/// The joints, in the order of every message: two revolute joints, in
/// radians, and the quill, in meters (0 retracted, positive down).
pub const JOINTS: [&str; 3] = ["shoulder", "elbow", "quill"];

// ANCHOR: messages
/// What the controller publishes, 100 times a second.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmState {
    /// Counts every message: a gap shows a lost one.
    pub seq: u32,
    /// The controller's clock: seconds since it started.
    pub time_s: f64,
    /// Shoulder and elbow in radians, the quill in meters, as in [`JOINTS`].
    pub positions: [f32; 3],
    pub velocities: [f32; 3],
    /// The speed override, in percent of programmed speed.
    pub speed_percent: u8,
    /// Whether the program runs (`false`: holding still where it is).
    pub running: bool,
    /// Whether the cup holds a part.
    pub gripping: bool,
}

/// A goal the application sends. The controller may refuse it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ArmCommand {
    /// Scale the program's speed: 10 to 100 percent.
    SetSpeed(u8),
    /// Hold still where the arm is (`false`), or go on (`true`).
    Run(bool),
}

/// The controller's answer to a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CommandReply {
    Accepted,
    Refused(String),
}
// ANCHOR_END: messages

/// One step of the program.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Shoulder and elbow to these angles, along one profile.
    Move([f32; 2]),
    /// The quill to this extension.
    Quill(f32),
    /// Wait while the cup grips (`true`) or releases (`false`).
    Vacuum(bool),
}

// ANCHOR: controller
/// The arm's controller: a program of moves, stepped in time.
#[derive(Clone, Debug)]
pub struct ArmController {
    pub positions: [f32; 3],
    pub velocities: [f32; 3],
    pub speed_percent: u8,
    pub running: bool,
    pub gripping: bool,
    pub time_s: f64,
    program: Vec<Step>,
    step: usize,
    /// Program time spent in the current step, and the joints when it began.
    elapsed_s: f32,
    start: [f32; 3],
    seq: u32,
}

impl Default for ArmController {
    fn default() -> Self {
        Self::new()
    }
}

impl ArmController {
    /// The arm at its pick spot, quill up, at full speed.
    pub fn new() -> Self {
        let pick = spot(std::f32::consts::FRAC_PI_4);
        let place = spot(-std::f32::consts::FRAC_PI_4);
        let program = vec![
            Step::Move(pick),
            Step::Quill(STROKE_M),
            Step::Vacuum(true),
            Step::Quill(0.0),
            Step::Move(place),
            Step::Quill(STROKE_M),
            Step::Vacuum(false),
            Step::Quill(0.0),
        ];
        let positions = [pick[0], pick[1], 0.0];
        Self {
            positions,
            velocities: [0.0; 3],
            speed_percent: 100,
            running: true,
            gripping: false,
            time_s: 0.0,
            program,
            step: 0,
            elapsed_s: 0.0,
            start: positions,
            seq: 0,
        }
    }

    /// Advances the controller's clock by `dt` seconds. The program advances
    /// by `dt` scaled with the speed override: the same path, more slowly.
    pub fn step(&mut self, dt: f32) {
        self.time_s += f64::from(dt);
        let scale = f32::from(self.speed_percent) / 100.0;
        let before = self.positions;
        if self.running {
            self.elapsed_s += dt * scale;
            while self.advance() {}
        }
        for joint in 0..3 {
            self.velocities[joint] = (self.positions[joint] - before[joint]) / dt;
        }
    }

    /// Applies the current step at `elapsed_s`; `true` if it ended and the
    /// next one began.
    fn advance(&mut self) -> bool {
        let (done, duration) = match self.program[self.step] {
            Step::Move(to) => {
                let profile = joint_profile([self.start[0], self.start[1]], to);
                let (fraction, _) = profile.at(self.elapsed_s);
                for axis in 0..2 {
                    self.positions[axis] =
                        self.start[axis] + (to[axis] - self.start[axis]) * fraction;
                }
                let duration = profile.duration();
                (self.elapsed_s >= duration, duration)
            }
            Step::Quill(to) => {
                let duration = (to - self.start[2]).abs() / QUILL_SPEED;
                let fraction = (self.elapsed_s / duration.max(1e-6)).min(1.0);
                self.positions[2] = self.start[2] + (to - self.start[2]) * fraction;
                (self.elapsed_s >= duration, duration)
            }
            Step::Vacuum(grip) => {
                let done = self.elapsed_s >= VACUUM_S;
                if done {
                    self.gripping = grip;
                }
                (done, VACUUM_S)
            }
        };
        if done {
            self.elapsed_s -= duration;
            self.step = (self.step + 1) % self.program.len();
            self.start = self.positions;
        }
        done
    }

    /// Accepts or refuses a goal. The controller decides, not the sender.
    pub fn command(&mut self, command: &ArmCommand) -> CommandReply {
        match *command {
            ArmCommand::SetSpeed(percent) if (10..=100).contains(&percent) => {
                self.speed_percent = percent;
                CommandReply::Accepted
            }
            ArmCommand::SetSpeed(percent) => {
                CommandReply::Refused(format!("speed {percent}% is outside 10..=100"))
            }
            ArmCommand::Run(run) => {
                self.running = run;
                CommandReply::Accepted
            }
        }
    }

    /// The message for this instant.
    pub fn state(&mut self) -> ArmState {
        self.seq += 1;
        ArmState {
            seq: self.seq,
            time_s: self.time_s,
            positions: self.positions,
            velocities: self.velocities,
            speed_percent: self.speed_percent,
            running: self.running,
            gripping: self.gripping,
        }
    }
}
// ANCHOR_END: controller

/// Shoulder and elbow for a spot at `angle` from the arm's facing, quill up.
fn spot(angle: f32) -> [f32; 2] {
    let target = Vec2::from_angle(angle) * REACH_M;
    inverse_kinematics(UPPER_M, FORE_M, target, Elbow::Left)
        .expect("the spot is in reach")
}

/// The unit profile of a joint move, as fast as the slower axis allows for
/// its share of the move (Chapter 9's `Scara::move_to`).
fn joint_profile(from: [f32; 2], to: [f32; 2]) -> Trapezoid {
    let mut speed = f32::INFINITY;
    let mut acceleration = f32::INFINITY;
    for axis in 0..2 {
        let distance = (to[axis] - from[axis]).abs();
        if distance > 1e-6 {
            speed = speed.min(AXIS_SPEED[axis] / distance);
            acceleration = acceleration.min(AXIS_ACCELERATION[axis] / distance);
        }
    }
    if speed.is_finite() {
        Trapezoid {
            distance: 1.0,
            speed,
            acceleration,
        }
    } else {
        Trapezoid {
            distance: 0.0,
            speed: 1.0,
            acceleration: 1.0,
        }
    }
}
