# Chapter 2 · A Tool Workbench

Volume 1, Chapter 23 ended with the window most tools start from: a toolbar, an
inspector on the left, a plot at the bottom, and a 3D view fitted into whatever space
the panels left. The code decided that layout. It works until the tool has a second
user. One wants the plot larger, another wants two plots and no 3D view, a third wants
the alarm list on the right because that is where it was in the last tool they used.
Engineering software answers this with a *workbench*: a set of views (the scene,
tables, trends, an alarm list, a log) that users arrange into tabs and splits
themselves, and that the application remembers the next time it starts.

The egui ecosystem has the parts: two docking crates, `egui_dock` and `egui_tiles`,
for the arrangement; `egui_table` and `egui_extras` for tables; `egui_plot`, known
from Volume 1, for trends. `rfd` provides the native file dialogs that Volume 1,
Chapter 26 only pointed to, and Project Fluent translates the tool. This chapter puts
them together inside a Bevy application: where the layout lives, how a Bevy camera
renders into a tab, how a table shows ten thousand entities and a plot a day of
samples without touching all of them, and how a tool speaks the language of its users.

One rule runs through the whole chapter. Every egui crate in the build must use the
same egui version as `bevy_egui`, because two versions of egui are two incompatible
libraries. Volume 1 met the rule with `egui_plot`; this workbench has five such
crates, and the day before this chapter was written, egui moved on without them.

**In this chapter you will learn:**

- why a workbench keeps its views and its layout apart, and how to model both
- how `egui_dock` and `egui_tiles` represent a layout, and why this book picks
  `egui_dock`
- how to render a Bevy camera into a tab and route the pointer to it
- three ways to show tables, up to ten thousand entities in `egui_table`
- how to draw a day of samples with a few thousand points, without losing a spike
- how to open native file dialogs with `rfd` without blocking a frame
- how to save a layout so that the next version of the tool can still read it
- how to localize a tool with Fluent, with plurals, decimal commas and
  pseudo-localization, and what `bevy_fluent`, Fluent's Bevy plugin, does differently
- how to keep the egui crates of a workspace on one version

## Views and layouts

A workbench has two kinds of state that are easy to mix up. A *view* is a kind of
content: the 3D scene, the station table, the trends, the alarm list. A *layout* is the
arrangement of views on the screen: which views are open, which share a tab group, how
wide each split is. Views belong to the application and change when its code changes.
Layouts belong to the user and change when they drag a tab.

Keep the two apart and the rest follows. The layout becomes plain data over a small
type of view identifiers, so it can be saved, reset or shipped as a default; the views
become ordinary functions that draw into whatever area they are given. The chapter's
crate is `code/crates/ch02-workbench/`, and its view identifier is an enum without
data:

```rust
/// Every kind of content the workbench can show. The layout stores these
/// values, so they are small, copyable and serializable, and carry no data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum View {
    /// The 3D view of the cell.
    Scene,
    /// The stations, with their state and latest readings.
    Stations,
    /// Long trends of the selected station's sensors.
    Trends,
    /// Alarms, newest first. Version 1 of the layout format called it
    /// `Events`.
    #[serde(alias = "Events")]
    Alarms,
    /// What the workbench itself did: files, layouts, languages.
    Log,
}

impl View {
    pub const ALL: [View; 5] = [
        View::Scene,
        View::Stations,
        View::Trends,
        View::Alarms,
        View::Log,
    ];

    /// The id of the view's title in the translation files.
    pub fn title_id(self) -> &'static str {
        match self {
            View::Scene => "view-scene",
            View::Stations => "view-stations",
            View::Trends => "view-trends",
            View::Alarms => "view-alarms",
            View::Log => "view-log",
        }
    }
}
```

The enum is what the layout stores and what a layout file contains, and it carries no
data on purpose. A view takes what it needs, such as the selected station, from the
application when it draws, so a layout never holds a stale copy and two views never
disagree about the selection. The serde alias is for older layout files; it comes back
later in the chapter.

What each view draws is a function of the world. The functions need several queries
and resources, so the crate bundles them into one system parameter, borrowed for one
egui pass, and a single function dispatches on the view:

```rust
/// Everything the views read and write, borrowed for one egui pass. A
/// `SystemParam` bundles it, so a system takes all of it with one parameter.
#[derive(SystemParam)]
pub struct ViewData<'w, 's> {
    pub localization: Res<'w, Localization>,
    pub clock: Res<'w, DeviceClock>,
    pub selected: ResMut<'w, Selected>,
    pub scene: ResMut<'w, SceneTab>,
    pub alarms: Res<'w, Alarms>,
    pub log: ResMut<'w, ActivityLog>,
    pub recording: Option<Res<'w, Recording>>,
    pub stations: Query<
        'w,
        's,
        (
            Entity,
            &'static Station,
            &'static StationState,
            &'static Sensors,
        ),
    >,
    pub sensors: Query<'w, 's, (&'static Sensor, &'static Reading, &'static History)>,
    /// Whether the trends show live data or the recording.
    pub show_recording: Local<'s, bool>,
}

/// Draws one view.
pub fn show(view: View, ui: &mut egui::Ui, data: &mut ViewData) {
    match view {
        View::Scene => data.scene.show(ui),
        View::Stations => stations(ui, data),
        View::Trends => trends(ui, data),
        View::Alarms => alarms(ui, data),
        View::Log => log(ui, data),
    }
}
```

`ViewData` is a `#[derive(SystemParam)]` struct, like the graph parameter of Volume 1,
Chapter 22: one parameter gives a system all its fields, and the scheduler sees
everything they access. The view functions know nothing about tabs or docking crates;
they draw into a `Ui`. That makes the next section's comparison cheap: swapping the
docking crate replaces an adapter of about forty lines, not the views.

![Views are functions of the world, borrowed through ViewData for one egui pass. The layout is a DockState of view identifiers that the user rearranges and that is saved between runs. An adapter, egui_dock's TabViewer or egui_tiles' Behavior, connects the two.](../images/ch02-views-layout.svg)

## egui_dock or egui_tiles

Both crates manage a tree of views that the user rearranges by dragging tabs, and
both are generic over your view type. They differ in how they model the tree, and in
what they do for you.

| | `egui_dock` 0.21 | `egui_tiles` 0.17 |
|---|---|---|
| Layout model | binary splits and tab groups | `Linear`, `Tabs` and `Grid` containers |
| You implement | `TabViewer` | `Behavior` |
| Floating windows | yes, inside the main window | no |
| Close buttons | on by default | off by default |
| Own UI texts | `Translations` | none to translate |
| Saving | `serde` feature, off by default | `serde` feature, on by default |
| Mapping a layout | `filter_map_tabs`, `retain_tabs` | rebuild the tiles yourself |

The decision for this book was left to a trial: the same five views, the same cell,
once in each crate. Both programs are in the chapter's crate, `ch02_workbench` with
`egui_dock` and `ch02_tiles` with `egui_tiles`, and both work.

### The dock as a tree

`egui_dock` stores a layout in a `DockState<Tab>`. A dock state has *surfaces*: the
main surface fills the area you give it, and every floating window is a surface of its
own. Each surface is a binary tree. A leaf is a tab group with one active tab, and an
inner node splits its area between two children, side by side or one above the other,
with a fraction for the first child. The default layout is built by splitting:

```rust
/// The layout a new user sees, and the one "Reset layout" restores: the
/// scene with trends below it on the left, stations over alarms on the right.
/// The log shares a tab group with the trends.
pub fn default_layout() -> DockState<View> {
    let mut dock = DockState::new(vec![View::Scene]);
    let tree = dock.main_surface_mut();
    let [left, right] = tree.split_right(NodeIndex::root(), 0.64, vec![View::Stations]);
    tree.split_below(left, 0.62, vec![View::Trends, View::Log]);
    tree.split_below(right, 0.5, vec![View::Alarms]);
    dock
}
```

`split_right(parent, fraction, tabs)` turns a leaf into a split: the old leaf on the
left, keeping `fraction` of the width, and a new leaf with `tabs` on the right. The
tree is stored as an array in heap order (the children of node *i* are at 2*i* + 1 and
2*i* + 2, with `Empty` nodes in the gaps), which you will see again in the saved file.

### The tab viewer

The dock widget draws the tab bars, the splitters and the drop zones, and calls back
into a `TabViewer` for everything that depends on what a tab is:

```rust
/// The workbench's `TabViewer`: built for one egui pass from the views' data.
pub struct DockViews<'a, 'w, 's> {
    pub data: &'a mut ViewData<'w, 's>,
}

impl TabViewer for DockViews<'_, '_, '_> {
    type Tab = View;

    /// A view appears at most once, so the view itself is a unique id.
    fn id(&mut self, view: &mut View) -> egui::Id {
        egui::Id::new(*view)
    }

    fn title(&mut self, view: &mut View) -> egui::WidgetText {
        self.data.localization.text(view.title_id()).into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, view: &mut View) {
        views::show(*view, ui, self.data);
    }

    /// The scene tab must stay transparent: the 3D camera has drawn there
    /// before egui, and a filled background would cover it.
    fn clear_background(&self, view: &View) -> bool {
        *view != View::Scene
    }

    /// No margin around the scene, so the 3D view fills its tab.
    fn tab_style_override(&self, view: &View, global: &TabStyle) -> Option<TabStyle> {
        (*view == View::Scene).then(|| {
            let mut style = global.clone();
            style.tab_body.inner_margin = egui::Margin::ZERO;
            style
        })
    }

    /// Every view scrolls itself (tables, plots, the log) or not at all.
    fn scroll_bars(&self, _view: &View) -> [bool; 2] {
        [false, false]
    }

    /// A floating window is drawn above the dock, and the 3D camera renders
    /// below all of egui: the scene cannot float.
    fn allowed_in_windows(&self, view: &mut View) -> bool {
        *view != View::Scene
    }
}
```

Three methods are required. `id` must be unique: egui keeps each tab's state (scroll
positions, column widths) under it, so a tab moved to another group keeps its state.
Each view appears once, so the view is its own id. `title` and `ui` go to the
translations and the view functions.

The optional methods are where the scene differs, as the next section explains: no
background (`clear_background`), no margin (`tab_style_override`), no floating
(`allowed_in_windows`). `scroll_bars` turns off the scroll area that `egui_dock` wraps
around every tab body, since every view here scrolls itself or not at all. The viewer
is built for each egui pass from the views' data, as Chapter 3's `SignalViewer` will be,
and the dock fills what the menu and status bars leave of the root `Ui`:

```rust
fn workbench(
    mut contexts: EguiContexts,
    mut layout: ResMut<Layout>,
    mut data: ViewData,
    settings: Res<WorkbenchSettings>,
    stations: Query<&StationState>,
    mut actions: ResMut<MenuActions>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("menu").show(&mut root, |ui| {
        menu_bar(
            ui,
            &data.localization,
            &settings,
            &layout.dock,
            &mut actions.0,
        );
    });
    egui::Panel::bottom("status").show(&mut root, |ui| {
        status_bar(ui, &data, &stations);
    });

    // The dock fills what the panels left. The viewer lives for this pass.
    let style = Style::from_egui(root.style());
    DockArea::new(&mut layout.dock)
        .style(style)
        .show_inside(&mut root, &mut DockViews { data: &mut data });
    Ok(())
}
```

`Style::from_egui` takes the dock's colors from egui's visuals, so the dock follows a
light or dark theme.

### The same views in egui_tiles

`egui_tiles` keeps a `Tree<Pane>`: tiles by `TileId`, each either a pane (one of your
views) or a container, which is a row or a column, a set of tabs, or a grid that
arranges its children itself. Space is divided by *shares*: children with shares 1, 2
and 3 get one, two and three sixths. The same default layout:

```rust
/// The default layout as a tile tree: the scene over the trends and log on
/// the left, stations over alarms on the right. Containers are tiles too,
/// and their children divide the space by shares.
pub fn default_tree() -> Tree<View> {
    let mut tiles = Tiles::default();
    let scene = tiles.insert_pane(View::Scene);
    let trends = tiles.insert_pane(View::Trends);
    let log = tiles.insert_pane(View::Log);
    let stations = tiles.insert_pane(View::Stations);
    let alarms = tiles.insert_pane(View::Alarms);
    let below = tiles.insert_tab_tile(vec![trends, log]);
    let left = tiles.insert_vertical_tile(vec![scene, below]);
    let right = tiles.insert_vertical_tile(vec![stations, alarms]);
    let root = tiles.insert_horizontal_tile(vec![left, right]);
    let mut tree = Tree::new("workbench", root, tiles);
    set_shares(&mut tree, left, [0.62, 0.38]);
    set_shares(&mut tree, root, [0.64, 0.36]);
    tree
}

fn set_shares(tree: &mut Tree<View>, container: TileId, shares: [f32; 2]) {
    if let Some(egui_tiles::Tile::Container(egui_tiles::Container::Linear(linear))) =
        tree.tiles.get_mut(container)
    {
        let children = linear.children.clone();
        for (child, share) in children.into_iter().zip(shares) {
            linear.shares.set_share(child, share);
        }
    }
}
```

The model is flatter than a binary tree (a row of four views is one container, where
`egui_dock` nests three splits), and its adapter, `Behavior`, requires two methods,
the counterparts of a `TabViewer`'s `title` and `ui`:

```rust
pub struct TileViews<'a, 'w, 's> {
    pub data: &'a mut ViewData<'w, 's>,
}

impl Behavior<View> for TileViews<'_, '_, '_> {
    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile: TileId,
        view: &mut View,
    ) -> UiResponse {
        // egui_tiles paints nothing behind a pane. Every view but the scene
        // gets the panel background; the scene stays transparent.
        if *view != View::Scene {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        }
        let mut content = ui.new_child(
            egui::UiBuilder::new().max_rect(
                ui.max_rect()
                    .shrink(if *view == View::Scene { 0.0 } else { 6.0 }),
            ),
        );
        views::show(*view, &mut content, self.data);
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, view: &View) -> egui::WidgetText {
        self.data.localization.text(view.title_id()).into()
    }

    /// Keep tab bars even around a single pane, as egui_dock does, so that
    /// every view can be dragged by its tab.
    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            all_panes_must_have_tabs: true,
            ..Default::default()
        }
    }
}
```

Two details differ. `egui_tiles` paints nothing behind a pane, so the adapter paints
every background but the scene's. And it simplifies the tree in every frame, by
default dropping the tab bar of a group with a single pane; `all_panes_must_have_tabs`
keeps every view draggable by a tab.

### The verdict

The trial chose `egui_dock` for the workbench and for the twin (Chapter 16):

- **Restoring a layout.** `filter_map_tabs` maps a saved layout onto this version's
  views in one call and repairs the tree around removed ones (the section on
  remembering the layout). With `egui_tiles` you rebuild the tiles by hand, or drop
  unknown panes through `Behavior::retain_pane`.
- **Floating windows.** An operator can pull the alarm list out of the dock and keep
  it over the scene; `egui_tiles` has no windows.
- **Closing and reopening views.** Close buttons and a tab menu come built in.
- **Its own texts.** Its menus and buttons ("Close", "Eject", "Minimize window") can
  be translated with the rest of the tool, through `Translations`.

`egui_tiles` is the better choice for grids that rearrange themselves and shares
instead of nested fractions; it comes from the team behind the Rerun viewer, which
uses it for the same job. Both crates have releases for egui 0.36. Neither had one for
egui 0.37 when this chapter was written; `egui_tiles` 0.18 followed on 19 October
2026, `egui_dock` 0.22 on 20 November.

## The 3D view as a tab

Volume 1, Chapter 23 fitted the 3D view between egui panels: it gave egui a camera of
its own, rendered after the 3D camera, and turned the rectangle the panels left free
into the 3D camera's viewport. A tab is just another rectangle, so the same two
cameras work here:

```rust
fn spawn_scene(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // egui gets a camera of its own, as in Volume 1, Chapter 23: it draws
    // the whole window on top of the 3D camera, whose viewport is the tab.
    egui_settings.auto_create_primary_context = false;
    commands.spawn((
        SceneCamera,
        Camera3d::default(),
        Camera {
            is_active: false, // until a tab shows the scene
            ..default()
        },
    ));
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
```

The 3D camera starts inactive, until a tab shows the scene. The egui camera renders
after it, blends egui over the 3D image without clearing it, and draws the whole
window. Wherever egui paints a background, the 3D image is covered, which is why the
scene tab must not be cleared: it is a hole in egui through which the 3D camera shows.

### Reporting the tab

The scene view does not touch the camera. It reports what the camera needs:

```rust
/// What the scene view reported during this egui pass.
#[derive(Resource, Default)]
pub struct SceneTab {
    /// The tab's drawing area in egui points, if a tab showed the scene.
    pub rect: Option<egui::Rect>,
    pub pixels_per_point: f32,
    /// Pointer movement while dragging over the scene, in points.
    pub drag: egui::Vec2,
    /// Scrolling over the scene, in points.
    pub scroll: f32,
}

impl SceneTab {
    /// Called by the scene view: claims the rest of `ui` for the 3D camera,
    /// and takes the input egui says is meant for it.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
        if response.dragged_by(egui::PointerButton::Primary) {
            self.drag += response.drag_delta();
        }
        if response.hovered() {
            self.scroll += ui.input(|input| input.smooth_scroll_delta.y);
        }
    }
}
```

`allocate_rect` claims the tab's area as one widget that senses clicks and drags, and
its `Response` answers the routing question of Volume 1, Chapter 23 the other way
round. There, run conditions on `EguiWantsInput` silenced the camera while egui wanted
the pointer. In a workbench almost the whole window is egui, and the camera should
listen over one tab only. egui knows exactly when the pointer drags or scrolls over
that tab, so the view records it, and the camera reads it from the resource.

The global checks would get it wrong. egui counts the pointer as "over egui" only
above its *areas*, the layers it places itself (windows, popups, menus). A `Ui` that
the application creates with `Ui::new`, as the workbench does for its root, registers
no area, so nothing drawn in it counts: not the dock, and not the panels of Volume 1,
Chapter 23, which were built the same way. A probe written for this chapter moved the
pointer over a docked table and a docked scene: `EguiWantsInput` reported `false` for
both, and `true` once an egui window was under the pointer. A camera gated by Volume
1's run conditions would therefore zoom while the user scrolls the station table. The
tab's response avoids that by construction.

The tab's widget costs part of Bevy's picking, though. Hovering still reaches 3D
entities, but a press on the tab is a press on an egui widget: egui uses the pointer
until the release, and for that long bevy_egui's picking backend reports egui on top.
A second probe pressed on a mesh under a widget like the tab's. The mesh got
`PointerPress` and every drag event, but lost the hover two frames later, and a click
held for more than one frame never brought it a `PointerRelease` or a `PointerClick`.
Selecting a part by clicking therefore needs a ray cast of its own, as Chapter 4 does,
or `EguiContextSettings::capture_pointer_input` set to `false`, which also lets clicks
through egui's windows. When Chapter 4 brings the built-in `PanOrbitCamera`, which has
no input mapping of its own, the same response decides when the camera may listen.

### Fitting the camera

Three systems run in the egui pass, chained:

```rust
.add_systems(
    EguiPrimaryContextPass,
    (begin_scene_tab, workbench, fit_scene_camera).chain(),
)
```

`begin_scene_tab` forgets last frame's rectangle, the workbench draws the views, and
`fit_scene_camera` turns what the scene view reported into the camera's viewport:

```rust
/// Runs after the views were drawn: the scene's rectangle becomes the 3D
/// camera's viewport, in physical pixels; no rectangle, no rendering.
pub fn fit_scene_camera(
    tab: Res<SceneTab>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<SceneCamera>>,
    mut orbit: ResMut<Orbit>,
) {
    let viewport = tab.rect.and_then(|rect| {
        let scale = tab.pixels_per_point;
        let window_size = window.physical_size();
        let min = UVec2::new((rect.min.x * scale) as u32, (rect.min.y * scale) as u32)
            .min(window_size);
        let max = UVec2::new((rect.max.x * scale) as u32, (rect.max.y * scale) as u32)
            .min(window_size);
        // A collapsed tab can have no area; wgpu rejects empty viewports.
        (max.x > min.x && max.y > min.y).then(|| (min, max - min))
    });
    // Written only when they differ, so `Camera` does not look changed in
    // every frame (Volume 1, Chapter 18).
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
```

The rectangle is in egui points and the viewport in physical pixels, so it is scaled
by `pixels_per_point`, which includes the window's scale factor and egui's zoom. It is
clamped to the window, because wgpu rejects a viewport one rounded pixel outside it,
and an empty one, which a collapsed tab group produces.

![The scene tab in one frame. In the egui pass, the scene view writes its rectangle and the pointer input into SceneTab; fit_scene_camera then sets the 3D camera's viewport and switches it on. When rendering, the 3D camera draws first and the egui camera draws the whole window over it, leaving the scene tab unfilled.](../images/ch02-scene-tab.svg)

If no tab showed the scene, the rectangle stays `None` and the camera is off.
`egui_dock` calls `ui` only for the active tab of each group, so this covers every way
of hiding the scene: closing its tab, putting another tab in front, collapsing its
group. A hidden scene costs no GPU time.

### What a viewport cannot do

The scene cannot float: a floating window is drawn above the dock and the 3D camera
below all of egui, so the dock's paint under the window would cover it.
`allowed_in_windows` keeps it in the dock.

When a view must float, overlap others or appear twice, render to a texture instead
(Volume 1, Chapter 24) and show the image with `ui.image(...)`. It can then go
anywhere egui draws, for the price of one more texture, a copy per frame, and pointer
coordinates mapped by hand. Several scene tabs (top, side, perspective) work either
way, with one camera and one `SceneTab`-like resource each. With viewports, the cameras
share the window's textures, which has a catch: the twin's schematic tab, a 2D camera
drawn after the 3D view, replaced the 3D view's image until it was given
`msaa_writeback: MsaaWriteback::Always` (Chapter 9).

## Tables that scale

Tools are full of tables, and egui offers three levels of them.

`egui::Grid` lays out rows of ordinary widgets, all of them in every frame, with no
fixed header: fine for a dozen rows, as in Volume 1. `egui_extras::TableBuilder` adds
a fixed header, resizable columns and a scrolling body that lays out only the visible
rows. The alarm list is such a table:

```rust
/// The alarm list, newest first: a small table, so `egui_extras`'s
/// `TableBuilder` is enough. It lays out only the rows that are visible.
fn alarms(ui: &mut egui::Ui, data: &mut ViewData) {
    let l = &data.localization;
    let alarms = &data.alarms.0;
    egui_extras::TableBuilder::new(ui)
        .id_salt("alarms")
        .striped(true)
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::remainder().clip(true))
        .header(20.0, |mut header| {
            for id in ["col-time", "col-source", "col-state", "col-message"] {
                header.col(|ui| {
                    ui.strong(l.text(id));
                });
            }
        })
        .body(|body| {
            body.rows(20.0, alarms.len(), |mut row| {
                let alarm = &alarms[alarms.len() - 1 - row.index()];
                row.col(|ui| {
                    ui.monospace(clock_text(alarm.at_s, true));
                });
                row.col(|ui| {
                    ui.label(&alarm.source);
                });
                row.col(|ui| {
                    if alarm.active {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            l.text("alarm-active"),
                        );
                    } else {
                        ui.weak(l.text("alarm-cleared"));
                    }
                });
                row.col(|ui| {
                    ui.label(alarm_message(alarm, l));
                });
            });
        });
}
```

`rows(height, count, f)` computes the visible rows from the row height and calls `f`
only for those. The message column is `remainder()` and comes last: in a first version
it was third, and the state column after it was squeezed to its header's width,
wrapping "active" onto two lines.

### egui_table

`egui_table` is built for millions of rows and data you do not want to copy. You
implement a `TableDelegate`, and the table calls it back. The station table has two
header rows, the upper one grouping each sensor's columns, and a first column that
stays in place:

```rust
Table::new()
    .id_salt("stations")
    .num_rows(table.rows.len() as u64)
    .columns(vec![Column::new(110.0).resizable(true); 6])
    .num_sticky_cols(1)
    .headers([
        HeaderRow {
            height: 22.0,
            groups: vec![0..2, 2..4, 4..6],
        },
        HeaderRow::new(22.0),
    ])
    .show(ui, &mut table);
```

```rust
/// The station table: two header rows, the upper one grouping the columns
/// of each sensor, and a sticky first column with the station.
struct StationTable<'a> {
    rows: Vec<StationRow>,
    localization: &'a Localization,
    selected: Option<Entity>,
    clicked: Option<Entity>,
}

impl TableDelegate for StationTable<'_> {
    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let id = match (cell.row_nr, cell.group_index) {
            (0, 0) => "",
            (0, 1) => "col-temperature",
            (0, 2) => "col-vibration",
            (_, 0) => "col-station",
            (_, 1) => "col-state",
            (_, column) if column % 2 == 0 => "col-value",
            _ => "col-limit",
        };
        if !id.is_empty() {
            cell_frame().show(ui, |ui| ui.strong(self.localization.text(id)));
        }
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row_nr: u64) {
        let row = &self.rows[row_nr as usize];
        if Some(row.entity) == self.selected {
            ui.painter().rect_filled(
                ui.max_rect(),
                0.0,
                ui.visuals().selection.bg_fill,
            );
        }
        // The whole row is one click target. It is registered before the
        // cells, whose labels are not interactive, so it gets the click.
        let click =
            ui.interact(ui.max_rect(), ui.id().with("click"), egui::Sense::click());
        if click.clicked() {
            self.clicked = Some(row.entity);
        }
    }

    fn cell_ui(&mut self, ui: &mut egui::Ui, cell: &CellInfo) {
        let row = &self.rows[cell.row_nr as usize];
        let l = self.localization;
        let text = match cell.col_nr {
            0 => egui::RichText::new(&row.label),
            1 => {
                let [r, g, b, _] = state_color(row.state).to_srgba().to_u8_array();
                egui::RichText::new(l.text(state_id(row.state)))
                    .color(egui::Color32::from_rgb(r, g, b))
            }
            column => {
                let sensor = row.readings[(column - 2) / 2];
                match (sensor, column % 2 == 0) {
                    (Some((value, limit, unit)), true) => {
                        let text = egui::RichText::new(format!(
                            "{} {unit}",
                            l.number(value, 1)
                        ));
                        if value > limit {
                            text.color(ui.visuals().error_fg_color)
                        } else {
                            text
                        }
                    }
                    (Some((_, limit, unit)), false) => {
                        egui::RichText::new(format!("{} {unit}", l.number(limit, 1)))
                            .weak()
                    }
                    (None, _) => egui::RichText::new("-"),
                }
            }
        };
        cell_frame().show(ui, |ui| ui.label(text));
    }

    fn default_row_height(&self) -> f32 {
        22.0
    }
}
```

`HeaderRow::groups` lists column ranges that share one header cell. `row_ui` runs for
each visible row before its cells (twice when sticky columns split it): the place for
a selection background, and for making the whole row one click target, registered
before the cells draw their labels, which are not selectable here. A click writes the
shared `Selected` resource, which the scene draws as an outline and the trends follow:
selection is application state, and every view reads it. The crate adds no margins,
row lines or sorting ("batteries not included", says its documentation); cells get a
small `Frame` for their margin.

### Ten thousand rows

The program `ch02_big_table` spawns ten thousand sensor entities and shows them in one
table, sorted by any column:

```sh
cargo run -p ch02-workbench --example ch02_big_table
```

Two questions decide whether such a table stays fast: what a frame fetches, and when
the order is recomputed. For the first, the table calls the delegate's `prepare` with
the rows and columns it is about to draw, and the delegate fetches exactly those:

```rust
/// The visible rows, borrowed from the query for this pass.
struct Row<'a> {
    signal: &'a Signal,
    value: &'a Value,
}

struct SensorTable<'a, 'w, 's> {
    order: &'a Order,
    sensors: &'a Query<'w, 's, (&'static Signal, &'static Value)>,
    now_s: f64,
    /// Filled by `prepare`: the rows from `first` on that are about to be drawn.
    first: u64,
    rows: Vec<Row<'a>>,
    clicked: Option<SortColumn>,
}

impl<'a> TableDelegate for SensorTable<'a, '_, '_> {
    fn prepare(&mut self, info: &PrefetchInfo) {
        self.first = info.visible_rows.start;
        self.rows = info
            .visible_rows
            .clone()
            .filter_map(|row| self.order.entities.get(row as usize))
            .filter_map(|&entity| self.sensors.get(entity).ok())
            .map(|(signal, value)| Row { signal, value })
            .collect();
    }

    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let (column, name) = COLUMNS[cell.group_index];
        let arrow = match (column == self.order.column, self.order.ascending) {
            (false, _) => "",
            (true, true) => " ^",
            (true, false) => " v",
        };
        ui.add_space(6.0);
        if ui.button(format!("{name}{arrow}")).clicked() {
            self.clicked = Some(column);
        }
    }

    fn cell_ui(&mut self, ui: &mut egui::Ui, cell: &CellInfo) {
        let Some(row) = self.rows.get((cell.row_nr - self.first) as usize) else {
            return;
        };
        ui.add_space(6.0);
        match COLUMNS[cell.col_nr].0 {
            SortColumn::Tag => ui.monospace(&row.signal.tag),
            SortColumn::Area => ui.label(row.signal.area),
            SortColumn::Value => ui.monospace(format!("{:9.2}", row.value.value)),
            SortColumn::Unit => ui.label(row.signal.unit),
            SortColumn::Updated => ui.label(format!(
                "{:.2} s ago",
                (self.now_s - row.value.at_s).max(0.0)
            )),
        };
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row_nr: u64) {
        if row_nr % 2 == 1 {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, ui.visuals().faint_bg_color);
        }
    }
}
```

Nothing is copied: `Row` borrows the components from the query for the pass. Whether
the world has a hundred sensors or a million, a frame touches the forty or so on
screen.

The order must cover all rows. Sorting ten thousand entities in every frame is
wasteful, and confusing too: rows would jump under the pointer sixty times a second.
The order lives in a resource, rebuilt only when it must be:

```rust
/// The rows in display order. Sorting ten thousand entities takes about a
/// millisecond: cheap once, wasteful in every frame, and confusing when rows
/// jump under the user's pointer at frame rate.
#[derive(Resource)]
struct Order {
    column: SortColumn,
    ascending: bool,
    entities: Vec<Entity>,
    /// Set when the column or the direction changed.
    stale: bool,
    sorted_at_s: f64,
    sort_ms: f64,
}
```

```rust
fn sort_rows(
    time: Res<Time>,
    mut order: ResMut<Order>,
    sensors: Query<(Entity, &Signal, &Value)>,
    changed: Query<(), Changed<Value>>,
    added: Query<(), Added<Signal>>,
    mut removed: RemovedComponents<Signal>,
) {
    let now = time.elapsed_secs_f64();
    let rows_changed = !added.is_empty() || removed.read().count() > 0;
    let keys_changed = matches!(order.column, SortColumn::Value | SortColumn::Updated)
        && !changed.is_empty();
    let due = now - order.sorted_at_s >= 0.5;
    if !(order.stale || rows_changed || (keys_changed && due)) {
        return;
    }
    let start = Instant::now();
    let mut rows: Vec<_> = sensors.iter().collect();
    let column = order.column;
    rows.sort_by(|(_, a, va), (_, b, vb)| {
        let ordering = match column {
            SortColumn::Tag => a.tag.cmp(&b.tag),
            SortColumn::Area => a.area.cmp(b.area),
            SortColumn::Value => va.value.total_cmp(&vb.value),
            SortColumn::Unit => a.unit.cmp(b.unit),
            SortColumn::Updated => va.at_s.total_cmp(&vb.at_s),
        };
        // Ties broken by tag, so that equal keys keep a stable order.
        ordering.then_with(|| a.tag.cmp(&b.tag))
    });
    if !order.ascending {
        rows.reverse();
    }
    order.entities = rows.into_iter().map(|(entity, ..)| entity).collect();
    order.stale = false;
    order.sorted_at_s = now;
    order.sort_ms = start.elapsed().as_secs_f64() * 1000.0;
}
```

A new sort column, or rows added or removed, re-sort at once. Changed values re-sort
only if the key depends on them, and at most twice a second; `Changed<Value>` compares
change ticks (Volume 1, Chapter 5), not values. Ties are broken by tag, so rows with
equal keys keep their order between sorts.

![Ten thousand sensor entities in egui_table, most recently updated first. The status line reports 38 rows fetched in the last pass, the table drawn in 0.35 ms and the last sort, by update time, in 0.88 ms. The order is up to 0.34 s old: rows updated since show their new values in place without moving.](../images/screens/ch02_big_table.png)

The screenshot shows both at work: the order is a third of a second old, and rows
updated since show their current values without moving. The table took 0.35 ms to draw
on the machine used for this chapter, and the sort 0.88 ms in the dev profile. Drawing
does not grow with the number of rows; sorting does, and at a million rows it would
take on the order of a hundred milliseconds and belong on a task (Volume 1, Chapter
13), with the table showing the previous order meanwhile.

> [!NOTE]
> On its first frame, `egui_table` measures every column in an invisible sizing pass
> and sizes it to its content, whatever width you passed to `Column::new`. To keep a
> column wider than its content, give it a `range`, as the example does. Widths the
> user drags are kept in egui's memory under the table's id.

## Trends with egui_plot

A trend is Volume 1, Chapter 23's plot over a long history. Every sensor of the cell
samples once per second of device time and starts with a day of history: 86,400
samples for a plot about a thousand pixels wide, or eighty-six segments per pixel
column for egui to tessellate in every frame. A history is a ring buffer of samples in
device time:

```rust
/// The history of one signal: samples `[t, value]` in device time, oldest
/// first, at most `capacity` of them.
#[derive(Clone, Debug)]
pub struct Trend {
    samples: VecDeque<[f64; 2]>,
    capacity: usize,
}
```

```rust
/// Appends a sample. Device time never runs backwards within one
/// signal; a sample older than the newest one is a device fault, and is
/// dropped so that the history stays sorted.
pub fn push(&mut self, t: f64, value: f64) {
    if self.samples.back().is_some_and(|last| t < last[0]) {
        return;
    }
    if self.samples.len() == self.capacity {
        self.samples.pop_front();
    }
    self.samples.push_back([t, value]);
}
```

The samples stay sorted by time, which makes the rest fast; a sample older than the
newest is a device fault and is dropped. The time is the device's timestamp (Volume 2,
Chapter 6), never the frame time, which would plot the network's jitter rather than
the process.

### Two points per pixel column

Keeping every *n*th sample is the obvious reduction, and wrong for engineering data: a
two-second spike falls between the kept samples, and the plot shows a quiet day. The
reduction that keeps what matters splits the visible time range into one slice per
pixel column and keeps the lowest and the highest sample of each:

```rust
/// The samples between `t0` and `t1`, reduced to at most two per column
/// when there are more than that: the lowest and the highest value of
/// each of `columns` equal slices of time, in the order they occurred.
/// A line through them covers nearly the same pixels as the full line.
pub fn envelope(&self, t0: f64, t1: f64, columns: usize) -> Vec<[f64; 2]> {
    // One sample beyond each end, so the line reaches the plot's edges.
    let start = self
        .samples
        .partition_point(|s| s[0] < t0)
        .saturating_sub(1);
    let end =
        (self.samples.partition_point(|s| s[0] <= t1) + 1).min(self.samples.len());
    if start >= end {
        return Vec::new();
    }
    let visible = self.samples.range(start..end);
    let columns = columns.max(1);
    if end - start <= 2 * columns {
        return visible.copied().collect();
    }

    let width = (t1 - t0) / columns as f64;
    let column_of =
        |t: f64| ((t - t0) / width).floor().clamp(-1.0, columns as f64) as i64;
    let mut out = Vec::with_capacity(2 * columns + 4);
    let mut current: Option<(i64, [f64; 2], [f64; 2])> = None; // column, min, max
    for &sample in visible {
        let column = column_of(sample[0]);
        match &mut current {
            Some((c, min, max)) if *c == column => {
                if sample[1] < min[1] {
                    *min = sample;
                }
                if sample[1] > max[1] {
                    *max = sample;
                }
            }
            _ => {
                if let Some((_, min, max)) = current.take() {
                    push_pair(&mut out, min, max);
                }
                current = Some((column, sample, sample));
            }
        }
    }
    if let Some((_, min, max)) = current {
        push_pair(&mut out, min, max);
    }
    out
}
```

Two binary searches find the visible range, plus one sample beyond each end so that
the line reaches the edges. One pass then collects each column's minimum and maximum,
in the order they occurred. A line through them covers nearly the same pixels as the
full line, with at most two points per column, and every spike survives as the
maximum of its column. (Exactly the same pixels would take each column's first and
last samples too, four points per column.) The crate's test
`the_envelope_keeps_a_short_spike_that_striding_loses` checks it against keeping every
108th sample, which gives as many points and loses the spike.

### The plot

The plot asks for the envelope of what it shows:

```rust
/// One linked trend plot. In auto-bounds mode the plot shows the whole
/// history; once the user zooms or pans, only what is visible is reduced.
/// Returns the number of points handed to egui.
fn trend_plot(
    ui: &mut egui::Ui,
    id: &str,
    series: &[(&str, &crate::trend::Trend)],
    limit: Option<(&str, f64)>,
    height: f32,
    time_of_day: bool,
) -> usize {
    let mut drawn = 0;
    let mut plot = Plot::new(id)
        .height(height)
        .legend(Legend::default())
        .link_axis("trends", [true, false])
        .link_cursor("trends", [true, false]);
    if time_of_day {
        plot = plot
            .x_grid_spacer(uniform_grid_spacer(time_grid))
            .x_axis_formatter(|mark: GridMark, range| {
                clock_text(mark.value, range.end() - range.start() < 600.0)
            });
    }
    plot.show(ui, |plot_ui| {
        let bounds = plot_ui.plot_bounds();
        let columns = plot_ui.transform().frame().width().max(1.0) as usize;
        for (i, (name, trend)) in series.iter().enumerate() {
            let (t0, t1) = if plot_ui.auto_bounds().x {
                trend.span().unwrap_or((0.0, 1.0))
            } else {
                (bounds.min()[0], bounds.max()[0])
            };
            let points = trend.envelope(t0, t1, columns);
            drawn += points.len();
            let color = SERIES_COLORS[i % SERIES_COLORS.len()];
            plot_ui.line(Line::new(*name, PlotPoints::new(points)).color(color));
        }
        if let Some((name, limit)) = limit {
            plot_ui.hline(
                HLine::new(name, limit).color(egui::Color32::from_rgb(200, 60, 50)),
            );
        }
    });
    drawn
}
```

Inside `show`, `plot_bounds()` returns the previous frame's bounds and
`transform().frame()` the plot's area, so the envelope matches what the user sees. In
auto-bounds mode, though, the plot fits its bounds to the data it is given, and data
reduced to last frame's bounds (on the first frame, a small range around the origin)
could never grow them. So the envelope covers the whole history until the user zooms
or pans.

The x axis shows times of day, with a grid spacer at whole hours and minutes; egui's
default spacer uses powers of ten of the axis value, which for seconds puts lines at
05:33, 08:20 and 11:06. The limit is a horizontal line. And `link_axis` and
`link_cursor` give a station's two plots one x range and one cursor, so zooming one
zooms both.

In the workbench's screenshot (in the walkthrough below), the two trends of the
coating station show 172,810 samples with 3,971 points. At the right edge of the
vibration trend, a vertical line reaches the limit: the two seconds in which the
station's bearing failed and the vibration rose above 4.5 mm/s. The envelope kept them.

## Files with rfd

Volume 1, Chapter 26 opened files by drag and drop and stored the last one in the
settings. Users also expect "Open..." and "Save As...", and they expect the dialog of
their operating system, with its favorites, recent folders and network drives. `rfd`
provides native dialogs on Windows, macOS and Linux (where it uses the XDG desktop
portal, with `zenity` as a fallback).

`rfd::FileDialog` blocks until the user closes the dialog, and the frame loop with it:
no rendering, no simulation, no network. `AsyncFileDialog` has the same builder and
returns a future. Where to call it is the subtle part. In `rfd`'s macOS backend, the
dialog is created when you *call* `pick_file`, not when the future is polled, and
AppKit creates windows only on the main thread. Called elsewhere, `rfd` hands the work
to the main thread's event loop and waits. From a system on a Bevy worker thread, that
wait cannot end: the main thread returns to the event loop only after the schedule,
including that very system, has finished. `rfd`'s documentation gives the rule: open
the dialog on the main thread, and await it elsewhere.

The workbench therefore splits the job in two:

```rust
/// Opens the dialogs that were asked for. `NonSendMarker` keeps the system
/// on the main thread: on macOS, rfd shows the dialog during the call to
/// `pick_file` or `save_file`, not when the future is first polled, and
/// AppKit accepts windows only from the main thread. What the future waits
/// for, the user, can then be awaited anywhere.
fn show_dialogs(
    _main_thread: NonSendMarker,
    mut requests: MessageReader<OpenDialog>,
    mut pending: ResMut<PendingDialog>,
    window: Query<&RawHandleWrapper, With<PrimaryWindow>>,
    localization: Res<Localization>,
) {
    for &OpenDialog(request) in requests.read() {
        if pending.0.is_some() {
            continue; // one dialog at a time
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .add_filter(localization.text("filter-csv"), &["csv"]);
        if let Ok(handle) = window.single() {
            // SAFETY: this system runs on the main thread, where a window
            // handle may be used on every platform.
            let handle = unsafe { handle.get_handle() };
            dialog = dialog.set_parent(&handle);
        }
        let pool = IoTaskPool::get();
        let task = match request {
            FileRequest::OpenRecording => {
                let chosen = dialog
                    .set_title(localization.text("dialog-open-recording"))
                    .pick_file();
                pool.spawn(
                    async move { chosen.await.map(|file| file.path().to_owned()) },
                )
            }
            FileRequest::ExportAlarms => {
                let chosen = dialog
                    .set_title(localization.text("dialog-export-alarms"))
                    .set_file_name("alarms.csv")
                    .save_file();
                pool.spawn(
                    async move { chosen.await.map(|file| file.path().to_owned()) },
                )
            }
        };
        pending.0 = Some((request, task));
    }
}

/// Checks once per frame whether the open dialog was closed.
fn finish_dialogs(
    mut pending: ResMut<PendingDialog>,
    mut chosen: MessageWriter<FileChosen>,
) {
    let Some((request, task)) = &mut pending.0 else {
        return;
    };
    let Some(result) = check_ready(task) else {
        return; // still open
    };
    let request = *request;
    pending.0 = None;
    // `None` means the user cancelled.
    if let Some(path) = result {
        chosen.write(FileChosen { request, path });
    }
}
```

`show_dialogs` takes a `NonSendMarker`, the system parameter that tells the scheduler
to run the system on the main thread. There it builds the dialog, and `pick_file` or
`save_file` shows it (on macOS, as a sheet attached to the window). The future, which
only waits for the user, goes to the `IoTaskPool`. `finish_dialogs` polls the task
once per frame with `check_ready`, and when the user has chosen, it sends a
`FileChosen` message; `None` means the user canceled.

`set_parent` attaches the dialog to the window: on Windows it makes the dialog modal,
and on macOS `rfd` would otherwise fall back to the application's main window. The
handle comes from the window's `RawHandleWrapper` component; getting it is `unsafe`,
because some platforms allow window operations only on the main thread, which is where
this system runs.

On the Mac this chapter was written on, opening the dialog cost one long frame, about
a quarter of a second in which AppKit created the panel; every frame after it took its
usual 16 ms while the dialog stayed open.

![A file dialog without a blocked frame. The menu asks for a dialog; show_dialogs, on the main thread, opens it and hands the waiting to a task; finish_dialogs polls the task every frame and sends FileChosen, the same message that the recent files and scripts send.](../images/ch02-file-dialog.svg)

The message is the seam that keeps the rest simple. What happens to a chosen file does
not depend on how it was chosen:

```rust
/// What happens to a chosen file does not depend on how it was chosen.
fn handle_files(
    mut chosen: MessageReader<FileChosen>,
    mut commands: Commands,
    mut settings: ResMut<WorkbenchSettings>,
    alarms: Res<Alarms>,
    localization: Res<Localization>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
) {
    for FileChosen { request, path } in chosen.read() {
        let file = Arg::Text(file_name(path));
        match request {
            FileRequest::OpenRecording => match read_recording(path) {
                Ok(recording) => {
                    let args = vec![
                        ("file", file),
                        ("rows", Arg::Number(recording.rows as f64)),
                        ("series", Arg::Number(recording.series.len() as f64)),
                    ];
                    log.add(clock.now_s, "log-recording", args);
                    commands.insert_resource(recording);
                    remember(&mut settings, path);
                    commands.queue(SaveSettingsDeferred(Duration::from_millis(500)));
                }
                Err(reason) => {
                    let args = vec![("file", file), ("reason", Arg::Text(reason))];
                    log.add(clock.now_s, "log-recording-failed", args);
                }
            },
            FileRequest::ExportAlarms => {
                match write_alarms(path, &alarms.0, &localization) {
                    Ok(count) => {
                        let args =
                            vec![("count", Arg::Number(count as f64)), ("file", file)];
                        log.add(clock.now_s, "log-export", args);
                    }
                    Err(reason) => {
                        log.add(
                            clock.now_s,
                            "log-export-failed",
                            vec![("reason", Arg::Text(reason))],
                        );
                    }
                }
            }
        }
    }
}
```

The recent files, the demo script at 4 seconds and a test all send the same message,
with no dialog at all. Recordings are small, so they are read synchronously; a large
file would be read on the `IoTaskPool` and delivered by a message, like the dialog's
result. The recent files themselves are a user setting, stored with Volume 1, Chapter
26's `bevy_settings`:

```rust
/// The user's choices that are not the layout: plain values, saved by
/// `bevy_settings` to `settings.toml` (Volume 1, Chapter 26).
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug, Default)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "workbench")]
struct WorkbenchSettings {
    /// Empty until the user picks a language in the menu.
    language: String,
    /// The most recently opened recordings, newest first.
    recent: Vec<String>,
}
```

For "Discard unsaved changes?" questions, `rfd::MessageDialog` and
`AsyncMessageDialog` show native message boxes, with the same main-thread rule.

## Remembering the layout

A user who arranged their views expects to find them again tomorrow. Volume 1, Chapter
26's settings are reflected values written as TOML, and a `DockState` is serde data
with no `Reflect`; the layout is also large, machine-written, and reset or shared as a
whole. The workbench keeps it in a file of its own, `layout.ron`, next to
`settings.toml` in the user's preferences directory:

```rust
/// The layout and where it is saved. `saved` is the text last written, so
/// that the layout is written only when it changed.
#[derive(Resource)]
struct Layout {
    dock: DockState<View>,
    path: Option<PathBuf>,
    saved: String,
}
```

```rust
/// Twice a second, writes the layout if it differs from what was last
/// written. Saving on every change, rather than at exit, survives quitting
/// from the macOS menu and crashes (Volume 1, Chapter 26).
fn save_layout(
    time: Res<Time<Real>>,
    mut next_check: Local<f64>,
    mut layout: ResMut<Layout>,
) {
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
```

Saving on change rather than at exit follows Volume 1, Chapter 26: quitting from the
macOS menu, or a crash, would lose a layout saved at exit. Comparing with the last
written text is the change detection, since a `DockState` has none of its own.

The file is the dock state as serde writes it: the surfaces, each with its node array
in heap order, the splits with their fractions, and each leaf with its tabs and the
rectangles of the last frame, which are recomputed on the next one:

```ron
(
    version: 2,
    dock: (
        surfaces: [
            Main((
                nodes: [
                    Horizontal((
                        rect: (min: (x: 0.0, y: 23.0), max: (x: 1600.0, y: 877.0)),
                        fraction: 0.64,
                        ...
                    )),
                    ...
                    Leaf((
                        ...
                        tabs: [Trends, Log],
                        active: (0),
                        ...
```

### Files from other versions

A layout file outlives the version that wrote it. Three things happen to views over
time: they are renamed, removed and added. A renamed view is the serde alias you saw on
`View::Alarms`: version 1 called it `Events`, and the alias reads the old name. A
removed view is harder, because deserializing a `DockState<View>` fails on the first
name the enum does not have, and the user loses the whole layout for one retired
view. The file is therefore read with a more forgiving tab type:

```rust
/// A view as a layout file names it. `untagged` makes serde try `Known`
/// first; any other name becomes `Unknown` instead of an error. Both write
/// the same text, so a file written with `View` reads back as `SavedView`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedView {
    Known(View),
    Unknown(String),
}

/// A layout as it is saved: the dock state and the version of the format.
#[derive(Serialize, Deserialize)]
pub struct LayoutFile<T> {
    pub version: u32,
    pub dock: DockState<T>,
}

/// Version 1 named the alarm list `Events`; version 2 renamed it and added
/// the log.
pub const LAYOUT_VERSION: u32 = 2;
```

`#[serde(untagged)]` makes serde try each variant in turn: a name `View` knows becomes
`Known`, any other becomes `Unknown`. RON writes a unit variant as its bare name, and
the untagged enum reads `Oee` as `Unknown("Oee")` as happily as `Scene` as
`Known(View::Scene)`, so files written with `View` read back unchanged. Restoring maps
the one onto the other:

```rust
/// A restored layout, and what had to change to restore it.
pub struct Restored {
    pub dock: DockState<View>,
    /// Views the file named that this version does not have (or names twice).
    pub dropped: Vec<String>,
    /// Views this version has that the file did not name.
    pub added: Vec<View>,
}

/// Reads a layout written by this or an older version of the application.
pub fn from_ron(text: &str) -> Result<Restored, String> {
    let file: LayoutFile<SavedView> = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.version > LAYOUT_VERSION {
        return Err(format!(
            "layout version {} is newer than this tool",
            file.version
        ));
    }
    // Keep the views this version knows, each once; a tab id must be unique.
    let mut seen = HashSet::new();
    let mut dropped = Vec::new();
    let mut dock = file.dock.filter_map_tabs(|saved| match saved {
        SavedView::Known(view) if seen.insert(*view) => Some(*view),
        SavedView::Known(view) => {
            dropped.push(format!("{view:?} (twice)"));
            None
        }
        SavedView::Unknown(name) => {
            dropped.push(name.clone());
            None
        }
    });
    // `filter_map_tabs` keeps an emptied main surface, as a tree of empty
    // nodes; with no tab left in it there is nothing to restore.
    let has_main = matches!(
        dock.get_surface(SurfaceIndex::main()),
        Some(Surface::Main(tree)) if tree.num_tabs() > 0
    );
    if !has_main {
        dock = DockState::new(Vec::new());
    }
    let added: Vec<View> = View::ALL
        .into_iter()
        .filter(|view| dock.find_tab(view).is_none())
        .collect();
    for &view in &added {
        add_view(&mut dock, view);
    }
    Ok(Restored {
        dock,
        dropped,
        added,
    })
}
```

`filter_map_tabs` builds a dock state of another tab type, dropping the tabs for which
the closure returns `None` and repairing the tree around them: an emptied group
disappears and its sibling takes the space. The closure drops unknown views, and a
view named twice in a hand-edited file, because tab ids must be unique. One case needs
a check: `filter_map_tabs` keeps a main surface it emptied, as a tree of empty nodes,
so a file with nothing usable starts from an empty dock instead. Views the file did
not name are added at their usual place, by the same function that reopens a closed
view from the View menu:

```rust
/// Opens a view that is not in the layout, next to the view it is usually
/// grouped with, or in the first tab group if that one is closed too.
pub fn add_view(dock: &mut DockState<View>, view: View) {
    if dock.find_tab(&view).is_some() {
        return;
    }
    if dock.main_surface().is_empty() {
        *dock.main_surface_mut() = Tree::new(vec![view]);
        return;
    }
    let neighbor = match view {
        View::Scene => None,
        View::Stations => Some(View::Alarms),
        View::Trends => Some(View::Log),
        View::Alarms => Some(View::Stations),
        View::Log => Some(View::Trends),
    };
    match neighbor.and_then(|n| dock.find_tab(&n)) {
        Some(path) => {
            dock.set_focused_node_and_surface(path.node_path());
            dock.push_to_focused_leaf(view);
        }
        None => dock.push_to_first_leaf(view),
    }
}
```

Finally, the version number lets the tool refuse a file from a *newer* version, whose
format it cannot know, instead of misreading it. The headless program
`ch02_layout_roundtrip` exercises all of it:

```rust
let default = layout::default_layout();
println!("default layout:");
print_tree(&layout::describe(&default));

let text = layout::to_ron(&default).expect("a layout serializes");
let Restored {
    dock,
    dropped,
    added,
} = layout::from_ron(&text).expect("it reads back");
println!(
    "saved as {} bytes of RON; read back {}, {} dropped, {} added",
    text.len(),
    if layout::describe(&dock) == layout::describe(&default) {
        "unchanged"
    } else {
        "CHANGED"
    },
    dropped.len(),
    added.len()
);
```

```rust
let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/layouts");
let old =
    std::fs::read_to_string(dir.join("layout_v1.ron")).expect("the file exists");
let restored = layout::from_ron(&old).expect("a version 1 layout reads");
println!("\nlayout_v1.ron:");
print_tree(&layout::describe(&restored.dock));
println!("  dropped: {:?}", restored.dropped);
println!("  added:   {:?}", restored.added);

let newer = old.replace("version: 1", "version: 3");
match layout::from_ron(&newer) {
    Ok(_) => println!("\na version 3 layout was read"),
    Err(reason) => println!("\na version 3 layout is refused: {reason}"),
}
```

```sh
cargo run -p ch02-workbench --example ch02_layout_roundtrip
```

```text
default layout:
  side by side, 0.64
    one above the other, 0.62
      [Scene]
      [Trends, Log]
    one above the other, 0.50
      [Stations]
      [Alarms]
saved as 3006 bytes of RON; read back unchanged, 0 dropped, 0 added

layout_v1.ron:
  side by side, 0.70
    [Scene, Trends, Log]
    one above the other, 0.50
      [Stations]
      [Alarms]
  dropped: ["Oee"]
  added:   [Log]

a version 3 layout is refused: layout version 3 is newer than this tool
```

The version 1 file in `assets/layouts/` had the scene and the trends in one group, and
stations with an `Oee` view over `Events`. Restored, `Oee` is gone, `Events` is the
alarm list, and the log, new in version 2, joined the trends. The workbench writes the
same report to its log, so a user who misses a view after an update can see why. The
tests in `tests/layout.rs` add a view named twice, a file of unknown views only, a
closed view reopened next to its neighbor, and a rearranged layout, with a floating
window, saved to a file and restored.

## Localizing a tool

Tools in plants and laboratories are used by people who do not all read English, and
an operator who misreads a label is not a cosmetic problem. Messages have variables
("3 stations waiting") and plural rules that differ between languages, numbers use a
decimal comma in much of Europe, and some things must not be translated at all: signal
tags, station codes, unit symbols.

Project Fluent, designed by Mozilla, handles exactly this. A translation file holds
one message per id, and each language's file decides the grammar of its own messages,
so plural categories never leak into the code. The workbench's English file has
entries like these:

```text
view-trends = Trends
alarm-high = { $value } { $unit }, above the limit of { $limit } { $unit }
status-blocked =
    { $count ->
        [0] No station waiting
        [one] One station waiting
       *[other] { $count } stations waiting
    }
```

and the German one the same ids:

```text
view-trends = Verläufe
alarm-high = { $value } { $unit }, über der Grenze von { $limit } { $unit }
status-blocked =
    { $count ->
        [0] Keine Station wartet
        [one] Eine Station wartet
       *[other] { $count } Stationen warten
    }
```

The `->` block selects a variant by the value of `$count`: first by exact match
(`[0]`), then by the language's plural category, with `*` marking the default. The
code only asks for `status-blocked` with a count.

### Fluent without bevy_fluent

`bevy_fluent` integrates Fluent with Bevy's assets, but when this chapter was written
its newest release was for Bevy 0.19, with the port to 0.20 an open pull request. Its
release for 0.20 came ten days later, and the end of this section runs it next to what
is built here. Fluent itself does not depend on Bevy: `fluent-bundle` parses `.ftl`
files and formats messages, and an asset loader of twenty lines connects it to Bevy, the
fallback this volume's plan named:

```rust
/// A parsed `.ftl` file. `FluentResource` keeps its source text and the
/// syntax tree that points into it; the `Arc` lets several bundles share it.
#[derive(Asset, TypePath)]
pub struct FtlFile(pub Arc<FluentResource>);

#[derive(Default, TypePath)]
pub struct FtlLoader;

impl AssetLoader for FtlLoader {
    type Asset = FtlFile;
    type Settings = ();
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<FtlFile, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let text = String::from_utf8(bytes)?;
        // Fluent recovers from syntax errors: a broken message becomes
        // "junk" and the rest of the file still works. A translator's typo
        // should cost one message, not the whole language.
        let resource = match FluentResource::try_new(text) {
            Ok(resource) => resource,
            Err((resource, errors)) => {
                for error in errors {
                    warn!("{}: {error}", load_context.path());
                }
                resource
            }
        };
        Ok(FtlFile(Arc::new(resource)))
    }

    fn extensions(&self) -> &[&str] {
        &["ftl"]
    }
}
```

A `FluentResource` keeps its source text with the syntax tree that points into it. It is
in an `Arc` so that the asset and the bundles built from it share one parsed copy. The
loader is lenient on purpose: Fluent's parser turns a broken message into "junk" and
keeps the rest, so a translator's typo costs one message, not the language. Translations
are assets, so with the `dev` feature's file watcher (Volume 1, Chapter 16) a translator
can edit `assets/i18n/de/workbench.ftl` while the tool runs. English is compiled in:

```rust
/// English is compiled in. The tool has text from its first frame on, and a
/// message missing from a translation falls back to it.
const ENGLISH: &str = include_str!("../assets/i18n/en/workbench.ftl");
```

That gives the tool text from its first frame, before any asset has loaded, and a
fallback for every message a translation lacks. `Localization` holds the bundle of the
language in use with the English one behind it:

```rust
/// The texts of the language in use, with English behind them.
#[derive(Resource)]
pub struct Localization {
    language: LanguageIdentifier,
    bundle: Bundle,
    english: Bundle,
    decimal_comma: bool,
}

impl Localization {
    /// Picks the best language for `requested` among those with a file in
    /// `files` (plus English and pseudo-English), and builds its bundle.
    pub fn new(requested: &str, files: &HashMap<String, Arc<FluentResource>>) -> Self {
        let english_resource = Arc::new(
            FluentResource::try_new(ENGLISH.to_owned())
                .expect("the English texts parse"),
        );
        let default: LanguageIdentifier = "en".parse().expect("a valid language id");
        let mut available = vec![default.clone(), PSEUDO.parse().expect("a valid id")];
        available.extend(files.keys().filter_map(|id| id.parse().ok()));
        let requested: Vec<LanguageIdentifier> =
            requested.parse().into_iter().collect();
        // "de-CH" finds "de"; "fr" finds nothing and gets the default.
        let language = negotiate_languages(
            &requested,
            &available,
            Some(&default),
            NegotiationStrategy::Lookup,
        )[0]
        .clone();

        let english = bundle_for(&default, english_resource.clone());
        let resource = files
            .get(&language.to_string())
            .cloned()
            .unwrap_or(english_resource);
        let mut bundle = bundle_for(&language, resource);
        if language == PSEUDO {
            bundle.set_transform(Some(pseudo));
        }
        Self {
            decimal_comma: uses_decimal_comma(&language),
            language,
            bundle,
            english,
        }
    }

    pub fn language(&self) -> &LanguageIdentifier {
        &self.language
    }

    pub fn text(&self, id: &str) -> String {
        self.format(id, None)
    }

    pub fn text_with(&self, id: &str, args: &FluentArgs) -> String {
        self.format(id, Some(args))
    }

    /// The language's bundle first, then English; a message missing from
    /// both shows its id, which is easy to spot and to search for.
    fn format(&self, id: &str, args: Option<&FluentArgs>) -> String {
        for bundle in [&self.bundle, &self.english] {
            if let Some(pattern) = bundle.get_message(id).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, args, &mut errors);
                for error in errors {
                    warn!("message {id}: {error}");
                }
                return text.into_owned();
            }
        }
        format!("<{id}>")
    }
```

`negotiate_languages`, from `fluent-langneg` (already a dependency of
`fluent-bundle`), picks the best available language: `de-CH` finds `de`, and `fr` gets
the default. `format` tries the language, then English, and shows a message missing
from both as its id in angle brackets, ugly on purpose so that it is easy to spot. A
system rebuilds the resource when the user picks a language or a translation file
loads or changes:

```rust
/// Rebuilds the localization when the user picks another language, and when
/// a translation file finishes loading or changes on disk (hot reloading).
fn rebuild_localization(
    requested: Res<RequestedLanguage>,
    files: Res<TranslationFiles>,
    assets: Res<Assets<FtlFile>>,
    mut events: MessageReader<AssetEvent<FtlFile>>,
    mut localization: ResMut<Localization>,
) {
    let files_changed = events
        .read()
        .any(|e| matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }));
    if !requested.is_changed() && !files_changed {
        return;
    }
    let loaded: HashMap<String, Arc<FluentResource>> = files
        .0
        .iter()
        .filter_map(|(id, handle)| Some((id.clone(), assets.get(handle)?.0.clone())))
        .collect();
    *localization = Localization::new(&requested.0, &loaded);
}
```

The replaced resource is marked changed, and a system in the example sets
`egui_dock`'s `Translations` from it, so the dock's own menus switch too. The views
need no notification: they look up their texts in every frame.

### Numbers, facts and invisible characters

Three findings of the workbench's localization are worth knowing before they find you.

**Numbers are yours.** Fluent selects plural forms from numbers, but `fluent-bundle`
writes numbers with Rust's `f64` formatting in every language, and of its `NUMBER`
options it applies only a minimum count of fraction digits. German readers would see
`21.456` where they expect `21,5`. The views format numbers themselves and hand Fluent
the text:

```rust
/// A number with a fixed count of decimals, in the language's notation.
/// Fluent selects plural forms, but `fluent-bundle` writes numbers with
/// Rust's `f64` formatting in every language, so the views format
/// decimals themselves and hand Fluent the finished text.
pub fn number(&self, value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    if self.decimal_comma {
        text.replace('.', ",")
    } else {
        text
    }
}
```

A real tool would take its formats from a locale library such as ICU4X; the workbench
needs a decimal separator. Counts stay numbers, so that Fluent can choose "Eine
Station" or "3 Stationen".

**Store facts, not sentences.** An alarm is shown for hours, perhaps after the user
switched language; stored as text, the list would mix languages. Alarms and log
entries keep a message id and their arguments as plain data, and the views build the
sentence when they draw it:

```rust
/// An alarm's message, built from its facts in the language in use.
pub fn alarm_message(alarm: &Alarm, localization: &Localization) -> String {
    match alarm.kind {
        AlarmKind::High { value, limit } => {
            let mut args = fluent_bundle::FluentArgs::new();
            args.set("value", localization.number(value, 1));
            args.set("limit", localization.number(limit, 1));
            args.set("unit", alarm.unit);
            localization.text_with("alarm-high", &args)
        }
        AlarmKind::Down => localization.text("alarm-down"),
    }
}
```

The alarm export writes the message in the language in use, next to the source and the
time, which are the same in every language.

**Isolation marks.** Fluent wraps every placeable in the Unicode marks U+2068 and
U+2069, so that a right-to-left name displays correctly inside left-to-right text.
egui draws nothing for them, but they stay in the strings: an exported CSV cell then
holds invisible characters, and searching it for "5,7" fails. The workbench shows no
right-to-left text, so its bundles call `set_use_isolating(false)`; a tool that shows
Arabic or Hebrew names should keep them and strip them where text leaves the tool.

### Pseudo-localization

Most localization bugs are found weeks after release: a label clipped because German
is longer, a message that never went through the translation files.
Pseudo-localization finds them on the developer's machine. Fluent bundles accept a
transform for every text fragment, and the workbench's pseudo-English swaps letters
for accented look-alikes and makes every fragment a third longer:

```rust
/// Pseudo-localization: accented look-alikes, so that text that bypasses
/// the translation files stands out, and a third more length, about what
/// German needs, so that labels that would be clipped are clipped now.
fn pseudo(text: &str) -> Cow<'_, str> {
    let mut out = String::with_capacity(2 * text.len());
    for c in text.chars() {
        out.push(match c {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ö',
            'u' => 'ü',
            'c' => 'ç',
            'n' => 'ñ',
            's' => 'š',
            'A' => 'Å',
            'E' => 'É',
            'O' => 'Ø',
            'S' => 'Š',
            other => other,
        });
    }
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    out.extend(std::iter::repeat_n('~', letters.div_ceil(3)));
    Cow::Owned(out)
}
```

With `--lang en-XA`, every text from the translation files looks like "Štátíöñš~~~",
while tags, station codes and numbers stay plain, as they should. Anything else that
stays plain came from a literal in the code. The first pseudo-localized run of this
example found one, the legend entry `"limit"` of the trends; it now comes from the
translation files, as the German screenshot shows:

![The workbench in German, started with --lang de: menus, view titles, the dock's tabs, the station table's headers and states, the alarm messages and the status line come from the German translation file, with decimal commas; station codes, tags and units are data and stay as they are.](../images/screens/ch02_workbench_de.png)

### bevy_fluent next to the loader

`bevy_fluent` 0.16.0, its release for Bevy 0.20, came out on 26 October 2026, ten days
after this chapter was written: a contributor's port, open since 12 October, merged by a
collaborator of the project, who published the release three minutes later. It has two
loaders. One reads a `.ftl` file as a `ResourceAsset`; the other reads a manifest, a
`.ftl.ron` or `.ftl.yml` file that names a language and its files, and builds a
`BundleAsset` from them, a Fluent bundle for that language. A `Locale` resource holds the requested language and a
default, and the system parameter `LocalizationBuilder` turns a loaded folder into a
`Localization`, the folder's bundles in the order in which to try them. The workbench's
files need one manifest each, next to them:

```ron
(
    locale: "de",
    resources: ["workbench.ftl"],
)
```

The workbench keeps its own loader, for reasons this section ends with, so `bevy_fluent`
is a development dependency of the chapter's crate, for one program:

```toml
[dev-dependencies]
# Project Fluent's Bevy plugin, released for Bevy 0.20 after this chapter was
# written; `ch02_bevy_fluent` runs it next to the chapter's loader. It brings
# a second Fluent: `fluent` 0.16.1, on `fluent-bundle` 0.15 (0.16.2, on
# `fluent-bundle` 0.16, was yanked), whose types are not the workbench's.
bevy_fluent = "0.16.0"
fluent = "0.16.1"
# The `Content` trait, through which `bevy_fluent` formats messages.
fluent_content = "0.0.5"
```

`ch02_bevy_fluent` (headless) adds `FluentPlugin`, loads `assets/i18n/` as a folder, and
builds the chapter's `Localization` from the same files:

```rust
fn load_folder(mut commands: Commands, asset_server: Res<AssetServer>) {
    // Every file under `assets/i18n/`: the two `.ftl` files and the two
    // manifests, `en/workbench.ftl.ron` and `de/workbench.ftl.ron`.
    commands.insert_resource(Translations(asset_server.load_folder("i18n")));
}
```

Once the folder has loaded, it asks both for the same languages. `LocalizationBuilder`
reads `Locale`, so a system that changes the one and uses the other needs them in a
`ParamSet`; a tool would change `Locale` in one system and rebuild in another:

```rust
println!("\nrequested  bevy_fluent's chain  the chapter's language");
for requested in ["de-CH", "de", "fr", "en-XA"] {
    *params.p0() = Locale::new(id(requested)).with_default(id("en"));
    let localization = params.p1().build(&folder.0);
    let chain: Vec<String> =
        localization.locales().map(ToString::to_string).collect();
    let chapter = chapter_localization(requested);
    println!(
        "{requested:<10} {:<20} {}",
        chain.join(", "),
        chapter.language()
    );
}
```

Messages with arguments go through `fluent_content`'s `Content` trait, as a `Request`:

```rust
// The chapter's arguments are `fluent_bundle::FluentArgs` (0.16);
// `bevy_fluent`'s are `fluent::FluentArgs`, from `fluent-bundle` 0.15.
let mut args = fluent::FluentArgs::new();
args.set("count", 3);
let blocked = fluent.content(Request::new("status-blocked").args(&args));
let mut args = fluent::FluentArgs::new();
args.set("value", chapter.number(21.456, 1));
args.set("limit", chapter.number(20.0, 1));
args.set("unit", "°C");
let alarm = fluent.content(Request::new("alarm-high").args(&args));
```

```sh
cargo run -p ch02-workbench --example ch02_bevy_fluent
```

```text
first frame, German requested:
  the chapter's Localization: "File" (en)
  bevy_fluent's folder: Loading, no text
folder loaded in frame 14

requested  bevy_fluent's chain  the chapter's language
de-CH      de, en               de
de         de, en               de
fr         en                   en
en-XA      en                   en-XA

in German   bevy_fluent / the chapter
menu-file   Some("Datei")
            "Datei"
```

The words agree; nearly everything around them differs, in eight ways (the frame in
which the folder loaded varies from run to run).

**A chain, not a fallback.** `bevy_fluent` negotiates with `fluent-langneg`'s
`Filtering` strategy: every loaded language that matches the request, best first, then
the default. The chapter's `Lookup` picks one language, with English behind it in
`format`. With two languages the two agree. With a regional file next to a general one,
`de-AT` next to `de`, a request for `de-AT` gets both in `bevy_fluent`'s chain, the
Austrian one first, and a message missing from it comes from the German file.

**No text before the folder.** The chapter's English is compiled in, so the workbench
has text in its first frame, English until German has loaded. `bevy_fluent` has none
until its folder has loaded, and no way to make a bundle from a string. A manifest does
not help: it names its files relative to itself, but the loader joins the names to the
manifest's path without its asset source. Loaded from `memory://` in this chapter's
trial, the German manifest read its `.ftl` file from the assets folder, and a manifest
under `embedded://` would do the same. A tool on `bevy_fluent` shows a loading screen,
or nothing, for its first frames.

**Closed bundles.** The loader builds each bundle and hands it out behind an `Arc`, and
nothing in the crate changes one afterwards. Its bundles keep Fluent's defaults:
isolation marks around every placeable, as the output shows, and no transform, so no
pseudo-localization (`en-XA` gets English). A tool that exports text strips the marks
itself.

**A missing message is `None`.** `content` returns an `Option`, and the application
decides what a missing message looks like; the chapter's angle brackets are one
`unwrap_or_else` away.

**Requests as strings.** `Content` also takes a request as a string,
`"id.attribute?name=value&name=value"`, which keeps a label's code short. It splits at
the first dot anywhere, though: `alarm-high?value=21.5&...` asks for the attribute
`5&limit=...` of a message called `alarm-high?value=21`, and there is none. In German,
with decimal commas, the same request works, so the bug shows in one language only.
Arguments with numbers belong in a `FluentArgs`.

**A second Fluent.** Those `FluentArgs` are not the chapter's. `bevy_fluent` 0.16
requires `fluent` 0.16, and the newest 0.16 that Cargo can pick is 0.16.1, on
`fluent-bundle` 0.15.3: 0.16.2 moved to `fluent-bundle` 0.16 in a patch release, broke
builds, and was yanked, with 0.17.0 in its place. The build has two Fluents,
`fluent-bundle` 0.15.3 for `bevy_fluent` and 0.16.0 for the workbench, just as it would
have two eguis without the workspace's pins (the next section). They compile side by
side, but a value of one is not a value of the other. A workbench on `bevy_fluent`
would move its own Fluent back to 0.15.

**One file fails every language.** Bevy's `load_folder` fails the whole folder when one
of its files fails to load. A French manifest that names a file nobody has delivered
yet fails the folder, and `LocalizationBuilder` then builds an empty `Localization`: no
French, no German, no English. With the chapter's loader, the missing file costs its own
language. A broken message costs one message with both, since both parse leniently.

**Two loaders for `.ftl`.** The chapter's loader and `bevy_fluent`'s both claim the
extension. A typed load picks a loader by type, but an untyped one, which
`load_folder` and the manifests make, takes the one registered last. With the chapter's
`LocalizationPlugin` added after `FluentPlugin`, a manifest gets an `FtlFile` where it
expects a `ResourceAsset`, `bevy_fluent`'s loader panics on an `unwrap`, and Bevy
catches the panic and fails the folder. Added before, both work. The tests in
`tests/bevy_fluent.rs` document this and the other findings.

Hot reloading works as with the chapter's loader. A manifest's files are dependencies
of its bundle: edited on disk, the file and every bundle that names it are reloaded (in
the trial, about 0.3 seconds later, the file watcher's delay), and an
`AssetEvent::<BundleAsset>::Modified` arrives. The `Localization` holds copies of the
bundles, so the tool builds it again on that event, as `rebuild_localization` does.

The workbench keeps its loader. `bevy_fluent` would save its twenty lines and bring
manifests, which pay off when a tool's texts are split into a file per view and
translated by different people, and a chain over regional files. It would cost text in
the first frame, pseudo-localization, the choice about isolation marks and a failure
that stays in its language, and it would bring a second Fluent. For a tool that opens
with a loading screen anyway and keeps its translation files complete, it is a sound
choice, once the order of the plugins is checked.

## One egui version

Nothing in Cargo makes egui crates agree on egui: two crates that depend on different
minor versions simply get two copies. The workspace pins the family in one place, with
a comment that says why, and the chapter's crate takes them from there:

```toml
# The egui family. bevy_egui 0.43 is the release line for Bevy 0.20; every crate
# below must use the same egui version (0.36), or the build would contain two
# incompatible copies of egui. A crate's version says nothing about its egui:
# egui_plot 0.37 is on egui 0.36, egui_extras 0.37 on egui 0.37. The newer
# releases noted below are on egui 0.37 and wait until bevy_egui moves.
bevy_egui = "0.43.1"
egui_plot = "0.37.0"            # 0.38 needs egui 0.37
egui_dock = "0.21.1"            # Chapter 2; 0.22 needs egui 0.37
egui_tiles = "0.17.1"           # Chapter 2; 0.18 needs egui 0.37
egui_table = "0.10.0"           # Chapter 2; 0.11 needs egui 0.37
egui_extras = "0.36.2"          # Chapter 2; 0.37 needs egui 0.37
egui-snarl = "0.12.0"           # Chapter 3; 0.13 needs egui 0.37
```

```toml
bevy_egui = { workspace = true }
egui_plot = { workspace = true }
# The `serde` feature lets a `DockState` be saved; egui_tiles has it on by
# default.
egui_dock = { workspace = true, features = ["serde"] }
egui_tiles = { workspace = true }
egui_table = { workspace = true }
egui_extras = { workspace = true }
# Native file dialogs; no Bevy or egui dependency.
rfd = "0.18.0"
# Project Fluent, through the chapter's own asset loader.
fluent-bundle = "0.16.0"
fluent-langneg = "0.13"
unic-langid = "0.9"
```

The comment about version numbers is not academic. egui 0.37 and `egui_extras` 0.37
were released on 15 October 2026, the day before this chapter was written, while
`bevy_egui` 0.43 is on egui 0.36. In a fresh project, `cargo add egui_extras` picks
the newest:

```text
      Adding egui_extras v0.37.0 to dependencies
```

and `cargo tree --duplicates` shows the result, one line of descent per copy (the
project is called `two-eguis`):

```text
accesskit v0.24.1
└── egui v0.36.2
    └── two-eguis v0.1.0 (...)

accesskit v0.25.1
└── egui v0.37.0
    └── egui_extras v0.37.0
        └── two-eguis v0.1.0 (...)
...
```

The compiler's error, when a view written against `bevy_egui`'s `Ui` hands it to the
new table builder, looks contradictory until you know the cause:

```text
error[E0308]: mismatched types
 --> src/lib.rs:3:36
  |
3 |     egui_extras::TableBuilder::new(ui)
  |     ------------------------------ ^^ expected `egui::ui::Ui`, found `Ui`
  |
note: there are multiple different versions of crate `egui` in the dependency graph
...
```

The fix is to pin `egui_extras` to 0.36.2, the last release on egui 0.36, as the
workspace does. Three days later the trap widened: `egui_plot` 0.38, `egui_tiles` 0.18
and `egui_table` 0.11 came out on 19 October, all on egui 0.37, so four of the five
crates in the workbench have a newest release that `bevy_egui` 0.43 cannot use, and
`egui_dock` 0.22 made it all five on 20 November 2026. The workspace's requirements
already keep them out. For a version below 1.0, `"0.37.0"`
means 0.37.0 or a later 0.37 patch, never 0.38, so `cargo update` cannot bring them in
either. When `bevy_egui` moves to a new egui, every crate of the family needs a release
for it before the workbench can follow, and the slowest decides. Chapter 1's
inspector shows how long that can take: `bevy-inspector-egui` released its version for
Bevy 0.20 on 17 October 2026, nine days after Bevy and a day after this chapter was
written.

## Putting it together: the workbench

The full program is `code/crates/ch02-workbench/examples/ch02_workbench/`:

```sh
cargo run -p ch02-workbench --example ch02_workbench
cargo run -p ch02-workbench --example ch02_workbench -- --lang de
```

It is a production cell of four stations in a row (press, weld, coat, pack), each with
a temperature and a vibration sensor. The model, in `src/cell.rs`, gives every sensor
a day of history and runs a short script so that every run tells the same story: the
coating station's vibration rises, crosses its limit of 4.5 mm/s at 2 seconds and
raises an alarm; at 3 seconds the station is stopped and its neighbors are blocked and
starved; at 4 seconds a script opens Volume 1, Chapter 26's sample recording through
`FileChosen`, as a user would.

The menus follow one rule: the UI records what the user chose, and an ordinary system
carries it out after the egui pass:

```rust
/// What the user chose in the menus. The UI only records the choice; an
/// ordinary system carries it out after the egui pass.
pub enum MenuAction {
    Dialog(FileRequest),
    OpenRecent(PathBuf),
    ToggleView(View),
    ResetLayout,
    Language(&'static str),
    Quit,
}

#[derive(Resource, Default)]
pub struct MenuActions(pub Vec<MenuAction>);
```

Inside the pass, the views borrow much of the world through `ViewData`; changing the
layout, writing messages, saving settings or exiting from there would mean more
parameters, more borrow conflicts and side effects in the middle of drawing.
`apply_menu_actions`, in `menu.rs`, does them in `Update`. At startup the layout is
restored, with every outcome in the log:

```rust
fn restore_layout(
    mut commands: Commands,
    options: Res<Options>,
    clock: Res<DeviceClock>,
    mut log: ResMut<ActivityLog>,
) {
    let path = options
        .layout
        .clone()
        .or_else(|| layout::default_layout_path(APP_NAME));
    let text = path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok());
    let now = clock.now_s;
    let dock = match text.as_deref().map(layout::from_ron) {
        None => {
            log.add(now, "log-layout-default", vec![]);
            layout::default_layout()
        }
        Some(Err(reason)) => {
            log.add(
                now,
                "log-layout-refused",
                vec![("reason", Arg::Text(reason))],
            );
            layout::default_layout()
        }
        Some(Ok(restored)) => {
            let shown = path.as_deref().map_or_default(file_name);
            log.add(now, "log-layout-restored", vec![("path", Arg::Text(shown))]);
            for name in restored.dropped {
                log.add(now, "log-layout-dropped", vec![("view", Arg::Text(name))]);
            }
            for view in restored.added {
                let name = format!("{view:?}");
                log.add(now, "log-layout-added", vec![("view", Arg::Text(name))]);
            }
            restored.dock
        }
    };
    commands.insert_resource(Layout {
        dock,
        path,
        saved: text.unwrap_or_default(),
    });
}
```

![The workbench five seconds after start: the scene with the stopped coating station outlined, the station table with grouped headers, the alarm list, and the trends of the selected station over the last 24 hours, 172,810 samples drawn with 3,971 points. The vibration trend ends in a spike to 5.7 mm/s, kept by the envelope.](../images/screens/ch02_workbench.png)

The screenshot shows the views working together through shared state. The coating
station, selected at start, is outlined in the scene and highlighted in the table, and
its sensors are in the trends. The alarm list has the vibration alarm, cleared because
the machine stopped, and the active "Station stopped", newest first. The status line
counts in the user's language, the recording appears as a second source of the trends,
and the log, behind the trends, lists the layout, the language and the recording.

Drag the Alarms tab onto the scene and it joins the scene's group; drag it to the
scene's right edge and it becomes a column; pull it out of the dock and it floats.
Start the program again and the layout is as you left it; View > Reset layout restores
the default. The third program, `ch02_tiles`, shows the same cell in `egui_tiles`, the
other half of the trial:

```sh
cargo run -p ch02-workbench --example ch02_tiles
```

## The twin, version 2

The workbench is Volume 3's first piece of the twin's new interface, `twin2-workbench`, in
the workspace of the twin's pieces (`code/twin/`), on the tagged release of Volume 2's
twin. It replaces the KPI dashboard and the alarm list (Feathers and BSN) that Volume 2's
twin keeps from Volume 1 with this chapter's design: a view enum, view functions, a
versioned layout file, the scene tab, and the localization module. Its tabs are the 3D
view, the stations in an `egui_table`, `egui_plot` trends of throughput, work in progress
and the belts' loads, the alarms, Chapter 1's inspector, the selected station's signals
with their quality (Volume 2, Chapter 6), the commands this window sent, and, since
Chapter 16, a recording of the signals on a timeline.

Three things differ from this chapter's workbench. The layout has a default for each
role, and each role's arrangement is saved in a file of its own, so that an engineer who
also operates keeps both:

```rust
/// The layout a new user sees, and the one "Reset layout" restores: the
/// scene with trends below it on the left, stations over alarms on the
/// right. A viewer gets no desk; an engineer gets the inspector and the
/// signals beside the stations and the alarms.
pub fn default_layout(role: Role) -> DockState<View> {
    let engineer = role >= Role::Engineer;
    let mut dock = DockState::new(vec![View::Scene]);
    let tree = dock.main_surface_mut();
    let right = match engineer {
        true => vec![View::Stations, View::Inspector],
        false => vec![View::Stations],
    };
    let [left, right] = tree.split_right(NodeIndex::root(), 0.62, right);
    let below = match role {
        Role::Viewer => vec![View::Trends],
        _ => vec![View::Trends, View::Desk],
    };
    tree.split_below(left, 0.64, below);
    let alarms = match engineer {
        true => vec![View::Alarms, View::Signals],
        false => vec![View::Alarms],
    };
    tree.split_below(right, 0.55, alarms);
    dock
}
```

The File menu opens and saves scenarios (Volume 2, Chapter 3), and opens recordings for
the recording view, through the same dialogs and `FileChosen` message, but not line
configurations: Volume 2's release follows its
plant's files as they change, and has no way to switch to another plant while it runs, so
the plant is chosen when the tool starts. And the workbench compiles its two languages
in, instead of loading them as assets, so that it needs no asset folder of its own.

The workbench relies on one of the refactorings of Volume 2's twin, the view split into
plugins: the tool takes Volume 2's scene and leaves out its Feathers panels and keys
(`twin_view().disable::<TwinPanelsPlugin>().disable::<TwinKeysPlugin>()`). One detail
needed care. The dock covers the whole window, so egui wants the pointer everywhere, and
bevy_egui would block picking in the scene too: the workbench switches egui's pointer
capture off (`EguiContextSettings::capture_pointer_input`), and the scene tab's gate of
Chapter 4 decides instead, for picking as for the camera. `twin2-studio` assembles the
workbench with the other pieces (Chapter 16).

## When not to build a workbench

A workbench is the right shape for a tool that people use for hours, for different
tasks, on screens of different sizes. It is the wrong one in four situations.

**An operator screen with a fixed purpose.** A line overview at a station, a test
bench panel, an andon board: these should look the same on every shift, and nobody
should be able to hide the alarm list by dragging a tab. A fixed layout in `bevy_ui`
and Feathers (Volume 1, Chapter 21) is the right tool.

**Touch first.** Dragging tabs with a finger is awkward, and the drop zones are small.
For tablets and touch panels, fixed screens with large controls work better.

**One plot and three sliders.** A small tool with one task needs Volume 1, Chapter
23's panels, not a docking crate and a layout file.

**A team that reads one language.** Skip Fluent, but still keep the texts in one
place, with ids rather than literals in the views; adding a language later is then a
file, not a rewrite.

## Common pitfalls

- **Two eguis.** A new release of one egui crate pulls in a new egui. Pin the family
  in the workspace, and check with `cargo tree --duplicates` when the compiler says a
  `Ui` is not a `Ui`.
- **A scene tab that stays black or gray.** The dock painted the tab's background over
  the 3D image. Return `false` from `clear_background` for the scene, and remember that
  the egui camera must not clear either.
- **The camera moves when the user scrolls a table.** It reads the mouse directly.
  Take the scene's input from the scene tab's `Response`, not from global input or
  `EguiWantsInput`, which does not count what is drawn in an application's own `Ui`,
  docked views and panels alike, as egui.
- **A scene in a floating window.** It is covered by the dock below the window. Keep it
  out with `allowed_in_windows`, or render to a texture.
- **A frozen frame loop while a dialog is open.** That is `rfd::FileDialog`. Use
  `AsyncFileDialog`, opened on the main thread, and await it on a task.
- **A layout file that will not load after an update.** A removed view fails the whole
  file. Read it with an untagged tab type and drop what this version lacks.
- **Messages in two languages.** Something stored a formatted sentence. Store ids and
  arguments, and format when drawing.
- **German that says 21.5.** `fluent-bundle` formats numbers the same in every
  language; format decimals yourself.
- **`bevy_fluent` shows no text in any language.** Its folder failed: one file in it
  did not load (a manifest naming a missing file), or another loader for `.ftl` was
  registered after `FluentPlugin`. Check the folder's load state, and add
  `FluentPlugin` after any other loader of `.ftl` files.
- **Columns narrower than you asked for.** `egui_table` sizes columns to their content
  on its first frame; give them a `range`.

## Summary

- A workbench separates views (what the application can show, an enum of identifiers
  and functions that draw from the world) from the layout (the user's arrangement,
  plain data over those identifiers, saved between runs).
- `egui_dock` models a layout as surfaces of binary trees of tab groups, `egui_tiles`
  as tiles in linear, tab and grid containers. This book uses `egui_dock` for its
  floating windows, its mapping of saved layouts and its translatable texts.
- A Bevy camera renders into a tab through a viewport fitted to the tab after each egui
  pass; the tab must not be painted, the camera is off when no tab shows it, and the
  tab's `Response` is the camera's input.
- `egui_extras`' `TableBuilder` suits small tables; `egui_table` fetches only the
  visible rows in `prepare`, and the sort order belongs in a resource, rebuilt when its
  key changes.
- Long trends reduce to a minimum and a maximum per pixel column, which keeps every
  spike that striding would lose; time axes need grid lines at hours and minutes.
- `rfd`'s async dialogs keep frames running: open them on the main thread, await them
  on a task, and deliver the result as a message.
- Layout files carry a version; renamed views are serde aliases, removed views are read
  as `Unknown` and dropped, new views are added at their usual place.
- Fluent localizes messages with plurals; English is compiled in as the fallback,
  translations are assets, numbers and stored facts are formatted by the code, and
  pseudo-localization finds what slipped past the translation files.
- `bevy_fluent` 0.16 adds manifests and a chain of bundles over a folder, but has no
  text before the folder loads, keeps isolation marks, takes no transform, fails every
  language with one file, and brings a second Fluent; the workbench keeps its loader.
- The egui family moves together: pin it in the workspace, and expect the slowest
  crate to decide when the workbench can follow a new egui.

## Exercises

1. **A second scene.** Add a `View::TopView` that shows the cell from above, next to
   the perspective scene.
   *Hint:* each scene view needs its own camera and its own `SceneTab`-like resource;
   make `SceneTab` a component on the camera, and let the view find its camera by a
   marker. A view enum with data, such as `Scene(Angle)`, would also work; think about
   what that means for saved layouts.

2. **Close the scene, save the GPU.** Measure that a hidden scene costs nothing: show
   the frame time in the status bar, then put the Stations tab in front of the scene.
   *Hint:* `FrameTimeDiagnosticsPlugin`, as in `ch02_big_table`. On a machine with
   vsync, measure the render time instead, with Bevy's render diagnostics.

3. **Filter the big table.** Add a text field above `ch02_big_table`'s table that
   filters rows by tag or area, without filtering in every frame.
   *Hint:* the filter is part of the order: keep the filter text in `Order`, mark the
   order stale when it changes, and let `sort_rows` skip rows that do not match.

4. **Migrate instead of dropping.** Give version 1's `Oee` view a successor, a KPI
   panel. Make restoring map `Oee` to it instead of dropping it, and report the
   migration in the log.
   *Hint:* add the view, then match on `SavedView::Unknown(name)` in `from_ron`'s
   closure before dropping; keep the mapping in one table so that the next rename is
   one line.

5. **A third language.** Add French, including its plural rules and its number format
   (a decimal comma, and a narrow space before units), and use pseudo-localization to
   check that nothing is clipped.
   *Hint:* a new `assets/i18n/fr/workbench.ftl` and a fourth entry in `LANGUAGES`, a
   fixed-size array, are enough for the texts. `uses_decimal_comma` already lists
   French; the unit spacing is in a message (`alarm-high`) and in the `format!` calls
   of `src/views.rs` that put a unit after a number.
