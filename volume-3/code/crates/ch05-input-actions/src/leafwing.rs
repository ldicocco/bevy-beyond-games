//! The same shortcuts with leafwing-input-manager: an `InputMap` of
//! shortcuts, and a system that polls the `ActionState` that comes with it
//! and sends command requests.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use leafwing_input_manager::plugin::InputManagerSystem;
use leafwing_input_manager::prelude::{
    ActionState, Actionlike, ButtonlikeChord, InputManagerPlugin, InputMap, ModifierKey,
};

use crate::command::CommandRequest;
use crate::focus::{FocusSystems, KeyFocus};
use crate::shortcuts::{Chord, Context, RequireKeyPress, SHORTCUTS, Shortcuts};

// ANCHOR: action
/// The action is the shortcut: an index into `SHORTCUTS`, which names the
/// command. `Actionlike` makes it a button.
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
pub struct ShortcutAction(pub usize);
// ANCHOR_END: action

/// How the shortcuts are split into input maps.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Maps {
    /// One map for all contexts: clashes between contexts are resolved.
    #[default]
    One,
    /// One map per context, like bevy_enhanced_input's context entities:
    /// leafwing resolves clashes only within a map.
    PerContext,
}

/// An entity with an `InputMap<ShortcutAction>` and the `ActionState` that
/// comes with it; with one map per context, the context it holds.
#[derive(Component)]
pub struct KeyMap(pub Option<Context>);

// ANCHOR: plugin
#[derive(Default)]
pub struct LeafwingShortcutsPlugin {
    pub maps: Maps,
}

impl Plugin for LeafwingShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputManagerPlugin::<ShortcutAction>::default())
            .insert_resource(self.maps)
            .add_systems(
                PreUpdate,
                (
                    (rebuild_maps, follow_focus)
                        .chain()
                        .after(FocusSystems)
                        .before(InputManagerSystem::Update),
                    send_requests.after(InputManagerSystem::ManualControl),
                ),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: rebuild
/// The input maps, built from `Shortcuts` at start and after every change.
fn rebuild_maps(
    mut commands: Commands,
    shortcuts: Res<Shortcuts>,
    maps: Res<Maps>,
    existing: Query<Entity, With<KeyMap>>,
) {
    if !shortcuts.is_changed() {
        return;
    }
    for entity in &existing {
        commands.entity(entity).despawn();
    }
    let groups: Vec<Option<Context>> = match *maps {
        Maps::One => vec![None],
        Maps::PerContext => Context::ALL.into_iter().map(Some).collect(),
    };
    for group in groups {
        let mut map = InputMap::<ShortcutAction>::default();
        for (index, spec, chords) in shortcuts.iter() {
            if group.is_none_or(|context| context == spec.context) {
                for chord in chords {
                    insert_chord(&mut map, ShortcutAction(index), *chord);
                }
            }
        }
        commands.spawn((KeyMap(group), map));
    }
}
// ANCHOR_END: rebuild

// ANCHOR: insert_chord
/// A plain key goes in as a `KeyCode`, a chord as a `ButtonlikeChord`. A
/// chord of a single key would never clash with a longer one: leafwing
/// compares only chords with more than one part.
fn insert_chord(
    map: &mut InputMap<ShortcutAction>,
    action: ShortcutAction,
    chord: Chord,
) {
    let mut modifiers = Vec::new();
    if chord.mods.primary {
        modifiers.push(if cfg!(target_os = "macos") {
            ModifierKey::Super
        } else {
            ModifierKey::Control
        });
    }
    if chord.mods.shift {
        modifiers.push(ModifierKey::Shift);
    }
    if chord.mods.alt {
        modifiers.push(ModifierKey::Alt);
    }
    if modifiers.is_empty() {
        map.insert(action, chord.key);
    } else {
        map.insert(action, ButtonlikeChord::new(modifiers).with(chord.key));
    }
}
// ANCHOR_END: insert_chord

// ANCHOR: follow_focus
/// The shortcuts of inactive contexts are disabled: leafwing still follows
/// their keys, but reports them as released.
fn follow_focus(
    focus: Res<KeyFocus>,
    mut maps: Query<&mut ActionState<ShortcutAction>, With<KeyMap>>,
) {
    for mut state in &mut maps {
        for action in state.keys() {
            let active = focus.is_active(SHORTCUTS[action.0].context);
            if state.action_disabled(&action) == active {
                if active {
                    state.enable_action(&action);
                } else {
                    state.disable_action(&action);
                }
            }
        }
    }
}
// ANCHOR_END: follow_focus

// ANCHOR: send_requests
/// Repeating shortcuts fire on the press, after `DELAY` and then every
/// `INTERVAL`, like `Pulse` in bevy_enhanced_input. leafwing reports how
/// long an action has been held; the repeat is ours to write.
const DELAY: Duration = Duration::from_millis(400);
const INTERVAL: Duration = Duration::from_millis(100);

fn send_requests(
    maps: Query<&ActionState<ShortcutAction>, With<KeyMap>>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    require_press: Res<RequireKeyPress>,
    mut fired: Local<HashMap<usize, u32>>,
    mut requests: MessageWriter<CommandRequest>,
) {
    for state in &maps {
        for action in state.get_pressed() {
            let index = action.0;
            if !SHORTCUTS[index].repeats {
                if state.just_pressed(&action)
                    && let Some(request) =
                        shortcuts.request(index, &keys, require_press.0)
                {
                    requests.write(request);
                }
                continue;
            }
            // How many times the shortcut should have fired by now.
            let held = state.current_duration(&action);
            let due = 1 + held.checked_sub(DELAY).map_or(0, |after| {
                1 + (after.as_millis() / INTERVAL.as_millis()) as u32
            });
            let count = fired.entry(index).or_default();
            while *count < due {
                *count += 1;
                if let Some(request) = shortcuts.request(index, &keys, false) {
                    requests.write(request);
                }
            }
        }
    }
    // A released shortcut starts counting again at its next press.
    fired.retain(|index, _| maps.iter().any(|s| s.pressed(&ShortcutAction(*index))));
}
// ANCHOR_END: send_requests
