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
