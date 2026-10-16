//! A detail of Bevy's `Touches` that the recognizer works around.

use bevy::input::InputPlugin;
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;

fn touch(app: &mut App, phase: TouchPhase, x: f32) {
    let window = Entity::PLACEHOLDER;
    app.world_mut().write_message(TouchInput {
        phase,
        position: Vec2::new(x, 100.0),
        window,
        force: None,
        id: 7,
    });
}

// ANCHOR: delta_test
#[test]
fn a_resting_finger_keeps_its_last_delta() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin));
    touch(&mut app, TouchPhase::Started, 100.0);
    app.update();
    touch(&mut app, TouchPhase::Moved, 110.0);
    app.update();
    let delta = |app: &App| {
        app.world()
            .resource::<Touches>()
            .get_pressed(7)
            .unwrap()
            .delta()
    };
    assert_eq!(delta(&app), Vec2::new(10.0, 0.0));
    // A frame without touch messages: the finger rests, and still reports
    // the movement of the frame before.
    app.update();
    assert_eq!(delta(&app), Vec2::new(10.0, 0.0));
}
// ANCHOR_END: delta_test
