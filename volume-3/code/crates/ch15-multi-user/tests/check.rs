//! The authority's rules, without a network: who may do what.

use bevy::prelude::*;
use ch15_multi_user::commands::{LineCommand, Operator, Role, check};
use ch15_multi_user::identity::{decode_user_data, encode_user_data};
use ch15_multi_user::model::LineControl;

fn who(name: &str, role: Role) -> Operator {
    Operator {
        name: name.into(),
        role,
    }
}

fn held_by(name: &str) -> LineControl {
    LineControl {
        holder: Some(name.into()),
    }
}

// ANCHOR: roles_test
#[test]
fn a_viewer_may_do_nothing() {
    let vera = who("Vera", Role::Viewer);
    for command in [
        LineCommand::TakeControl,
        LineCommand::Pause,
        LineCommand::Acknowledge(Entity::PLACEHOLDER),
    ] {
        assert!(check(&vera, &LineControl::default(), &command).is_err());
    }
}

#[test]
fn running_the_line_needs_control() {
    let omar = who("Omar", Role::Operator);
    let free = LineControl::default();
    assert_eq!(
        check(&omar, &free, &LineCommand::Pause),
        Err("take control first".into())
    );
    assert_eq!(check(&omar, &held_by("Omar"), &LineCommand::Pause), Ok(()));
    // Acknowledging changes nothing in the line: no control needed.
    let alarm = LineCommand::Acknowledge(Entity::PLACEHOLDER);
    assert_eq!(check(&omar, &free, &alarm), Ok(()));
}
// ANCHOR_END: roles_test

#[test]
fn control_is_held_by_one_user_at_a_time() {
    let erin = who("Erin", Role::Engineer);
    assert_eq!(
        check(&erin, &held_by("Omar"), &LineCommand::TakeControl),
        Err("Omar has control".into())
    );
    assert!(check(&erin, &held_by("Omar"), &LineCommand::ReleaseControl).is_err());
    assert_eq!(
        check(&erin, &held_by("Erin"), &LineCommand::TakeControl),
        Ok(())
    );
}

#[test]
fn configuration_is_for_engineers_within_limits() {
    let set = |seconds| LineCommand::SetCycleTime {
        station: Entity::PLACEHOLDER,
        seconds,
    };
    let omar = who("Omar", Role::Operator);
    let erin = who("Erin", Role::Engineer);
    assert!(check(&omar, &held_by("Omar"), &set(5.0)).is_err());
    assert_eq!(check(&erin, &held_by("Erin"), &set(5.0)), Ok(()));
    assert!(check(&erin, &held_by("Erin"), &set(0.1)).is_err());
    assert!(check(&omar, &held_by("Omar"), &LineCommand::SetSpeed(50.0)).is_err());
}

#[test]
fn identities_survive_the_token() {
    let erin = who("Erin", Role::Engineer);
    let back = decode_user_data(&encode_user_data(&erin)).expect("our own data");
    assert_eq!((back.name.as_str(), back.role), ("Erin", Role::Engineer));
    // Zeroed user data is not ours: such a client is turned away.
    assert!(decode_user_data(&[0; 256]).is_none());
}

#[test]
fn rejections_say_why() {
    let free = LineControl::default();
    let vera = who("Vera", Role::Viewer);
    assert_eq!(
        check(&vera, &free, &LineCommand::TakeControl),
        Err("Viewer may not take control".into())
    );
    let omar = who("Omar", Role::Operator);
    assert_eq!(
        check(&omar, &free, &LineCommand::ReleaseControl),
        Err("you do not have control".into())
    );
    assert_eq!(
        check(&omar, &held_by("Omar"), &LineCommand::ReleaseControl),
        Ok(())
    );
    let reset = LineCommand::Reset(Entity::PLACEHOLDER);
    assert_eq!(
        check(&omar, &free, &reset),
        Err("take control first".into())
    );
    assert_eq!(check(&omar, &held_by("Omar"), &reset), Ok(()));
    let set = LineCommand::SetCycleTime {
        station: Entity::PLACEHOLDER,
        seconds: 5.0,
    };
    assert_eq!(
        check(&omar, &held_by("Omar"), &set),
        Err("Operator may not set a cycle time to 5 s".into())
    );
}

#[test]
fn commands_describe_themselves_for_the_log() {
    let station = Entity::PLACEHOLDER;
    let described: Vec<String> = [
        LineCommand::TakeControl,
        LineCommand::ReleaseControl,
        LineCommand::Pause,
        LineCommand::Resume,
        LineCommand::SetSpeed(2.5),
        LineCommand::Acknowledge(station),
        LineCommand::Reset(station),
        LineCommand::SetCycleTime {
            station,
            seconds: 12.0,
        },
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(
        described,
        [
            "take control",
            "release control",
            "pause",
            "resume",
            "set speed 2.5",
            "acknowledge an alarm",
            "reset a station",
            "set a cycle time to 12 s",
        ]
    );
}

#[test]
fn ranges_include_their_ends() {
    let omar = who("Omar", Role::Operator);
    let held = held_by("Omar");
    for speed in [0.5, 20.0] {
        assert_eq!(check(&omar, &held, &LineCommand::SetSpeed(speed)), Ok(()));
    }
    assert_eq!(
        check(&omar, &held, &LineCommand::SetSpeed(0.4)),
        Err("speed 0.4 is outside 0.5 to 20".into())
    );
    let erin = who("Erin", Role::Engineer);
    let held = held_by("Erin");
    let set = |seconds| LineCommand::SetCycleTime {
        station: Entity::PLACEHOLDER,
        seconds,
    };
    for seconds in [1.0, 60.0] {
        assert_eq!(check(&erin, &held, &set(seconds)), Ok(()));
    }
    assert_eq!(
        check(&erin, &held, &set(61.0)),
        Err("cycle time 61 s is outside 1 to 60 s".into())
    );
}

#[test]
fn requests_are_mapped_to_the_servers_entities() {
    use bevy::ecs::entity::{EntityHashMap, MapEntities};
    use ch15_multi_user::commands::CommandRequest;

    let mut world = World::new();
    let [client, server] = [world.spawn_empty().id(), world.spawn_empty().id()];
    let mut map = EntityHashMap::default();
    map.insert(client, server);
    let mapped = |command| {
        let mut request = CommandRequest { id: 7, command };
        request.map_entities(&mut map.clone());
        request.command
    };
    assert_eq!(
        mapped(LineCommand::Acknowledge(client)),
        LineCommand::Acknowledge(server)
    );
    assert_eq!(
        mapped(LineCommand::SetCycleTime {
            station: client,
            seconds: 5.0
        }),
        LineCommand::SetCycleTime {
            station: server,
            seconds: 5.0
        }
    );
    assert_eq!(mapped(LineCommand::Pause), LineCommand::Pause);
}

#[test]
fn user_data_that_does_not_fit_is_cut_or_refused() {
    // A name longer than the token holds is cut to the 254 bytes left.
    let long = who(&"a".repeat(300), Role::Operator);
    let back = decode_user_data(&encode_user_data(&long)).expect("our own data");
    assert_eq!(back.name.len(), 254);
    // ... and on a character boundary: an "é" across the end is left out whole.
    let accented = who(&("a".repeat(253) + "é"), Role::Operator);
    let back = decode_user_data(&encode_user_data(&accented)).expect("our own data");
    assert_eq!(back.name, "a".repeat(253));
    // A length past the end, or a name that is not UTF-8: not ours.
    let mut data = [0; 256];
    data[..2].copy_from_slice(&[2, 255]);
    assert!(decode_user_data(&data).is_none());
    data[..4].copy_from_slice(&[2, 2, 0xff, 0xfe]);
    assert!(decode_user_data(&data).is_none());
}
