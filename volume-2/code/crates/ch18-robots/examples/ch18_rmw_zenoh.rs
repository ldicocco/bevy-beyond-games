// harness: headless timeout=60
//! The twin as a ROS 2 node on `rmw_zenoh`, with ROS 2's wire format written
//! by hand on a plain Zenoh session: key expressions, CDR, attachments and
//! liveliness tokens.
//!
//! The program does what `ch18_ros2` does: it publishes its simulated arm's
//! joints on `/joint_states` and drives a vehicle with the velocity commands
//! on `/cmd_vel`. Without arguments, it listens as a Zenoh peer on a free
//! port and a stand-in node connects to it. With `--router <endpoint>`, it
//! connects to the router of a ROS 2 system on `rmw_zenoh` (`ros2 run
//! rmw_zenoh_cpp rmw_zenohd`, `tcp/127.0.0.1:7447` on the same computer) and
//! runs for 30 seconds.
//!
//! Run with: `cargo run -p ch18-robots --example ch18_rmw_zenoh`

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use ch18_robots::headless_plugins;
use ch18_robots::robot::{client_of, free_endpoint, listening_peer};
use ch18_robots::ros::{
    Attachment, Entity as RosEntity, JOINT_STATE, JointState, TWIST, Twist, Vector3,
    from_cdr, node_token, to_cdr, topic_key, topic_key_any_hash, topic_token,
};
use ch18_robots::twin::{
    SimulatedRobots, SimulatedRobotsPlugin, SimulationSystems, command_vehicle,
    joint_state,
};
use zenoh::Wait;
use zenoh::handlers::FifoChannelHandler;
use zenoh::liveliness::LivelinessToken;
use zenoh::pubsub::{Publisher, Subscriber};
use zenoh::sample::Sample;

/// ROS 2's default domain.
const DOMAIN: u32 = 0;

// ANCHOR: zenoh_node
/// The twin as a ROS 2 node, by hand: a publisher, a subscriber, and the
/// tokens that make both visible to ROS 2's tools.
#[derive(Resource)]
struct RosOverZenoh {
    joint_states: Publisher<'static>,
    cmd_vel: Subscriber<FifoChannelHandler<Sample>>,
    /// The publisher's id in the attachments, and its message counter.
    gid: [u8; 16],
    seq: i64,
    _tokens: Vec<LivelinessToken>,
    _session: zenoh::Session,
}

fn open_twin_node(config: zenoh::Config) -> Result<RosOverZenoh, zenoh::Error> {
    let session = zenoh::open(config).wait()?;
    let zid = session.zid();
    let id = zid.to_string();
    let live = |key: String| session.liveliness().declare_token(key).wait();
    let tokens = vec![
        live(node_token(DOMAIN, &id, "twin"))?,
        live(topic_token(
            DOMAIN,
            &id,
            "twin",
            1,
            RosEntity::Publisher,
            "/joint_states",
            &JOINT_STATE,
        ))?,
        live(topic_token(
            DOMAIN,
            &id,
            "twin",
            2,
            RosEntity::Subscription,
            "/cmd_vel",
            &TWIST,
        ))?,
    ];
    let joint_states = session
        .declare_publisher(topic_key(DOMAIN, "/joint_states", &JOINT_STATE))
        .wait()?;
    let cmd_vel = session
        .declare_subscriber(topic_key_any_hash(DOMAIN, "/cmd_vel", &TWIST))
        .wait()?;
    Ok(RosOverZenoh {
        joint_states,
        cmd_vel,
        gid: zid.to_le_bytes(),
        seq: 0,
        _tokens: tokens,
        _session: session,
    })
}
// ANCHOR_END: zenoh_node

fn now_ns() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    // Nanoseconds since 1970 fit an `i64` until the year 2262.
    i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
}

// ANCHOR: systems
/// Before the step: every velocity command that arrived, decoded from CDR.
fn take_commands(
    ros: Res<RosOverZenoh>,
    mut robots: ResMut<SimulatedRobots>,
    time: Res<Time>,
) {
    while let Ok(Some(sample)) = ros.cmd_vel.try_recv() {
        match from_cdr::<Twist>(&sample.payload().to_bytes()) {
            Ok(twist) => command_vehicle(&mut robots, &twist, time.elapsed_secs_f64()),
            Err(error) => warn!("{}: {error}", sample.key_expr()),
        }
    }
}

/// After the step: the arm's joints in CDR, with the attachment that
/// `rmw_zenoh` requires.
fn publish_joints(
    mut ros: ResMut<RosOverZenoh>,
    robots: Res<SimulatedRobots>,
) -> Result {
    ros.seq += 1;
    let attachment = Attachment {
        seq: ros.seq,
        time_ns: now_ns(),
        gid: ros.gid,
    };
    let message = to_cdr(&joint_state(&robots.arm))?;
    ros.joint_states
        .put(message)
        .attachment(attachment.to_bytes())
        .wait()?;
    Ok(())
}
// ANCHOR_END: systems

#[derive(Resource)]
struct RunFor(f64);

fn stop_after(time: Res<Time>, run_for: Res<RunFor>, mut exit: MessageWriter<AppExit>) {
    if time.elapsed_secs_f64() >= run_for.0 {
        exit.write(AppExit::Success);
    }
}

// ANCHOR: stand_in
/// A ROS 2 node as `rmw_zenoh` would run it, also by hand: velocity
/// commands at 10 Hz from 0.5 to 2.5 s, and the joint states it hears.
fn stand_in_for_ros2(
    config: zenoh::Config,
    start: Instant,
) -> Result<(), zenoh::Error> {
    let session = zenoh::open(config).wait()?;
    let gid = session.zid().to_le_bytes();
    let cmd_vel = session
        .declare_publisher(topic_key(DOMAIN, "/cmd_vel", &TWIST))
        .wait()?;
    let joint_states = session
        .declare_subscriber(topic_key(DOMAIN, "/joint_states", &JOINT_STATE))
        .wait()?;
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
            sent += 1;
            let attachment = Attachment {
                seq: sent,
                time_ns: now_ns(),
                gid,
            };
            cmd_vel
                .put(to_cdr(&twist)?)
                .attachment(attachment.to_bytes())
                .wait()?;
            next_command += Duration::from_millis(100);
        }
        while let Some(sample) = joint_states.try_recv()? {
            let state: JointState = from_cdr(&sample.payload().to_bytes())?;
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
    session.close().wait()?;
    Ok(())
}
// ANCHOR_END: stand_in

fn print_counts(robots: Res<SimulatedRobots>, ros: Res<RosOverZenoh>, time: Res<Time>) {
    let at = time.elapsed_secs_f64();
    println!(
        "{at:5.2} s  twin: {} commands received, {} joint states sent",
        robots.commands, ros.seq
    );
}

fn main() -> Result<(), zenoh::Error> {
    let args: Vec<String> = std::env::args().collect();
    let router = args
        .iter()
        .position(|a| a == "--router")
        .and_then(|i| args.get(i + 1).cloned());
    // ANCHOR: config
    let (config, stand_in_config) = match &router {
        // A ROS 2 system's router: the twin is one more client of it.
        Some(router) => (client_of(router), None),
        // On its own: the twin listens, and the stand-in connects to it.
        None => {
            let endpoint = free_endpoint()?;
            (listening_peer(&endpoint), Some(client_of(&endpoint)))
        }
    };
    // ANCHOR_END: config
    let mut app = App::new();
    app.add_plugins(headless_plugins())
        .add_plugins(SimulatedRobotsPlugin)
        .insert_resource(open_twin_node(config)?)
        .insert_resource(RunFor(if router.is_some() { 30.0 } else { 5.5 }))
        .add_systems(
            FixedUpdate,
            (
                take_commands.before(SimulationSystems),
                publish_joints.after(SimulationSystems),
            ),
        )
        .add_systems(Update, stop_after)
        .add_systems(Last, print_counts.run_if(on_message::<AppExit>));
    let start = Instant::now();
    let stand_in = stand_in_config.map(|config| {
        std::thread::spawn(move || {
            if let Err(error) = stand_in_for_ros2(config, start) {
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
