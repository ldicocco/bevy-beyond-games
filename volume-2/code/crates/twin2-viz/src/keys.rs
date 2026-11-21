//! The keys of Volume 1's twin: Space pauses, S saves and L loads a
//! scenario, Escape deselects. A plugin of their own, so that an application
//! that maps its commands to input actions (Volume 3) can leave them out.

use bevy::prelude::*;
use twin2_core::prelude::*;

use crate::dashboard::toggled;
use crate::selection::SelectedStation;

/// Space pauses, S saves and L loads a scenario, Escape deselects; an
/// application that maps its own input leaves this plugin out.
pub struct TwinKeysPlugin;

impl Plugin for TwinKeysPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SelectedStation>().add_systems(
            Update,
            (
                (keyboard_pause, keyboard_scenarios).run_if(in_state(AppState::Ready)),
                deselect_on_escape,
            ),
        );
    }
}

/// Space toggles pause, just like the button.
fn keyboard_pause(
    keys: Res<ButtonInput<KeyCode>>,
    mut run_state: Single<&mut RunState>,
) {
    if keys.just_pressed(KeyCode::Space) {
        **run_state = toggled(**run_state);
    }
}

/// S saves and L loads the newest scenario, just like the buttons.
fn keyboard_scenarios(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::KeyS) {
        commands.trigger(SaveScenario::default());
    }
    if keys.just_pressed(KeyCode::KeyL) {
        commands.trigger(LoadScenario::default());
    }
}

fn deselect_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    mut selected: ResMut<SelectedStation>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        selected.0 = None;
    }
}
