//! Selecting machines: a click selects one, Ctrl (or Cmd) and a click
//! toggles one, a rectangle dragged with Shift selects several, and Escape
//! or a click on the background clears the selection.

use bevy::camera::primitives::Aabb;
use bevy::ecs::system::SystemParam;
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
            Self::Window
        } else {
            Self::Crossing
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
    /// The rectangle and how it selects, while a drag is in progress.
    pub fn rect(&self) -> Option<(Rect, BoxMode)> {
        let start = self.start?;
        Some((
            Rect::from_corners(start, self.end),
            BoxMode::of_drag(start, self.end),
        ))
    }
}

/// What finds each machine's footprint on the screen: the camera, the
/// machines, and the hierarchy and boxes of their parts.
#[derive(SystemParam)]
struct Footprints<'w, 's> {
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    machines: Query<'w, 's, (Entity, &'static GlobalTransform), With<Machine>>,
    children: Query<'w, 's, &'static Children>,
    parts: Query<'w, 's, (&'static GlobalTransform, &'static Aabb)>,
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
    footprints: Footprints,
    selection: Query<Entity, With<Selected>>,
    mut drag: ResMut<SelectionBox>,
    mut commands: Commands,
) {
    let Footprints {
        camera,
        machines,
        children,
        parts,
    } = footprints;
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

/// Click, toggle, box and Escape selection, and the box's overlay.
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::camera::RenderTarget;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::picking::backend::HitData;
    use bevy::picking::events::Pointer;
    use bevy::picking::pointer::{Location, PointerId};
    use bevy::window::WindowRef;

    use super::*;

    /// Where the primary button went down in every test.
    const DOWN: Vec2 = Vec2::new(100.0, 100.0);

    /// Two machines of one part each, a window, and the click observers.
    struct Cell {
        world: World,
        window: Entity,
        machines: [Entity; 2],
        parts: [Entity; 2],
    }

    fn cell() -> Cell {
        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(PressedAt(Some(DOWN)));
        world.add_observer(click_machine);
        world.add_observer(click_background);
        let window = world.spawn(Window::default()).id();
        let mut machine = || {
            let machine = world.spawn(Machine).id();
            (machine, world.spawn(ChildOf(machine)).id())
        };
        let ((m0, p0), (m1, p1)) = (machine(), machine());
        Cell {
            world,
            window,
            machines: [m0, m1],
            parts: [p0, p1],
        }
    }

    impl Cell {
        /// A primary click on `entity`, released at `at`. It bubbles up from
        /// a part to its machine, and from there to the window.
        fn click_at(&mut self, entity: Entity, at: Vec2) {
            let target = RenderTarget::Window(WindowRef::Entity(self.window))
                .normalize(Some(self.window))
                .unwrap();
            self.world.trigger(PointerClick {
                entity,
                pointer: Pointer::new(
                    PointerId::Mouse,
                    Location {
                        target,
                        position: at,
                    },
                ),
                button: PointerButton::Primary,
                hit: HitData {
                    camera: Entity::PLACEHOLDER,
                    depth: 1.0,
                    position: None,
                    normal: None,
                    extra: None,
                },
                duration: Duration::from_millis(80),
                count: 1,
            });
            self.world.flush();
        }

        fn click(&mut self, entity: Entity) {
            self.click_at(entity, DOWN + Vec2::new(1.0, 1.0));
        }

        fn hold(&mut self, key: KeyCode, held: bool) {
            let mut keys = self.world.resource_mut::<ButtonInput<KeyCode>>();
            if held {
                keys.press(key);
            } else {
                keys.release(key);
            }
        }

        fn selected(&self) -> [bool; 2] {
            self.machines
                .map(|m| self.world.entity(m).contains::<Selected>())
        }
    }

    #[test]
    fn a_click_selects_the_machine_and_ctrl_toggles_it() {
        let mut cell = cell();
        let [p0, p1] = cell.parts;
        cell.click(p0);
        assert_eq!(cell.selected(), [true, false]);
        cell.click(p1);
        assert_eq!(cell.selected(), [false, true]);
        // The click stops at the machine: the window, which would clear the
        // selection, does not see it.
        cell.click(p1);
        assert_eq!(cell.selected(), [false, true]);
        cell.hold(KeyCode::ControlLeft, true);
        cell.click(p0);
        assert_eq!(cell.selected(), [true, true]);
        cell.click(p1);
        assert_eq!(cell.selected(), [true, false]);
        // Ctrl and a click on the background keep the selection.
        cell.click(cell.window);
        assert_eq!(cell.selected(), [true, false]);
        cell.hold(KeyCode::ControlLeft, false);
        cell.click(cell.window);
        assert_eq!(cell.selected(), [false, false]);
    }

    #[test]
    fn a_drag_or_a_shift_click_selects_nothing() {
        let mut cell = cell();
        let [p0, _] = cell.parts;
        // Released farther than `CLICK_SLOP` from where it went down.
        cell.click_at(p0, DOWN + Vec2::new(CLICK_SLOP + 1.0, 0.0));
        assert_eq!(cell.selected(), [false, false]);
        cell.hold(KeyCode::ShiftLeft, true);
        cell.click(p0);
        assert_eq!(cell.selected(), [false, false]);
        cell.hold(KeyCode::ShiftLeft, false);
        cell.click(p0);
        assert_eq!(cell.selected(), [true, false]);
        // Neither does a drag on the background clear it.
        cell.click_at(cell.window, DOWN + Vec2::new(0.0, 50.0));
        assert_eq!(cell.selected(), [true, false]);
    }

    #[test]
    fn escape_clears_the_selection() {
        let mut cell = cell();
        for machine in cell.machines {
            cell.world.entity_mut(machine).insert(Selected);
        }
        cell.world.run_system_once(clear_on_escape).unwrap();
        assert_eq!(cell.selected(), [true, true]);
        cell.hold(KeyCode::Escape, true);
        cell.world.run_system_once(clear_on_escape).unwrap();
        assert_eq!(cell.selected(), [false, false]);
    }

    #[test]
    fn a_drag_box_exists_only_while_dragging() {
        let mut drag = SelectionBox::default();
        assert!(drag.rect().is_none());
        drag.start = Some(Vec2::new(300.0, 100.0));
        drag.end = Vec2::new(300.0, 250.0);
        // A box of no width is a window, from either side.
        let (rect, mode) = drag.rect().unwrap();
        assert_eq!(mode, BoxMode::Window);
        assert_eq!((rect.width(), rect.height()), (0.0, 150.0));
        drag.end = Vec2::new(200.0, 50.0);
        let (rect, mode) = drag.rect().unwrap();
        assert_eq!(mode, BoxMode::Crossing);
        assert_eq!(rect, Rect::new(200.0, 50.0, 300.0, 100.0));
    }

    #[test]
    fn edges_count_for_a_window_but_not_for_a_crossing() {
        let drag = Rect::new(0.0, 0.0, 100.0, 100.0);
        // The machine's rectangle is the drag's own: inside, edges included.
        assert!(box_selects(drag, BoxMode::Window, drag));
        // A machine that only touches the drag's right edge.
        let touching = Rect::new(100.0, 20.0, 150.0, 60.0);
        assert!(!box_selects(drag, BoxMode::Crossing, touching));
        assert!(!box_selects(drag, BoxMode::Window, touching));
    }
}
