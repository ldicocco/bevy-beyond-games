//! The remote methods, the read-only mode, and what the scheduler can see
//! of `bevy_console`'s system parameter.

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings};
use bevy::ecs::system::ScheduleSystem;
use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::remote::{RemoteMethodSystemId, RemoteMethods};
use bevy_brp_extras::BrpExtrasPlugin;
use bevy_console::{ConsoleCommand, ConsoleCommandEntered, PrintConsoleLine};
use ch06_developer_tooling::CellCorePlugin;
use ch06_developer_tooling::command::RunControl;
use ch06_developer_tooling::console::SpeedCommand;
use ch06_developer_tooling::remote::{read_only, remote_plugin};
use serde_json::{Value, json};

/// The cell with its BRP methods, but no transport: requests are run as
/// the server would run them, by the method's system id.
fn remote_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin, CellCorePlugin, remote_plugin()));
    app.update();
    app
}

fn call(app: &mut App, method: &str, params: Value) -> Result<Value, String> {
    let methods = app.world().resource::<RemoteMethods>();
    let Some(RemoteMethodSystemId::Instant(id)) = methods.get(method).copied() else {
        return Err(format!("no instant method {method}"));
    };
    let params = (!params.is_null()).then_some(params);
    app.world_mut()
        .run_system_with(id, params)
        .expect("the handler did not run")
        .map_err(|error| error.message)
}

#[test]
fn cell_command_runs_a_console_line() {
    let mut app = remote_app();
    let reply = call(&mut app, "cell.command", json!({ "line": "speed 2" }));
    assert_eq!(reply, Ok(json!({ "reply": "running at 2x" })));
    assert_eq!(app.world().resource::<RunControl>().speed, 2.0);
    let error = call(&mut app, "cell.command", json!({ "line": "fail presss" }));
    assert_eq!(error, Err("no station named `presss`".to_string()));
    let status = call(&mut app, "cell.status", Value::Null).unwrap();
    assert_eq!(status["speed"], json!(2.0));
}

// ANCHOR: order_test
/// `BrpExtrasPlugin` adds a `RemotePlugin` if it finds none, so one added
/// after it is a second one.
#[test]
#[should_panic(expected = "plugin was already added in application")]
fn the_remote_plugin_goes_before_the_extras() {
    App::new().add_plugins((MinimalPlugins, BrpExtrasPlugin, remote_plugin()));
}
// ANCHOR_END: order_test

// ANCHOR: read_only_test
#[test]
fn a_read_only_server_refuses_commands_and_writes() {
    let mut app = remote_app();
    read_only(app.world_mut());
    for (method, params) in [
        ("cell.command", json!({ "line": "pause" })),
        ("world.mutate_resources", json!({})),
        ("world.write_message", json!({})),
    ] {
        let refused = call(&mut app, method, params);
        assert_eq!(
            refused,
            Err("this server is read-only".to_string()),
            "{method}"
        );
    }
    assert!(!app.world().resource::<RunControl>().paused);
    assert!(call(&mut app, "cell.status", Value::Null).is_ok());
}
// ANCHOR_END: read_only_test

// ANCHOR: access_test
/// Two systems that both write `PrintConsoleLine` messages: is the
/// conflict visible to ambiguity detection (Volume 1, Chapter 6)?
fn conflicts_seen<M>(second: impl IntoScheduleConfigs<ScheduleSystem, M>) -> bool {
    fn reply(mut lines: MessageWriter<PrintConsoleLine>) {
        lines.write(PrintConsoleLine::new("ok".into()));
    }
    let mut world = World::new();
    world.init_resource::<Messages<PrintConsoleLine>>();
    world.init_resource::<Messages<ConsoleCommandEntered>>();
    let mut schedule = Schedule::default();
    schedule.set_build_settings(ScheduleBuildSettings {
        ambiguity_detection: LogLevel::Error,
        ..default()
    });
    schedule.add_systems((reply, second));
    schedule.initialize(&mut world).is_err()
}

#[test]
fn the_scheduler_cannot_see_what_a_console_command_writes() {
    fn plain(mut lines: MessageWriter<PrintConsoleLine>) {
        lines.write(PrintConsoleLine::new("ok".into()));
    }
    fn speed(mut command: ConsoleCommand<SpeedCommand>) {
        if let Some(Ok(_)) = command.take() {
            command.reply("ok");
        }
    }
    // A plain writer conflicts with another writer...
    assert!(conflicts_seen(plain));
    // ...but `ConsoleCommand` writes the same messages and declares nothing.
    assert!(!conflicts_seen(speed));
}
// ANCHOR_END: access_test

#[test]
fn cell_status_lists_the_stations_in_order_and_the_belts() {
    let mut app = remote_app();
    call(&mut app, "cell.command", json!({ "line": "fail oven" })).unwrap();
    let status = call(&mut app, "cell.status", Value::Null).unwrap();
    let stations: Vec<(&str, &str)> = status["stations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["state"].as_str().unwrap()))
        .collect();
    assert_eq!(stations[0].0, "press");
    assert_eq!(stations[1], ("oven", "Down"));
    assert_eq!(stations[2].0, "packer");
    let belts = status["belts"].as_array().unwrap();
    assert_eq!(belts.len(), 2);
    assert!(belts.iter().all(|belt| belt["capacity"] == json!(4)));
    assert_eq!(status["seed"], json!(7));
}
