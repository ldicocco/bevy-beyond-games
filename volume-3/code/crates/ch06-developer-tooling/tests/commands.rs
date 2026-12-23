//! The command layer, the console grammar, the keys and the model, without a
//! window.

use bevy::ecs::system::RunSystemOnce;
use bevy::input::ButtonState;
use bevy::input::InputPlugin;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_developer_tooling::CellCorePlugin;
use ch06_developer_tooling::cell::{
    Activity, Belt, CellRng, Kpis, Station, StationStatus,
};
use ch06_developer_tooling::command::{
    CellCommand, CellControl, CommandLog, CommandRequest, RunControl, Via,
};
use ch06_developer_tooling::console::parse_line;

/// The cell without a window, one fixed step per update.
fn cell_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin, CellCorePlugin))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.update();
    app
}

fn request(app: &mut App, command: CellCommand) {
    app.world_mut().write_message(CommandRequest {
        command,
        via: Via::Script,
    });
    app.update();
}

// ANCHOR: parse_test
#[test]
fn console_lines_parse_with_clap() {
    assert_eq!(parse_line("speed 4"), Ok(CellCommand::Speed(4.0)));
    assert_eq!(
        parse_line("fail oven --for 30"),
        Ok(CellCommand::Fail {
            station: "oven".into(),
            seconds: 30.0
        })
    );
    // The default comes from the `#[arg]` attribute.
    assert_eq!(
        parse_line("fail press"),
        Ok(CellCommand::Fail {
            station: "press".into(),
            seconds: 60.0
        })
    );
    let error = parse_line("speed fast").unwrap_err();
    assert!(error.contains("invalid value 'fast'"), "{error}");
    let error = parse_line("fail").unwrap_err();
    assert!(error.contains("<STATION>"), "{error}");
    let error = parse_line("launch rocket").unwrap_err();
    assert!(error.starts_with("unknown command `launch`"), "{error}");
}
// ANCHOR_END: parse_test

#[test]
fn commands_display_as_the_lines_that_run_them() {
    for line in ["pause", "speed 4", "fail oven --for 30", "seed 42"] {
        let command = parse_line(line).unwrap();
        assert_eq!(command.to_string(), line);
        assert_eq!(parse_line(&command.to_string()), Ok(command));
    }
}

#[test]
fn requests_change_the_run_control_and_are_logged() {
    let mut app = cell_app();
    request(&mut app, CellCommand::Speed(4.0));
    request(&mut app, CellCommand::Pause);
    request(&mut app, CellCommand::Speed(16.0));
    let run = *app.world().resource::<RunControl>();
    assert_eq!(
        run,
        RunControl {
            paused: true,
            speed: 4.0
        }
    );
    assert!(app.world().resource::<Time<Virtual>>().is_paused());
    let log = &app.world().resource::<CommandLog>().0;
    let outcomes: Vec<(String, bool)> = log
        .iter()
        .map(|entry| (entry.command.to_string(), entry.ok))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("speed 4".to_string(), true),
            ("pause".to_string(), true),
            ("speed 16".to_string(), false),
        ]
    );
}

// ANCHOR: model_test
#[test]
fn a_failed_oven_blocks_the_press() {
    let mut app = cell_app();
    request(
        &mut app,
        CellCommand::Fail {
            station: "oven".into(),
            seconds: 120.0,
        },
    );
    // One simulated minute, at 64 fixed steps per second.
    for _ in 0..64 * 60 {
        app.update();
    }
    let world = app.world_mut();
    let mut belts = world.query::<&Belt>();
    let belt_1 = belts.iter(world).find(|b| b.name == "belt 1").unwrap();
    assert_eq!(belt_1.parts.len(), belt_1.capacity);
    let mut stations = world.query::<(&Station, &StationStatus)>();
    let labels: Vec<(String, &str)> = stations
        .iter(world)
        .map(|(s, status)| (s.name.clone(), status.label(60.0)))
        .collect();
    assert!(labels.contains(&("press".into(), "Blocked")), "{labels:?}");
    assert!(labels.contains(&("oven".into(), "Down")), "{labels:?}");
}
// ANCHOR_END: model_test

#[test]
fn the_same_seed_gives_the_same_cell() {
    // Two simulated minutes; what every station spent working.
    let busy = |seed: u64| -> Vec<f64> {
        let mut app = cell_app();
        request(&mut app, CellCommand::Seed(seed));
        for _ in 0..64 * 120 {
            app.update();
        }
        let world = app.world_mut();
        let mut stations = world.query::<(&Station, &StationStatus)>();
        stations.iter(world).map(|(_, s)| s.busy_s).collect()
    };
    assert_eq!(busy(42), busy(42));
    assert_ne!(busy(42), busy(43));
}

#[test]
fn a_key_press_reaches_the_command_layer() {
    let mut app = cell_app();
    // What the window backend sends, and what `brp_extras/send_keys` writes.
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Space,
        logical_key: Key::Space,
        state: ButtonState::Pressed,
        text: Some(" ".into()),
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert!(app.world().resource::<RunControl>().paused);
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log.last().map(|e| e.via), Some(Via::Shortcut));
    // The virtual clock follows in the same frame.
    assert!(app.world().resource::<Time<Virtual>>().is_paused());
}

/// Carries out a command directly, as a remote method does, for its reply.
fn execute(app: &mut App, command: CellCommand) -> Result<String, String> {
    app.world_mut()
        .run_system_once(move |mut cell: CellControl| {
            cell.execute(&command, Via::Script)
        })
        .unwrap()
}

#[test]
fn every_command_replies_with_what_happened() {
    let mut app = cell_app();
    let replies = [
        (
            CellCommand::Speed(16.0),
            "speed must be between 0.25 and 8, not 16",
        ),
        (CellCommand::Speed(0.25), "running at 0.25x"),
        (CellCommand::Pause, "paused, speed 0.25x"),
        (CellCommand::Resume, "running at 0.25x"),
        (
            CellCommand::Fail {
                station: "oven".into(),
                seconds: 30.0,
            },
            "oven down for 30 s",
        ),
        (
            CellCommand::Fail {
                station: "drill".into(),
                seconds: 30.0,
            },
            "no station named `drill`",
        ),
        (CellCommand::Seed(42), "random stream restarted from 42"),
    ];
    for (command, expected) in replies {
        let reply = execute(&mut app, command.clone());
        assert_eq!(reply.unwrap_or_else(|error| error), expected, "{command}");
    }
    assert_eq!(app.world().resource::<CellRng>().seed, 42);
    let log = &app.world().resource::<CommandLog>().0;
    let ok: Vec<bool> = log.iter().map(|entry| entry.ok).collect();
    assert_eq!(ok, [false, true, true, true, true, false, true]);
}

#[test]
fn a_station_shows_down_until_its_failure_has_passed() {
    let status = StationStatus {
        activity: Activity::Blocked,
        down_until_s: Some(90.0),
        ..default()
    };
    assert_eq!(status.label(89.9), "Down");
    assert_eq!(status.label(90.0), "Blocked");
    let idle = StationStatus::default();
    assert_eq!(idle.label(0.0), "Starved");
}

#[test]
fn the_speed_keys_stop_at_the_ends_of_the_range() {
    let mut app = cell_app();
    let press = |app: &mut App, key_code: KeyCode| {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Unidentified(
                    bevy::input::keyboard::NativeKey::Unidentified,
                ),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
        }
    };
    let speed = |app: &App| app.world().resource::<RunControl>().speed;
    for expected in [2.0, 4.0, 8.0, 8.0] {
        press(&mut app, KeyCode::BracketRight);
        assert_eq!(speed(&app), expected);
    }
    for _ in 0..6 {
        press(&mut app, KeyCode::BracketLeft);
    }
    assert_eq!(speed(&app), 0.25);
    // Every press is a concrete command, also at the ends: none fails.
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log.len(), 10);
    assert!(
        log.iter()
            .all(|entry| entry.ok && entry.via == Via::Shortcut)
    );
}

#[test]
fn work_in_progress_is_what_entered_the_cell_and_has_not_left() {
    let mut app = cell_app();
    request(
        &mut app,
        CellCommand::Fail {
            station: "packer".into(),
            seconds: 40.0,
        },
    );
    for _ in 0..6 {
        // Fifteen simulated seconds at 64 fixed steps per second.
        for _ in 0..64 * 15 {
            app.update();
        }
        let world = app.world_mut();
        let mut stations = world.query::<(&Station, &StationStatus)>();
        let press = stations
            .iter(world)
            .find(|(station, _)| station.input.is_none())
            .map(|(_, status)| status.clone())
            .unwrap();
        let holding = u32::from(press.activity != Activity::Starved);
        let kpis = world.resource::<Kpis>();
        assert_eq!(kpis.wip + kpis.parts_out, press.parts_done + holding);
    }
    assert!(app.world().resource::<Kpis>().parts_out > 0);
}
