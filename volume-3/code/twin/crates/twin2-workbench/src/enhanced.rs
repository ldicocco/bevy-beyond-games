//! The shortcuts with `bevy_enhanced_input` (Chapter 5): one context entity
//! per `Context`, one action entity per shortcut, one binding per chord,
//! all built from `Shortcuts`. An observer turns a started action into a
//! `WorkbenchAction`, the same message a menu sends.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_enhanced_input::prelude::*;

use crate::actions::WorkbenchAction;
use crate::shortcuts::{Chord, Context, SHORTCUTS, Shortcuts};
use crate::view::View;

// ANCHOR: focus
/// Who has the keyboard: the tab the user last clicked into, and whether
/// egui wants the keys (a text field, an open menu).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyFocus {
    pub tab: Option<View>,
    pub typing: bool,
}

impl KeyFocus {
    pub fn is_active(&self, context: Context) -> bool {
        match context {
            Context::Workbench => true,
            Context::Operator => !self.typing,
            Context::Scene => !self.typing && self.tab == Some(View::Scene),
            Context::Table => !self.typing && self.tab == Some(View::Stations),
        }
    }
}
// ANCHOR_END: focus

#[derive(Component)]
pub struct KeyContext(pub Context);

#[derive(InputAction)]
#[action_output(bool)]
pub struct Shortcut;

#[derive(Component)]
pub struct ShortcutIndex(pub usize);

pub struct EnhancedShortcutsPlugin;

impl Plugin for EnhancedShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EnhancedInputPlugin)
            .add_input_context::<KeyContext>()
            .init_resource::<KeyFocus>()
            .init_resource::<Shortcuts>()
            .add_systems(
                PreUpdate,
                (follow_egui, rebuild_contexts, follow_focus)
                    .chain()
                    .before(EnhancedInputSystems::Prepare),
            )
            .add_observer(on_start);
    }
}

/// egui decided in the last frame's pass whether it wants the keyboard.
fn follow_egui(wants: Option<Res<EguiWantsInput>>, mut focus: ResMut<KeyFocus>) {
    let typing = wants.is_some_and(|w| w.wants_any_keyboard_input());
    if focus.typing != typing {
        focus.typing = typing;
    }
}

/// Builds the contexts, actions and bindings from `Shortcuts`, at start and
/// whenever the shortcuts change.
fn rebuild_contexts(
    mut commands: Commands,
    shortcuts: Res<Shortcuts>,
    contexts: Query<Entity, With<KeyContext>>,
) {
    if !shortcuts.is_changed() {
        return;
    }
    for entity in &contexts {
        commands.entity(entity).despawn();
    }
    for context in Context::ALL {
        let parent = commands
            .spawn((
                KeyContext(context),
                ContextPriority::<KeyContext>::new(context.priority()),
            ))
            .id();
        for (index, (spec, chords)) in SHORTCUTS.iter().zip(&shortcuts.0).enumerate() {
            if spec.context != context {
                continue;
            }
            let action = commands
                .spawn((
                    ActionOf::<KeyContext>::new(parent),
                    Action::<Shortcut>::new(),
                    ShortcutIndex(index),
                    ActionSettings {
                        // Ctrl+S takes the S away from contexts after it.
                        consume_input: true,
                        require_reset: true,
                        ..default()
                    },
                ))
                .id();
            for chord in chords {
                commands.spawn((BindingOf(action), binding(*chord)));
            }
        }
    }
}

fn binding(chord: Chord) -> Binding {
    let mut mod_keys = ModKeys::empty();
    if chord.mods.primary {
        mod_keys |= if cfg!(target_os = "macos") {
            ModKeys::SUPER
        } else {
            ModKeys::CONTROL
        };
    }
    if chord.mods.shift {
        mod_keys |= ModKeys::SHIFT;
    }
    Binding::Keyboard {
        key: chord.key,
        mod_keys,
    }
}

fn follow_focus(
    mut commands: Commands,
    focus: Res<KeyFocus>,
    contexts: Query<(Entity, &KeyContext, &ContextActivity<KeyContext>)>,
) {
    for (entity, context, activity) in &contexts {
        let active = focus.is_active(context.0);
        if **activity != active {
            commands
                .entity(entity)
                .insert(ContextActivity::<KeyContext>::new(active));
        }
    }
}

// ANCHOR: on_start
/// A shortcut runs its action once, when its action starts, and only in the
/// frame its key went down (Chapter 5: the crates read the state of keys,
/// so a key left held after a chord must not count).
fn on_start(
    start: On<Start<Shortcut>>,
    actions: Query<&ShortcutIndex>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    mut requests: MessageWriter<WorkbenchAction>,
) {
    let Ok(index) = actions.get(start.action) else {
        return;
    };
    let pressed = shortcuts.0[index.0]
        .iter()
        .any(|chord| chord.is_held(&keys) && keys.just_pressed(chord.key));
    if pressed {
        requests.write(SHORTCUTS[index.0].action);
    }
}
// ANCHOR_END: on_start
