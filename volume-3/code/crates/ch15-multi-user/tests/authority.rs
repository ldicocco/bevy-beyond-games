//! The authority without a network: received commands in, replies out, and
//! the line changed only by the commands that pass the check.

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use ch15_multi_user::commands::*;
use ch15_multi_user::model::*;

/// An authority with the line spawned, and no simulation: only commands
/// change it.
fn authority() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AuthorityPlugin));
    spawn_line(&mut app.world_mut().commands());
    app.world_mut().flush();
    app
}

fn user(app: &mut App, name: &str, role: Role) -> Entity {
    let name = name.into();
    app.world_mut().spawn(Operator { name, role }).id()
}

/// Sends `command` as `client`'s and returns the one reply it gets.
fn send(app: &mut App, client: Entity, command: LineCommand) -> Outcome {
    let id = app.world().resource::<CommandLog>().0.len() as u32 + 1;
    let request = CommandRequest { id, command };
    app.world_mut()
        .write_message(ReceivedCommand { client, request });
    app.update();
    let mut replies = app.world_mut().resource_mut::<Messages<ReplyTo>>();
    let replies: Vec<ReplyTo> = replies.drain().collect();
    let [ReplyTo { client: to, reply }] = replies.as_slice() else {
        panic!("one reply expected, got {replies:?}");
    };
    assert_eq!((*to, reply.id), (client, id));
    reply.outcome.clone()
}

fn line<C: Component + Clone>(app: &mut App) -> C {
    let world = app.world_mut();
    let mut query = world.query_filtered::<&C, With<Line>>();
    query.single(world).expect("one line").clone()
}

fn station(app: &mut App, name: &str) -> Entity {
    let world = app.world_mut();
    let mut stations = world.query::<(Entity, &Station)>();
    stations
        .iter(world)
        .find(|(_, station)| station.name == name)
        .map(|(entity, _)| entity)
        .expect("the station exists")
}

fn rejected(reason: &str) -> Outcome {
    Outcome::Rejected(reason.into())
}

#[test]
fn only_commands_that_pass_change_the_line() {
    let mut app = authority();
    let omar = user(&mut app, "Omar", Role::Operator);
    assert_eq!(
        send(&mut app, omar, LineCommand::Pause),
        rejected("take control first")
    );
    assert_eq!(line::<RunState>(&mut app), RunState::Running);
    assert_eq!(
        send(&mut app, omar, LineCommand::TakeControl),
        Outcome::Applied
    );
    assert_eq!(
        line::<LineControl>(&mut app).holder.as_deref(),
        Some("Omar")
    );
    assert_eq!(send(&mut app, omar, LineCommand::Pause), Outcome::Applied);
    assert_eq!(line::<RunState>(&mut app), RunState::Paused);
    assert_eq!(
        send(&mut app, omar, LineCommand::SetSpeed(4.0)),
        Outcome::Applied
    );
    assert_eq!(line::<SimSpeed>(&mut app), SimSpeed(4.0));

    // Every command is logged, applied or not, with who sent it.
    let log = &app.world().resource::<CommandLog>().0;
    let logged: Vec<(&str, &str, bool)> = log
        .iter()
        .map(|e| {
            (
                e.who.as_str(),
                e.what.as_str(),
                e.outcome == Outcome::Applied,
            )
        })
        .collect();
    assert_eq!(
        logged,
        [
            ("Omar", "pause", false),
            ("Omar", "take control", true),
            ("Omar", "pause", true),
            ("Omar", "set speed 4", true),
        ]
    );
}

#[test]
fn a_reset_clears_a_faulted_station_and_its_alarms() {
    let mut app = authority();
    let omar = user(&mut app, "Omar", Role::Operator);
    send(&mut app, omar, LineCommand::TakeControl);
    let (mill, drill) = (station(&mut app, "Mill"), station(&mut app, "Drill"));
    assert_eq!(
        send(&mut app, omar, LineCommand::Reset(mill)),
        rejected("station is not faulted")
    );
    let world = app.world_mut();
    *world.get_mut::<StationStatus>(mill).unwrap() = StationStatus::Faulted;
    let alarm = |station, text: &str| Alarm {
        station,
        text: text.into(),
        raised_s: 1.0,
    };
    let mill_alarm = world.spawn(alarm(mill, "Mill faulted")).id();
    let drill_alarm = world.spawn(alarm(drill, "Drill faulted")).id();

    assert_eq!(
        send(&mut app, omar, LineCommand::Reset(mill)),
        Outcome::Applied
    );
    // The part is still in the slot: the station hands it on.
    let world = app.world();
    assert_eq!(
        world.get::<StationStatus>(mill),
        Some(&StationStatus::Blocked)
    );
    assert!(world.get_entity(mill_alarm).is_err());
    assert!(world.get_entity(drill_alarm).is_ok());

    let world = app.world_mut();
    let the_line = world.query_filtered::<Entity, With<Line>>().single(world);
    assert_eq!(
        send(&mut app, omar, LineCommand::Reset(the_line.unwrap())),
        rejected("no such station")
    );
}

#[test]
fn an_acknowledgement_names_who_saw_the_alarm() {
    let mut app = authority();
    let vera = user(&mut app, "Vera", Role::Viewer);
    let omar = user(&mut app, "Omar", Role::Operator);
    let mill = station(&mut app, "Mill");
    let alarm = app
        .world_mut()
        .spawn(Alarm {
            station: mill,
            text: "Mill faulted".into(),
            raised_s: 1.0,
        })
        .id();
    assert_eq!(
        send(&mut app, vera, LineCommand::Acknowledge(alarm)),
        rejected("Viewer may not acknowledge an alarm")
    );
    // No control needed.
    assert_eq!(
        send(&mut app, omar, LineCommand::Acknowledge(alarm)),
        Outcome::Applied
    );
    assert_eq!(
        app.world().get::<Acknowledged>(alarm),
        Some(&Acknowledged { by: "Omar".into() })
    );
    assert_eq!(
        send(&mut app, omar, LineCommand::Acknowledge(mill)),
        rejected("no such alarm")
    );
}

#[test]
fn an_engineer_changes_a_cycle_time() {
    let mut app = authority();
    let erin = user(&mut app, "Erin", Role::Engineer);
    send(&mut app, erin, LineCommand::TakeControl);
    let mill = station(&mut app, "Mill");
    let set = LineCommand::SetCycleTime {
        station: mill,
        seconds: 5.0,
    };
    assert_eq!(send(&mut app, erin, set), Outcome::Applied);
    assert_eq!(app.world().get::<Station>(mill).unwrap().cycle_s, 5.0);
}

#[test]
fn a_client_without_an_identity_gets_nothing() {
    let mut app = authority();
    let stranger = app.world_mut().spawn_empty().id();
    let request = CommandRequest {
        id: 1,
        command: LineCommand::TakeControl,
    };
    app.world_mut().write_message(ReceivedCommand {
        client: stranger,
        request,
    });
    app.update();
    assert!(app.world().resource::<Messages<ReplyTo>>().is_empty());
    assert!(app.world().resource::<CommandLog>().0.is_empty());
    assert_eq!(line::<LineControl>(&mut app).holder, None);
}

#[test]
fn control_goes_with_the_operator_who_holds_it() {
    let mut app = authority();
    let omar = user(&mut app, "Omar", Role::Operator);
    let erin = user(&mut app, "Erin", Role::Engineer);
    send(&mut app, omar, LineCommand::TakeControl);
    // Someone else leaving changes nothing.
    app.world_mut().despawn(erin);
    assert_eq!(
        line::<LineControl>(&mut app).holder.as_deref(),
        Some("Omar")
    );
    app.world_mut().despawn(omar);
    assert_eq!(line::<LineControl>(&mut app).holder, None);
}
