// harness: headless timeout=60
//! Zenoh: a robot publishes its joints, the application follows it as a
//! device source, sends it goals as queries, and answers a tool's query.
//!
//! The robot (Chapter 9's arm, under `lab/arm1`) runs on a thread of its
//! own, with a Zenoh peer listening on a free port of 127.0.0.1. The
//! application connects to it as a peer. A script then has the robot
//! accept one command and refuse another, stall its stream for half a
//! second, and leave the network and come back.
//!
//! Run with: `cargo run -p ch18-robots --example ch18_zenoh`

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use ch18_robots::robot::{
    Robot, RobotKeys, client_of, connecting_peer, free_endpoint, listening_peer,
};
use ch18_robots::server::{StateServer, take_snapshot};
use ch18_robots::source::ZenohSource;
use ch18_robots::{
    PrintChangesPlugin, headless_plugins, quick_link, spawn_arm_signals,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use twin2_io::prelude::*;
use twin2_signals::prelude::*;

/// What the script does, and when (seconds of the signal clock).
const SPEED_150_S: f64 = 1.0;
const SPEED_50_S: f64 = 1.4;
const ASK_S: f64 = 2.0;
const STALL_S: f64 = 2.5;
const RESUME_S: f64 = 3.0;
const LEAVE_S: f64 = 3.5;
const RETURN_S: f64 = 4.5;
const END_S: f64 = 5.5;

#[derive(Resource)]
struct Setup {
    robot_endpoint: String,
    twin_endpoint: String,
    robot: Option<Robot>,
    answers: UnboundedReceiver<String>,
    answer_tx: UnboundedSender<String>,
}

// ANCHOR: spawn_link
/// The application's side: a Zenoh peer connected to the robot, as a
/// writable device source, and the arm's signals fed by it.
fn spawn_robot_link(
    mut commands: Commands,
    setup: Res<Setup>,
    runtime: Res<IoRuntime>,
) {
    let keys = RobotKeys::new("lab/arm1");
    let source = ZenohSource::new(connecting_peer(&setup.robot_endpoint), keys);
    let link = commands
        .spawn_link("arm1", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.2))
        .id();
    spawn_arm_signals(&mut commands, link);
    // The application's own view of the arm, for tools that ask.
    let config = listening_peer(&setup.twin_endpoint);
    commands.insert_resource(StateServer::start(
        &runtime,
        config,
        "twin/arm1",
        "arm1.",
    ));
}
// ANCHOR_END: spawn_link

/// The signal layer as the script uses it: the index, the actuators'
/// commands and the readings.
#[derive(SystemParam)]
struct SignalAccess<'w, 's> {
    index: Res<'w, SignalIndex>,
    commands: Query<'w, 's, &'static mut ActuatorCommand>,
    readings: Query<'w, 's, (&'static Signal, &'static Reading)>,
}

// ANCHOR: script
fn script(
    clock: Res<SignalClock>,
    time: Res<Time>,
    signals: SignalAccess,
    mut setup: ResMut<Setup>,
    runtime: Res<IoRuntime>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let SignalAccess {
        index,
        mut commands,
        readings,
    } = signals;
    let now = clock.now_s;
    let reached = |t: f64| now >= t && now - time.delta_secs_f64() < t;
    let mut command = |tag: &str, value: Value| -> Result {
        let actuator = index.tag(tag).ok_or("no such actuator")?;
        println!("{now:5.2} s  application: {tag} := {}", value.to_f64());
        commands.get_mut(actuator)?.set(value);
        Ok(())
    };
    if reached(SPEED_150_S) {
        command("arm1.speed_percent", Value::Number(150.0))?;
    }
    if reached(SPEED_50_S) {
        command("arm1.speed_percent", Value::Number(50.0))?;
    }
    if reached(ASK_S) {
        ask_the_twin(&runtime, &setup.twin_endpoint, setup.answer_tx.clone());
    }
    if reached(STALL_S) {
        println!("{now:5.2} s  robot: state messages stop");
        setup
            .robot
            .as_ref()
            .ok_or("no robot")?
            .set_publishing(false);
    }
    if reached(RESUME_S) {
        println!("{now:5.2} s  robot: state messages resume");
        setup.robot.as_ref().ok_or("no robot")?.set_publishing(true);
    }
    if reached(LEAVE_S) {
        println!("{now:5.2} s  robot: leaves the network");
        setup.robot.take().ok_or("no robot")?.stop();
    }
    if reached(RETURN_S) {
        println!("{now:5.2} s  robot: back on the network");
        let keys = RobotKeys::new("lab/arm1");
        setup.robot = Some(Robot::start(&setup.robot_endpoint, keys)?);
    }
    if reached(END_S) {
        print_readings(now, &readings);
        exit.write(AppExit::Success);
    }
    Ok(())
}
// ANCHOR_END: script

fn print_readings(now: f64, readings: &Query<(&Signal, &Reading)>) {
    let mut lines: Vec<_> = readings
        .iter()
        .filter(|(_, r)| r.has_value())
        .map(|(s, r)| {
            let value = match r.value {
                Value::Bool(b) => b.to_string(),
                Value::Number(x) => format!("{x:.3}"),
            };
            format!("  {} = {value} {} ({})", s.tag, s.unit, r.quality)
        })
        .collect();
    lines.sort();
    println!("{now:5.2} s  readings:");
    for line in lines {
        println!("{line}");
    }
}

// ANCHOR: ask
/// A tool on the network asks the application, not the robot, for the
/// arm's state: a client of the application's endpoint sends a query.
fn ask_the_twin(runtime: &IoRuntime, endpoint: &str, answers: UnboundedSender<String>) {
    let config = client_of(endpoint);
    runtime.0.spawn(async move {
        let asked = async {
            let session = zenoh::open(config).await?;
            let replies = session.get("twin/arm1/**").await?;
            // One reply per signal, in no particular order.
            let mut lines = Vec::new();
            while let Ok(reply) = replies.recv_async().await {
                if let Ok(sample) = reply.result() {
                    let text = sample.payload().try_to_string()?.into_owned();
                    lines.push(format!("{} {text}", sample.key_expr()));
                }
            }
            lines.sort();
            for line in lines {
                let _ = answers.send(line);
            }
            session.close().await?;
            Ok::<_, zenoh::Error>(())
        };
        if let Err(error) = asked.await {
            let _ = answers.send(format!("query failed: {error}"));
        }
    });
}
// ANCHOR_END: ask

fn print_answers(mut setup: ResMut<Setup>, clock: Res<SignalClock>) {
    while let Ok(answer) = setup.answers.try_recv() {
        println!("{:5.2} s  tool: {answer}", clock.now_s);
    }
}

fn main() -> Result<(), zenoh::Error> {
    let robot_endpoint = free_endpoint()?;
    let twin_endpoint = free_endpoint()?;
    let robot = Robot::start(&robot_endpoint, RobotKeys::new("lab/arm1"))?;
    println!(" 0.00 s  robot: lab/arm1 on {robot_endpoint}");
    let (answer_tx, answers) = tokio::sync::mpsc::unbounded_channel();
    App::new()
        .add_plugins(headless_plugins())
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
            PrintChangesPlugin,
        ))
        .insert_resource(Setup {
            robot_endpoint,
            twin_endpoint,
            robot: Some(robot),
            answers,
            answer_tx,
        })
        .add_systems(Startup, spawn_robot_link)
        .add_systems(
            Update,
            (
                script.in_set(SignalSystems::Control),
                take_snapshot.in_set(SignalSystems::Publish),
                print_answers.after(SignalSystems::Publish),
            ),
        )
        .run();
    Ok(())
}
