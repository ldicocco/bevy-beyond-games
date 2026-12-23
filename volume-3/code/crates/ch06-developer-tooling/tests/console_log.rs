//! The console's own share of the log, from `console_log_layer`: warnings
//! from everywhere and the audit log, nothing else, and without the NUL
//! bytes of `bevy_console`'s capture. A test binary of its own, because the
//! log subscriber is global to the process.

use bevy::input::InputPlugin;
use bevy::log::LogPlugin;
use bevy::log::tracing_subscriber::fmt;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_console::PrintConsoleLine;
use ch06_developer_tooling::CellCorePlugin;
use ch06_developer_tooling::command::{CellCommand, CommandRequest, Via};
use ch06_developer_tooling::console::console_log_layer;

#[derive(Resource, Default)]
struct Captured(Vec<String>);

#[test]
fn the_console_gets_warnings_and_the_audit_log_once_and_without_nuls() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        LogPlugin {
            custom_layer: console_log_layer,
            // The terminal's copy of the log goes nowhere.
            fmt_layer: |_| {
                Some(Box::new(fmt::Layer::default().with_writer(std::io::sink)))
            },
            ..default()
        },
        InputPlugin,
        CellCorePlugin,
    ))
    .add_message::<PrintConsoleLine>()
    .init_resource::<Captured>()
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
    .add_systems(
        Last,
        |mut lines: MessageReader<PrintConsoleLine>, mut captured: ResMut<Captured>| {
            captured
                .0
                .extend(lines.read().map(|line| line.line.clone()));
        },
    );
    app.update();

    info!("an ordinary info line, not for the console");
    warn!("a warning from elsewhere");
    for command in [CellCommand::Speed(2.0), CellCommand::Speed(16.0)] {
        app.world_mut().write_message(CommandRequest {
            command,
            via: Via::Script,
        });
    }
    // The buffer is flushed in an unordered set of `Update`: two frames
    // see every line out, and a third shows that none comes twice.
    for _ in 0..3 {
        app.update();
    }

    let lines = &app.world().resource::<Captured>().0;
    assert!(lines.iter().all(|line| !line.contains('\0')), "{lines:?}");
    let ends = [
        "a warning from elsewhere",
        "script: speed 2 -> running at 2x",
        "script: speed 16 -> speed must be between 0.25 and 8, not 16",
    ];
    assert_eq!(lines.len(), ends.len(), "{lines:?}");
    for (line, end) in lines.iter().zip(ends) {
        assert!(line.ends_with(end), "{line:?} should end with {end:?}");
    }
}
