//! Tests of Chapter 18's pieces: the arm's program, the ROS 2 wire format
//! against bytes captured from ROS 2 Lyrical on `rmw_zenoh`, the vehicle's
//! watchdog, and the Zenoh source against a robot in the same process.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use ch18_robots::arm::{
    ArmCommand, ArmController, CommandReply, FORE_M, STROKE_M, UPPER_M,
};
use ch18_robots::robot::{Robot, RobotKeys, connecting_peer, free_endpoint};
use ch18_robots::ros::{
    Attachment, Entity as RosEntity, JOINT_STATE, JointState, TWIST, Twist, Vector3,
    from_cdr, node_token, to_cdr, topic_key, topic_key_any_hash, topic_token,
};
use ch18_robots::source::{ZenohSource, command_for, fields};
use ch18_robots::twin::joint_state;
use ch18_robots::vehicle::VelocityControlled;
use ch18_robots::{arm_tag_map, quick_link};
use twin2_io::prelude::*;
use twin2_physics::mechanisms::forward_kinematics;
use twin2_physics::vehicles::drive::DriveLimits;
use twin2_signals::prelude::*;

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Steps the arm in 10 ms steps until `done` holds; returns the time it took.
fn run_until(arm: &mut ArmController, done: impl Fn(&ArmController) -> bool) -> f64 {
    let start = arm.time_s;
    while !done(arm) {
        arm.step(0.01);
        assert!(arm.time_s - start < 20.0, "the arm never got there");
    }
    arm.time_s - start
}

#[test]
fn the_arm_works_between_two_spots_a_quarter_turn_apart() {
    let mut arm = ArmController::new();
    let tip = |arm: &ArmController| {
        forward_kinematics(UPPER_M, FORE_M, [arm.positions[0], arm.positions[1]])
    };
    let pick = tip(&arm);
    assert!((pick.length() - 0.55).abs() < 1e-4);
    assert!((pick.to_angle().to_degrees() - 45.0).abs() < 0.01);
    // Down, grip, up, across, down, release.
    run_until(&mut arm, |a| a.gripping);
    // Down, within the 4 mm the quill can rise in what is left of the step.
    assert!((arm.positions[2] - STROKE_M).abs() < 0.004 + 1e-6);
    run_until(&mut arm, |a| !a.gripping);
    let place = tip(&arm);
    assert!((place.length() - 0.55).abs() < 1e-4);
    assert!((place.to_angle().to_degrees() + 45.0).abs() < 0.01);
}

#[test]
fn half_speed_takes_twice_as_long() {
    let cycle = |percent| {
        let mut arm = ArmController::new();
        assert_eq!(
            arm.command(&ArmCommand::SetSpeed(percent)),
            CommandReply::Accepted
        );
        run_until(&mut arm, |a| a.gripping);
        run_until(&mut arm, |a| !a.gripping)
    };
    let (full, half) = (cycle(100), cycle(50));
    assert!((half / full - 2.0).abs() < 0.05, "{full} s and {half} s");
}

#[test]
fn the_controller_refuses_what_it_cannot_do() {
    let mut arm = ArmController::new();
    assert!(matches!(
        arm.command(&ArmCommand::SetSpeed(150)),
        CommandReply::Refused(_)
    ));
    assert_eq!(arm.speed_percent, 100);
    assert_eq!(arm.command(&ArmCommand::Run(false)), CommandReply::Accepted);
    let before = arm.positions;
    arm.step(0.5);
    assert_eq!(arm.positions, before, "a held arm stays where it is");
}

/// A `geometry_msgs/Twist` as `ros2 topic pub` sent it on `rmw_zenoh`
/// (Lyrical), with its attachment.
const ROS2_TWIST: &str = "00010000000000000000e03f00000000000000000000000000000000\
                          00000000000000000000000000000000333333333333d33f";
const ROS2_TWIST_ATTACHMENT: &str =
    "0100000000000000ddc821b70b27e11810d98938582470b7372c5f1fd4352d7dee";
/// A `sensor_msgs/JointState` from the same tool. Its padding bytes are not
/// zero: the C++ serializer leaves them as they were.
const ROS2_JOINT_STATE: &str = "00010000764cdb6ad80d5e2a01000000005f726f02000000\
                                0900000073686f756c6465720000000006000000656c626f\
                                77005f640200000069707469000000000000d03f00000000\
                                0000f8bf0000000000000000";

#[test]
fn messages_decode_as_ros2_encodes_them() {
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
    assert_eq!(from_cdr::<Twist>(&hex(ROS2_TWIST)).unwrap(), twist);
    // A Twist has no padding: the bytes are the same.
    assert_eq!(to_cdr(&twist).unwrap(), hex(ROS2_TWIST));

    let state: JointState = from_cdr(&hex(ROS2_JOINT_STATE)).unwrap();
    assert_eq!(state.header.stamp.sec, 1_792_756_854);
    assert_eq!(state.header.stamp.nanosec, 710_807_000);
    assert_eq!(state.name, ["shoulder", "elbow"]);
    assert_eq!(state.position, [0.25, -1.5]);
    assert!(state.velocity.is_empty() && state.effort.is_empty());
    // Ours has zeros where the C++ one has leftovers, and the same length.
    let ours = to_cdr(&state).unwrap();
    assert_eq!(ours.len(), hex(ROS2_JOINT_STATE).len());
    assert_eq!(from_cdr::<JointState>(&ours).unwrap(), state);
}

#[test]
fn attachments_have_rmw_zenohs_layout() {
    let bytes = hex(ROS2_TWIST_ATTACHMENT);
    let attachment = Attachment::from_bytes(&bytes).unwrap();
    assert_eq!(attachment.seq, 1);
    assert_eq!(attachment.gid[0], 0xd9);
    assert_eq!(attachment.to_bytes(), bytes);
    assert_eq!(Attachment::from_bytes(&bytes[..20]), None);
}

#[test]
fn keys_and_tokens_follow_rmw_zenoh() {
    assert_eq!(
        topic_key(0, "/joint_states", &JOINT_STATE),
        "0/joint_states/sensor_msgs::msg::dds_::JointState_/\
         RIHS01_a13ee3a330e346c9d87b5aa18d24e11690752bd33a0350f11c5882bc9179260e"
    );
    assert_eq!(
        topic_key_any_hash(3, "/robot1/cmd_vel", &TWIST),
        "3/robot1/cmd_vel/geometry_msgs::msg::dds_::Twist_/*"
    );
    let zid = "90d3225e9b896374259b60dc8e8d8ccc";
    assert_eq!(
        node_token(0, zid, "twin"),
        format!("@ros2_lv/0/{zid}/0/0/NN/%/%/twin")
    );
    let token = topic_token(
        0,
        zid,
        "twin",
        1,
        RosEntity::Publisher,
        "/joint_states",
        &JOINT_STATE,
    );
    assert!(
        token.starts_with(&format!("@ros2_lv/0/{zid}/0/1/MP/%/%/twin/%joint_states/"))
    );
    assert!(token.ends_with("/::,10:,:,:,,"));
}

#[test]
fn the_vehicle_stops_when_the_commands_stop() {
    let mut vehicle = VelocityControlled::new(DriveLimits::TOTE_CARRIER, 0.5);
    let twist = Twist {
        linear: Vector3 {
            x: 0.5,
            ..default()
        },
        ..default()
    };
    let dt = 0.02;
    let mut now = 0.0;
    while now < 1.0 {
        vehicle.command(&twist, now);
        vehicle.step(now, dt as f32);
        now += dt;
    }
    assert!((vehicle.drive.speed - 0.5).abs() < 1e-3);
    // No command from here on: the watchdog stops it within its limits.
    while now < 1.5 {
        vehicle.step(now, dt as f32);
        now += dt;
    }
    assert!(vehicle.drive.speed > 0.45, "not before the watchdog");
    while now < 3.0 {
        vehicle.step(now, dt as f32);
        now += dt;
    }
    assert_eq!(vehicle.drive.speed, 0.0);
}

#[derive(Resource, Default)]
struct Seen {
    links: Vec<LinkState>,
    commands: Vec<CommandState>,
}

#[test]
fn the_zenoh_source_follows_the_robot_on_and_off_the_network() {
    let endpoint = free_endpoint().unwrap();
    let keys = RobotKeys::new("test/arm");
    let robot = Robot::start(&endpoint, keys.clone()).unwrap();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()))
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .init_resource::<Seen>()
        .add_observer(|e: On<LinkStateChanged>, mut seen: ResMut<Seen>| {
            seen.links.push(e.to)
        })
        .add_observer(|e: On<CommandStateChanged>, mut seen: ResMut<Seen>| {
            seen.commands.push(e.to)
        });
    // The arm's tag map, moved under the robot's root.
    let mut map = arm_tag_map();
    for signal in &mut map.signals {
        signal.address = signal.address.replace("lab/arm1", "test/arm");
    }
    let world = app.world_mut();
    let source = ZenohSource::new(connecting_peer(&endpoint), keys.clone());
    let link = world
        .commands()
        .spawn_link("arm", source, quick_link())
        .insert(DeviceSource::writable(0.5, 0.0))
        .id();
    let arm = world.spawn_empty().id();
    let signals =
        spawn_signals(&mut world.commands(), &map, |_| Some(arm), link).unwrap();
    world.flush();
    let speed = signals[map
        .signals
        .iter()
        .position(|s| s.tag == "arm1.speed_percent")
        .unwrap()];

    let until = |app: &mut App, what: &str, done: &dyn Fn(&World) -> bool| {
        let start = Instant::now();
        while !done(app.world()) {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timed out waiting for {what}"
            );
            app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let quality = |world: &World, entity| world.get::<Reading>(entity).unwrap().quality;

    until(&mut app, "good readings", &|w| {
        signals.iter().all(|&s| quality(w, s).is_good())
    });
    app.world_mut()
        .get_mut::<ActuatorCommand>(speed)
        .unwrap()
        .set(Value::Number(150.0));
    until(&mut app, "a refusal", &|w| {
        w.resource::<Seen>()
            .commands
            .contains(&CommandState::Failed(Failure::Rejected))
    });
    app.world_mut()
        .get_mut::<ActuatorCommand>(speed)
        .unwrap()
        .set(Value::Number(40.0));
    until(&mut app, "the new speed", &|w| {
        w.get::<Reading>(speed).unwrap().value == Value::Number(40.0)
    });
    robot.stop();
    until(&mut app, "the link to drop", &|w| {
        w.resource::<Seen>()
            .links
            .contains(&LinkState::Reconnecting)
    });
    let _robot = Robot::start(&endpoint, keys).unwrap();
    until(&mut app, "the link back, and the speed sent again", &|w| {
        w.resource::<Seen>().links.last() == Some(&LinkState::Connected)
            && w.get::<Reading>(speed).unwrap().value == Value::Number(40.0)
            && quality(w, speed).is_good()
    });
}

/// Every field of a state message is a value of one signal, and the two
/// writable ones become the controller's commands.
#[test]
fn state_fields_and_commands_match_the_tag_map() {
    let mut arm = ArmController::new();
    let state = arm.state();
    let fields = fields(&state);
    let names: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "shoulder",
            "elbow",
            "quill",
            "speed_percent",
            "running",
            "gripping"
        ]
    );
    assert_eq!(fields[0].1, Value::Number(f64::from(state.positions[0])));
    assert_eq!(fields[3].1, Value::Number(100.0));
    assert_eq!(fields[4].1, Value::Bool(true));
    // Every address of the arm's tag map names one of these fields.
    let source = ZenohSource::new(
        connecting_peer("tcp/127.0.0.1:1"),
        RobotKeys::new("lab/arm1"),
    );
    for signal in arm_tag_map().signals {
        let field = signal.address.rsplit_once('#').unwrap().1;
        assert!(names.contains(&field), "{}", signal.address);
        assert_eq!(signal.address, source.address(field));
    }
    assert_eq!(
        command_for("speed_percent", Value::Number(49.6)),
        Some(ArmCommand::SetSpeed(50))
    );
    assert_eq!(
        command_for("running", Value::Bool(false)),
        Some(ArmCommand::Run(false))
    );
    assert_eq!(command_for("running", Value::Number(1.0)), None);
    assert_eq!(command_for("shoulder", Value::Number(0.5)), None);
}

#[test]
fn a_robot_has_three_keys_under_its_root() {
    let keys = RobotKeys::new("lab/arm1");
    assert_eq!(
        [keys.state(), keys.command(), keys.alive()],
        ["lab/arm1/state", "lab/arm1/command", "lab/arm1/alive"]
    );
}

#[test]
fn malformed_messages_and_attachments_are_refused() {
    // Big-endian CDR, and too short for a header.
    assert!(from_cdr::<Twist>(&[0x00, 0x00, 0x00, 0x00]).is_err());
    assert!(from_cdr::<Twist>(&[0x00]).is_err());
    // A GID's length other than 16.
    let mut bytes = hex(ROS2_TWIST_ATTACHMENT);
    bytes[16] = 15;
    assert_eq!(Attachment::from_bytes(&bytes), None);
    // A GID cut short.
    let bytes = hex(ROS2_TWIST_ATTACHMENT);
    assert_eq!(Attachment::from_bytes(&bytes[..32]), None);
}

#[test]
fn the_joint_state_names_every_joint() {
    let state = joint_state(&ArmController::new());
    assert_eq!(state.name, ["shoulder", "elbow", "quill"]);
    assert_eq!(state.position.len(), 3);
    assert_eq!(state.velocity, [0.0; 3]);
    assert!(state.effort.is_empty());
    // It encodes to CDR and back.
    assert_eq!(
        from_cdr::<JointState>(&to_cdr(&state).unwrap()).unwrap(),
        state
    );
}

#[test]
fn a_vehicle_without_commands_stands_still() {
    let mut vehicle = VelocityControlled::new(DriveLimits::TOTE_CARRIER, 0.5);
    assert!(vehicle.timed_out(0.0));
    for step in 0..50 {
        vehicle.step(f64::from(step) * 0.02, 0.02);
    }
    assert_eq!((vehicle.position, vehicle.heading), (Vec2::ZERO, 0.0));
}
