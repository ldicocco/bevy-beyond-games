// harness: headless timeout=60
//! The twin as a ROS 2 node, through `ros2-client` on DDS: it publishes
//! its simulated arm's joints on `/joint_states` and drives a simulated
//! vehicle with the velocity commands on `/cmd_vel`.
//!
//! Without arguments, a second node in the same process stands in for the
//! ROS 2 system: it sends velocity commands for two seconds and listens to
//! the joint states. With `--external`, the program runs for 30 seconds
//! and leaves both sides to a real ROS 2 system on the same network and
//! domain, such as `ros2 topic echo /joint_states` and `ros2 topic pub
//! /cmd_vel geometry_msgs/msg/Twist "{linear: {x: 0.5}}"`.
//!
//! Run with: `cargo run -p ch18-robots --example ch18_ros2`

use std::time::{Duration, Instant};

use bevy::prelude::*;
use ch18_robots::headless_plugins;
use ch18_robots::ros::{JointState, Twist, Vector3};
use ch18_robots::twin::{
    SimulatedRobots, SimulatedRobotsPlugin, SimulationSystems, command_vehicle,
    joint_state,
};
use ros2_client::qos::WhenFull;
use ros2_client::{
    Context, MessageTypeName, Name, Node, NodeName, NodeOptions, Publisher, QosProfile,
    Subscription,
};

type AnyError = Box<dyn std::error::Error + Send + Sync>;

// ANCHOR: ros_node
/// The twin's ROS 2 node, its publisher and its subscription. The node owns
/// the DDS entities behind them and must live as long as they do.
#[derive(Resource)]
struct Ros {
    _context: Context,
    _node: Node,
    joint_states: Publisher<JointState>,
    cmd_vel: Subscription<Twist>,
    /// Joint states published, and those the publisher could not send.
    sent: u32,
    dropped: u32,
}

fn open_twin_node() -> Result<Ros, AnyError> {
    let context = Context::new()?;
    let options = NodeOptions::new().enable_rosout(false);
    let mut node = context.new_node(NodeName::new("/", "twin")?, options)?;
    let joints = node.create_topic(
        &Name::new("/", "joint_states")?,
        MessageTypeName::new("sensor_msgs", "JointState"),
        &QosProfile::publisher_default(),
    )?;
    // Reliable, so that reliable subscribers match too; failing at once
    // when the send window is full, so that a slow subscriber never holds
    // up a frame.
    let reliable = QosProfile::publisher_default().reliability_reliable(WhenFull::Fail);
    let joint_states = node.create_publisher(&joints, Some(reliable))?;
    let commands = node.create_topic(
        &Name::new("/", "cmd_vel")?,
        MessageTypeName::new("geometry_msgs", "Twist"),
        &QosProfile::subscription_default(),
    )?;
    // Best effort, keeping only the newest command: a best-effort
    // subscriber matches every publisher, and an old velocity is worthless.
    let cmd_vel = node.create_subscription(&commands, None)?;
    Ok(Ros {
        _context: context,
        _node: node,
        joint_states,
        cmd_vel,
        sent: 0,
        dropped: 0,
    })
}
// ANCHOR_END: ros_node

// ANCHOR: systems
/// Before the step: every velocity command that arrived.
fn take_commands(ros: Res<Ros>, mut robots: ResMut<SimulatedRobots>, time: Res<Time>) {
    while let Ok(Some((twist, _info))) = ros.cmd_vel.take() {
        command_vehicle(&mut robots, &twist, time.elapsed_secs_f64());
    }
}

/// After the step: the arm's joints, to whoever subscribes.
fn publish_joints(mut ros: ResMut<Ros>, robots: Res<SimulatedRobots>) {
    ros.sent += 1;
    if ros.joint_states.publish(joint_state(&robots.arm)).is_err() {
        ros.dropped += 1;
    }
}
// ANCHOR_END: systems

fn print_counts(robots: Res<SimulatedRobots>, ros: Res<Ros>, time: Res<Time>) {
    let at = time.elapsed_secs_f64();
    println!(
        "{at:5.2} s  twin: {} commands received, {} joint states sent ({} dropped)",
        robots.commands, ros.sent, ros.dropped
    );
}

#[derive(Resource)]
struct RunFor(f64);

fn stop_after(time: Res<Time>, run_for: Res<RunFor>, mut exit: MessageWriter<AppExit>) {
    if time.elapsed_secs_f64() >= run_for.0 {
        exit.write(AppExit::Success);
    }
}

// ANCHOR: stand_in
/// A ROS 2 node of its own, as a ROS 2 system would run it: it sends
/// velocity commands at 10 Hz from 0.5 to 2.5 s and counts the joint
/// states it hears until 5 s.
fn stand_in_for_ros2(start: Instant) -> Result<(), AnyError> {
    let context = Context::new()?;
    let options = NodeOptions::new().enable_rosout(false);
    let mut node = context.new_node(NodeName::new("/", "operator")?, options)?;
    let commands = node.create_topic(
        &Name::new("/", "cmd_vel")?,
        MessageTypeName::new("geometry_msgs", "Twist"),
        &QosProfile::publisher_default(),
    )?;
    let cmd_vel: Publisher<Twist> = node.create_publisher(&commands, None)?;
    let joints = node.create_topic(
        &Name::new("/", "joint_states")?,
        MessageTypeName::new("sensor_msgs", "JointState"),
        &QosProfile::subscription_default(),
    )?;
    let joint_states: Subscription<JointState> =
        node.create_subscription(&joints, None)?;
    let twist = Twist {
        linear: Vector3 {
            x: 0.5,
            ..default()
        },
        angular: Vector3 {
            z: 0.3,
            ..default()
        },
    };
    let (mut sent, mut heard) = (0, 0);
    let mut next_command = Duration::from_millis(500);
    while start.elapsed() < Duration::from_secs(5) {
        let now = start.elapsed();
        if now >= next_command && now < Duration::from_millis(2500) {
            cmd_vel.publish(twist)?;
            sent += 1;
            next_command += Duration::from_millis(100);
        }
        while let Some((state, _info)) = joint_states.take()? {
            if heard == 0 {
                let joints: Vec<String> = (state.name.iter().zip(&state.position))
                    .map(|(name, p)| format!("{name} {p:.3}"))
                    .collect();
                let at = now.as_secs_f64();
                println!(
                    "{at:5.2} s  operator: first joint state: {}",
                    joints.join(", ")
                );
            }
            heard += 1;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let at = start.elapsed().as_secs_f64();
    println!("{at:5.2} s  operator: {sent} commands sent, {heard} joint states heard");
    Ok(())
}
// ANCHOR_END: stand_in

fn main() -> Result<(), AnyError> {
    let external = std::env::args().any(|a| a == "--external");
    let mut app = App::new();
    app.add_plugins(headless_plugins())
        .add_plugins(SimulatedRobotsPlugin)
        .insert_resource(open_twin_node()?)
        .insert_resource(RunFor(if external { 30.0 } else { 5.5 }))
        .add_systems(
            FixedUpdate,
            (
                take_commands.before(SimulationSystems),
                publish_joints.after(SimulationSystems),
            ),
        )
        .add_systems(Update, stop_after)
        .add_systems(Last, print_counts.run_if(on_message::<AppExit>));
    // Started with the app, so that both print the same clock.
    let start = Instant::now();
    let stand_in = (!external).then(|| {
        std::thread::spawn(move || {
            if let Err(error) = stand_in_for_ros2(start) {
                println!("operator: {error}");
            }
        })
    });
    app.run();
    if let Some(stand_in) = stand_in {
        let _ = stand_in.join();
    }
    Ok(())
}
