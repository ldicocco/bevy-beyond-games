//! A client's view of the line: the 3D scene and the operator panel.
//!
//! Everything here reads the mirrored world and writes nothing to it. The
//! scene gives replicated entities meshes when they arrive (observers, as
//! Volume 1's `twin-viz` does), places parts from the conveyor loads and a
//! local clock, and the panel turns clicks into `Issue` messages for the
//! desk.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, Viewport};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass,
    PrimaryEguiContext, egui,
};

use crate::commands::{LineCommand, Operator, Role};
use crate::desk::{Desk, DeskState, Issue};
use crate::model::*;

/// Who this client is, as its token says. The panel greys out what the
/// role may not do; the server checks again either way.
#[derive(Resource, Clone, Debug)]
pub struct Me(pub Operator);

pub struct LineViewPlugin;

impl Plugin for LineViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default());
        // egui gets a camera of its own (Volume 1, Chapter 23), so the panel
        // does not shrink with the 3D camera's viewport.
        app.world_mut()
            .resource_mut::<EguiGlobalSettings>()
            .auto_create_primary_context = false;
        app.init_resource::<ViewClock>()
            .insert_resource(ClearColor(Color::srgb(0.9, 0.91, 0.93)))
            .add_systems(Startup, (setup_scene, spawn_ui_camera))
            .add_observer(dress_station)
            .add_observer(dress_conveyor)
            .add_observer(dress_part)
            .add_systems(
                Update,
                (follow_clock, (color_stations, place_parts)).chain(),
            )
            .add_systems(EguiPrimaryContextPass, panel);
    }
}

const SPACING: f32 = 4.0;

fn station_position(index: u8) -> Vec3 {
    Vec3::new((f32::from(index) - 1.5) * SPACING, 0.6, 0.0)
}

#[derive(Resource)]
struct Palette {
    starved: Handle<StandardMaterial>,
    working: Handle<StandardMaterial>,
    blocked: Handle<StandardMaterial>,
    faulted: Handle<StandardMaterial>,
    belt: Handle<StandardMaterial>,
    part: Handle<StandardMaterial>,
    station_mesh: Handle<Mesh>,
    part_mesh: Handle<Mesh>,
}

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut color = |r: f32, g: f32, b: f32| materials.add(Color::srgb(r, g, b));
    commands.insert_resource(Palette {
        starved: color(0.55, 0.57, 0.6),
        working: color(0.2, 0.65, 0.35),
        blocked: color(0.9, 0.65, 0.15),
        faulted: color(0.85, 0.2, 0.2),
        belt: color(0.25, 0.27, 0.3),
        part: color(0.3, 0.5, 0.85),
        station_mesh: meshes.add(Cuboid::new(1.6, 1.2, 1.6)),
        part_mesh: meshes.add(Cuboid::new(0.4, 0.3, 0.4)),
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(18.0, 6.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.78, 0.8, 0.82))),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 9.0, 12.5)
            .looking_at(Vec3::new(0.0, 0.0, 0.3), Vec3::Y),
    ));
}

fn spawn_ui_camera(mut commands: Commands) {
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 1,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}

// ANCHOR: dress
/// A station arrived through replication: give it a body to draw.
fn dress_station(
    add: On<Add<Station>>,
    mut commands: Commands,
    stations: Query<&Station>,
    palette: Res<Palette>,
) {
    let station = stations.get(add.entity).expect("just added");
    commands.entity(add.entity).insert((
        Mesh3d(palette.station_mesh.clone()),
        MeshMaterial3d(palette.starved.clone()),
        Transform::from_translation(station_position(station.index)),
    ));
}
// ANCHOR_END: dress

fn dress_conveyor(
    add: On<Add<Conveyor>>,
    mut commands: Commands,
    conveyors: Query<&Conveyor>,
    stations: Query<&Station>,
    mut meshes: ResMut<Assets<Mesh>>,
    palette: Res<Palette>,
) {
    let conveyor = conveyors.get(add.entity).expect("just added");
    // The stations arrive in the same update as the conveyor, before it.
    let (Ok(from), Ok(to)) = (stations.get(conveyor.from), stations.get(conveyor.to))
    else {
        return;
    };
    let (a, b) = (station_position(from.index), station_position(to.index));
    let length = a.distance(b) - 1.6;
    commands.entity(add.entity).insert((
        Mesh3d(meshes.add(Cuboid::new(length, 0.15, 0.8))),
        MeshMaterial3d(palette.belt.clone()),
        Transform::from_translation((a + b) / 2.0 - Vec3::Y * 0.3),
    ));
}

fn dress_part(add: On<Add<Part>>, mut commands: Commands, palette: Res<Palette>) {
    commands.entity(add.entity).insert((
        Mesh3d(palette.part_mesh.clone()),
        MeshMaterial3d(palette.part.clone()),
        Transform::default(),
        Visibility::Hidden,
    ));
}

fn color_stations(
    palette: Res<Palette>,
    mut stations: Query<
        (&StationStatus, &mut MeshMaterial3d<StandardMaterial>),
        Changed<StationStatus>,
    >,
) {
    for (status, mut material) in &mut stations {
        material.0 = match status {
            StationStatus::Starved => palette.starved.clone(),
            StationStatus::Working { .. } => palette.working.clone(),
            StationStatus::Blocked => palette.blocked.clone(),
            StationStatus::Faulted => palette.faulted.clone(),
        };
    }
}

// ANCHOR: clock
/// The line's clock as this client draws it. Replicated `SimClock` values
/// arrive ten times a second; between them the view clock runs on at the
/// line's speed, and it follows the received value without jumping back.
#[derive(Resource, Default)]
pub struct ViewClock {
    pub seconds: f64,
    last_received: f64,
}

fn follow_clock(
    time: Res<Time>,
    mut view: ResMut<ViewClock>,
    line: Single<(&SimClock, &RunState, &SimSpeed)>,
) {
    let (clock, run, speed) = line.into_inner();
    if *run == RunState::Running {
        view.seconds += time.delta_secs_f64() * f64::from(speed.0);
    }
    if clock.seconds != view.last_received {
        view.last_received = clock.seconds;
        let gap = clock.seconds - view.seconds;
        // Far off (the first update, a pause): take the server's value.
        // Close: close a fifth of the gap, never going backwards.
        view.seconds = if gap.abs() > 0.5 {
            clock.seconds
        } else {
            view.seconds + (gap * 0.2).max(0.0)
        };
    }
}
// ANCHOR_END: clock

// ANCHOR: place_parts
/// Parts on conveyors are placed from the load and the clock; parts in a
/// station sit on it. The server never sends a part's position.
fn place_parts(
    view: Res<ViewClock>,
    conveyors: Query<(&Conveyor, &Load)>,
    stations: Query<(&Station, &WorkSlot)>,
    mut parts: Query<(&mut Transform, &mut Visibility), With<Part>>,
) {
    for (conveyor, load) in &conveyors {
        let (Ok((from, _)), Ok((to, _))) =
            (stations.get(conveyor.from), stations.get(conveyor.to))
        else {
            continue;
        };
        let (a, b) = (station_position(from.index), station_position(to.index));
        for (slot, carried) in load.parts.iter().enumerate() {
            let Ok((mut transform, mut visibility)) = parts.get_mut(carried.part)
            else {
                continue;
            };
            let along = progress(carried, conveyor, view.seconds);
            // Queued parts wait one behind the other at the end.
            let queued = 1.0 - 0.18 * slot as f32;
            let s = 0.2 + 0.6 * along.min(queued);
            transform.translation = a.lerp(b, s) - Vec3::Y * 0.05;
            *visibility = Visibility::Visible;
        }
    }
    for (station, slot) in &stations {
        if let Some(part) = slot.part
            && let Ok((mut transform, mut visibility)) = parts.get_mut(part)
        {
            transform.translation = station_position(station.index) + Vec3::Y * 0.75;
            *visibility = Visibility::Visible;
        }
    }
}
// ANCHOR_END: place_parts

/// Formats line time as minutes and seconds.
fn clock_text(seconds: f64) -> String {
    format!("{:02}:{:04.1}", (seconds / 60.0) as u32, seconds % 60.0)
}

/// What the operator panel shows: who this client is, the line time, the
/// desk's commands, and the mirrored line with its stations and alarms.
#[derive(SystemParam)]
struct PanelView<'w, 's> {
    me: Res<'w, Me>,
    view: Res<'w, ViewClock>,
    desk: Res<'w, Desk>,
    line: Query<
        'w,
        's,
        (
            &'static Line,
            &'static RunState,
            &'static SimSpeed,
            &'static LineKpis,
            &'static LineControl,
        ),
    >,
    stations: Query<
        'w,
        's,
        (
            Entity,
            &'static Station,
            &'static StationStatus,
            &'static StationStats,
        ),
    >,
    alarms: Query<'w, 's, (Entity, &'static Alarm, Option<&'static Acknowledged>)>,
}

fn panel(
    mut contexts: EguiContexts,
    shown: PanelView,
    mut issue: MessageWriter<Issue>,
    mut cameras: Query<&mut Camera, With<Camera3d>>,
    window: Query<&Window>,
) -> Result {
    let PanelView {
        me,
        view,
        desk,
        line,
        stations,
        alarms,
    } = shown;
    let ctx = contexts.ctx_mut()?.clone();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let can = |role: Role| me.0.role >= role;
    egui::Panel::left("operator")
        .exact_size(420.0)
        .show(&mut root, |ui| {
            ui.heading(format!("{} ({:?})", me.0.name, me.0.role));
            let Some((line, run, speed, kpis, control)) = line.iter().next() else {
                ui.label("Waiting for the line...");
                return;
            };
            ui.label(format!(
                "{} - {:?} at {}x - line time {}",
                line.name,
                run,
                speed.0,
                clock_text(view.seconds)
            ));
            let per_hour = f64::from(kpis.produced) / view.seconds.max(1.0) * 3600.0;
            ui.label(format!(
                "{} finished, {per_hour:.0} per hour",
                kpis.produced
            ));
            ui.separator();
            // ANCHOR: run_buttons
            ui.label(format!(
                "Control: {}",
                control.holder.as_deref().unwrap_or("nobody")
            ));
            ui.add_enabled_ui(can(Role::Operator), |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Take control").clicked() {
                        issue.write(Issue(LineCommand::TakeControl));
                    }
                    if ui.button("Release").clicked() {
                        issue.write(Issue(LineCommand::ReleaseControl));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Pause").clicked() {
                        issue.write(Issue(LineCommand::Pause));
                    }
                    if ui.button("Resume").clicked() {
                        issue.write(Issue(LineCommand::Resume));
                    }
                    for value in [1.0, 2.0, 4.0, 8.0] {
                        if ui.button(format!("{value}x")).clicked() {
                            issue.write(Issue(LineCommand::SetSpeed(value)));
                        }
                    }
                });
            });
            // ANCHOR_END: run_buttons
            ui.separator();
            ui.strong("Stations");
            let mut sorted: Vec<_> = stations.iter().collect();
            sorted.sort_by_key(|(_, station, ..)| station.index);
            for (entity, station, status, stats) in sorted {
                ui.horizontal(|ui| {
                    let state = match status {
                        StationStatus::Starved => "starved",
                        StationStatus::Working { .. } => "working",
                        StationStatus::Blocked => "blocked",
                        StationStatus::Faulted => "FAULTED",
                    };
                    ui.label(format!(
                        "{:<8} {state:<8} {:>3} done, cycle {:.0} s",
                        station.name, stats.completed, station.cycle_s
                    ));
                    if *status == StationStatus::Faulted
                        && ui
                            .add_enabled(
                                can(Role::Operator),
                                egui::Button::new("Reset"),
                            )
                            .clicked()
                    {
                        issue.write(Issue(LineCommand::Reset(entity)));
                    }
                    if ui
                        .add_enabled(can(Role::Engineer), egui::Button::new("-1 s"))
                        .clicked()
                    {
                        issue.write(Issue(LineCommand::SetCycleTime {
                            station: entity,
                            seconds: station.cycle_s - 1.0,
                        }));
                    }
                });
            }
            ui.separator();
            ui.strong("Alarms");
            for (entity, alarm, acknowledged) in &alarms {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} at {}",
                        alarm.text,
                        clock_text(alarm.raised_s)
                    ));
                    match acknowledged {
                        Some(ack) => {
                            ui.label(format!("seen by {}", ack.by));
                        }
                        None => {
                            if ui
                                .add_enabled(
                                    can(Role::Operator),
                                    egui::Button::new("Acknowledge"),
                                )
                                .clicked()
                            {
                                issue.write(Issue(LineCommand::Acknowledge(entity)));
                            }
                        }
                    }
                });
            }
            ui.separator();
            // ANCHOR: desk_list
            ui.strong("Commands");
            for entry in desk.entries.iter().rev().take(8) {
                let state = match &entry.state {
                    DeskState::Pending => "pending".to_string(),
                    DeskState::Applied { after } => {
                        format!("applied after {:.0} ms", after.as_secs_f64() * 1000.0)
                    }
                    DeskState::Rejected { reason } => format!("rejected: {reason}"),
                };
                ui.label(format!("#{} {}: {state}", entry.id, entry.what));
            }
            // ANCHOR_END: desk_list
        });
    // The 3D view draws into what the panel left free, within the window
    // (in the first frames the panel may not have its size yet).
    let free = root.available_rect_before_wrap();
    let scale = ctx.pixels_per_point();
    let Some(size) = window.iter().next().map(Window::physical_size) else {
        return Ok(());
    };
    let position = UVec2::new((free.min.x * scale) as u32, (free.min.y * scale) as u32)
        .min(size.saturating_sub(UVec2::ONE));
    let extent = UVec2::new(
        (free.width() * scale) as u32,
        (free.height() * scale) as u32,
    )
    .min(size - position);
    if extent.x < 2 || extent.y < 2 {
        return Ok(());
    }
    for mut camera in &mut cameras {
        let current = camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size));
        if current != Some((position, extent)) {
            camera.viewport = Some(Viewport {
                physical_position: position,
                physical_size: extent,
                ..default()
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_clock_follows_the_line_without_going_back() {
        // `Time` stands still: only received values move the view clock.
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ViewClock>()
            .add_systems(Update, follow_clock);
        let line = app
            .world_mut()
            .spawn((SimClock::default(), RunState::Running, SimSpeed(1.0)))
            .id();
        let receive = |app: &mut App, seconds: f64| {
            app.world_mut().get_mut::<SimClock>(line).unwrap().seconds = seconds;
            app.update();
            app.world().resource::<ViewClock>().seconds
        };
        // Far off, as the first value is: taken as it is.
        assert_eq!(receive(&mut app, 10.0), 10.0);
        // Close ahead: a fifth of the gap.
        assert!((receive(&mut app, 10.3) - 10.06).abs() < 1e-9);
        // Close behind: the view clock waits.
        assert!((receive(&mut app, 9.9) - 10.06).abs() < 1e-9);
        // Far behind: taken as it is.
        assert_eq!(receive(&mut app, 2.0), 2.0);
    }

    #[test]
    fn line_time_reads_as_minutes_and_seconds() {
        assert_eq!(clock_text(0.0), "00:00.0");
        assert_eq!(clock_text(125.3), "02:05.3");
    }
}
