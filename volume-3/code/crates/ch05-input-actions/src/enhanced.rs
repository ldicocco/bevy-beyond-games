//! The shortcuts with bevy_enhanced_input: one context entity per `Context`,
//! one action entity per shortcut, one binding entity per chord, all built
//! from `Shortcuts`. Observers turn the actions into command requests.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use crate::command::CommandRequest;
use crate::focus::{FocusSystems, KeyFocus};
use crate::shortcuts::{Chord, Context, RequireKeyPress, SHORTCUTS, Shortcuts};

// ANCHOR: types
/// The input context: one entity for each `Context`, with that context as
/// data. Its `ContextPriority` and `ContextActivity` are per entity.
#[derive(Component)]
pub struct KeyContext(pub Context);

/// The tool's shortcuts are data, so they share one action type...
#[derive(InputAction)]
#[action_output(bool)]
pub struct Shortcut;

/// ...and each action entity knows which entry of `SHORTCUTS` it is.
#[derive(Component)]
pub struct ShortcutIndex(pub usize);
// ANCHOR_END: types

// ANCHOR: plugin
pub struct EnhancedShortcutsPlugin;

impl Plugin for EnhancedShortcutsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EnhancedInputPlugin)
            .add_input_context::<KeyContext>()
            .add_systems(
                PreUpdate,
                (rebuild_contexts, follow_focus)
                    .chain()
                    .after(FocusSystems)
                    .before(EnhancedInputSystems::Prepare),
            )
            .add_observer(on_start)
            .add_observer(on_fire);
    }
}
// ANCHOR_END: plugin

// ANCHOR: rebuild
/// Builds the contexts, actions and bindings from `Shortcuts`, at start and
/// whenever the user changes a shortcut. Despawning a context despawns its
/// actions and their bindings, which are linked to it by relationships.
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
        for (index, spec, chords) in shortcuts.iter() {
            if spec.context != context {
                continue;
            }
            let mut action = commands.spawn((
                ActionOf::<KeyContext>::new(parent),
                Action::<Shortcut>::new(),
                ShortcutIndex(index),
                ActionSettings {
                    // Ctrl+S takes the S away from contexts evaluated later.
                    consume_input: true,
                    // A key held when the binding appears does not count
                    // until it is released.
                    require_reset: true,
                    ..default()
                },
            ));
            if spec.repeats {
                // Once on the press, after 0.4 s ten times a second. Pulse
                // counts real time, so it keeps going while the cell is
                // paused.
                action.insert(Pulse::new(0.1).with_initial_delay(0.4));
            }
            let action = action.id();
            for chord in chords {
                commands.spawn((BindingOf(action), binding(*chord)));
            }
        }
    }
}
// ANCHOR_END: rebuild

// ANCHOR: binding
/// A chord as a binding: the key, and the modifiers that must be held.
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
    if chord.mods.alt {
        mod_keys |= ModKeys::ALT;
    }
    Binding::Keyboard {
        key: chord.key,
        mod_keys,
    }
}
// ANCHOR_END: binding

// ANCHOR: follow_focus
/// Switches each context on or off with the keyboard focus. An inactive
/// context's actions read nothing and end their current state.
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
// ANCHOR_END: follow_focus

// ANCHOR: observers
/// A shortcut runs its command once, when its action starts...
fn on_start(
    start: On<Start<Shortcut>>,
    actions: Query<&ShortcutIndex>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    require_press: Res<RequireKeyPress>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if let Ok(index) = actions.get(start.action)
        && !SHORTCUTS[index.0].repeats
        && let Some(request) = shortcuts.request(index.0, &keys, require_press.0)
    {
        requests.write(request);
    }
}

/// ...or, if it repeats, every time its `Pulse` fires.
fn on_fire(
    fire: On<Fire<Shortcut>>,
    actions: Query<&ShortcutIndex>,
    shortcuts: Res<Shortcuts>,
    keys: Res<ButtonInput<KeyCode>>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if let Ok(index) = actions.get(fire.action)
        && SHORTCUTS[index.0].repeats
        && let Some(request) = shortcuts.request(index.0, &keys, false)
    {
        requests.write(request);
    }
}
// ANCHOR_END: observers
