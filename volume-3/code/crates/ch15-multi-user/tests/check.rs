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
