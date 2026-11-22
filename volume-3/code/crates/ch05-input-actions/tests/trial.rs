//! The trial's results as tests, and mocked actions in both crates.

use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy_enhanced_input::prelude::{ActionMock, TriggerState};
use ch02_workbench::cell::{Alarm, AlarmKind, Alarms, CellPlugin, Selected, Station};
use ch05_input_actions::ShortcutCorePlugin;
use ch05_input_actions::command::{
    Acknowledged, CellCommand, CommandLog, CommandRequest, RunControl, SPEEDS, Via,
};
use ch05_input_actions::enhanced::ShortcutIndex;
use ch05_input_actions::focus::KeyFocus;
use ch05_input_actions::leafwing::ShortcutAction;
use ch05_input_actions::rebind::{Capture, Rebind, RebindPlugin};
use ch05_input_actions::shortcuts::{Chord, Mods, SHORTCUTS, Shortcuts};
use ch05_input_actions::trial::{
    InputCrate, run, scenarios, send_key, summary, trial_app,
};
use leafwing_input_manager::plugin::InputManagerSystem;
use leafwing_input_manager::prelude::ActionState;

use CellCommand as C;

fn result(input: InputCrate, name: &str, require_press: bool) -> Vec<CellCommand> {
    let scenario = scenarios().into_iter().find(|s| s.name == name).unwrap();
    run(input, &scenario, require_press)
}

const BOTH: [InputCrate; 2] = [InputCrate::Enhanced, InputCrate::Leafwing];

#[test]
fn space_pauses_unless_a_field_has_the_keyboard() {
    for input in BOTH {
        assert_eq!(result(input, "Space", true), [C::TogglePause]);
        assert_eq!(result(input, "Space, typing in a field", true), []);
        assert_eq!(
            result(input, "Primary+S, typing in a field", true),
            [C::SaveAlarms]
        );
    }
}

// ANCHOR: primary_s_test
#[test]
fn primary_s_saves_without_side_view() {
    for input in BOTH {
        assert_eq!(result(input, "Primary+S, scene", true), [C::SaveAlarms]);
        assert_eq!(
            result(input, "Primary+Shift+S, scene", true),
            [C::SaveAlarmsAs]
        );
        assert_eq!(
            result(input, "Primary+S, Primary up first", true),
            [C::SaveAlarms]
        );
    }
    // leafwing resolves clashes within one input map only.
    assert_eq!(
        result(InputCrate::LeafwingPerContext, "Primary+S, scene", true),
        [C::SaveAlarms, C::SideView]
    );
}
// ANCHOR_END: primary_s_test

#[test]
fn both_crates_read_key_states_not_key_presses() {
    for input in BOTH {
        assert_eq!(
            result(input, "Primary+S, Primary up first", false),
            [C::SaveAlarms, C::SideView]
        );
    }
}

#[test]
fn the_focused_tab_decides_what_primary_c_does() {
    for input in BOTH {
        assert_eq!(result(input, "Primary+C, table", true), [C::CopyRows]);
        assert_eq!(result(input, "Primary+C, scene", true), []);
    }
}

#[test]
fn a_held_step_key_repeats() {
    for input in BOTH {
        assert_eq!(result(input, "Period held for 1 s", true), [C::Step; 8]);
    }
}

#[test]
fn a_modal_dialog_takes_every_key() {
    for input in BOTH {
        assert_eq!(
            result(input, "Space, Enter, dialog open", true),
            [C::Confirm]
        );
    }
}

#[test]
fn a_rebound_key_counts_from_its_next_press() {
    // bevy_enhanced_input's `require_reset` waits for the release...
    let name = "Pause rebound to held P";
    assert_eq!(result(InputCrate::Enhanced, name, false), [C::TogglePause]);
    // ...leafwing starts the action at once, unless a press is required.
    assert_eq!(
        result(InputCrate::Leafwing, name, false),
        [C::TogglePause; 2]
    );
    assert_eq!(result(InputCrate::Leafwing, name, true), [C::TogglePause]);
}

fn pause_index() -> usize {
    SHORTCUTS.iter().position(|s| s.id == "pause").unwrap()
}

// ANCHOR: mock_enhanced
#[test]
fn a_mocked_action_runs_its_command_in_bevy_enhanced_input() {
    let mut app = trial_app(InputCrate::Enhanced, true);
    let world = app.world_mut();
    let pause = world
        .query::<(Entity, &ShortcutIndex)>()
        .iter(world)
        .find(|(_, index)| index.0 == pause_index())
        .map(|(entity, _)| entity)
        .unwrap();
    // The action fires for one evaluation, without any key.
    world
        .entity_mut(pause)
        .insert(ActionMock::once(TriggerState::Fired, true));
    app.update();

    assert!(app.world().resource::<RunControl>().paused);
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log[0].1.via, Via::Script);
}
// ANCHOR_END: mock_enhanced

// ANCHOR: mock_leafwing
/// Presses the pause action once, after leafwing has read the keys and
/// before the adapter reads the actions.
fn press_pause(
    mut states: Query<&mut ActionState<ShortcutAction>>,
    mut done: Local<bool>,
) {
    if !*done {
        *done = true;
        for mut state in &mut states {
            state.press(&ShortcutAction(pause_index()));
        }
    }
}

#[test]
fn a_pressed_action_runs_its_command_in_leafwing() {
    let mut app = trial_app(InputCrate::Leafwing, true);
    app.add_systems(
        PreUpdate,
        press_pause.in_set(InputManagerSystem::ManualControl),
    );
    app.update();

    assert!(app.world().resource::<RunControl>().paused);
    let log = &app.world().resource::<CommandLog>().0;
    assert_eq!(log[0].1.via, Via::Script);
}
// ANCHOR_END: mock_leafwing

#[test]
fn the_summary_counts_repeats_in_a_row() {
    assert_eq!(summary(&[]), "-");
    let commands = [C::Step, C::Step, C::Step, C::TogglePause, C::Step];
    assert_eq!(summary(&commands), "Step x3, Pause, Step");
}

/// Sends requests as a script would, all in one frame, and runs it.
fn request(app: &mut App, commands: &[CellCommand]) {
    for &command in commands {
        app.world_mut().write_message(CommandRequest {
            command,
            via: Via::Script,
        });
    }
    app.update();
}

#[test]
fn the_speed_stops_at_both_ends_and_the_clock_follows() {
    let mut app = trial_app(InputCrate::Enhanced, true);
    request(&mut app, &[C::Faster; 6]);
    assert_eq!(app.world().resource::<RunControl>().speed, SPEEDS.len() - 1);
    let speed = app.world().resource::<Time<Virtual>>().relative_speed();
    assert_eq!(speed, 8.0);
    request(&mut app, &[C::Slower; 9]);
    assert_eq!(app.world().resource::<RunControl>().speed, 0);
    let speed = app.world().resource::<Time<Virtual>>().relative_speed();
    assert_eq!(speed, 0.25);
}

#[test]
fn next_and_previous_go_round_the_stations_in_order() {
    let mut app = trial_app(InputCrate::Enhanced, true);
    let world = app.world_mut();
    let mut order: Vec<(usize, Entity)> = world
        .query::<(Entity, &Station)>()
        .iter(world)
        .map(|(entity, station)| (station.index, entity))
        .collect();
    order.sort();
    let order: Vec<Entity> = order.into_iter().map(|(_, entity)| entity).collect();
    let selected = |app: &App| app.world().resource::<Selected>().0;
    let start = selected(&app).unwrap();
    let at = order.iter().position(|e| *e == start).unwrap();
    let n = order.len();

    request(&mut app, &[C::SelectNext]);
    assert_eq!(selected(&app), Some(order[(at + 1) % n]));
    request(&mut app, &vec![C::SelectNext; n - 1]);
    assert_eq!(selected(&app), Some(start));
    request(&mut app, &[C::SelectPrevious]);
    assert_eq!(selected(&app), Some(order[(at + n - 1) % n]));
    // With nothing selected, Previous starts from the last station.
    app.world_mut().resource_mut::<Selected>().0 = None;
    request(&mut app, &[C::SelectPrevious]);
    assert_eq!(selected(&app), order.last().copied());
}

#[test]
fn acknowledge_takes_the_oldest_alarm_nobody_has_acknowledged() {
    let mut app = trial_app(InputCrate::Enhanced, true);
    let alarm = |source: &str| Alarm {
        at_s: 0.0,
        source: source.to_owned(),
        unit: "",
        kind: AlarmKind::Down,
        active: true,
    };
    let mut alarms = app.world_mut().resource_mut::<Alarms>();
    alarms.0.push(alarm("ST10"));
    alarms.0.push(alarm("ST20"));
    request(&mut app, &[C::Acknowledge; 3]);
    // Two alarms, unless the cell raised one of its own in that frame.
    let raised = app.world().resource::<Alarms>().0.len();
    let expected: Vec<usize> = (0..raised.min(3)).collect();
    assert_eq!(app.world().resource::<Acknowledged>().0, expected);
}

/// The cell, the shortcuts and the rebinding dialog, without an input crate.
fn rebind_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin))
        .add_plugins((CellPlugin, ShortcutCorePlugin))
        .add_plugins(RebindPlugin { saved: false });
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn index(id: &str) -> usize {
    SHORTCUTS.iter().position(|s| s.id == id).unwrap()
}

/// Starts capturing a new chord for a shortcut, as Change... does.
fn change(app: &mut App, id: &str) {
    app.world_mut().resource_mut::<Rebind>().capture = Some(Capture {
        index: index(id),
        conflict: None,
    });
    app.update();
}

fn press(app: &mut App, key: KeyCode) {
    send_key(app.world_mut(), key, ButtonState::Pressed);
    app.update();
}

fn chords(app: &App, id: &str) -> Vec<Chord> {
    app.world()
        .resource::<Shortcuts>()
        .chords(index(id))
        .to_vec()
}

#[test]
fn a_free_chord_is_taken_at_once_and_capturing_is_modal_until_then() {
    let mut app = rebind_app();
    change(&mut app, "frame");
    assert!(app.world().resource::<KeyFocus>().modal);
    // Modifiers alone, Enter and Esc are no chord.
    for key in [KeyCode::ShiftLeft, KeyCode::Enter, KeyCode::Escape] {
        press(&mut app, key);
    }
    assert!(app.world().resource::<Rebind>().capture.is_some());
    press(&mut app, KeyCode::KeyG);
    let shift_g = Chord {
        key: KeyCode::KeyG,
        mods: Mods {
            shift: true,
            ..default()
        },
    };
    assert_eq!(chords(&app, "frame"), [shift_g]);
    assert!(app.world().resource::<Rebind>().capture.is_none());
    assert!(!app.world().resource::<KeyFocus>().modal);
}

#[test]
fn a_taken_chord_waits_and_confirm_moves_it() {
    let mut app = rebind_app();
    change(&mut app, "step");
    press(&mut app, KeyCode::KeyS);
    let s = Chord::key(KeyCode::KeyS);
    let capture = app.world().resource::<Rebind>().capture.unwrap();
    assert_eq!(capture.conflict, Some((s, index("side-view"))));
    // Nothing changes until the user decides.
    assert_eq!(
        chords(&app, "step"),
        Shortcuts::default().chords(index("step"))
    );
    assert_eq!(chords(&app, "side-view"), [s]);

    request(&mut app, &[C::Confirm]);
    assert_eq!(chords(&app, "step"), [s]);
    assert_eq!(chords(&app, "side-view"), []);
    assert!(app.world().resource::<Rebind>().capture.is_none());
}

#[test]
fn cancel_keeps_both_shortcuts_as_they_were() {
    let mut app = rebind_app();
    request(&mut app, &[C::ShowShortcuts]);
    assert!(app.world().resource::<Rebind>().open);
    change(&mut app, "step");
    press(&mut app, KeyCode::KeyS);
    request(&mut app, &[C::Cancel]);
    assert_eq!(*app.world().resource::<Shortcuts>(), Shortcuts::default());
    assert!(app.world().resource::<Rebind>().capture.is_none());
    assert!(app.world().resource::<Rebind>().open);
}
