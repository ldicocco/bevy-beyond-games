//! Selecting machines: a click selects one, Ctrl (or Cmd) and a click
//! toggles one, a rectangle dragged with Shift selects several, and Escape
//! or a click on the background clears the selection.

use bevy::camera::primitives::Aabb;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::bounds::{machine_bounds, screen_rect};
use crate::highlight::{Machine, Selected};

/// A press and release farther apart than this, in logical pixels, is a
/// drag (the camera orbits), not a click.
pub const CLICK_SLOP: f32 = 4.0;

/// Where the primary button last went down, to tell a click from a drag.
#[derive(Resource, Default)]
struct PressedAt(Option<Vec2>);

fn remember_press(press: On<PointerPress>, mut at: ResMut<PressedAt>) {
    if press.button == PointerButton::Primary {
        at.0 = Some(press.pointer.position);
    }
}

fn toggles(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ])
}

fn boxes(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

/// A click that counts: the primary button, released near where it went
/// down, without Shift (which drags a selection box).
fn is_plain_click(
    click: &PointerClick,
    at: &PressedAt,
    keys: &ButtonInput<KeyCode>,
) -> bool {
    click.button == PointerButton::Primary
        && !boxes(keys)
        && at
            .0
            .is_some_and(|down| down.distance(click.pointer.position) <= CLICK_SLOP)
}

// ANCHOR: click
/// A click lands on the part that was hit and bubbles up the hierarchy
/// (Volume 1, Chapter 22). The machine answers for its parts and stops it.
fn click_machine(
    mut click: On<PointerClick>,
    machines: Query<Has<Selected>, With<Machine>>,
    selection: Query<Entity, With<Selected>>,
    keys: Res<ButtonInput<KeyCode>>,
    pressed_at: Res<PressedAt>,
    mut commands: Commands,
) {
    let Ok(was_selected) = machines.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if !is_plain_click(&click, &pressed_at, &keys) {
        return;
    }
    if toggles(&keys) {
        if was_selected {
            commands.entity(click.entity).remove::<Selected>();
        } else {
            commands.entity(click.entity).insert(Selected);
        }
        return;
    }
    for entity in &selection {
        if entity != click.entity {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(click.entity).insert(Selected);
}

/// Where no backend reports a hit, the window does, behind everything
/// else: a click there clears the selection.
fn click_background(
    click: On<PointerClick>,
    windows: Query<(), With<Window>>,
    selection: Query<Entity, With<Selected>>,
    keys: Res<ButtonInput<KeyCode>>,
    pressed_at: Res<PressedAt>,
    mut commands: Commands,
) {
    if windows.contains(click.entity)
        && is_plain_click(&click, &pressed_at, &keys)
        && !toggles(&keys)
    {
        for entity in &selection {
            commands.entity(entity).remove::<Selected>();
        }
    }
}
// ANCHOR_END: click

fn clear_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    selection: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::Escape) {
        for entity in &selection {
            commands.entity(entity).remove::<Selected>();
        }
    }
}

// ANCHOR: box_mode
/// How a dragged rectangle selects, as in CAD tools: dragged from left to
/// right, it selects what lies entirely inside (a window); dragged from
/// right to left, what it touches (a crossing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMode {
    Window,
    Crossing,
}

impl BoxMode {
    pub fn of_drag(start: Vec2, end: Vec2) -> Self {
        if end.x >= start.x {
            BoxMode::Window
        } else {
            BoxMode::Crossing
        }
    }
}

/// Whether the dragged rectangle selects a machine whose box covers
/// `target` on the screen. A crossing tests the rectangle around the
/// projected box, so it may take a machine whose shape the drag only
/// passes near.
pub fn box_selects(drag: Rect, mode: BoxMode, target: Rect) -> bool {
    match mode {
        BoxMode::Window => drag.contains(target.min) && drag.contains(target.max),
        BoxMode::Crossing => !drag.intersect(target).is_empty(),
    }
}
// ANCHOR_END: box_mode

/// The rectangle being dragged, in logical pixels of the window.
#[derive(Resource, Default, Debug)]
pub struct SelectionBox {
    pub start: Option<Vec2>,
    pub end: Vec2,
}

impl SelectionBox {
    pub fn rect(&self) -> Option<(Rect, BoxMode)> {
        let start = self.start?;
        Some((
            Rect::from_corners(start, self.end),
            BoxMode::of_drag(start, self.end),
        ))
    }
}

// ANCHOR: drag_box
/// Shift and the primary button drag a rectangle; on release, every
/// machine it selects is selected, in addition to the selection with
/// Ctrl or Cmd, in its place without. Hidden machines count too: the test
/// is on the screen, not on what the pointer could hit.
fn drag_box(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    machines: Query<(Entity, &GlobalTransform), With<Machine>>,
    selection: Query<Entity, With<Selected>>,
    children: Query<&Children>,
    parts: Query<(&GlobalTransform, &Aabb)>,
    mut drag: ResMut<SelectionBox>,
    mut commands: Commands,
) {
    let cursor = window.cursor_position();
    if buttons.just_pressed(MouseButton::Left)
        && boxes(&keys)
        && let Some(at) = cursor
    {
        drag.start = Some(at);
        drag.end = at;
    }
    if let Some(at) = cursor
        && drag.start.is_some()
    {
        drag.end = at;
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some((rect, mode)) = drag.rect() else {
        return;
    };
    drag.start = None;
    if !toggles(&keys) {
        for entity in &selection {
            commands.entity(entity).remove::<Selected>();
        }
    }
    let (camera, camera_transform) = *camera;
    for (machine, transform) in &machines {
        let hit = machine_bounds(machine, transform, &children, &parts)
            .and_then(|bounds| screen_rect(camera, camera_transform, transform, bounds))
            .is_some_and(|target| box_selects(rect, mode, target));
        if hit {
            commands.entity(machine).insert(Selected);
        }
    }
}
// ANCHOR_END: drag_box

/// The rectangle on screen: blue for a window, green for a crossing.
#[derive(Component)]
struct BoxOverlay;

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        BoxOverlay,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(px(1)),
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn show_overlay(
    drag: Res<SelectionBox>,
    overlay: Single<
        (&mut Node, &mut BorderColor, &mut BackgroundColor),
        With<BoxOverlay>,
    >,
) {
    if !drag.is_changed() {
        return;
    }
    let (mut node, mut border, mut background) = overlay.into_inner();
    let Some((rect, mode)) = drag.rect() else {
        node.display = Display::None;
        return;
    };
    let color = match mode {
        BoxMode::Window => Color::srgb(0.25, 0.55, 1.0),
        BoxMode::Crossing => Color::srgb(0.25, 0.80, 0.40),
    };
    node.display = Display::Flex;
    node.left = px(rect.min.x);
    node.top = px(rect.min.y);
    node.width = px(rect.width());
    node.height = px(rect.height());
    *border = BorderColor::all(color);
    *background = BackgroundColor(color.with_alpha(0.12));
}

pub struct SelectPlugin;

impl Plugin for SelectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PressedAt>()
            .init_resource::<SelectionBox>()
            .add_observer(remember_press)
            .add_observer(click_machine)
            .add_observer(click_background)
            .add_systems(Startup, spawn_overlay)
            .add_systems(Update, (clear_on_escape, drag_box, show_overlay).chain());
    }
}
