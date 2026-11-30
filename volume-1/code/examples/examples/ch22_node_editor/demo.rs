//! A virtual pointer that plays a short scripted demo at startup.
//!
//! `bevy_picking` does not care where pointer input comes from: the mouse, a
//! touch screen or, as here, a `PointerId::Custom` driven by `PointerInput`
//! messages. The same technique drives automated UI tests.

use bevy::asset::uuid::Uuid;
use bevy::camera::NormalizedRenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::picking::PickingSystems;
use bevy::picking::pointer::{
    Location, PointerAction, PointerButton, PointerId, PointerInput, PointerLocation,
};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DemoState>()
            .add_systems(Startup, spawn_demo_pointer)
            // Pointer input is produced in `First`, like the built-in mouse input.
            .add_systems(First, play_script.in_set(PickingSystems::Input))
            .add_systems(Update, draw_demo_pointer);
    }
}

// ANCHOR: script
const DEMO_POINTER: PointerId = PointerId::Custom(Uuid::from_u128(0x22));

enum Action {
    /// Glide to the entity with this `Name` (plus an offset in world units)
    /// over the given number of seconds.
    GlideTo(&'static str, Vec2, f32),
    Press,
    Release,
    /// Move off the canvas, so that hovered entities receive `PointerOut`.
    Leave,
    /// Despawn the virtual pointer.
    Finish,
}

/// (time in seconds, action): drag a wire from Constant C into Multiply,
/// then click Multiply to select it and hover over Display.
const SCRIPT: &[(f32, Action)] = &[
    (0.3, Action::GlideTo("Constant C/out", Vec2::ZERO, 0.2)),
    (0.6, Action::Press),
    (0.65, Action::GlideTo("Multiply/in 1", Vec2::ZERO, 1.0)),
    (1.75, Action::Release),
    (2.0, Action::GlideTo("Multiply", vec2(0.0, -30.0), 0.3)),
    (2.4, Action::Press),
    (2.45, Action::Release),
    (2.7, Action::GlideTo("Display", vec2(40.0, 34.0), 0.3)),
    (3.6, Action::Leave),
    (3.7, Action::Finish),
];
// ANCHOR_END: script

#[derive(Resource, Default)]
struct DemoState {
    next: usize,
    position: Option<Vec2>,
    /// An ongoing glide: (from, target name, offset, start time, duration).
    glide: Option<(Vec2, &'static str, Vec2, f32, f32)>,
}

fn spawn_demo_pointer(mut commands: Commands) {
    // `PointerId` requires `PointerLocation` and the other pointer components.
    commands.spawn((DEMO_POINTER, Name::new("Demo pointer")));
}

/// What the player needs to find named entities on screen.
#[derive(SystemParam)]
struct ScreenView<'w, 's> {
    window: Single<'w, 's, Entity, With<PrimaryWindow>>,
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform)>,
    targets: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
}

// ANCHOR: play_script
fn play_script(
    mut state: ResMut<DemoState>,
    time: Res<Time>,
    screen: ScreenView,
    pointers: Query<(Entity, &PointerId)>,
    mut input: MessageWriter<PointerInput>,
    mut commands: Commands,
) {
    let ScreenView {
        window,
        camera,
        targets,
    } = screen;
    let now = time.elapsed_secs();
    let (camera, camera_transform) = *camera;
    // The virtual pointer lives on the primary window, like the mouse.
    let window = WindowRef::Primary.normalize(Some(*window)).unwrap();
    let target = NormalizedRenderTarget::Window(window);
    // Where is the named entity on screen (in window pixels)?
    let screen_position = |name: &str, offset: Vec2| {
        let (_, transform) = targets.iter().find(|(n, _)| n.as_str() == name)?;
        let world = transform.translation() + offset.extend(0.0);
        camera.world_to_viewport(camera_transform, world).ok()
    };

    // Continue an ongoing glide: one `Move` per frame.
    let mut moves = Vec::new();
    if let Some((from, name, offset, start, duration)) = state.glide
        && let Some(goal) = screen_position(name, offset)
    {
        let t = ((now - start) / duration).clamp(0.0, 1.0);
        moves.push(from.lerp(goal, t * t * (3.0 - 2.0 * t)));
        if t >= 1.0 {
            state.glide = None;
        }
    }

    // Start the actions that are due.
    let mut buttons = Vec::new();
    while let Some((at, action)) = SCRIPT.get(state.next)
        && now >= *at
    {
        state.next += 1;
        let position = state.position.unwrap_or(vec2(640.0, 680.0));
        match action {
            Action::GlideTo(name, offset, duration) => {
                moves.push(position);
                state.glide = Some((position, name, *offset, now, *duration));
            }
            Action::Press => buttons.push(PointerAction::Press(PointerButton::Primary)),
            Action::Release => {
                buttons.push(PointerAction::Release(PointerButton::Primary))
            }
            Action::Leave => moves.push(vec2(-100.0, -100.0)),
            Action::Finish => {
                for (entity, id) in &pointers {
                    if *id == DEMO_POINTER {
                        commands.entity(entity).despawn();
                    }
                }
            }
        }
    }

    // Emit the pointer input messages, exactly as the mouse input plugin does.
    for position in moves {
        let delta = position - state.position.unwrap_or(position);
        state.position = Some(position);
        let location = Location {
            target: target.clone(),
            position,
        };
        let action = PointerAction::Move { delta };
        input.write(PointerInput::new(DEMO_POINTER, location, action));
    }
    for action in buttons {
        let location = Location {
            target: target.clone(),
            position: state.position.unwrap_or_default(),
        };
        input.write(PointerInput::new(DEMO_POINTER, location, action));
    }
}
// ANCHOR_END: play_script

/// Draws the virtual pointer as an arrow, so you can see what it does.
fn draw_demo_pointer(
    pointers: Query<(&PointerId, &PointerLocation)>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut gizmos: Gizmos,
) {
    let (camera, camera_transform) = *camera;
    for (id, pointer) in &pointers {
        let Some(location) = pointer.location() else {
            continue;
        };
        if *id != DEMO_POINTER {
            continue;
        }
        let Ok(tip) = camera.viewport_to_world_2d(camera_transform, location.position)
        else {
            continue;
        };
        let arrow = [
            vec2(0.0, 0.0),
            vec2(0.0, -22.0),
            vec2(6.0, -16.0),
            vec2(15.0, -15.0),
        ];
        gizmos.lineloop_2d(arrow.map(|p| tip + p), Color::WHITE);
    }
}
