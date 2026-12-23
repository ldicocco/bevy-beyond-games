//! The command layer in a standalone twin: requests from the desk, checked,
//! applied and answered by the authority in the same process.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_commands::prelude::*;
use twin2_core::prelude::*;

fn app_as(name: &str, role: Role) -> App {
    let mut app = App::new();
    let core = TwinCorePlugin {
        config: Some(LineConfig::default()),
        ..default()
    };
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .add_plugins(LocalCommandsPlugin {
            name: name.into(),
            role,
            control: true,
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )));
    app.finish();
    app.cleanup();
    // Spawns the line.
    app.update();
    app
}

fn issue(app: &mut App, command: TwinCommand) -> DeskState {
    app.world_mut().write_message(Issue(command));
    app.update();
    let desk = app.world().resource::<Desk>();
    desk.last().expect("an entry").state.clone()
}

fn station(app: &mut App, name: &str) -> Entity {
    let world = app.world_mut();
    let mut stations = world.query_filtered::<(Entity, &Name), With<Station>>();
    stations
        .iter(world)
        .find(|(_, n)| n.as_str() == name)
        .map(|(e, _)| e)
        .expect("the station exists")
}

#[test]
fn the_local_engineer_controls_the_line() {
    let mut app = app_as("Erin", Role::Engineer);
    let control = line_state::<LineControl>(app.world()).clone();
    assert_eq!(control.holder.as_deref(), Some("Erin"));

    // Applied in the frame it was issued: the line's run state, which the
    // core's clock follows in the next frame.
    assert!(matches!(
        issue(&mut app, TwinCommand::Pause),
        DeskState::Applied { .. }
    ));
    assert_eq!(*line_state::<RunState>(app.world()), RunState::Paused);
    app.update();
    let state = app.world().resource::<State<SimState>>();
    assert_eq!(*state.get(), SimState::Paused);

    issue(&mut app, TwinCommand::SetSpeed(60.0));
    assert_eq!(line_state::<SimSpeed>(app.world()).0, 60.0);

    let mill = station(&mut app, "Mill");
    issue(
        &mut app,
        TwinCommand::SetCycleTime {
            station: mill,
            seconds: 20.0,
        },
    );
    let params = app.world().get::<StationParams>(mill).unwrap();
    assert_eq!(params.mean_cycle_s, 20.0);

    let log = app.world().resource::<CommandLog>();
    assert_eq!(log.0.len(), 3);
    assert!(log.0.iter().all(|entry| entry.outcome == Outcome::Applied));
}

#[test]
fn a_viewer_is_rejected_and_logged() {
    let mut app = app_as("Vera", Role::Viewer);
    assert_eq!(line_state::<LineControl>(app.world()).holder, None);
    let state = issue(&mut app, TwinCommand::Pause);
    assert_eq!(
        state,
        DeskState::Rejected {
            reason: "Viewer may not pause".into()
        }
    );
    assert_eq!(*line_state::<RunState>(app.world()), RunState::Running);
    let log = app.world().resource::<CommandLog>();
    assert_eq!(log.0[0].who, "Vera");
}

#[test]
fn an_operator_may_not_change_the_line() {
    let mut app = app_as("Omar", Role::Operator);
    let mill = station(&mut app, "Mill");
    let state = issue(
        &mut app,
        TwinCommand::SetCycleTime {
            station: mill,
            seconds: 20.0,
        },
    );
    assert!(matches!(state, DeskState::Rejected { .. }));
    let state = issue(
        &mut app,
        TwinCommand::SaveScenario {
            name: "../x".into(),
        },
    );
    assert_eq!(
        state,
        DeskState::Rejected {
            reason: "../x: a scenario's name, not a path".into()
        }
    );
}

#[test]
fn a_new_seed_starts_a_new_run() {
    let mut app = app_as("Erin", Role::Engineer);
    let run = |app: &App| line_state::<LineRun>(app.world()).number;
    let first = run(&app);
    issue(&mut app, TwinCommand::Restart { seed: Some(99) });
    // The core rebuilds the line in the next frame, when it sees the
    // configuration changed.
    app.update();
    assert_eq!(app.world().resource::<LineConfig>().seed, 99);
    assert_eq!(run(&app), first + 1);
    // The new line is the local user's again.
    let control = line_state::<LineControl>(app.world()).clone();
    assert_eq!(control.holder.as_deref(), Some("Erin"));
}

#[test]
fn alarms_stay_until_repaired_and_acknowledged() {
    let mut app = app_as("Omar", Role::Operator);
    let drill = station(&mut app, "Drill");
    app.world_mut().trigger(StationFailed {
        entity: drill,
        repair_s: 600.0,
    });
    app.update();
    let alarm = app.world().get::<StationAlarm>(drill).unwrap().clone();
    assert!(!alarm.is_acknowledged() && !alarm.cleared);

    // Acknowledged while the station is down: the alarm stays.
    issue(&mut app, TwinCommand::Acknowledge { station: drill });
    let alarm = app.world().get::<StationAlarm>(drill).unwrap();
    assert_eq!(alarm.acknowledged_by.as_deref(), Some("Omar"));

    // Repaired and acknowledged: gone.
    app.world_mut().trigger(StationRepaired { entity: drill });
    app.update();
    assert!(app.world().get::<StationAlarm>(drill).is_none());

    // Nothing left to acknowledge.
    let state = issue(&mut app, TwinCommand::Acknowledge { station: drill });
    assert_eq!(
        state,
        DeskState::Rejected {
            reason: "no alarm to acknowledge".into()
        }
    );
}

#[test]
fn a_repaired_station_keeps_its_alarm_until_someone_acknowledges_it() {
    let mut app = app_as("Omar", Role::Operator);
    let saw = station(&mut app, "Saw");
    app.world_mut().trigger(StationFailed {
        entity: saw,
        repair_s: 300.0,
    });
    app.update();
    app.world_mut().trigger(StationRepaired { entity: saw });
    app.update();
    let alarm = app.world().get::<StationAlarm>(saw).unwrap();
    assert!(alarm.cleared && !alarm.is_acknowledged());

    // Acknowledged after the repair: gone at once.
    let state = issue(&mut app, TwinCommand::Acknowledge { station: saw });
    assert!(matches!(state, DeskState::Applied { .. }));
    assert!(app.world().get::<StationAlarm>(saw).is_none());
}

#[test]
fn speeds_step_up_and_down() {
    assert_eq!(faster(10.0), 20.0);
    assert_eq!(faster(15.0), 20.0);
    assert_eq!(faster(1200.0), 1200.0);
    assert_eq!(slower(10.0), 5.0);
    assert_eq!(slower(0.5), 0.5);
}

#[test]
fn control_is_taken_and_released() {
    let omar = Operator {
        name: "Omar".into(),
        role: Role::Operator,
    };
    let erin = Operator {
        name: "Erin".into(),
        role: Role::Engineer,
    };
    let held = LineControl {
        holder: Some("Omar".into()),
    };
    assert_eq!(
        check(&erin, &held, &TwinCommand::TakeControl),
        Err("Omar has control".into())
    );
    assert_eq!(
        check(&erin, &held, &TwinCommand::Pause),
        Err("take control first".into())
    );
    assert_eq!(check(&omar, &held, &TwinCommand::Pause), Ok(()));
    assert_eq!(
        check(&omar, &held, &TwinCommand::SetSpeed(5000.0)),
        Err("speed 5000 is outside 0.1 to 1200".into())
    );
    // Acknowledging needs no control.
    let station = Entity::PLACEHOLDER;
    assert_eq!(
        check(&erin, &held, &TwinCommand::Acknowledge { station }),
        Ok(())
    );
}

#[test]
fn each_role_may_do_its_own_commands() {
    let held_by = |name: &str| LineControl {
        holder: Some(name.into()),
    };
    let user = |name: &str, role| Operator {
        name: name.into(),
        role,
    };
    let (vera, omar, erin) = (
        user("Vera", Role::Viewer),
        user("Omar", Role::Operator),
        user("Erin", Role::Engineer),
    );
    let save = TwinCommand::SaveScenario {
        name: "night".into(),
    };
    let load = TwinCommand::LoadScenario {
        name: "night".into(),
    };
    let restart = TwinCommand::Restart { seed: None };
    // A viewer may do nothing, not even with control.
    assert_eq!(
        check(&vera, &held_by("Vera"), &TwinCommand::TakeControl),
        Err("Viewer may not take control".into())
    );
    // An operator saves; loading and restarting change the line.
    assert_eq!(check(&omar, &held_by("Omar"), &save), Ok(()));
    assert_eq!(
        check(&omar, &held_by("Omar"), &load),
        Err("Operator may not load scenario night".into())
    );
    assert_eq!(
        check(&omar, &held_by("Omar"), &restart),
        Err("Operator may not restart".into())
    );
    assert_eq!(check(&erin, &held_by("Erin"), &load), Ok(()));
    assert_eq!(check(&erin, &held_by("Erin"), &restart), Ok(()));
    // Releasing needs control; acknowledging does not.
    assert_eq!(
        check(&omar, &held_by("Erin"), &TwinCommand::ReleaseControl),
        Err("you do not have control".into())
    );
    assert_eq!(
        check(&omar, &held_by("Omar"), &TwinCommand::ReleaseControl),
        Ok(())
    );
}

#[test]
fn values_are_checked_against_their_ranges() {
    let erin = Operator {
        name: "Erin".into(),
        role: Role::Engineer,
    };
    let held = LineControl {
        holder: Some("Erin".into()),
    };
    let check = |command| check(&erin, &held, &command);
    for speed in [0.1, 1200.0] {
        assert_eq!(check(TwinCommand::SetSpeed(speed)), Ok(()));
    }
    // A value that is no number is outside every range.
    for speed in [0.05, 1201.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            check(TwinCommand::SetSpeed(speed)),
            Err(format!("speed {speed} is outside 0.1 to 1200"))
        );
    }
    let station = Entity::PLACEHOLDER;
    let cycle = |seconds| TwinCommand::SetCycleTime { station, seconds };
    assert_eq!(check(cycle(1.0)), Ok(()));
    assert_eq!(check(cycle(3600.0)), Ok(()));
    assert_eq!(
        check(cycle(0.5)),
        Err("cycle time 0.5 s is outside 1 to 3600 s".into())
    );
    assert!(check(cycle(f32::NAN)).is_err());
    // A scenario is named, never a path; an empty name is the twin's choice.
    for name in ["a/b", "a\\b", "night.ron"] {
        let load = TwinCommand::LoadScenario { name: name.into() };
        assert_eq!(
            check(load),
            Err(format!("{name}: a scenario's name, not a path"))
        );
    }
    let save = TwinCommand::SaveScenario {
        name: String::new(),
    };
    assert_eq!(check(save), Ok(()));
}

#[test]
fn commands_say_what_was_asked() {
    let station = Entity::PLACEHOLDER;
    let cases = [
        (TwinCommand::SetSpeed(60.0), "set speed 60x"),
        (TwinCommand::Acknowledge { station }, "acknowledge an alarm"),
        (
            TwinCommand::SetCycleTime {
                station,
                seconds: 12.5,
            },
            "set a cycle time to 12.5 s",
        ),
        (
            TwinCommand::SaveScenario {
                name: String::new(),
            },
            "save a scenario",
        ),
        (
            TwinCommand::SaveScenario {
                name: "night".into(),
            },
            "save scenario night",
        ),
        (
            TwinCommand::LoadScenario {
                name: String::new(),
            },
            "load the newest scenario",
        ),
        (
            TwinCommand::Restart { seed: Some(9) },
            "restart with seed 9",
        ),
        (TwinCommand::Restart { seed: None }, "restart"),
    ];
    for (command, text) in cases {
        assert_eq!(command.to_string(), text);
    }
}

#[test]
fn speeds_stay_within_the_steps() {
    assert_eq!(faster(0.1), 0.5);
    assert_eq!(faster(5000.0), 1200.0);
    assert_eq!(slower(0.1), 0.5);
    assert_eq!(slower(5000.0), 1200.0);
    // Every step leads to the next one and back.
    for pair in SPEEDS.windows(2) {
        assert_eq!(faster(pair[0]), pair[1]);
        assert_eq!(slower(pair[1]), pair[0]);
    }
}

#[test]
fn requests_name_the_authoritys_entities_after_mapping() {
    use bevy::ecs::entity::{EntityHashMap, MapEntities};

    let mut world = World::new();
    let [client, server] = [world.spawn_empty().id(), world.spawn_empty().id()];
    let mut map = EntityHashMap::default();
    map.insert(client, server);
    let mapped = |command| {
        let mut request = CommandRequest { id: 1, command };
        request.map_entities(&mut map.clone());
        request.command
    };
    assert_eq!(
        mapped(TwinCommand::Acknowledge { station: client }),
        TwinCommand::Acknowledge { station: server }
    );
    assert_eq!(
        mapped(TwinCommand::SetCycleTime {
            station: client,
            seconds: 9.0
        }),
        TwinCommand::SetCycleTime {
            station: server,
            seconds: 9.0
        }
    );
    assert_eq!(mapped(TwinCommand::Pause), TwinCommand::Pause);
}

#[test]
fn execute_answers_for_unknown_users_and_stations() {
    let mut app = app_as("Erin", Role::Engineer);
    let world = app.world_mut();
    let stranger = world.spawn_empty().id();
    assert_eq!(
        execute(world, stranger, &TwinCommand::Pause),
        Outcome::Rejected("unknown user".into())
    );
    // Not logged: nobody asked.
    assert!(world.resource::<CommandLog>().0.is_empty());
    let user = world
        .query_filtered::<Entity, With<LocalUser>>()
        .single(world)
        .unwrap();
    let line = world
        .query_filtered::<Entity, With<ProductionLine>>()
        .single(world)
        .unwrap();
    let no_station = Outcome::Rejected("no such station".into());
    let cycle = TwinCommand::SetCycleTime {
        station: line,
        seconds: 20.0,
    };
    assert_eq!(execute(world, user, &cycle), no_station);
    let ack = TwinCommand::Acknowledge { station: line };
    assert_eq!(execute(world, user, &ack), no_station);
    assert_eq!(world.resource::<CommandLog>().0.len(), 2);
}

#[test]
fn the_same_seed_restarts_as_a_new_run() {
    let mut app = app_as("Erin", Role::Engineer);
    let run = |app: &App| line_state::<LineRun>(app.world()).number;
    let (first, seed) = (run(&app), app.world().resource::<LineConfig>().seed);
    issue(&mut app, TwinCommand::Restart { seed: None });
    app.update();
    assert_eq!(run(&app), first + 1);
    issue(&mut app, TwinCommand::Restart { seed: Some(seed) });
    app.update();
    assert_eq!(run(&app), first + 2);
    assert_eq!(app.world().resource::<LineConfig>().seed, seed);
}

#[test]
fn control_is_freed_when_its_holder_leaves() {
    let mut app = app_as("Erin", Role::Engineer);
    let world = app.world_mut();
    let user = world
        .query_filtered::<Entity, With<LocalUser>>()
        .single(world)
        .unwrap();
    world.despawn(user);
    assert_eq!(line_state::<LineControl>(app.world()).holder, None);
}

#[test]
fn the_desk_numbers_its_requests() {
    let mut app = app_as("Omar", Role::Operator);
    issue(&mut app, TwinCommand::Pause);
    issue(&mut app, TwinCommand::Resume);
    let desk = app.world().resource::<Desk>();
    let ids: Vec<u32> = desk.entries.iter().map(|entry| entry.id).collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(desk.pending(), 0);
    assert_eq!(desk.last().map(|e| &e.command), Some(&TwinCommand::Resume));
}
