//! # twin2-workbench: the twin's docked workbench
//!
//! Volume 2's twin shows Volume 1's interface: a Feathers dashboard, an
//! inspector panel of formatted text, and keys read directly. This crate
//! replaces them with this volume's: a docked egui workbench (Chapter 2)
//! with the 3D view in a tab, trends, station and alarm tables, the
//! inspector for the selected station (Chapter 1), its signals, the desk
//! of commands, and a recording of the signals on a timeline (Chapter 16);
//! native dialogs for scenarios and recordings; English and German; and
//! input actions for its shortcuts (Chapter 5).
//!
//! Every action, from a shortcut or a menu, goes through one path
//! (`actions`): what changes the twin becomes a command of
//! `twin2-commands`, which the authority checks against the user's role and
//! who controls the line, and the role decides what the menus offer.
//!
//! Required: `DefaultPlugins`, the twin's core (or, on a client of
//! `twin2-net`, its model), the commands' desk and a local user
//! (`LocalCommandsPlugin` or the network client), and
//! `twin2_viz_extras::TwinVizExtrasPlugins` for the 3D view. Leave Volume
//! 2's panels and keys out of its view: `twin_view().disable::<
//! TwinPanelsPlugin>().disable::<TwinKeysPlugin>()`.

use std::path::PathBuf;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, Viewport};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::window::PrimaryWindow;
use bevy_egui::{
    EguiContext, EguiContextSettings, EguiGlobalSettings, EguiPlugin,
    EguiPrimaryContextPass, PrimaryEguiContext, egui,
};
use egui_dock::{DockArea, DockState, Style, TabStyle, TabViewer};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_viz_extras::prelude::{Look, PointerGate, Quality, TwinSceneCamera};

pub mod actions;
pub mod enhanced;
pub mod files;
pub mod i18n;
pub mod inspector;
pub mod layout;
pub mod menu;
pub mod shortcuts;
pub mod timeline;
pub mod trend;
pub mod view;
pub mod views;

use actions::{ShortcutsWindow, WorkbenchAction, apply_actions};
use i18n::{Localization, RequestedLanguage, follow_requested_language};
use menu::{LineSummary, MenuChoice};
use view::View;
use views::{SceneTab, TwinTrends};

pub mod prelude {
    pub use crate::actions::WorkbenchAction;
    pub use crate::files::{FileChosen, FileRequest};
    pub use crate::i18n::{Localization, RequestedLanguage};
    pub use crate::timeline::{RecordingStart, RecordingTimeline};
    pub use crate::view::View;
    pub use crate::{StatusLine, WorkbenchLayout, WorkbenchPlugin};
}

// ANCHOR: plugin
/// The workbench, for the app's local user.
pub struct WorkbenchPlugin {
    /// `en`, `de` or `en-XA`; the user can change it in the menu.
    pub language: String,
    /// Where the layout is saved; `None`: in the user's preferences
    /// directory, one file per role. A layout file that cannot be read is
    /// replaced by the role's default.
    pub layout: Option<PathBuf>,
}

impl Default for WorkbenchPlugin {
    fn default() -> Self {
        Self {
            language: "en".into(),
            layout: None,
        }
    }
}

/// The folder of the layouts in the user's preferences directory.
pub const APP_NAME: &str = "org.bevy-beyond-games.twin-workbench";

impl Plugin for WorkbenchPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<EguiPlugin>() {
            app.add_plugins(EguiPlugin::default());
        }
        app.add_plugins((
            inspector::TwinInspectorPlugin,
            enhanced::EnhancedShortcutsPlugin,
            files::FileDialogPlugin,
            timeline::TimelinePlugin,
        ))
        .add_message::<WorkbenchAction>()
        .insert_resource(Localization::new(&self.language))
        .insert_resource(RequestedLanguage(self.language.clone()))
        .insert_resource(LayoutChoice(self.layout.clone()))
        .init_resource::<SceneTab>()
        .init_resource::<TwinTrends>()
        .init_resource::<ShortcutsWindow>()
        .init_resource::<StatusLine>()
        .add_systems(Startup, (spawn_egui_camera, restore_layout))
        .add_systems(
            EguiPrimaryContextPass,
            (begin_pass, workbench, fit_scene_camera).chain(),
        )
        .add_plugins(SchematicView)
        .add_systems(
            Update,
            (
                apply_actions.before(CommandSystems::Send),
                views::sample_trends.run_if(in_state(AppState::Ready)),
                follow_requested_language,
                follow_language,
                save_layout,
            ),
        );
    }
}
// ANCHOR_END: plugin

/// The schematic's tab, in builds with `schematic`: the drawing, its
/// camera fitted to the tab after each pass, and the pointer let through
/// while it is over the tab.
struct SchematicView;

impl Plugin for SchematicView {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "schematic")]
        _app.add_plugins(twin2_schematic::SchematicPlugin)
            .init_resource::<views::SchematicTab>()
            .add_systems(
                EguiPrimaryContextPass,
                (
                    begin_schematic_pass.before(workbench),
                    fit_schematic_camera.after(workbench),
                ),
            );
    }
}

/// A message for the status bar.
#[derive(Resource, Default)]
pub struct StatusLine(pub String);

#[derive(Resource)]
struct LayoutChoice(Option<PathBuf>);

/// The layout, where it is saved, and the text last written.
#[derive(Resource)]
pub struct WorkbenchLayout {
    pub dock: DockState<View>,
    pub path: Option<PathBuf>,
    saved: String,
}

/// The local user's role: a standalone twin's user, or a client's. Without
/// one, the workbench shows everything and changes nothing.
pub fn user_role(world: &mut World) -> Role {
    let mut users = world.query_filtered::<&Operator, With<LocalUser>>();
    users.iter(world).next().map_or(Role::Viewer, |u| u.role)
}

fn user_name(world: &mut World) -> String {
    let mut users = world.query_filtered::<&Operator, With<LocalUser>>();
    users
        .iter(world)
        .next()
        .map_or_else(String::new, |u| u.name.clone())
}

// ANCHOR: egui_camera
/// egui's own camera, drawing the whole window over the 3D camera without
/// clearing it (Chapter 2). Its context does not capture the pointer for
/// picking: the dock covers the window, and the scene tab's gate decides
/// instead (`twin2-viz-extras`'s `picking`).
fn spawn_egui_camera(mut commands: Commands, mut settings: ResMut<EguiGlobalSettings>) {
    settings.auto_create_primary_context = false;
    commands.spawn((
        Name::new("Workbench camera"),
        PrimaryEguiContext,
        EguiContextSettings {
            capture_pointer_input: false,
            ..default()
        },
        Camera2d,
        RenderLayers::none(),
        Camera {
            // Above the 3D view (0) and the schematic's camera (1).
            order: 2,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}
// ANCHOR_END: egui_camera

/// The layout saved for this user's role, or the role's default.
fn restore_layout(world: &mut World) {
    let role = user_role(world);
    let choice = world.resource::<LayoutChoice>().0.clone();
    let path = choice.or_else(|| layout::default_layout_path(APP_NAME, role));
    let text = path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok());
    let dock = match text.as_deref().map(layout::from_ron) {
        Some(Ok(restored)) => {
            if !restored.dropped.is_empty() {
                world.resource_mut::<StatusLine>().0 =
                    format!("layout: dropped {}", restored.dropped.join(", "));
            }
            restored.dock
        }
        Some(Err(reason)) => {
            world.resource_mut::<StatusLine>().0 = format!("layout: {reason}");
            layout::starting_layout(role)
        }
        None => layout::starting_layout(role),
    };
    world.insert_resource(WorkbenchLayout {
        dock,
        path,
        saved: text.unwrap_or_default(),
    });
}

/// At the start of the pass nothing has shown the scene yet, and the gate
/// is shut until the scene tab opens it.
fn begin_pass(mut tab: ResMut<SceneTab>, mut gate: ResMut<PointerGate>) {
    tab.rect = None;
    gate.open = false;
}

// ANCHOR: tab_viewer
/// The dock's `TabViewer`, built for one pass over the world.
struct DockViews<'a> {
    world: &'a mut World,
}

impl TabViewer for DockViews<'_> {
    type Tab = View;

    fn id(&mut self, view: &mut View) -> egui::Id {
        egui::Id::new(*view)
    }

    fn title(&mut self, view: &mut View) -> egui::WidgetText {
        self.world
            .resource::<Localization>()
            .text(view.title_id())
            .into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, view: &mut View) {
        views::show(*view, ui, self.world);
    }

    /// The scene's and the schematic's tabs stay transparent: their cameras
    /// drew there first.
    fn clear_background(&self, view: &View) -> bool {
        !matches!(view, View::Scene | View::Schematic)
    }

    fn tab_style_override(&self, view: &View, global: &TabStyle) -> Option<TabStyle> {
        matches!(view, View::Scene | View::Schematic).then(|| {
            let mut style = global.clone();
            style.tab_body.inner_margin = egui::Margin::ZERO;
            style
        })
    }

    fn scroll_bars(&self, _view: &View) -> [bool; 2] {
        [false, false]
    }

    /// The cameras render below all of egui: their views cannot float.
    fn allowed_in_windows(&self, view: &mut View) -> bool {
        !matches!(view, View::Scene | View::Schematic)
    }
}
// ANCHOR_END: tab_viewer

// ANCHOR: workbench
/// The egui pass, with the world: menus and run controls above, the status
/// bar below, the dock in between. What the user chose is carried out after
/// the pass, by `apply_choices`.
fn workbench(world: &mut World) {
    let Ok(ctx) = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single_mut(world)
        .map(|mut ctx| ctx.get_mut().clone())
    else {
        return;
    };
    let Some(mut layout) = world.remove_resource::<WorkbenchLayout>() else {
        return;
    };
    reveal(world, &mut layout);
    let role = user_role(world);
    let me = user_name(world);
    let line = line_summary(world);
    let mut choices = Vec::new();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    {
        let localization = world.resource::<Localization>();
        let shortcuts = world.resource::<shortcuts::Shortcuts>();
        let look = *world.resource::<Look>();
        let quality = *world.resource::<Quality>();
        egui::Panel::top("menu").show(&mut root, |ui| {
            menu::menu_bar(
                ui,
                localization,
                shortcuts,
                role,
                &layout.dock,
                look,
                quality,
                &mut choices,
            );
        });
        if let Some(line) = &line {
            egui::Panel::top("run").show(&mut root, |ui| {
                menu::run_bar(ui, localization, role, &me, line, &mut choices);
            });
        }
    }
    if let Some(line) = &line {
        let localization = world.resource::<Localization>();
        let desk = world.resource::<Desk>();
        let status = &world.resource::<StatusLine>().0;
        egui::Panel::bottom("status").show(&mut root, |ui| {
            menu::status_bar(ui, localization, line, desk, status);
        });
    }
    // The tab the user works in has the keyboard (Chapter 5's focus).
    let focused = layout.dock.find_active_focused().map(|(_, view)| *view);
    world.resource_mut::<enhanced::KeyFocus>().tab = focused;
    let style = Style::from_egui(root.style());
    DockArea::new(&mut layout.dock)
        .style(style)
        .show_inside(&mut root, &mut DockViews { world });
    let mut open = world.resource::<ShortcutsWindow>().0;
    if open {
        let localization = world.resource::<Localization>();
        let shortcuts = world.resource::<shortcuts::Shortcuts>();
        menu::shortcuts_window(&ctx, localization, shortcuts, &mut open);
        world.resource_mut::<ShortcutsWindow>().0 = open;
    }
    apply_choices(world, &mut layout, choices);
    world.insert_resource(layout);
}
// ANCHOR_END: workbench

/// Brings a view to the front that something outside the pass asked for:
/// the recording view, when a recording opens.
fn reveal(world: &mut World, layout: &mut WorkbenchLayout) {
    let Some(view) = world.resource_mut::<timeline::Reveal>().0.take() else {
        return;
    };
    layout::add_view(&mut layout.dock, view);
    if let Some(path) = layout.dock.find_tab(&view) {
        layout.dock.set_focused_node_and_surface(path.node_path());
        let _ = layout.dock.set_active_tab(path);
    }
}

fn line_summary(world: &mut World) -> Option<LineSummary> {
    let mut lines = world.query::<(
        &RunState,
        &SimSpeed,
        Option<&LineControl>,
        &SimClock,
        &LineRun,
        &LineKpis,
    )>();
    let (run, speed, control, clock, line_run, kpis) = lines.iter(world).next()?;
    let scenario = world.get_resource::<ScenarioStatus>();
    Some(LineSummary {
        run: *run,
        speed: speed.0,
        holder: control.and_then(|c| c.holder.clone()),
        now_s: clock.now_s - line_run.started_at_s,
        kpis: kpis.clone(),
        scenario: scenario.map(|s| s.message.clone()).unwrap_or_default(),
    })
}

fn apply_choices(
    world: &mut World,
    layout: &mut WorkbenchLayout,
    choices: Vec<MenuChoice>,
) {
    for choice in choices {
        match choice {
            MenuChoice::Action(action) => {
                world.write_message(action);
            }
            MenuChoice::ToggleView(view) => match layout.dock.find_tab(&view) {
                Some(path) => {
                    layout.dock.remove_tab(path);
                }
                None => layout::add_view(&mut layout.dock, view),
            },
            MenuChoice::ResetLayout => {
                let translations = layout.dock.translations.clone();
                let role = user_role(world);
                layout.dock =
                    layout::starting_layout(role).with_translations(translations);
            }
            MenuChoice::Language(id) => {
                world.resource_mut::<RequestedLanguage>().0 = id.to_string();
            }
            MenuChoice::Look(look) => *world.resource_mut::<Look>() = look,
            MenuChoice::Quality(quality) => *world.resource_mut::<Quality>() = quality,
        }
    }
}

// ANCHOR: fit_camera
/// After the pass: the scene tab's rectangle becomes the 3D camera's
/// viewport, in physical pixels; no tab, no rendering (Chapter 2).
fn fit_scene_camera(
    tab: Res<SceneTab>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<TwinSceneCamera>>,
) {
    let viewport = tab_viewport(tab.rect, tab.pixels_per_point, window.physical_size());
    fit_camera(&mut camera, viewport);
}

/// A tab's rectangle, in egui's points, as a viewport within the window:
/// position and size in physical pixels, if it covers any.
fn tab_viewport(
    rect: Option<egui::Rect>,
    pixels_per_point: f32,
    window_size: UVec2,
) -> Option<(UVec2, UVec2)> {
    let rect = rect?;
    let pixels = |p: egui::Pos2| {
        UVec2::new(
            (p.x * pixels_per_point) as u32,
            (p.y * pixels_per_point) as u32,
        )
        .min(window_size)
    };
    let (min, max) = (pixels(rect.min), pixels(rect.max));
    (max.x > min.x && max.y > min.y).then(|| (min, max - min))
}

/// Gives the camera its viewport, or turns it off without one. Writes only
/// what changed, so that the camera counts as changed only then.
fn fit_camera(camera: &mut Mut<Camera>, viewport: Option<(UVec2, UVec2)>) {
    if camera.is_active != viewport.is_some() {
        camera.is_active = viewport.is_some();
    }
    if let Some((position, size)) = viewport {
        let current = camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size));
        if current != Some((position, size)) {
            camera.viewport = Some(Viewport {
                physical_position: position,
                physical_size: size,
                ..default()
            });
        }
    }
}
// ANCHOR_END: fit_camera

/// At the start of the pass nothing has shown the schematic yet.
#[cfg(feature = "schematic")]
fn begin_schematic_pass(mut tab: ResMut<views::SchematicTab>) {
    tab.rect = None;
    tab.hovered = false;
}

// ANCHOR: fit_schematic
/// After the pass: the schematic's tab becomes its camera's viewport, as the
/// scene's does for the 3D camera; and while the pointer is over the tab,
/// the gate opens for it. Each camera's own input and picking stay inside
/// its viewport, so one gate serves both views.
#[cfg(feature = "schematic")]
fn fit_schematic_camera(
    tab: Res<views::SchematicTab>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<
        &mut Camera,
        With<twin2_schematic::prelude::TwinSchematicCamera>,
    >,
    mut gate: ResMut<PointerGate>,
) {
    let viewport = tab_viewport(tab.rect, tab.pixels_per_point, window.physical_size());
    fit_camera(&mut camera, viewport);
    if tab.hovered {
        gate.open = true;
    }
}
// ANCHOR_END: fit_schematic

/// The docking crate's own texts follow the language.
fn follow_language(
    localization: Res<Localization>,
    layout: Option<ResMut<WorkbenchLayout>>,
) {
    if let Some(mut layout) = layout
        && (localization.is_changed() || layout.is_added())
    {
        layout.dock.translations = localization.dock_translations();
    }
}

/// Twice a second, writes the layout if it differs from what was last
/// written (Chapter 2).
fn save_layout(
    time: Res<Time<Real>>,
    mut next_check: Local<f64>,
    layout: Option<ResMut<WorkbenchLayout>>,
) {
    let Some(mut layout) = layout else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if now < *next_check {
        return;
    }
    *next_check = now + 0.5;
    let Some(path) = layout.path.clone() else {
        return;
    };
    let Ok(text) = layout::to_ron(&layout.dock) else {
        return;
    };
    if text != layout.saved {
        match layout::save(&layout.dock, &path) {
            Ok(()) => layout.saved = text,
            Err(e) => warn!("layout not saved: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_becomes_a_viewport_in_physical_pixels_within_the_window() {
        let rect = |x0, y0, x1, y1| {
            Some(egui::Rect::from_min_max(
                egui::pos2(x0, y0),
                egui::pos2(x1, y1),
            ))
        };
        let window = UVec2::new(1600, 1000);
        assert_eq!(
            tab_viewport(rect(10.0, 20.0, 110.0, 220.0), 2.0, window),
            Some((UVec2::new(20, 40), UVec2::new(200, 400)))
        );
        // Cut at the window's edge; nothing left of it, or no tab: none.
        assert_eq!(
            tab_viewport(rect(700.0, 400.0, 900.0, 600.0), 2.0, window),
            Some((UVec2::new(1400, 800), UVec2::new(200, 200)))
        );
        assert_eq!(
            tab_viewport(rect(800.0, 0.0, 900.0, 100.0), 2.0, window),
            None
        );
        assert_eq!(
            tab_viewport(rect(10.0, 10.0, 10.0, 90.0), 1.0, window),
            None
        );
        assert_eq!(tab_viewport(None, 1.0, window), None);
    }

    #[test]
    fn the_camera_changes_only_when_its_viewport_does() {
        let mut world = World::new();
        let camera = world.spawn(Camera::default()).id();
        let tab = (UVec2::new(20, 40), UVec2::new(200, 400));
        let viewport = Some(tab);
        let fit = |world: &mut World, viewport| {
            world.clear_trackers();
            fit_camera(&mut world.get_mut::<Camera>(camera).unwrap(), viewport);
            world
                .entity(camera)
                .get_ref::<Camera>()
                .unwrap()
                .is_changed()
        };
        assert!(fit(&mut world, viewport));
        let fitted = world.get::<Camera>(camera).unwrap();
        assert!(fitted.is_active);
        let set = fitted.viewport.as_ref().unwrap();
        assert_eq!((set.physical_position, set.physical_size), tab);
        assert!(!fit(&mut world, viewport));
        assert!(fit(&mut world, None));
        assert!(!world.get::<Camera>(camera).unwrap().is_active);
        assert!(!fit(&mut world, None));
    }
}
