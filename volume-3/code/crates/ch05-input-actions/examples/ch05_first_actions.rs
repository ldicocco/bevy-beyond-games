// harness: headless
//! One action, Pause on the Space key, in both input crates: leafwing-input-manager
//! keeps its state in a component that a system polls; bevy_enhanced_input
//! reports it to observers. The same simulated key presses drive both.
//!
//! Demonstrates: `Actionlike`, `InputMap`, `ActionState`; an input context,
//! `InputAction`, `Action`, `Bindings` in BSN, `Start`/`Fire`/`Complete`
//! observers; key presses sent as `KeyboardInput` messages.
//!
//! Run with: `cargo run -p ch05-input-actions --example ch05_first_actions`

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::scene::ScenePlugin;
use bevy_enhanced_input::prelude::*;
// Both preludes export an `ActionState`: leafwing's component, and an old
// name of bevy_enhanced_input's `TriggerState`. Naming one wins over globs.
use leafwing_input_manager::prelude::{ActionState, *};

// ANCHOR: leafwing_action
/// leafwing-input-manager: the actions are the variants of an enum.
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
enum OperatorAction {
    Pause,
}
// ANCHOR_END: leafwing_action

// ANCHOR: enhanced_action
/// bevy_enhanced_input: a context is an ordinary component...
#[derive(Component, Default, Clone)]
struct Operator;

/// ...and each action is a type of its own, with the type of its value.
#[derive(InputAction)]
#[action_output(bool)]
struct Pause;
// ANCHOR_END: enhanced_action

/// What happened in the current frame, printed at its end.
#[derive(Resource, Default)]
struct Report {
    leafwing: Vec<&'static str>,
    enhanced: Vec<&'static str>,
}

fn main() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        InputPlugin,
        AssetPlugin::default(),
        ScenePlugin,
    ))
    .init_resource::<Report>();

    // ANCHOR: leafwing_setup
    app.add_plugins(InputManagerPlugin::<OperatorAction>::default())
        .add_systems(Startup, spawn_leafwing)
        .add_systems(Update, poll_leafwing);
    // ANCHOR_END: leafwing_setup

    // ANCHOR: enhanced_setup
    app.add_plugins(EnhancedInputPlugin)
        .add_input_context::<Operator>()
        .add_systems(Startup, spawn_enhanced)
        .add_observer(on_start)
        .add_observer(on_fire)
        .add_observer(on_complete);
    // ANCHOR_END: enhanced_setup

    // `finish` runs the plugins' `finish`, where bevy_enhanced_input sets up
    // the systems of the registered contexts; `App::run` would call it.
    app.finish();
    app.cleanup();

    app.update(); // Startup: spawn the context and the map.
    app.add_systems(Last, print_report);
    let script = [
        (Some(ButtonState::Pressed), "Space pressed"),
        (None, "Space held"),
        (Some(ButtonState::Released), "Space released"),
        (None, "nothing"),
    ];
    for (frame, (key, what)) in script.into_iter().enumerate() {
        if let Some(state) = key {
            send_key(app.world_mut(), KeyCode::Space, state);
        }
        println!("frame {}: {what}", frame + 1);
        app.update();
    }
}

// ANCHOR: send_key
/// What the window backend sends when a key goes down or up. Bevy's
/// `InputPlugin` turns these messages into `ButtonInput<KeyCode>` in
/// `PreUpdate`, which both input crates read.
fn send_key(world: &mut World, key_code: KeyCode, state: ButtonState) {
    world.write_message(KeyboardInput {
        key_code,
        logical_key: Key::Space,
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}
// ANCHOR_END: send_key

// ANCHOR: leafwing_spawn
/// The bindings are a component; `ActionState` is added with it.
fn spawn_leafwing(mut commands: Commands) {
    commands.spawn(InputMap::new([(OperatorAction::Pause, KeyCode::Space)]));
}

/// A system asks the state, as it would ask `ButtonInput<KeyCode>`.
fn poll_leafwing(
    actions: Single<&ActionState<OperatorAction>>,
    mut report: ResMut<Report>,
) {
    if actions.just_pressed(&OperatorAction::Pause) {
        report.leafwing.push("just_pressed");
    } else if actions.pressed(&OperatorAction::Pause) {
        report.leafwing.push("pressed");
    }
    if actions.just_released(&OperatorAction::Pause) {
        report.leafwing.push("just_released");
    }
}
// ANCHOR_END: leafwing_spawn

// ANCHOR: enhanced_spawn
/// The context entity, its action and the action's binding: three entities
/// linked by relationships, written in BSN.
fn spawn_enhanced(mut commands: Commands) {
    commands.spawn_scene(bsn! {
        Operator
        Actions<Operator> [
            Action::<Pause>::new()
            Bindings [
                Binding(KeyCode::Space)
            ]
        ]
    });
}

/// Observers run when the action changes state, targeted at the context.
fn on_start(_start: On<Start<Pause>>, mut report: ResMut<Report>) {
    report.enhanced.push("Start");
}
// ANCHOR_END: enhanced_spawn

fn on_fire(_fire: On<Fire<Pause>>, mut report: ResMut<Report>) {
    report.enhanced.push("Fire");
}

fn on_complete(_complete: On<Complete<Pause>>, mut report: ResMut<Report>) {
    report.enhanced.push("Complete");
}

fn print_report(mut report: ResMut<Report>) {
    let show = |events: &[&str]| {
        if events.is_empty() {
            "-".to_owned()
        } else {
            events.join(", ")
        }
    };
    println!("  leafwing-input-manager: {}", show(&report.leafwing));
    println!("  bevy_enhanced_input:    {}", show(&report.enhanced));
    *report = Report::default();
}
