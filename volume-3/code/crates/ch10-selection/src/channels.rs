//! Highlighting without outlines: a channel for each state, differing in
//! more than hue, so that status, hover, selection and alarm can all show
//! on one machine at once.
//!
//! - status: the surface color of the machine's own material;
//! - hover: a thin dashed box, or with `HoverStyle::Tint` a tint;
//! - selection: a thick box, its hidden edges dashed;
//! - alarm: a marker above the machine, pulsing until acknowledged.

use std::f32::consts::TAU;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::shape::Aabb3d;

use crate::bounds::machine_bounds;
use crate::highlight::{
    AlarmMark, Highlight, HighlightSystems, Level, Machine, Status,
};

/// The machine's own material: the one its body is drawn with, whose color
/// shows its status. No other machine holds this handle (`own_material`).
#[derive(Component, Clone, Debug)]
pub struct MachineMaterial(pub Handle<StandardMaterial>);

/// What hover and selection change: a box around the machine, the tint of
/// its material, or an outline (`outlines`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverStyle {
    #[default]
    Frame,
    Tint,
    Outline,
}

// ANCHOR: groups
/// One gizmo group per channel, so that each has its own line width, style
/// and depth behavior.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct HoverGizmos;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct SelectionGizmos;

/// The selection box again, drawn over everything: where a machine in
/// front hides the box, these dashes still show it.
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
            line: GizmoLineConfig {
                width: 4.0,
                ..default()
            },
            ..default()
        },
    )
    // A depth bias of -1 puts the lines in front of everything.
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
            line: GizmoLineConfig {
                width: 3.0,
                ..default()
            },
            depth_bias: -1.0,
            ..default()
        },
    );
}
// ANCHOR_END: groups

/// The selection box, and the selection's outline.
pub const SELECTION: Color = Color::srgb(0.20, 0.55, 1.0);
/// The selection box of a machine that is also hovered.
pub const SELECTION_HOVERED: Color = Color::srgb(0.55, 0.78, 1.0);
/// The hover box, and the hover outline.
pub const HOVER: Color = Color::srgb(0.92, 0.94, 0.97);
/// An active alarm's marker, and its outline.
pub const ALARM: Color = Color::srgb(0.95, 0.15, 0.12);
/// An acknowledged alarm's marker.
pub const ACKNOWLEDGED: Color = Color::srgb(0.96, 0.62, 0.10);

// ANCHOR: status_color
/// Status as the surface color, as in Volume 1's twin. Muted colors, so
/// that the interaction channels stand out against them.
pub fn status_color(status: Status) -> Color {
    match status {
        Status::Running => Color::srgb(0.55, 0.68, 0.58),
        Status::Idle => Color::srgb(0.66, 0.68, 0.70),
        Status::Blocked => Color::srgb(0.80, 0.67, 0.40),
        Status::Down => Color::srgb(0.70, 0.42, 0.40),
    }
}

fn apply_status_colors(
    machines: Query<(&Status, &MachineMaterial), Changed<Status>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (status, material) in &machines {
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.base_color = status_color(*status);
        }
    }
}
// ANCHOR_END: status_color

// ANCHOR: own_material
/// A copy of a material for one machine. A handle refers to one asset, and
/// every entity that holds the handle draws with it: change the color
/// behind a shared handle and every machine that shares it changes.
pub fn own_material(
    materials: &mut Assets<StandardMaterial>,
    shared: &Handle<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let copy = materials.get(shared).cloned().unwrap_or_default();
    materials.add(copy)
}
// ANCHOR_END: own_material

// ANCHOR: tint
/// Hover and selection as a tint: the emissive color of the machine's own
/// material, by the strongest state. One channel, so precedence decides.
fn apply_tint(
    style: Res<HoverStyle>,
    machines: Query<(Ref<Highlight>, &MachineMaterial)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (highlight, material) in &machines {
        if !(style.is_changed() || highlight.is_changed()) {
            continue;
        }
        let glow = match (*style, highlight.strongest()) {
            (HoverStyle::Tint, Some(Level::Hover)) => LinearRgba::gray(0.06),
            (HoverStyle::Tint, Some(Level::Selected)) => {
                LinearRgba::rgb(0.0, 0.05, 0.16)
            }
            (HoverStyle::Tint, Some(Level::Alarm)) => LinearRgba::rgb(0.25, 0.0, 0.0),
            _ => LinearRgba::BLACK,
        };
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.emissive = glow;
        }
    }
}
// ANCHOR_END: tint

// ANCHOR: draw_frames
/// Hover and selection as boxes around the machine's parts, a little
/// larger than the parts, so that the lines do not fight with the surfaces.
fn draw_frames(
    style: Res<HoverStyle>,
    machines: Query<(Entity, &GlobalTransform, &Highlight), With<Machine>>,
    children: Query<&Children>,
    parts: Query<(&GlobalTransform, &Aabb)>,
    mut hover: Gizmos<HoverGizmos>,
    mut selection: Gizmos<SelectionGizmos>,
    mut hidden: Gizmos<HiddenEdgeGizmos>,
) {
    for (machine, transform, highlight) in &machines {
        let frame_hover = highlight.hovered && *style == HoverStyle::Frame;
        let frame_selection = highlight.selected && *style != HoverStyle::Outline;
        if !(frame_selection || frame_hover) {
            continue;
        }
        let Some(bounds) = machine_bounds(machine, transform, &children, &parts) else {
            continue;
        };
        let bounds = grown(bounds, 0.02);
        if frame_selection {
            let color = if frame_hover {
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

fn grown(bounds: Aabb3d, margin: f32) -> Aabb3d {
    Aabb3d {
        min: bounds.min - margin,
        max: bounds.max + margin,
    }
}

// ANCHOR: draw_markers
/// Alarms as a marker above the machine, facing the camera: a ring with an
/// exclamation mark, on a stem. An active alarm pulses twice a second; an
/// acknowledged one stays, steady and smaller, until the alarm is cleared.
fn draw_alarm_markers(
    time: Res<Time>,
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
                (ALARM.with_alpha(0.55 + 0.45 * pulse), 0.07 + 0.015 * pulse)
            }
            AlarmMark::Acknowledged => (ACKNOWLEDGED, 0.055),
        };
        let Some(bounds) = machine_bounds(machine, transform, &children, &parts) else {
            continue;
        };
        let top = Vec3::new(bounds.center().x, bounds.max.y, bounds.center().z);
        let top = transform.transform_point(top);
        let center = top + Vec3::Y * 0.22;
        // The ring's plane faces the camera: its normal (local Z) points at it.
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
// ANCHOR_END: draw_markers

/// Status colors, the tint, the boxes and the alarm markers, all drawn
/// from `Highlight` after the derivation.
pub struct ChannelsPlugin;

impl Plugin for ChannelsPlugin {
    fn build(&self, app: &mut App) {
        configure_groups(app);
        app.init_resource::<HoverStyle>().add_systems(
            Update,
            (
                apply_status_colors,
                apply_tint,
                draw_frames,
                draw_alarm_markers,
            )
                .in_set(HighlightSystems),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::Alarm;

    fn materials_with(
        count: usize,
    ) -> (Assets<StandardMaterial>, Vec<Handle<StandardMaterial>>) {
        let mut materials = Assets::<StandardMaterial>::default();
        let handles = (0..count)
            .map(|_| materials.add(StandardMaterial::default()))
            .collect();
        (materials, handles)
    }

    fn material(world: &World, handle: &Handle<StandardMaterial>) -> StandardMaterial {
        world
            .resource::<Assets<StandardMaterial>>()
            .get(handle)
            .unwrap()
            .clone()
    }

    #[test]
    fn status_colors_follow_changes_of_status() {
        let mut world = World::new();
        let (materials, handles) = materials_with(2);
        world.insert_resource(materials);
        let down = world
            .spawn((Status::Down, MachineMaterial(handles[0].clone())))
            .id();
        world.spawn((Status::Idle, MachineMaterial(handles[1].clone())));
        let apply = world.register_system(apply_status_colors);
        world.run_system(apply).unwrap();
        assert_eq!(
            material(&world, &handles[0]).base_color,
            status_color(Status::Down)
        );
        assert_eq!(
            material(&world, &handles[1]).base_color,
            status_color(Status::Idle)
        );

        // No change of status, no write: a color set elsewhere stays.
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        materials.get_mut(&handles[0]).unwrap().base_color = Color::WHITE;
        world.run_system(apply).unwrap();
        assert_eq!(material(&world, &handles[0]).base_color, Color::WHITE);
        world.entity_mut(down).insert(Status::Running);
        world.run_system(apply).unwrap();
        let running = status_color(Status::Running);
        assert_eq!(material(&world, &handles[0]).base_color, running);
    }

    #[test]
    fn the_tint_shows_the_strongest_state_in_the_tint_style_only() {
        let mut world = World::new();
        let (materials, handles) = materials_with(1);
        world.insert_resource(materials);
        world.insert_resource(HoverStyle::Tint);
        let machine = world
            .spawn((
                Highlight::of(true, true, None),
                MachineMaterial(handles[0].clone()),
            ))
            .id();
        let tint = world.register_system(apply_tint);
        let emissive = |world: &mut World| {
            world.run_system(tint).unwrap();
            material(world, &handles[0]).emissive
        };
        assert_eq!(emissive(&mut world), LinearRgba::rgb(0.0, 0.05, 0.16));
        let alarm = Alarm {
            text: "spindle overload".into(),
            acknowledged: false,
        };
        world
            .entity_mut(machine)
            .insert(Highlight::of(true, true, Some(&alarm)));
        assert_eq!(emissive(&mut world), LinearRgba::rgb(0.25, 0.0, 0.0));
        // Another style takes the tint away, though the highlight is the same.
        world.insert_resource(HoverStyle::Frame);
        assert_eq!(emissive(&mut world), LinearRgba::BLACK);
    }
}
