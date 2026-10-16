//! The trial's results as tests, and mocked actions in both crates.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::{ActionMock, TriggerState};
use ch05_input_actions::command::{CellCommand, CommandLog, RunControl, Via};
use ch05_input_actions::enhanced::ShortcutIndex;
use ch05_input_actions::leafwing::ShortcutAction;
use ch05_input_actions::shortcuts::SHORTCUTS;
use ch05_input_actions::trial::{InputCrate, run, scenarios, trial_app};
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
