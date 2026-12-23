//! Selection and highlighting (Chapter 10) on the twin's stations.
//!
//! Every station becomes a machine whose parts are the models below it.
//! One system derives its `Highlight` from hover (picking), selection (the
//! user), and its alarm (`twin2-commands`); the channels draw it: status as
//! the surface color of the station's own material, hover and selection as
//! boxes around its parts, alarms as a marker that pulses until someone
//! acknowledges it. Selection is a `Selected` marker on the station, by
//! click, toggle and box, and the first selected station is also Volume 2's
//! `SelectedStation`, which its views and the workbench's inspector read.
//! With the `outlines` feature, `StationOutlinesPlugin` (module `outlines`)
//! draws hover, selection and an active alarm as one outline instead of the
//! boxes.

use std::f32::consts::TAU;

use bevy::camera::primitives::Aabb;
use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::shape::Aabb3d;
use bevy::window::PrimaryWindow;
use twin2_commands::prelude::StationAlarm;
use twin2_core::prelude::*;
use twin2_viz::SelectedStation;

use crate::camera::PointerGate;
use crate::models::StationMaterials;

// ANCHOR: state
/// A machine: what hovering, selection and alarms are about. Every station
/// of the twin is one; its parts are its descendants.
#[derive(Component, Debug, Default)]
#[require(Hovered, Highlight)]
pub struct Machine;

/// Selected by the user: a marker on the station's entity, which every
/// view can read. Local to one window: a client of `twin2-net` keeps its
/// own selection.
#[derive(Component, Debug, Default)]
pub struct Selected;

/// What a machine's highlight shows, derived from the state above.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Highlight {
    pub hovered: bool,
    pub selected: bool,
    pub alarm: AlarmMark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlarmMark {
    #[default]
    None,
    Active,
    Acknowledged,
}

/// For a channel that shows one state, such as an outline: the state that
/// wins. The order of the variants is the order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Hover,
    Selected,
    Alarm,
}

impl Highlight {
    pub fn of(hovered: bool, selected: bool, alarm: Option<&StationAlarm>) -> Self {
        let alarm = match alarm {
            None => AlarmMark::None,
            Some(a) if a.is_acknowledged() => AlarmMark::Acknowledged,
            Some(_) => AlarmMark::Active,
        };
        Self {
            hovered,
            selected,
            alarm,
        }
    }

    /// Alarm over selection over hover; an acknowledged alarm keeps its
    /// marker but gives a shared channel back.
    pub fn strongest(&self) -> Option<Level> {
        if self.alarm == AlarmMark::Active {
            Some(Level::Alarm)
        } else if self.selected {
            Some(Level::Selected)
        } else if self.hovered {
            Some(Level::Hover)
        } else {
            None
        }
    }
}
// ANCHOR_END: state

/// What shows hover and selection: Chapter 10's boxes, or one outline,
/// which `StationOutlinesPlugin` sets when it is added.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HighlightStyle {
    #[default]
    Boxes,
    Outlines,
}

/// Orders the channels after the derivation.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HighlightSystems;

pub struct HighlightPlugin;

impl Plugin for HighlightPlugin {
    fn build(&self, app: &mut App) {
        configure_groups(app);
        app.init_resource::<SelectedStation>()
            .init_resource::<HighlightStyle>()
            .init_resource::<PressedAt>()
            .init_resource::<SelectionBox>()
            .add_observer(make_machine)
            .add_observer(remember_press)
            .add_observer(click_machine)
            .add_observer(click_background)
            .add_systems(
                Update,
                (
                    (clear_on_escape, drag_box, follow_selected_station).chain(),
                    derive_highlights.before(HighlightSystems),
                    (
                        apply_status_colors,
                        draw_frames.run_if(resource_equals(HighlightStyle::Boxes)),
                        draw_alarm_markers,
                    )
                        .in_set(HighlightSystems),
                )
                    .chain()
                    .run_if(in_state(AppState::Ready)),
            );
    }
}

fn make_machine(add: On<Add<Station>>, mut commands: Commands) {
    commands.entity(add.entity).insert(Machine);
}

/// What a machine's highlight is derived from, and the highlight.
type HighlightSources = (
    &'static Hovered,
    Has<Selected>,
    Option<&'static StationAlarm>,
    &'static mut Highlight,
);

// ANCHOR: derive
/// Every machine's highlight, every frame, written only when it differs: a
/// `Changed` filter would miss a removed `Selected` or alarm.
fn derive_highlights(mut machines: Query<HighlightSources, With<Machine>>) {
    for (hovered, selected, alarm, mut highlight) in &mut machines {
        highlight.set_if_neq(Highlight::of(hovered.get(), selected, alarm));
    }
}
// ANCHOR_END: derive

// ANCHOR: status_color
/// Status as the surface color: Chapter 10's muted colors, so that the
/// interaction channels stand out, with one for Volume 2's maintenance.
pub fn status_color(status: StationStatus) -> Color {
    match status {
        StationStatus::Working => Color::srgb(0.55, 0.68, 0.58),
        StationStatus::Starved => Color::srgb(0.66, 0.68, 0.70),
        StationStatus::Blocked => Color::srgb(0.80, 0.67, 0.40),
        StationStatus::Down => Color::srgb(0.70, 0.42, 0.40),
        StationStatus::Maintenance => Color::srgb(0.47, 0.62, 0.78),
    }
}

/// A changed status recolors the station's own material and its lamp.
fn apply_status_colors(
    stations: Query<(&StationStatus, &StationMaterials), Changed<StationStatus>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (status, own) in &stations {
        let color = status_color(*status);
        if let Some(mut material) = materials.get_mut(&own.status) {
            material.base_color = color;
        }
        if let Some(mut lamp) = materials.get_mut(&own.lamp) {
            lamp.base_color = color;
            lamp.emissive = LinearRgba::from(color) * 8.0;
        }
    }
}
// ANCHOR_END: status_color

/// One gizmo group per channel, each with its own width, style and depth.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct HoverGizmos;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct SelectionGizmos;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct HiddenEdgeGizmos;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct AlarmGizmos;

fn dashed(width: f32) -> GizmoLineConfig {
    GizmoLineConfig {
        width,
        style: GizmoLineStyle::Dashed {
            gap_scale: 3.0,
            line_scale: 5.0,
        },
        ..default()
    }
}

fn configure_groups(app: &mut App) {
    let solid = |width| GizmoLineConfig { width, ..default() };
    app.insert_gizmo_config(
        HoverGizmos,
        GizmoConfig {
            line: dashed(2.0),
            ..default()
        },
    )
    .insert_gizmo_config(
        SelectionGizmos,
        GizmoConfig {
            line: solid(4.0),
            ..default()
        },
    )
    .insert_gizmo_config(
        HiddenEdgeGizmos,
        GizmoConfig {
            line: dashed(1.5),
            depth_bias: -1.0,
            ..default()
        },
    )
    .insert_gizmo_config(
        AlarmGizmos,
        GizmoConfig {
            line: solid(3.0),
            depth_bias: -1.0,
            ..default()
        },
    );
}

pub const SELECTION: Color = Color::srgb(0.20, 0.55, 1.0);
pub const SELECTION_HOVERED: Color = Color::srgb(0.55, 0.78, 1.0);
pub const HOVER: Color = Color::srgb(0.92, 0.94, 0.97);
pub const ALARM: Color = Color::srgb(0.95, 0.15, 0.12);
pub const ACKNOWLEDGED: Color = Color::srgb(0.96, 0.62, 0.10);

/// The union of the parts' boxes, in the machine's space (Chapter 10).
pub fn machine_bounds(
    machine: Entity,
    machine_transform: &GlobalTransform,
    children: &Query<&Children>,
    parts: &Query<(&GlobalTransform, &Aabb)>,
) -> Option<Aabb3d> {
    let to_machine = machine_transform.affine().inverse();
    union_of_parts(
        children
            .iter_descendants(machine)
            .filter_map(|part| parts.get(part).ok())
            .map(|(transform, aabb)| (to_machine * transform.affine(), *aabb)),
    )
}

fn union_of_parts(parts: impl IntoIterator<Item = (Affine3A, Aabb)>) -> Option<Aabb3d> {
    let mut union: Option<(Vec3, Vec3)> = None;
    for (to_machine, aabb) in parts {
        let (center, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for corner in corners(center - half, center + half) {
            let p = to_machine.transform_point3(corner);
            union = Some(match union {
                None => (p, p),
                Some((min, max)) => (min.min(p), max.max(p)),
            });
        }
    }
    union.map(|(min, max)| Aabb3d::new((min + max) / 2.0, (max - min) / 2.0))
}

fn corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ]
}

/// The rectangle a machine's box covers on the screen.
fn screen_rect(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    machine_transform: &GlobalTransform,
    bounds: Aabb3d,
) -> Option<Rect> {
    let mut rect: Option<Rect> = None;
    for corner in corners(Vec3::from(bounds.min), Vec3::from(bounds.max)) {
        let world = machine_transform.transform_point(corner);
        let point = camera.world_to_viewport(camera_transform, world).ok()?;
        rect = Some(match rect {
            None => Rect::from_corners(point, point),
            Some(r) => r.union_point(point),
        });
    }
    rect
}

// ANCHOR: draw_frames
/// Hover and selection as boxes around the machine's parts; the selection's
/// hidden edges dashed, over everything.
fn draw_frames(
    machines: Query<(Entity, &GlobalTransform, &Highlight), With<Machine>>,
    children: Query<&Children>,
    parts: Query<(&GlobalTransform, &Aabb)>,
    mut hover: Gizmos<HoverGizmos>,
    mut selection: Gizmos<SelectionGizmos>,
    mut hidden: Gizmos<HiddenEdgeGizmos>,
) {
    for (machine, transform, highlight) in &machines {
        if !(highlight.selected || highlight.hovered) {
            continue;
        }
        let Some(bounds) = machine_bounds(machine, transform, &children, &parts) else {
            continue;
        };
        let bounds = Aabb3d {
            min: bounds.min - 0.02,
            max: bounds.max + 0.02,
        };
        if highlight.selected {
            let color = if highlight.hovered {
                SELECTION_HOVERED
            } else {
                SELECTION
            };
            selection.aabb_3d(bounds, *transform, color);
            hidden.aabb_3d(bounds, *transform, color.with_alpha(0.6));
        } else {
            hover.aabb_3d(bounds, *transform, HOVER);
        }
    }
}
// ANCHOR_END: draw_frames

/// Alarms as a marker above the machine, facing the camera: a ring with an
/// exclamation mark, on a stem. An active alarm pulses twice a second; an
/// acknowledged one stays, steady and smaller, until it is cleared.
fn draw_alarm_markers(
    time: Res<Time<Real>>,
    machines: Query<(Entity, &GlobalTransform, &Highlight), With<Machine>>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    children: Query<&Children>,
    parts: Query<(&GlobalTransform, &Aabb)>,
    mut gizmos: Gizmos<AlarmGizmos>,
) {
    for (machine, transform, highlight) in &machines {
        let (color, radius) = match highlight.alarm {
            AlarmMark::None => continue,
            AlarmMark::Active => {
                let pulse = 0.5 + 0.5 * (TAU * 2.0 * time.elapsed_secs()).sin();
                (ALARM.with_alpha(0.55 + 0.45 * pulse), 0.32 + 0.06 * pulse)
            }
            AlarmMark::Acknowledged => (ACKNOWLEDGED, 0.25),
        };
        let Some(bounds) = machine_bounds(machine, transform, &children, &parts) else {
            continue;
        };
        let top = Vec3::new(bounds.center().x, bounds.max.y, bounds.center().z);
        let top = transform.transform_point(top);
        let center = top + Vec3::Y * 0.8;
        let facing = (camera.translation() - center).normalize_or(Vec3::Z);
        let rotation = Quat::from_rotation_arc(Vec3::Z, facing);
        let up = rotation * Vec3::Y;
        gizmos.line(top, center - up * radius, color);
        gizmos.circle(Isometry3d::new(center, rotation), radius, color);
        gizmos.line(
            center + up * radius * 0.6,
            center - up * radius * 0.1,
            color,
        );
        gizmos.line(
            center - up * radius * 0.35,
            center - up * radius * 0.5,
            color,
        );
    }
}

/// A press and release farther apart than this, in logical pixels, is a
/// drag (the camera orbits), not a click.
pub const CLICK_SLOP: f32 = 4.0;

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

/// Shift and the primary button drag a selection box.
pub fn boxes(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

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
/// A click lands on the part that was hit and bubbles up to the station. A
/// plain click selects the station alone, Ctrl or Cmd toggles it.
fn click_machine(
    mut click: On<PointerClick>,
    machines: Query<Has<Selected>, With<Machine>>,
    marked: Query<Entity, With<Selected>>,
    keys: Res<ButtonInput<KeyCode>>,
    pressed_at: Res<PressedAt>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    let Ok(was_selected) = machines.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if !is_plain_click(&click, &pressed_at, &keys) {
        return;
    }
    let machine = click.entity;
    if toggles(&keys) {
        if was_selected {
            commands.entity(machine).remove::<Selected>();
            if primary.0 == Some(machine) {
                primary.0 = marked.iter().find(|e| *e != machine);
            }
        } else {
            commands.entity(machine).insert(Selected);
            primary.0 = Some(machine);
        }
        return;
    }
    for entity in &marked {
        if entity != machine {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(machine).insert(Selected);
    primary.0 = Some(machine);
}

/// A click on the background clears the selection.
fn click_background(
    click: On<PointerClick>,
    windows: Query<(), With<Window>>,
    marked: Query<Entity, With<Selected>>,
    keys: Res<ButtonInput<KeyCode>>,
    pressed_at: Res<PressedAt>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    if windows.contains(click.entity)
        && is_plain_click(&click, &pressed_at, &keys)
        && !toggles(&keys)
    {
        for entity in &marked {
            commands.entity(entity).remove::<Selected>();
        }
        primary.0 = None;
    }
}
// ANCHOR_END: click

fn clear_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    marked: Query<Entity, With<Selected>>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::Escape) {
        for entity in &marked {
            commands.entity(entity).remove::<Selected>();
        }
        primary.0 = None;
    }
}

/// The rectangle being dragged, in logical pixels of the window.
#[derive(Resource, Default, Debug)]
pub struct SelectionBox {
    pub start: Option<Vec2>,
    pub end: Vec2,
}

/// The input that drags the rectangle: the mouse buttons, the keys, the
/// gate and the window the cursor is in.
#[derive(SystemParam)]
struct DragInput<'w, 's> {
    buttons: Res<'w, ButtonInput<MouseButton>>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    gate: Res<'w, PointerGate>,
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
}

/// What finds each machine's footprint on the screen (Chapter 10): the
/// camera, the machines, and the hierarchy and boxes of their parts.
#[derive(SystemParam)]
struct Footprints<'w, 's> {
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    machines: Query<
        'w,
        's,
        (Entity, &'static GlobalTransform, &'static Station),
        With<Machine>,
    >,
    children: Query<'w, 's, &'static Children>,
    parts: Query<'w, 's, (&'static GlobalTransform, &'static Aabb)>,
}

// ANCHOR: drag_box
/// Shift and the primary button drag a rectangle; on release, every machine
/// whose box lies inside it (dragged left to right) or that it touches
/// (right to left) is selected (Chapter 10).
fn drag_box(
    input: DragInput,
    footprints: Footprints,
    marked: Query<Entity, With<Selected>>,
    mut drag: ResMut<SelectionBox>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    let DragInput {
        buttons,
        keys,
        gate,
        window,
    } = input;
    let Footprints {
        camera,
        machines,
        children,
        parts,
    } = footprints;
    let cursor = window.cursor_position();
    // The gate may be open for another view of the workbench (the
    // schematic's tab): a box starts only over the 3D view.
    let in_view = |at: Vec2| {
        camera
            .0
            .logical_viewport_rect()
            .is_none_or(|rect| rect.contains(at))
    };
    if buttons.just_pressed(MouseButton::Left)
        && boxes(&keys)
        && gate.open
        && let Some(at) = cursor
        && in_view(at)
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
    let Some(start) = drag.start.take() else {
        return;
    };
    let rect = Rect::from_corners(start, drag.end);
    let window_mode = drag.end.x >= start.x;
    if !toggles(&keys) {
        for entity in &marked {
            commands.entity(entity).remove::<Selected>();
        }
        primary.0 = None;
    }
    let (camera, camera_transform) = *camera;
    let mut hits: Vec<(usize, Entity)> = machines
        .iter()
        .filter(|(machine, transform, _)| {
            machine_bounds(*machine, transform, &children, &parts)
                .and_then(|b| screen_rect(camera, camera_transform, transform, b))
                .is_some_and(|target| match window_mode {
                    true => rect.contains(target.min) && rect.contains(target.max),
                    false => !rect.intersect(target).is_empty(),
                })
        })
        .map(|(machine, _, station)| (station.index, machine))
        .collect();
    hits.sort();
    for (_, machine) in &hits {
        commands.entity(*machine).insert(Selected);
    }
    if let Some((_, first)) = hits.first() {
        primary.0 = Some(*first);
    }
}
// ANCHOR_END: drag_box

// ANCHOR: follow
/// Volume 2's `SelectedStation` changed elsewhere (a click on a body of the
/// physical mode, the workbench's tables, a start option): the markers
/// follow, with that station alone. A station already marked leaves the
/// selection as it is, since this chapter's own selection sets it too.
fn follow_selected_station(
    primary: Res<SelectedStation>,
    marked: Query<Entity, With<Selected>>,
    mut commands: Commands,
) {
    if !primary.is_changed() {
        return;
    }
    match primary.0 {
        Some(station) if !marked.contains(station) => {
            for entity in &marked {
                commands.entity(entity).remove::<Selected>();
            }
            commands.entity(station).insert(Selected);
        }
        None => {
            for entity in &marked {
                commands.entity(entity).remove::<Selected>();
            }
        }
        Some(_) => {}
    }
}
// ANCHOR_END: follow

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn alarm(acknowledged: bool) -> StationAlarm {
        StationAlarm {
            raised_s: 0.0,
            text: "breakdown".into(),
            acknowledged_by: acknowledged.then(|| "ana".into()),
            cleared: false,
        }
    }

    #[test]
    fn an_active_alarm_wins_and_an_acknowledged_one_gives_the_channel_back() {
        let strongest = |hovered, selected, alarm: Option<&StationAlarm>| {
            Highlight::of(hovered, selected, alarm).strongest()
        };
        assert_eq!(strongest(false, false, None), None);
        assert_eq!(strongest(true, false, None), Some(Level::Hover));
        assert_eq!(strongest(true, true, None), Some(Level::Selected));
        assert_eq!(
            strongest(true, true, Some(&alarm(false))),
            Some(Level::Alarm)
        );
        let acknowledged = Highlight::of(true, false, Some(&alarm(true)));
        assert_eq!(acknowledged.alarm, AlarmMark::Acknowledged);
        assert_eq!(acknowledged.strongest(), Some(Level::Hover));
        assert_eq!(strongest(false, false, Some(&alarm(true))), None);
        assert!(Level::Alarm > Level::Selected && Level::Selected > Level::Hover);
    }

    #[test]
    fn the_machines_box_is_the_union_of_its_parts_in_its_own_space() {
        assert_eq!(union_of_parts([]), None);
        let unit = Aabb::from_min_max(Vec3::splat(-0.5), Vec3::splat(0.5));
        let long =
            Aabb::from_min_max(Vec3::new(-2.0, 0.0, -0.5), Vec3::new(2.0, 1.0, 0.5));
        let bounds = union_of_parts([
            (Affine3A::IDENTITY, unit),
            (Affine3A::from_translation(Vec3::new(0.0, 3.0, 0.0)), unit),
            // Turned a quarter about Y: its length runs along z.
            (Affine3A::from_rotation_y(std::f32::consts::FRAC_PI_2), long),
        ])
        .unwrap();
        let close = |a: Vec3, b: Vec3| a.distance(b) < 1e-5;
        assert!(
            close(bounds.min.into(), Vec3::new(-0.5, -0.5, -2.0)),
            "{bounds:?}"
        );
        assert!(
            close(bounds.max.into(), Vec3::new(0.5, 3.5, 2.0)),
            "{bounds:?}"
        );
    }

    /// Volume 2's selection, changed elsewhere: the markers follow it.
    #[test]
    fn the_markers_follow_the_selected_station() {
        let mut world = World::new();
        let [a, b] = [(); 2].map(|_| world.spawn(Machine).id());
        world.entity_mut(a).insert(Selected);
        world.insert_resource(SelectedStation(Some(b)));
        world.run_system_once(follow_selected_station).unwrap();
        assert!(!world.entity(a).contains::<Selected>());
        assert!(world.entity(b).contains::<Selected>());

        world.resource_mut::<SelectedStation>().0 = None;
        world.run_system_once(follow_selected_station).unwrap();
        assert!(!world.entity(b).contains::<Selected>());

        // A station already marked keeps the selection it belongs to.
        world.entity_mut(a).insert(Selected);
        world.entity_mut(b).insert(Selected);
        world.resource_mut::<SelectedStation>().0 = Some(b);
        world.run_system_once(follow_selected_station).unwrap();
        assert!(world.entity(a).contains::<Selected>());
        assert!(world.entity(b).contains::<Selected>());
    }
}
