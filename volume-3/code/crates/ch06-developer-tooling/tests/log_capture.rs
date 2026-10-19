//! `bevy_console`'s own log capture, measured. A test binary of its own,
//! because the log subscriber is global to the process.

use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy_console::{PrintConsoleLine, make_filtered_layer, send_log_buffer_to_console};

#[derive(Resource, Default)]
struct Captured(Vec<String>);

// ANCHOR: nul_test
#[test]
fn every_captured_line_starts_with_all_the_bytes_logged_before_it() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        LogPlugin {
            custom_layer: |app| make_filtered_layer(app, "log_capture=info".into()),
            ..default()
        },
    ))
    .add_message::<PrintConsoleLine>()
    .init_resource::<Captured>()
    // One line per frame, flushed to the console in the same frame.
    .add_systems(
        Update,
        (|mut n: Local<u32>| {
            *n += 1;
            info!("line {}", *n);
        })
        .before(send_log_buffer_to_console),
    )
    .add_systems(
        Last,
        |mut lines: MessageReader<PrintConsoleLine>, mut captured: ResMut<Captured>| {
            captured
                .0
                .extend(lines.read().map(|line| line.line.clone()));
        },
    );
    for _ in 0..4 {
        app.update();
    }
    let lines = &app.world().resource::<Captured>().0;
    let nuls: Vec<usize> = lines.iter().map(|l| l.matches('\0').count()).collect();
    let lengths: Vec<usize> = lines
        .iter()
        .map(|l| l.len() - l.matches('\0').count())
        .collect();
    // Each line is preceded by as many NULs as the bytes of all lines
    // before it, newlines included.
    assert_eq!(lines.len(), 4, "{lines:?}");
    for i in 0..lines.len() {
        let before: usize = lengths[..i].iter().map(|n| n + 1).sum();
        assert_eq!(
            nuls[i],
            before,
            "line {i}: {:?}",
            lines[i].replace('\0', "")
        );
    }
}
// ANCHOR_END: nul_test
