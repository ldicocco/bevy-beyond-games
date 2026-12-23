# Chapter 10 · Selection and Highlighting

Selecting something has two halves. The first is finding out what the pointer is over,
which Volume 1, Chapter 22 answered with `bevy_picking`: backends report hits, the hover
map decides, observers react. The second is showing the answer. The user must see at a
glance, and without doubt, which machine is under the pointer, which ones are selected,
and which one is raising an alarm. Volume 1 showed it with what it had: the hovered
machine glowed through its material's emissive color, a gizmo ring on the floor marked
the selection, and the twin drew a gizmo box around the selected station.

Those work for boxes. A machine loaded from CAD files, as Chapter 7 loads them, is less
obliging. It is not one mesh but several, in two models, arriving when their files have
loaded. Its material may be shared with every other machine of its type. Its status
already has a color that means something. And the pointer's ray must find it among
hundreds of thousands of triangles, every frame, while the camera moves.

The usual answer in 3D tools is an outline that traces the silhouette, and the crate
for it, `bevy_mod_outline`, is what this chapter was planned around. It had no release
for Bevy 0.20 when the chapter was written, so the chapter builds its highlighting from
what Bevy and Avian have first; the crate's release for Bevy 0.20 followed on 7 November
2026, and the outlines come after the channels. That turns out to be a useful order.
The hard questions of highlighting are not about drawing a line around a mesh: they are
about which state wins, where it comes from, what a machine made of parts is, and what
it costs to ask which one is under the pointer. The outlines inherit those answers.

**In this chapter you will learn:**

- what makes a highlight readable, and why color alone is not enough
- how to show status, hover, selection and alarm at once, each in a channel of its own
- how to derive a highlight from state that several sources change, removals included
- how outlines are drawn, by vertex extrusion or jump flood, and what CAD meshes need
  for them
- how to select by click, toggle and rectangle when a machine is made of loaded parts
- what mesh picking and collider picking cost on CAD meshes, and where their hits land
- whether colliders can serve picking while the physics is paused

## What a highlight must do

An engineering tool has more states to show than a web page. **Hover** is transient and
follows the pointer. **Selection** is persistent, may include several objects, and
survives a camera move. **Status** comes from the model: running, idle, blocked, down.
**Alarm** demands attention until someone acknowledges it. If all four use the surface
color, they overwrite each other: a selected station that breaks down either loses its
selection color or hides its failure.

The way out is to give each state its own visual channel:

| State | Changes | Source | Channel |
|---|---|---|---|
| Status | with the model | the model | surface color |
| Hover | every pointer move | picking | thin dashed box |
| Selection | on a click | the user | thick box |
| Alarm | until acknowledged | the model, the signals | marker that pulses |

Channels that differ in thickness, style or motion, not only in hue, also keep the view
usable for the many operators who cannot tell red from green: the alarm's marker pulses,
the selection's box is thick, the hover's is dashed. Where two states must share one
channel, as they will on an outline, the order in which they win has to be decided once,
in one place, and not by whichever system ran last.

## A machine made of parts

The chapter's crate is `code/crates/ch10-selection/`. It uses Chapter 7's crate for its
loaders and sample models, Avian with its picking backend, and, for the outlines at the
end of the highlighting, `bevy_mod_outline`:

```toml
# Collider picking, with Avian 0.8 from the workspace (default features
# off): `bevy_picking` adds its picking backend, `collider-from-mesh` the
# colliders Chapter 7's loader builds.
avian3d = { workspace = true, features = [
    "3d",
    "parry-f32",
    "parallel",
    "collider-from-mesh",
    "bevy_picking",
] }
# Chapter 7's loaders, sample models and heavy meshes.
ch07-engineering-geometry = { path = "../ch07-engineering-geometry" }
# Outlines, by vertex extrusion and by jump flood (the default `flood`
# feature): 0.14 is the release line for Bevy 0.20.
bevy_mod_outline = "0.14.0"
```

Its windowed program, `ch10_select_cell`, shows a machining cell of six machines. Each is
an entity of its own with two models below it, Chapter 7's station housing and, on the
housing's base plate, its shaft fixture:

```rust
/// Each machine is an entity with two models below it: the housing and,
/// inside it, the fixture. Their parts arrive when the files are loaded,
/// as children of the models; the machine answers for all of them.
fn spawn_cell(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    detail: Res<Detail>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // The fixture's colliders are built by the loader, on its thread.
    let fixture = asset_server
        .load_builder()
        .with_settings(|settings: &mut CadSettings| {
            settings.collider = Some(ColliderShape::Trimesh);
        })
        .load("models/fixture.obj");
    // With `--detail`, one detailed housing and its collider, shared.
    let heavy = detail.0.map(|k| {
        let part = housing(k);
        let collider = ColliderShape::Trimesh.build(&part.mesh).unwrap();
        let mesh = part
            .mesh
            .with_generated_outline_normals(&GenerateOutlineNormalsSettings::default())
            .unwrap();
        (meshes.add(mesh), collider)
    });
    let body = materials.add(StandardMaterial {
        perceptual_roughness: 0.6,
        ..default()
    });
    for (name, at, status) in MACHINES {
        let material = own_material(&mut materials, &body);
        let mut machine = commands.spawn((
            Machine,
            Name::new(name),
            status,
            MachineMaterial(material.clone()),
            Transform::from_translation(at),
        ));
        machine.with_child((
            CadModelRoot {
                model: fixture.clone(),
                material: None,
            },
            Transform::from_translation(FIXTURE_OFFSET),
        ));
        match &heavy {
            // Chapter 7's housing file says millimeters, Z up, and a
            // triangle-mesh collider in its `.meta` file.
            None => machine.with_child((
                CadModelRoot {
                    model: asset_server.load("models/housing.stl"),
                    material: Some(material),
                },
                Transform::from_translation(HOUSING_OFFSET),
            )),
            Some((mesh, collider)) => machine.with_child((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                collider.clone(),
                Transform::from_translation(HOUSING_OFFSET),
            )),
        };
    }
}
```

The hierarchy is three levels deep: the machine, its two models, and the models' parts,
which `CadModelRoot` spawns as children once the files are loaded (Chapter 7). The
housing is one part; the fixture has six, the base plate, two V-blocks, the end stop and
two pins. The loader builds a triangle-mesh collider for every part, on its own
thread: the housing's `.meta` file asks for it, and the fixture's load asks for it with
`with_settings`.

Picking reports the part it hit, never the machine. Two features of `bevy_picking` make
the machine answer for its parts. Pointer events bubble up the `ChildOf` hierarchy
(Volume 1, Chapter 22), so a click on a pin reaches the machine two levels up. And the
`Hovered` component is true while the pointer is over the entity *or any of its
descendants*, like the CSS `:hover` rule; `DirectlyHovered` is the variant for the
entity alone. Both are updated only when they change, and only for the mouse's pointer.
The machine's state is four components, `Hovered` among them:

```rust
/// A machine: what hovering, selection and alarms are about. Its parts are
/// its descendants. Picking hits a part; `Hovered`, from `bevy_picking`, is
/// true while the pointer is over the machine or any of its descendants.
#[derive(Component, Debug, Default)]
#[require(Hovered, Highlight, Status, Transform, Visibility)]
pub struct Machine;

/// What the model says the machine is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Running,
    Idle,
    Blocked,
    Down,
}

/// Selected by the user: a marker on the machine's entity, as in Volume 1,
/// Chapter 22, which every view can read.
#[derive(Component, Debug, Default)]
pub struct Selected;

/// An alarm raised by the model or the signal layer (Volume 2, Chapter 6).
/// It asks for attention until someone acknowledges it.
#[derive(Component, Clone, Debug)]
pub struct Alarm {
    pub text: String,
    pub acknowledged: bool,
}
```

`#[require(Hovered, ...)]` inserts `Hovered(false)` on every machine, which is how a
machine tells picking it wants its hover tracked; picking replaces the value when the
pointer enters or leaves (the component is immutable, so every change is an insertion).
`Status` comes from the model. `Selected` is Volume 1's marker component. `Alarm` comes
from the model or the signal layer and carries whether someone has acknowledged it.

## Deriving the highlight

Four components from three sources are awkward for the views that draw them. Each view
would have to know every source, and each would decide on its own which state wins. So
the crate derives one component from the four, the machine's `Highlight`:

```rust
/// What a machine's highlight shows, derived from the state above. The
/// views read this one component instead of four sources, and change
/// detection on it tells them when to redraw.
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

/// For a view with one channel, such as a tint or an outline: the state
/// that wins. The order of the variants is the order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Hover,
    Selected,
    Alarm,
}

impl Highlight {
    pub fn of(hovered: bool, selected: bool, alarm: Option<&Alarm>) -> Self {
        let alarm = match alarm {
            None => AlarmMark::None,
            Some(a) if a.acknowledged => AlarmMark::Acknowledged,
            Some(_) => AlarmMark::Active,
        };
        Self {
            hovered,
            selected,
            alarm,
        }
    }

    /// Alarm over selection over hover. An acknowledged alarm no longer
    /// claims a shared channel; its own marker still shows it.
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
```

`Highlight::of` is a pure function of the state, and `strongest` is the precedence, in
one place: an active alarm over selection over hover. An acknowledged alarm gives a
shared channel back, since its job of getting attention is done, but keeps its own
marker until the alarm is cleared. The variants of `Level` are declared in the order of
precedence, so they compare in it too. A test pins the rules down:

```rust
#[test]
fn alarm_wins_over_selection_and_selection_over_hover() {
    let strongest = |hovered, selected, alarm: Option<Alarm>| {
        Highlight::of(hovered, selected, alarm.as_ref()).strongest()
    };
    assert_eq!(strongest(false, false, None), None);
    assert_eq!(strongest(true, false, None), Some(Level::Hover));
    assert_eq!(strongest(true, true, None), Some(Level::Selected));
    assert_eq!(
        strongest(true, true, Some(alarm(false))),
        Some(Level::Alarm)
    );
    // Acknowledged, the alarm gives the shared channel back.
    assert_eq!(
        strongest(true, true, Some(alarm(true))),
        Some(Level::Selected)
    );
    let mark = Highlight::of(false, false, Some(&alarm(true))).alarm;
    assert_eq!(mark, AlarmMark::Acknowledged);
}
```

How should the highlight follow the state? The obvious answer is a system with a
`Changed` filter on the four components. It misses removals. When the user deselects a
machine, `Selected` is removed, and the machine has no changed component left for the
filter to find; the highlight would stay selected. Bevy reports removals separately, as
`RemovedComponents` or `Remove` observers, which would make the derivation three code
paths for one rule. The crate does something simpler:

```rust
/// Derives every machine's highlight, every frame, and writes it only when
/// it differs. A `Changed` filter would miss removals: a machine whose
/// `Selected` or `Alarm` was just removed has no changed component left
/// for a query to find.
#[allow(clippy::type_complexity)]
pub fn derive_highlights(
    mut machines: Query<
        (&Hovered, Has<Selected>, Option<&Alarm>, &mut Highlight),
        With<Machine>,
    >,
) {
    for (hovered, selected, alarm, mut highlight) in &mut machines {
        highlight.set_if_neq(Highlight::of(hovered.get(), selected, alarm));
    }
}
```

Every frame, every machine's highlight is computed again, and written only if it
differs. `set_if_neq` is what makes this cheap for everything downstream: change
detection fires only on a real change, so the views can filter on
`Changed<Highlight>` and do nothing in a quiet frame. The derivation itself is a loop
over the machines with four component reads each; for the few hundred machines of a
plant it costs microseconds. A second test checks both halves, that a removal is seen
and that an unchanged frame writes nothing:

```rust
/// What a view sees: the highlights that changed in this frame.
#[derive(Resource, Default)]
struct Seen(Vec<bool>);

fn watch(changed: Query<&Highlight, Changed<Highlight>>, mut seen: ResMut<Seen>) {
    seen.0 = changed.iter().map(|h| h.selected).collect();
}

/// Removing `Selected` leaves no changed component behind, yet the
/// highlight follows, and changes once, not every frame.
#[test]
fn the_highlight_follows_removals() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HighlightPlugin))
        .init_resource::<Seen>()
        .add_systems(Update, watch.in_set(HighlightSystems));
    let machine = app.world_mut().spawn(Machine).id();
    app.update();
    let seen = |app: &mut App| {
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<Seen>().0)
    };
    app.world_mut().entity_mut(machine).insert(Selected);
    assert_eq!(seen(&mut app), [true]);
    assert!(seen(&mut app).is_empty(), "no change, no write");
    app.world_mut().entity_mut(machine).remove::<Selected>();
    assert_eq!(seen(&mut app), [false]);
}
```

![Hover, selection, alarm and status come from picking, the user and the model; one system derives each machine's highlight from them, and each channel draws what it needs.](../images/ch10-channels.svg)

`HighlightPlugin` runs the derivation in `Update`, before the set the views run in.
Picking updates `Hovered` in `PreUpdate`, and the click observers, which run while
picking sends its events, change `Selected` there too, so the views see this frame's
pointer.

## Highlighting without outlines

`ChannelsPlugin` draws the four channels with two of Bevy's tools: the machine's
material for status (and, optionally, for a tint), and gizmos for the boxes and the
alarm's marker.

### Status as the surface color

Status is the slowest state and the most important to read from across a hall, so it
gets the largest area, the surface:

```rust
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
```

The colors are muted on purpose, so that the interaction channels, drawn in saturated
blue, white and red, stand out against any of them. The system writes the color into
`MachineMaterial`, the material of the machine's body, which must be *the machine's
own*. That is easy to get wrong. A `Handle<StandardMaterial>` refers to one asset, and
every entity that holds the handle draws with it. Chapter 7's spawn gives every STL part
the same gray material unless it is given another, and every machine that loads
`fixture.obj` shares the materials of the file's MTL library, because they are
sub-assets of one loaded asset. Color one through its handle and every machine that
shares it changes color. So the cell gives each machine a copy:

```rust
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
```

The test shows the trap and the remedy:

```rust
#[test]
fn a_shared_material_tints_every_machine_that_holds_it() {
    let mut materials = Assets::<StandardMaterial>::default();
    let shared = materials.add(StandardMaterial::default());
    let (a, b) = (shared.clone(), shared.clone());
    materials.get_mut(&a).unwrap().emissive = LinearRgba::gray(0.2);
    assert_eq!(materials.get(&b).unwrap().emissive, LinearRgba::gray(0.2));

    let (a, b) = (
        own_material(&mut materials, &shared),
        own_material(&mut materials, &shared),
    );
    materials.get_mut(&a).unwrap().emissive = LinearRgba::BLACK;
    assert_eq!(materials.get(&a).unwrap().emissive, LinearRgba::BLACK);
    assert_eq!(materials.get(&b).unwrap().emissive, LinearRgba::gray(0.2));
    // The component that keeps a machine's own handle.
    let _ = MachineMaterial(a);
}
```

The fixtures keep their shared materials. Nothing in this chapter changes them; a
highlight that tinted them would need a copy per machine, made when the highlight
starts and dropped when it ends.

### Boxes for hover and selection

The interaction channels are boxes around the machine: thin and dashed for hover, thick
for selection. A box needs the machine's extent, which no component holds: the machine
has no mesh, and its parts arrive when their files are loaded. Bevy computes an `Aabb`
for every mesh entity, in the mesh's own space, in `PostUpdate` of the frame the entity
appears in. The union of the parts' boxes, moved into the machine's space, is the
machine's box:

```rust
/// The union of the parts' boxes, in the machine's space. Each part's
/// `Aabb` is in its mesh's own space; `to_machine` takes that space into the
/// machine's. Transforming the eight corners keeps the result a box around
/// the part even when the part is rotated inside the machine.
pub fn union_of_parts(
    parts: impl IntoIterator<Item = (Affine3A, Aabb)>,
) -> Option<Aabb3d> {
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

/// The box around a machine's descendants that have a mesh box. `None`
/// until they exist and Bevy has computed their `Aabb`, which it does in
/// `PostUpdate` of the frame they appear in.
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
```

Transforming the eight corners of each part's box, not only its center and size, keeps
the result a box around the part when the part is turned inside the machine. Until the
parts exist and their boxes are computed, `machine_bounds` returns `None`, and the views
draw nothing; a machine whose files are still loading cannot be highlighted, which is
also true of what it would look like.

> [!NOTE]
> **Changed in 0.20:** the bounding volumes and primitive shapes moved from `bevy_math`
> to a new crate, `bevy_shape`. `Aabb3d` is `bevy::shape::Aabb3d` (or in the prelude)
> where older code imports `bevy::math::bounding::Aabb3d`.

Each channel gets a gizmo group of its own, so that each has its own line width, style
and depth behavior:

```rust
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
```

The fourth group answers a question every highlight must answer: what happens behind
another machine? The selection box is drawn with depth, so a machine in front hides part
of it, as it hides the machine. Drawn without depth, it would float over everything and
lose the sense of which machine is where. The crate does what engineering drawings do
with hidden edges: it draws the box twice, solid with depth, and dashed and thinner over
everything, with a `depth_bias` of -1. Where the box is visible, the solid line covers
the dashes; where a machine hides it, only the dashes show. The drawing system reads
each machine's highlight:

```rust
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
```

Gizmos are immediate mode: the boxes are drawn again every frame from the parts' boxes,
so a machine that moves or whose parts arrive late needs no bookkeeping. The cost is a
walk over the highlighted machines' descendants per frame, a few dozen entities for the
few machines a user highlights at once.

A box also shows what boxes cannot do. Around the housing, an almost box-shaped part,
it says exactly which machine is meant. Around an L-shaped bracket or a robot arm it
encloses empty space, and neighboring boxes overlap; the outline of the planned section
follows the silhouette instead.

### A marker for alarms

An alarm gets a channel that moves: a marker above the machine, a ring with an
exclamation mark on a stem, turned to face the camera:

```rust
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
```

`Quat::from_rotation_arc` turns the ring's plane so that its normal points at the
camera, which makes the ring a billboard drawn with gizmo lines. An active alarm pulses
twice a second in size and opacity; an acknowledged one stays, amber, smaller and
steady, until the alarm is cleared. The marker's group has a depth bias of -1 too: an
alarm behind another machine must still be seen.

### A tint, and precedence

Volume 1's hover glow is still available, as the crate's `HoverStyle::Tint`, which
`ch10_select_cell` switches to with T:

```rust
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
```

A tint is one channel for three states, so it must use `strongest`. It writes the
emissive color of the machine's own material, which is the material that carries the
status: the base color and the emissive color are different fields, so the code does not
conflict, but the eye sees one color. A blue glow on a green machine reads as a
different green, and an alarm's red glow on a machine whose status is already "down"
adds little. That is the case against color for interaction, seen on the screen; the
tint stays useful where status is not shown by color.

## Outlines with bevy_mod_outline

A box says which machine is meant by enclosing it; an outline says it by tracing it. The
line follows the silhouette, so it fits an L-shaped bracket as well as a housing, and two
neighbors never overlap. `bevy_mod_outline` draws such lines around meshes. Its release
for Bevy 0.20, 0.14.0, came on 7 November 2026, a month after Bevy's, from a port its
owner opened on 31 October. The chapter's crate takes it with its default features, of
which `flood` matters here (the manifest is in the section on machines made of parts).

### Volume and stencil

An outline has two parts, each a component. `OutlineVolume` is what you see: on its own
it would cover the whole object in the outline's color, widened by the outline's width,
which is in logical pixels (`visible`, `width`, `colour`; the crate spells it the
British way). `OutlineStencil` is the object's own shape, drawn first, which masks the
interior so that only the rim of the volume remains. The crate draws both in a pass of
its own, after Bevy's main 3D pass and tone mapping, with a depth buffer of its own. The
outline therefore lies on top of the finished image: the floor, or anything else
without a stencil, does not cut it. What can hide an outline is another stencil, which is
the second job of `OutlineStencil`, and the subject of a section below.

`ch10_outline_modes` shows the parts on their own: with `--no-stencils`, or the S key,
each outlined machine becomes a flat blue silhouette, the volume with nothing masking
it.

### Two ways to draw one

The crate has two methods, chosen by the `OutlineMode` component or, for entities
without one, by the `GlobalOutlineMode` resource. Since 0.13, `OutlinePlugin` makes you
choose that default: you add `OutlinePlugin::EXTRUDE_VERTEX` or
`OutlinePlugin::JUMP_FLOOD`.

**Vertex extrusion** draws the mesh a second time, as the volume, with every vertex
pushed outward. The push happens in clip space: the vertex shader turns the vertex's
*outline normal* into a direction on the screen, normalizes it, and moves the vertex that
many pixels along it. It costs one more draw of the mesh, and it is only as good as the
outline normals. Where the mesh has none, the shader takes the ordinary normals, and on a
CAD mesh that is wrong. Chapter 7's loader keeps a hard edge sharp by giving each face
its own vertex at the edge, with that face's normal, so a corner of the housing is three
vertices at one position with three normals. Pushed along their own normals, the three
move apart, and the volume opens at every edge.

`OutlineMeshExt::generate_outline_normals` closes it. It groups the vertices of a mesh by
their exact position, adds up their normals, each weighted by the angle of its triangle
at that corner, and stores the normalized sum as a separate vertex attribute,
`ATTRIBUTE_OUTLINE_NORMAL`, so the normals that light the mesh stay as they were. The
crate's test of the housing shows both halves:

```rust
/// Chapter 7's housing keeps its edges sharp: a corner is one vertex per
/// face, with that face's normal. The generated outline normals give all
/// the vertices of a position one direction, so they move together.
#[test]
fn outline_normals_join_the_vertices_of_a_corner() {
    let mesh = housing(1).mesh;
    let positions = vec3s(&mesh, Mesh::ATTRIBUTE_POSITION);
    let normals = vec3s(&mesh, Mesh::ATTRIBUTE_NORMAL);
    assert_eq!(directions_per_position(&positions, &normals), 3);

    let mesh = mesh
        .with_generated_outline_normals(&GenerateOutlineNormalsSettings::default())
        .unwrap();
    let outline = vec3s(&mesh, ATTRIBUTE_OUTLINE_NORMAL);
    assert_eq!(directions_per_position(&positions, &outline), 1);
    // The base's front left corner, at the origin: its outline normal
    // points out of all three faces, left, down and to the front.
    let corner = positions.iter().position(|p| *p == [0.0; 3]).unwrap();
    let n = Vec3::from(outline[corner]);
    assert!(n.x < 0.0 && n.y < 0.0 && n.z > 0.0, "{n}");
}
```

The price is in the crate's documentation: an averaged normal is not perpendicular to
the faces it leans away from, so the outline's width varies with the angle. The function
needs triangle lists, and it needs the mesh's data in the main world. A mesh created
with `RenderAssetUsages::RENDER_WORLD` only, as Chapter 7's loader does with
`keep_main_world` off, stays in `Assets<Mesh>` once it is on the GPU, but with only its
metadata: there are no vertices left to read. For every
mesh at once there is `AutoGenerateOutlineNormalsPlugin`, which generates them whenever a
mesh asset is added or modified; it does not ask whether the mesh will ever be outlined.

**Jump flood** works on the screen instead of the mesh. It renders the object's coverage
into a texture, marks the pixels on its edge, and then runs passes in which every pixel
looks at eight neighbors at a step that halves from pass to pass, keeping the offset to
the nearest edge pixel it has heard of. After the last pass, each pixel knows its
distance to the silhouette, and the pixels outside it within the width get the color. The
number of passes grows with the base-2 logarithm of the width in physical pixels (six
for 16 logical pixels on a display that doubles them), and each pass covers the
outline's bounding box on the screen. It needs no outline normals at all, and its width is the
same everywhere, since it is measured on the screen. In this crate it exists in one
variant, `OutlineMode::FloodFlat`.

`ch10_outline_modes` puts the three choices next to each other: the same machine, built
in memory three times so that only one copy has outline normals:

```rust
/// Each machine has its own meshes, so that only the middle one has outline
/// normals; the outline is set on the machine and propagates to its parts.
fn spawn_machines(
    mut commands: Commands,
    options: Res<Options>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.68, 0.58),
        perceptual_roughness: 0.6,
        ..default()
    });
    let steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.72, 0.74, 0.76),
        perceptual_roughness: 0.45,
        ..default()
    });
    let settings = GenerateOutlineNormalsSettings::default();
    for (way, x) in WAYS {
        let mut prepare = |mesh: Mesh| match way {
            Way::OutlineNormals => {
                meshes.add(mesh.with_generated_outline_normals(&settings).unwrap())
            }
            Way::MeshNormals | Way::JumpFlood => meshes.add(mesh),
        };
        let shell = prepare(housing(1).mesh);
        let fixture: Vec<_> = fixture_parts()
            .into_iter()
            .map(|part| prepare(part.mesh))
            .collect();
        let mode = match way {
            Way::JumpFlood => OutlineMode::FloodFlat,
            _ => OutlineMode::ExtrudeFlat,
        };
        commands
            .spawn((
                Name::new(way.label()),
                Transform::from_xyz(x, 0.0, 0.0),
                Visibility::default(),
                OutlineVolume {
                    visible: true,
                    width: 8.0,
                    colour: SELECTION,
                },
                OutlineStencil {
                    enabled: if options.stencils {
                        OutlineStencilEnabled::Always
                    } else {
                        OutlineStencilEnabled::Never
                    },
                    ..default()
                },
                mode,
                PropagateOutline,
            ))
            .with_children(|machine| {
                machine.spawn((
                    Mesh3d(shell),
                    MeshMaterial3d(body.clone()),
                    Transform::from_translation(HOUSING_OFFSET),
                ));
                machine
                    .spawn((
                        Transform::from_translation(FIXTURE_OFFSET),
                        Visibility::default(),
                    ))
                    .with_children(|model| {
                        for mesh in fixture {
                            model.spawn((Mesh3d(mesh), MeshMaterial3d(steel.clone())));
                        }
                    });
            });
    }
}
```

```sh
cargo run -p ch10-selection --example ch10_outline_modes -- --width 16
```

![The housing and its fixture three times, outlined 16 pixels wide. Left, extrusion along the mesh's own normals: the outline breaks into pieces at the edges and floats beside the stack light. Middle, extrusion along generated outline normals: closed, but thinner along the top edge than at the sides. Right, jump flood: closed, of even width, with rounded corners. Each also outlines the cable slot in the back wall, seen through the open front.](../images/screens/ch10_outline_modes.png)

At 3 pixels, key 1, the three are hard to tell apart: the cracks are as wide
as the outline, a pixel or two. At 16 they are not. Extrusion along the mesh's normals
breaks at every edge of the housing and leaves pieces floating beside the stack light;
the generated normals close the outline, which is visibly thinner along the roof's front
edge than at the sides; jump flood draws an even band with rounded corners. All three
also outline a small rectangle inside the housing, the cable slot in its back wall,
which the camera sees through the open front. An outline traces every edge of what the
machine covers on the screen, and a hole is an edge.

For the cell, extrusion with generated outline normals is the choice: CAD meshes are
regular enough, the outlines are thin, and one more draw of a mesh is the cheapest
outline there is. Jump flood earns its passes with thick outlines, or with meshes whose
normals cannot be fixed.

### One outline for a machine of parts

An outline belongs to a machine, and the machine has no mesh: its housing and fixture
are two models, the fixture six parts. The crate lets an entity take its outline from
its parent, with `InheritOutline`. `PropagateOutline` on the machine does that for the
whole subtree: observers mark every descendant, including the parts that arrive later,
when their files have loaded, and `StopPropagateOutline` would keep a subtree out. A
parent without a mesh is fine; it only carries the settings.

Inheriting the components would still give each part an outline of its own. What makes
it one is the default mode's *flat* depth. `ExtrudeFlat` and `FloodFlat` do not draw the
outline at the depth of each vertex but on a plane facing the camera, through the
entity's origin, and an inheriting part uses its parent's plane. The machine's parts
share one plane, their volumes merge there, and their stencils mask each other's
interiors: one outline around the union. Jump flood floods the parts of one plane, width
and color together, as one shape. `OutlineMode::ExtrudeReal` extrudes at the vertices'
real depths instead.

### Behind other machines

A flat outline at its machine's depth also answers the question the selection box had to
answer: what happens behind another machine? Every machine of the cell has a stencil,
and a stencil writes the outline pass's depth. A machine in front, on a nearer plane,
hides the outline of a machine behind it, as it hides the machine:

![The three machines seen along the row, all outlined. The nearest one, on the right, hides the outline of the middle one where they overlap, and the middle one hides the far one's; each outline shows only where its machine does.](../images/screens/ch10_outline_along.png)

`OutlineStencil` has a second setting for the other choice.
`OutlineStencilEnabled::IfVolume` draws a machine's stencil only while its own outline is
visible. Machines that are not highlighted then hide nothing, and a selected machine's
outline shows through every one of them, like an X-ray. A trial of this chapter with
only the far machine outlined drew its outline straight across the middle machine's
front. The box did both at once, a solid line where the box is visible and dashes where
it is hidden; an outline is either hidden or shown, and you choose per machine. The cell
keeps the default, `Always`: a selection is something you look at, and a machine in
front of it is something you would orbit around.

### Outlines as the shared channel

An outline is one channel, as a tint is. Hover, selection and an active alarm can all
want it, so `Highlight::strongest` decides, and the outline only maps the winner to a
width and a color:

```rust
/// The outline a machine's highlight asks for. One outline is one channel,
/// so the strongest state decides; widths are in logical pixels.
pub fn outline_of(highlight: &Highlight) -> OutlineVolume {
    let (width, colour) = match highlight.strongest() {
        None => return OutlineVolume::default(),
        Some(Level::Hover) => (2.0, HOVER),
        Some(Level::Selected) => (4.0, SELECTION),
        Some(Level::Alarm) => (5.0, ALARM),
    };
    OutlineVolume {
        visible: true,
        width,
        colour,
    }
}
```

The widths grow with precedence, so that the eye reads the order as well as the color.
`OutlinesPlugin`, in `code/crates/ch10-selection/src/outlines.rs`, does three things.
It gives every machine an outline, invisible at first, a stencil, and propagation, when
the machine appears:

```rust
/// Every machine gets an outline, invisible until a highlight asks for it,
/// and a stencil, which masks its own interior and hides the outlines of
/// machines behind it. `PropagateOutline` makes every descendant inherit
/// both, the parts that arrive later included.
fn prepare_machine(add: On<Add<Machine>>, mut commands: Commands) {
    commands.entity(add.entity).insert((
        OutlineVolume::default(),
        OutlineStencil::default(),
        PropagateOutline,
    ));
}
```

It gives the parts' meshes outline normals when Chapter 7's `CadModelSpawned` says a
model's parts exist. The six machines load the same two files and share their meshes,
so the first one does the work:

```rust
/// Vertex extrusion pushes each vertex outward along its outline normal.
/// A CAD mesh keeps its edges sharp by giving a corner one vertex per face,
/// each with that face's normal; pushed apart, they open cracks. The
/// generated normals average the normals at each position, so the
/// vertices of a corner move together.
fn add_outline_normals(
    spawned: On<CadModelSpawned>,
    children: Query<&Children>,
    parts: Query<&Mesh3d>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for part in children.iter_descendants(spawned.entity) {
        let Ok(Mesh3d(handle)) = parts.get(part) else {
            continue;
        };
        // Machines that load one file share its meshes: generate once.
        let has_normals = meshes
            .get(handle)
            .is_none_or(|mesh| mesh.contains_attribute(ATTRIBUTE_OUTLINE_NORMAL));
        if has_normals {
            continue;
        }
        if let Some(mut mesh) = meshes.get_mut(handle)
            && let Err(error) = mesh
                .generate_outline_normals(&GenerateOutlineNormalsSettings::default())
        {
            warn!("no outline normals for {part}: {error}");
        }
    }
}
```

And it sets each machine's outline from its highlight, when outlines are the chosen
style:

```rust
/// The outline follows the highlight, when outlines are the chosen style.
fn apply_outlines(
    style: Res<HoverStyle>,
    mut machines: Query<(Ref<Highlight>, &mut OutlineVolume), With<Machine>>,
) {
    for (highlight, mut outline) in &mut machines {
        if !(style.is_changed() || highlight.is_changed()) {
            continue;
        }
        let wanted = match *style {
            HoverStyle::Outline => outline_of(&highlight),
            _ => OutlineVolume::default(),
        };
        // `OutlineVolume` has no `PartialEq`: compare what it shows.
        let same = outline.visible == wanted.visible
            && outline.width == wanted.width
            && outline.colour == wanted.colour;
        if !same {
            *outline = wanted;
        }
    }
}
```

`OutlineVolume` does not implement `PartialEq`, so the system compares the fields it
sets before writing, for the same reason the derivation uses `set_if_neq`: the crate
recomputes an outline when its components change. A test drives the plugin without a
window; `OutlinePlugin`, which needs the GPU, is not in it, and nothing in the plugin
needs it:

```rust
/// The outline is set on the machine, with a stencil and propagation, and
/// follows its highlight when outlines are the chosen style. No GPU: the
/// test runs without `OutlinePlugin`, which only draws what these say.
#[test]
fn the_outline_follows_the_selection() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HighlightPlugin, OutlinesPlugin))
        .insert_resource(HoverStyle::Outline);
    let machine = app.world_mut().spawn(Machine).id();
    app.update();
    let entity = app.world().entity(machine);
    assert!(entity.contains::<OutlineStencil>());
    assert!(entity.contains::<PropagateOutline>());
    let visible = |app: &mut App| {
        app.update();
        app.world().get::<OutlineVolume>(machine).unwrap().visible
    };
    assert!(!visible(&mut app));
    app.world_mut().entity_mut(machine).insert(Selected);
    assert!(visible(&mut app));
    app.world_mut().entity_mut(machine).remove::<Selected>();
    assert!(!visible(&mut app));
    // Another style takes the outline away, even from a selection.
    app.world_mut().entity_mut(machine).insert(Selected);
    app.world_mut().insert_resource(HoverStyle::Frame);
    assert!(!visible(&mut app));
}
```

`HoverStyle` gained a third variant, `Outline`, and in `ch10_select_cell` the T key now
cycles from the boxes to the tint to the outlines (`--outlines` starts with them). The
status colors and the alarm's marker stay as they are: they are channels of their own.

![The cell after the demo's script, with outlines: M2 and M6 selected in blue, M4 under the pointer in thin white, M5 in alarm in red, with its marker above it. The outlines follow the housings and their stack lights; the small rectangles inside are the cable slots.](../images/screens/ch10_select_cell_outlines.png)

The precedence shows when two states meet. Hover over a selected machine, and the
outline stays blue, where the box turned light blue; raise an alarm on it, and the
outline turns red, and the selection is no longer visible in the scene, only in the
panel. That is the cost of a shared channel, and the reason the alarm keeps its marker:
acknowledged, the alarm gives the outline back to the selection, and the marker stays
until the alarm is cleared.

## Selecting

`SelectPlugin` turns pointer events and keys into `Selected` markers: a click selects
one machine, Ctrl (Cmd on a Mac) and a click toggles one, Shift and a drag selects by
rectangle, and Escape or a click on the background clears the selection.

### A click

A click arrives at the part that was hit and bubbles up. The crate observes clicks
globally and acts at the first `Machine` on the way, then stops the bubbling there:

```rust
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
```

Two details make this work in a 3D view. The first is telling a click from a drag.
`bevy_picking` sends `PointerClick` whenever the button goes down and up over the same
entity, even if the pointer moved in between, and in this view the left button also
orbits the camera (Chapter 4). A drag that starts and ends on the same machine would
select it. So an observer records where the primary button went down, and
`is_plain_click` accepts a release within four pixels of it.

The second is the background. Picking has a window backend that reports the window as
hit behind everything else, so a click on nothing is a click on the window entity. The
floor of `ch10_select_cell` has `Pickable::IGNORE`, so clicks on it reach the window too,
and `click_background` clears the selection. A click on a machine does not reach the
window, because `click_machine` stopped its propagation.

### A rectangle

Selecting several machines by dragging a rectangle has a convention in CAD tools worth
keeping, because engineers know it: dragged from left to right, the rectangle is a
*window* and selects what lies entirely inside; dragged from right to left, it is a
*crossing* and selects what it touches. The overlay shows which, blue for a window and
green for a crossing:

```rust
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
```

The test is on the screen. Each machine's box is projected corner by corner with
`Camera::world_to_viewport`, and the rectangle around the projected corners is the
machine's footprint on the screen:

```rust
/// The rectangle a machine's box covers on the screen: the eight corners,
/// projected, and the rectangle around them. `None` if a corner is behind
/// the camera, where a projection means nothing.
pub fn screen_rect(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    machine_transform: &GlobalTransform,
    bounds: Aabb3d,
) -> Option<Rect> {
    let (min, max) = (Vec3::from(bounds.min), Vec3::from(bounds.max));
    let mut rect: Option<Rect> = None;
    for corner in corners(min, max) {
        let world = machine_transform.transform_point(corner);
        let point = camera.world_to_viewport(camera_transform, world).ok()?;
        rect = Some(match rect {
            None => Rect::from_corners(point, point),
            Some(r) => r.union_point(point),
        });
    }
    rect
}
```

The footprint is generous. A crossing that passes near an L-shaped part, inside its box
but outside its shape, takes it; and a machine hidden behind another is selected by a
rectangle over it, since nothing asks what the pointer could hit. Both are what CAD tools
do too. The system that drags the rectangle reads the mouse directly, not picking,
because a rectangle is about the screen, not about what lies under one point. Its
`Footprints` parameter is a `SystemParam` struct with the camera, the machines and the
two queries that `machine_bounds` reads:

```rust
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
```

The left button that drags the rectangle also orbits the camera. Chapter 4's camera input
starts no gesture while its `PointerGate` is closed, the gate that Chapter 4's egui view
closes while egui has the pointer, so `ch10_select_cell` closes it while Shift is held:

```rust
/// Shift drags a selection box, so the camera must not orbit meanwhile:
/// Chapter 4's input starts no gesture while its gate is closed.
fn gate_camera(keys: Res<ButtonInput<KeyCode>>, mut gate: ResMut<PointerGate>) {
    let open = !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if gate.open != open {
        gate.open = open;
    }
}
```

A test checks the two modes:

```rust
#[test]
fn a_window_takes_what_is_inside_a_crossing_what_it_touches() {
    let start = Vec2::new(100.0, 100.0);
    let end = Vec2::new(300.0, 250.0);
    assert_eq!(BoxMode::of_drag(start, end), BoxMode::Window);
    assert_eq!(BoxMode::of_drag(end, start), BoxMode::Crossing);
    let drag = Rect::from_corners(start, end);
    let inside = Rect::new(120.0, 120.0, 200.0, 200.0);
    let across = Rect::new(250.0, 200.0, 400.0, 400.0);
    let outside = Rect::new(310.0, 100.0, 400.0, 200.0);
    for (target, window, crossing) in [
        (inside, true, true),
        (across, false, true),
        (outside, false, false),
    ] {
        assert_eq!(box_selects(drag, BoxMode::Window, target), window);
        assert_eq!(box_selects(drag, BoxMode::Crossing, target), crossing);
    }
}
```

### One selection, several views

`Selected` sits on the machine's entity, not in a resource and not in a view. Every view
reads it from there: the 3D view draws its boxes, the panel of `ch10_select_cell` lists
the selected machines, Chapter 1's inspector shows the selected machine's components,
and Chapter 8's schematic, when it is written, will change the stroke of the machine's
symbol. None of them knows about the others, and a selection made in one shows in all.
The same is true of the other direction: a list that selects a machine when its row is
clicked only inserts `Selected`.

In a session with several users (Chapter 15), selection is the one piece of this state
that stays local. Each operator selects for themselves; replicating `Selected` would
make one operator's click change every screen. Status and alarms come from the
authority, hover and selection never leave the client.

## Mesh picking or collider picking

Volume 1's mesh backend answers the picking question exactly: it casts the pointer's ray
against the triangles of the meshes in view and reports the nearest hit on the visible
surface. Avian's `PhysicsPickingPlugin`, which Volume 2, Chapter 10 used for the twin's
station boxes, answers a slightly different question: which *collider* does the ray hit?
Volume 2 measured one ray against a ball of 81,920 triangles, 162 microseconds through
its triangles and 80 nanoseconds through its sphere collider. A CAD model is not a ball,
and its collider is not a sphere. `ch10_pick_cost` measures what matters for a hall of
them:

```sh
cargo run -p ch10-selection --example ch10_pick_cost
```

It casts pointer rays as a camera would, 400 of them from one eye point, aimed at a grid
of points on a square across the model, so that some pass beside it:

```rust
/// 400 pointer rays from `eye`, aimed at a 20 x 20 grid of points on a
/// square `size` across, facing the eye, around `center`: some pass beside
/// the model, as a pointer's rays do.
fn pointer_rays(eye: Vec3, center: Vec3, size: f32) -> Vec<Ray3d> {
    let look = (center - eye).normalize();
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look);
    let mut rays = Vec::new();
    for i in 0..20 {
        for j in 0..20 {
            let (u, v) = ((i as f32 + 0.5) / 20.0 - 0.5, (j as f32 + 0.5) / 20.0 - 0.5);
            let target = center + (right * u + up * v) * size;
            rays.push(Ray3d::new(eye, Dir3::new(target - eye).unwrap()));
        }
    }
    rays
}

/// A camera 1.6 m in front of a housing at `machine`, a little to the
/// right, its eye 0.7 m above the floor.
fn housing_rays(machine: Vec3) -> Vec<Ray3d> {
    pointer_rays(
        machine + Vec3::new(0.25, 0.7, 1.6),
        machine + Vec3::new(0.0, 0.31, 0.0),
        0.9,
    )
}
```

and casts them the way each backend does, through `MeshRayCast` and through
`SpatialQuery`, timing the casts inside the system that makes them:

```rust
/// Which meshes a mesh cast may hit.
type Pick = Box<dyn Fn(Entity) -> bool + Send + Sync>;

/// Casts every ray through the triangles of the meshes `pick` accepts: the
/// nearest hit's distance per ray, and the microseconds per ray.
fn cast_meshes(
    world: &mut World,
    rays: &[Ray3d],
    pick: Pick,
) -> (Vec<Option<f32>>, f64) {
    world
        .run_system_once_with(
            |In((rays, pick)): In<(Vec<Ray3d>, Pick)>, mut cast: MeshRayCast| {
                // Headless, no camera decides what is visible: cast against all.
                let settings = MeshRayCastSettings::default()
                    .with_filter(&pick)
                    .with_visibility(RayCastVisibility::Any)
                    .always_early_exit();
                timed(&rays, |ray| {
                    cast.cast_ray(ray, &settings)
                        .first()
                        .map(|(_, hit)| hit.distance)
                })
            },
            (rays.to_vec(), pick),
        )
        .unwrap()
}

/// The same through the colliders on one layer, as Avian's backend casts.
fn cast_colliders(
    world: &mut World,
    rays: &[Ray3d],
    layer: u32,
) -> (Vec<Option<f32>>, f64) {
    world
        .run_system_once_with(
            move |In(rays): In<Vec<Ray3d>>, spatial: SpatialQuery| {
                let filter = SpatialQueryFilter::from_mask(LayerMask(1 << layer));
                timed(&rays, |ray| {
                    spatial
                        .cast_ray(ray.origin, ray.direction, 100.0, true, &filter)
                        .map(|hit| hit.distance)
                })
            },
            rays.to_vec(),
        )
        .unwrap()
}
```

The models are built in memory from Chapter 7's samples, in the crate's `models`
module: the housing with every face of its shell split into $k \times k$ pairs of
triangles, as Chapter 7's `ch07_cad_viewer --heavy` does, and the fixture's six parts.
The colliders are Chapter 7's three kinds, built with its `ColliderShape`.

### What a ray costs

The first experiment puts one housing at four levels of detail and times the rays
through its triangles, its convex hull and a triangle-mesh collider:

```rust
fn by_detail() {
    println!("-- 400 pointer rays at one housing: microseconds per ray");
    println!("detail  triangles    mesh     hull   trimesh   (trimesh built in)");
    for k in [1, 4, 16, 34] {
        let Part {
            mesh, triangles, ..
        } = housing(k);
        let (hull, _) = build_ms(|| ColliderShape::ConvexHull.build(&mesh));
        let (trimesh, trimesh_ms) = build_ms(|| ColliderShape::Trimesh.build(&mesh));
        let mut app = headless_app();
        let world = app.world_mut();
        let bundle = mesh_bundle(&mut world.resource_mut(), &mesh, HOUSING_OFFSET);
        let target = world.spawn(bundle).id();
        world.spawn(collider_bundle(hull, HULL, HOUSING_OFFSET));
        world.spawn(collider_bundle(trimesh, TRIMESH, HOUSING_OFFSET));
        app.update();
        let rays = housing_rays(Vec3::ZERO);
        let world = app.world_mut();
        let (_, on_mesh) = cast_meshes(world, &rays, Box::new(move |e| e == target));
        let (_, on_hull) = cast_colliders(world, &rays, HULL);
        let (_, on_trimesh) = cast_colliders(world, &rays, TRIMESH);
        println!(
            "k = {k:<3} {triangles:>9}  {on_mesh:>7.2}  {on_hull:>7.2}  {on_trimesh:>7.2}   \
             ({trimesh_ms:.1} ms)"
        );
    }
}
```

```text
-- 400 pointer rays at one housing: microseconds per ray
detail  triangles    mesh     hull   trimesh   (trimesh built in)
k = 1         560     3.47     0.66     0.17   (0.3 ms)
k = 4        7484    16.19     1.37     0.15   (2.3 ms)
k = 16     113660   121.75     4.05     0.20   (33.4 ms)
k = 34     508364   497.98     4.70     0.23   (168.5 ms)
```

That is the dev profile on an Apple M4 Pro. In five runs the larger figures varied by a
few percent, the smallest by up to a third. The mesh column grows with the triangles,
about a nanosecond each: Bevy's `MeshRayCast` tests a mesh's box first and then every
one of its triangles. At Chapter 7's detailed housing, half a millisecond per ray is a
thirtieth of a 60 Hz frame, for one pointer over one machine. The hull grows more
slowly, with its points: parry intersects a convex shape by an iterative method (GJK)
that searches its points at every step, and the detailed stack light puts more of them
on the hull's outline.

The triangle-mesh collider does not grow at all. It holds the same triangles, but parry
keeps a bounding volume hierarchy over them, and a ray descends the hierarchy to the few
triangles it can hit. A quarter of a microsecond, at half a million triangles, is less
than the hull, which has no hierarchy inside. The price is paid
once, when the collider is built: 168 milliseconds for the detailed housing, which is
why Chapter 7's loader builds it on the IO pool and not in a frame.

### What a hall costs

The second experiment keeps the light housing and fills a hall with copies of it, 1.2
meters apart, all sharing one mesh and one collider, and aims the rays at the machine in
the middle:

```rust
/// Halls of housings in a square grid, 1.2 m apart, all sharing one mesh
/// and one collider; the rays aim at the machine in the middle.
fn by_count() {
    println!("-- the same rays in a hall of light housings: microseconds per ray");
    println!("housings      mesh   trimesh");
    let Part { mesh, .. } = housing(1);
    let trimesh = ColliderShape::Trimesh.build(&mesh).unwrap();
    for count in [1usize, 10, 100, 1000] {
        let mut app = headless_app();
        let side = (count as f32).sqrt().ceil() as usize;
        let middle =
            Vec3::new((side / 2) as f32 * 1.2, 0.0, -((side / 2) as f32) * 1.2);
        let world = app.world_mut();
        let handle = world.resource_mut::<Assets<Mesh>>().add(mesh.clone());
        let aabb = mesh.get_aabb().unwrap();
        for i in 0..count {
            let at =
                Vec3::new((i % side) as f32 * 1.2, 0.0, -((i / side) as f32) * 1.2);
            world.spawn((
                Mesh3d(handle.clone()),
                aabb,
                Visibility::default(),
                Transform::from_translation(at + HOUSING_OFFSET),
            ));
            world.spawn(collider_bundle(
                trimesh.clone(),
                TRIMESH,
                at + HOUSING_OFFSET,
            ));
        }
        app.update();
        let rays = housing_rays(middle);
        let world = app.world_mut();
        let (_, on_mesh) = cast_meshes(world, &rays, Box::new(|_| true));
        let (_, on_trimesh) = cast_colliders(world, &rays, TRIMESH);
        println!("{count:>8}  {on_mesh:>8.2}  {on_trimesh:>8.2}");
    }
}
```

```text
-- the same rays in a hall of light housings: microseconds per ray
housings      mesh   trimesh
       1      2.99      0.14
      10      4.03      0.15
     100      7.02      0.30
    1000     13.25      0.42
```

Each ray touches the triangles of a machine or two, but the mesh backend's first pass
tests every mesh's box against it: `MeshRayCast` iterates all of them, in parallel, and
only then sorts the few whose box the ray crosses. Avian keeps its colliders' boxes in a
bounding volume hierarchy of its own. A thousand machines cost a collider ray three times
what one machine does, and a mesh ray four and a half times; in absolute terms, 0.4
microseconds against 13.

### Where the hits land

Speed is half of it. A collider is not the visible surface, and the third experiment
asks how far apart the two answers are, for the same 400 rays, through each kind of
collider:

```rust
/// One model, its parts as meshes and as three kinds of collider each.
fn where_hits_land() {
    println!("-- where 400 rays hit: colliders against the visible triangles");
    println!(
        "model    collider       hits  false hits  misses  off by > 1 mm: rays  median    max"
    );
    let shapes = [
        ("hull", HULL, ColliderShape::ConvexHull),
        ("decomposition", DECOMPOSITION, ColliderShape::DECOMPOSITION),
        ("trimesh", TRIMESH, ColliderShape::Trimesh),
    ];
    let models = [
        ("housing", vec![(housing(1), HOUSING_OFFSET)]),
        (
            "fixture",
            fixture_parts()
                .into_iter()
                .map(|part| (part, FIXTURE_OFFSET))
                .collect(),
        ),
    ];
    for (name, parts) in models {
        let mut app = headless_app();
        let world = app.world_mut();
        for (part, at) in &parts {
            let bundle = mesh_bundle(&mut world.resource_mut(), &part.mesh, *at);
            world.spawn(bundle);
            for (_, layer, shape) in shapes {
                let collider = shape.build(&part.mesh).unwrap();
                world.spawn(collider_bundle(collider, layer, *at));
            }
        }
        app.update();
        // The fixture is small: rays from closer, at a smaller square.
        let rays = if name == "fixture" {
            pointer_rays(Vec3::new(0.1, 0.4, 0.55), Vec3::new(0.0, 0.06, 0.0), 0.4)
        } else {
            housing_rays(Vec3::ZERO)
        };
        let world = app.world_mut();
        let (on_mesh, _) = cast_meshes(world, &rays, Box::new(|_| true));
        let hits = on_mesh.iter().flatten().count();
        for (label, layer, _) in shapes {
            let (on_collider, _) = cast_colliders(world, &rays, layer);
            let c = compare(&on_mesh, &on_collider);
            let median = c.off.get(c.off.len() / 2).copied().unwrap_or(0.0);
            let max = c.off.last().copied().unwrap_or(0.0);
            println!(
                "{name:<8} {label:<13} {hits:>5}  {:>10}  {:>6}  {:>19}  {median:>6.0}  {max:>5.0} mm",
                c.false_hits,
                c.misses,
                c.off.len()
            );
        }
    }
}
```

```text
-- where 400 rays hit: colliders against the visible triangles
model    collider       hits  false hits  misses  off by > 1 mm: rays  median    max
housing  hull            199          12       0                  165     387    418 mm
housing  decomposition   199           2       0                  147     390    418 mm
housing  trimesh         199           0       0                    0       0      0 mm
fixture  hull             68           4       0                   11      12     85 mm
fixture  decomposition    68           0       0                    5       1      6 mm
fixture  trimesh          68           0       0                    0       0      0 mm
```

"Hits" are the rays that hit the triangles; a "false hit" hits the collider but not the
triangles, a "miss" the other way round. No collider missed: each contains its part.
But the housing is open at the front, and its hull closes the opening. Of the 199 rays
that hit the housing, 165 meet the hull in the opening, a median 387 mm before the back
wall or the base they would have met; 12 more hit the hull where there is no housing at
all. Convex decomposition, Chapter 7's answer for parts that a hull fits badly, does no
better here: its pieces are convex too, and at Avian's default parameters some of them
still span the opening. On the fixture, the hulls of the V-blocks fill their grooves,
and a ray at a flat angle travels up to 85 mm through a filled groove; the decomposition
follows the grooves to within 6 mm.

The triangle mesh is exact, because it is the visible surface: the same triangles, with
the corners merged. For picking, then, a triangle-mesh collider gives mesh picking's
answer at a hierarchy's cost. For the solver, Chapter 7's advice stands: triangle meshes
for static bodies, primitives or hulls for moving parts. The machines of a twin are
static, so their triangle meshes serve both.

### Both backends in one app

`ch10_select_cell` switches between the two backends with P. Both plugins stay in the
app; each backend's settings switch it off:

```rust
/// Which backend answers the pointer.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickingMode {
    #[default]
    Meshes,
    Colliders,
}

/// Both backends stay in the app. `require_markers` makes a backend skip
/// every camera without its marker, and no camera here has one, so the
/// backend that is not chosen tests nothing.
fn apply_picking_mode(
    mode: Res<PickingMode>,
    mut meshes: ResMut<MeshPickingSettings>,
    mut colliders: ResMut<PhysicsPickingSettings>,
) {
    if mode.is_changed() {
        meshes.require_markers = *mode != PickingMode::Meshes;
        colliders.require_markers = *mode != PickingMode::Colliders;
    }
}
```

`require_markers` is meant to make picking opt-in: with it, a backend considers only
cameras and entities that carry its marker, `MeshPickingCamera` and `Pickable` for
Bevy's, `PhysicsPickable` for Avian's. Here no camera has a marker, so the backend that
requires them tests nothing. The same markers serve an app that needs both at once,
say the station housings by their colliders and a measuring tool's points by the
triangles: give each entity one backend's marker, and never both, or both report it
(Volume 2, Chapter 10).

The program also shows what the chosen backend costs per frame. Avian's backend times
itself, in `PhysicsPickingDiagnostics`. Bevy's does not, and a pair of systems around it
would also count whatever the scheduler runs in between. But `MeshPickingPlugin` is two
lines, a settings resource and one system, `update_hits`, so the crate adds them itself,
with the clock around the call. `MeshBackend` is a `SystemParam` struct with the eight
parameters of `update_hits`:

```rust
/// Bevy's mesh backend, with a clock. `MeshPickingPlugin` adds a resource
/// and one system, `update_hits`; this plugin adds the same resource and a
/// system that calls `update_hits` between two readings of the clock. Use
/// it in place of `MeshPickingPlugin`, not beside it.
pub struct TimedMeshPickingPlugin;

impl Plugin for TimedMeshPickingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MeshPickingSettings>()
            .init_resource::<PickingMode>()
            .init_resource::<PickingCost>()
            .add_systems(PreUpdate, timed_update_hits.in_set(PickingSystems::Backend));
    }
}

fn timed_update_hits(
    backend: MeshBackend,
    mode: Res<PickingMode>,
    mut cost: ResMut<PickingCost>,
) {
    let MeshBackend {
        settings,
        ray_map,
        cameras,
        pickables,
        marked,
        layers,
        ray_cast,
        hits,
    } = backend;
    let start = Instant::now();
    update_hits(
        settings, ray_map, cameras, pickables, marked, layers, ray_cast, hits,
    );
    if *mode == PickingMode::Meshes {
        PickingCost::push(&mut cost.meshes, start.elapsed());
    }
}

/// Avian's backend times itself, in `PhysicsPickingDiagnostics`. Read it
/// right after the backend: Avian resets its diagnostics in the physics
/// step, which runs before `Update` (in `FixedPostUpdate`).
fn read_collider_clock(
    mode: Res<PickingMode>,
    diagnostics: Res<PhysicsPickingDiagnostics>,
    mut cost: ResMut<PickingCost>,
) {
    if *mode == PickingMode::Colliders {
        PickingCost::push(&mut cost.colliders, diagnostics.update_hits);
    }
}
```

Avian resets its diagnostics at the start of every physics step, and the physics step
runs in `FixedPostUpdate`, between `PreUpdate` and `Update`; a reader in `Update` would
see zeros. So both clocks are read in `PreUpdate`, right after the backends. With the
pointer resting on a machine, `ch10_select_cell --demo` prints the median of the last
frames when it exits:

```text
picking by triangles: median 36.2 us per frame
```

In six runs the figure was 35 to 42 µs with the triangles, and in two runs with
`--colliders` 3.8 and 4.3 µs. With `--detail 34`, the housings of half a million
triangles each, one run of each gave 1,277 µs with the triangles and 5.3 µs with the
colliders: over a millisecond of every frame for one pointer, against five
microseconds.

The light cell's 36 µs are more than `ch10_pick_cost` predicts, about 4 µs for a dozen
meshes. The difference is the parallel pass over the meshes' boxes. A probe added to the
program for one run timed the same kind of pass over the cell's 43 mesh boxes: a
`par_iter` took a median 47.5 µs, a plain `iter` 0.5 µs. In the running app, handing
out the tasks of a parallel pass over a few dozen items costs a hundred times the work
they split. That overhead is per frame, not per triangle, and the collider backend's
descent of its hierarchy, on one thread, does not pay it.

### Colliders without the solver

Volume 2's twin runs Avian only in its physical mode. Its discrete mode, which moves
parts along conveyors by their transit times and not by forces, has no physics, and the
plan left open whether colliders could serve picking there without running the solver.
Avian's source and the fourth experiment answer it:

```rust
/// A machine whose housing is a static collider, a child of the machine,
/// in an app whose physics clock is paused from the start: is it found,
/// and is it found again after the machine moves?
fn without_the_solver() {
    println!("-- colliders with physics paused");
    let mut app = headless_app();
    app.world_mut().resource_mut::<Time<Physics>>().pause();
    let Part { mesh, .. } = housing(1);
    let collider = ColliderShape::Trimesh.build(&mesh).unwrap();
    app.world_mut()
        .spawn((MachineRoot, Transform::default(), Visibility::default()))
        .with_child(collider_bundle(collider, TRIMESH, HOUSING_OFFSET));
    app.update();
    let ask = |app: &mut App, at: Vec3| {
        let rays = housing_rays(at);
        let (hits, _) = cast_colliders(app.world_mut(), &rays, TRIMESH);
        hits.iter().flatten().count()
    };
    let moved = Vec3::new(3.0, 0.0, 0.0);
    println!(
        "spawned while paused:  {} of 400 rays hit it, {} where it is not",
        ask(&mut app, Vec3::ZERO),
        ask(&mut app, moved)
    );
    let mut machine = app
        .world_mut()
        .query_filtered::<&mut Transform, With<MachineRoot>>();
    machine.single_mut(app.world_mut()).unwrap().translation = moved;
    for _ in 0..3 {
        app.update();
    }
    println!(
        "moved 3 m, 3 frames:   {} rays hit it where it is now, {} where it was",
        ask(&mut app, moved),
        ask(&mut app, Vec3::ZERO)
    );
    app.world_mut().resource_mut::<Time<Physics>>().unpause();
    app.update();
    println!(
        "after one physics step: {} where it is now, {} where it was",
        ask(&mut app, moved),
        ask(&mut app, Vec3::ZERO)
    );
}
```

```text
-- colliders with physics paused
spawned while paused:  199 of 400 rays hit it, 0 where it is not
moved 3 m, 3 frames:   0 rays hit it where it is now, 0 where it was
after one physics step: 199 where it is now, 0 where it was
```

A collider enters Avian's query trees in an observer, the moment the component is
inserted, with a box computed from its position then. No physics step is needed, so a
static collider spawned while the physics clock is paused is found at once. Moving it is
another matter, and the middle line is the surprising one. Avian copies `Transform` to
its `Position` in the schedule the physics plugins run in, `FixedPostUpdate`, even while
paused; but the collider's box in the tree is refreshed only inside the physics step
(`update_moved_collider_aabbs`, in `PhysicsSchedule`), which does not run while the
clock is paused. A ray then descends the tree to the old box, and the shape test looks at
the new position: the machine is found nowhere. A test keeps the behavior in view, so
that a future Avian release that changes it is noticed:

```rust
#[test]
fn a_collider_moved_while_paused_is_found_nowhere() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();
    app.world_mut().resource_mut::<Time<Physics>>().pause();

    // A machine with a static collider below it, no rigid body.
    app.world_mut()
        .spawn((Root, Transform::default(), Visibility::default()))
        .with_child((
            Collider::cuboid(0.6, 0.6, 0.4),
            Transform::from_xyz(0.0, 0.3, 0.0),
        ));
    app.update();
    assert!(hit_at(&mut app, 0.0), "spawned while paused: found");

    let mut root = app
        .world_mut()
        .query_filtered::<&mut Transform, With<Root>>();
    root.single_mut(app.world_mut()).unwrap().translation.x = 3.0;
    for _ in 0..3 {
        app.update();
    }
    // `Position` follows the transform, in `FixedPostUpdate`; the box in the
    // query tree is refreshed only inside the physics step.
    assert!(!hit_at(&mut app, 3.0), "not where it is");
    assert!(!hit_at(&mut app, 0.0), "nor where it was");

    app.world_mut().resource_mut::<Time<Physics>>().unpause();
    app.update();
    assert!(hit_at(&mut app, 3.0), "one step later: found");
}
```

The last experiment asks what running the step costs when nothing moves: a hundred
machines, each a static housing collider, and no bodies:

```rust
/// What physics costs when nothing moves: 100 machines, each a static
/// housing collider, and no bodies. One fixed step per update; the median
/// update, paused and running.
fn idle_step() {
    let Part { mesh, .. } = housing(1);
    let collider = ColliderShape::Trimesh.build(&mesh).unwrap();
    let [paused_us, running_us] = [true, false].map(|paused| {
        let mut app = headless_app();
        if paused {
            app.world_mut().resource_mut::<Time<Physics>>().pause();
        }
        for i in 0..100 {
            let at = Vec3::new((i % 10) as f32 * 1.2, 0.0, -((i / 10) as f32) * 1.2);
            app.world_mut()
                .spawn((Transform::from_translation(at), Visibility::default()))
                .with_child(collider_bundle(collider.clone(), TRIMESH, HOUSING_OFFSET));
        }
        let mut samples: Vec<f64> = (0..300)
            .map(|_| {
                let start = Instant::now();
                app.update();
                start.elapsed().as_secs_f64() * 1e6
            })
            .skip(100)
            .collect();
        samples.sort_by(f64::total_cmp);
        samples[samples.len() / 2]
    });
    println!(
        "an update with 100 static colliders: {paused_us:.0} us paused, \
         {running_us:.0} us running"
    );
}
```

```text
an update with 100 static colliders: 153 us paused, 167 us running
```

About 15 µs per step, in three of four runs; under load, 25. So the discrete twin can
keep `PhysicsPlugins` with only static colliders and let it run: the step finds nothing
to solve, and moved colliders stay pickable. Pausing works too, as long as nothing moves
while paused. Volume 2's twin rebuilds its line when its configuration changes or a
scenario is loaded (Volume 2, Chapters 1 and 3), which spawns the colliders again in
their new places, but a
station dragged in an editor would need a step, or a respawn, before it can be picked
where it now stands.

## Putting it together: the machining cell

```sh
cargo run -p ch10-selection --example ch10_select_cell
cargo run -p ch10-selection --example ch10_select_cell -- --detail 34 --colliders
cargo run -p ch10-selection --example ch10_select_cell -- --outlines
```

The program adds both backends, Avian's physics for the colliders, the outline crate's
plugin with vertex extrusion as its default, and the chapter's plugins:

```rust
.add_plugins((
    // Both picking backends: Bevy's against triangles (here with a
    // clock, in place of `MeshPickingPlugin`), Avian's against colliders.
    // Neither is part of `DefaultPlugins` or `PhysicsPlugins`.
    TimedMeshPickingPlugin,
    PhysicsPlugins::default(),
    PhysicsPickingPlugin,
    HighlightPlugin,
    ChannelsPlugin,
    // Outlines by vertex extrusion, unless an entity asks otherwise.
    OutlinePlugin::EXTRUDE_VERTEX,
    OutlinesPlugin,
    SelectPlugin,
    PickingCostPlugin,
))
```

The models are loaded from Chapter 7's assets directory (`AssetPlugin::file_path`), so
the chapter keeps no copies of them. With `--demo`, a script plays a short session. Its
`ScriptTargets` parameter is a `SystemParam` struct with the camera, the machines and the
two queries that `machine_bounds` reads:

```rust
/// A pointer of the script's own: `PointerInput` messages are what Bevy's
/// picking reads from the mouse, so the scripted click goes through the
/// backends, the hover map and the click observers like a real one.
fn play_demo(
    mut frame: Local<u32>,
    window: Single<Entity, With<PrimaryWindow>>,
    targets: ScriptTargets,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: Commands,
) {
    let ScriptTargets {
        camera,
        machines,
        children,
        parts,
    } = targets;
    *frame += 1;
    let (camera, camera_transform) = *camera;
    let target = RenderTarget::Window(WindowRef::Entity(*window))
        .normalize(Some(*window))
        .unwrap();
    // The middle of a machine's box, on the screen.
    let on_screen = |name: &str| {
        let (machine, _, transform, _) =
            machines.iter().find(|(_, n, ..)| n.as_str() == name)?;
        let bounds = machine_bounds(machine, transform, &children, &parts)?;
        let middle = transform.transform_point(bounds.center().into());
        camera.world_to_viewport(camera_transform, middle).ok()
    };
    let mut send = |name: &str, action: PointerAction| {
        if let Some(position) = on_screen(name) {
            let location = Location {
                target: target.clone(),
                position,
            };
            pointer.write(PointerInput::new(PointerId::Mouse, location, action));
        }
    };
    let primary = PointerButton::Primary;
    match *frame {
        60 => send("M2", PointerAction::Move { delta: Vec2::ZERO }),
        62 => send("M2", PointerAction::Press(primary)),
        64 => send("M2", PointerAction::Release(primary)),
        70 => {
            // As Ctrl and a click would.
            if let Some((m6, ..)) =
                machines.iter().find(|(_, n, ..)| n.as_str() == "M6")
            {
                commands.entity(m6).insert(Selected);
            }
        }
        80 => send("M4", PointerAction::Move { delta: Vec2::ZERO }),
        90 => {
            for (machine, name, _, mut status) in machines {
                if name.as_str() == "M5" {
                    raise_alarm(&mut commands, machine, &mut status);
                }
            }
        }
        _ => {}
    }
}
```

The script drives the mouse's own pointer, `PointerId::Mouse`, with `PointerInput`
messages, the messages Bevy's picking input writes from the mouse, because `Hovered`
follows only the mouse pointer (Volume 1, Chapter 22). Its click on M2 therefore goes
through the chosen backend, the hover map, the bubbling and `click_machine`, like a real
one. M6 joins the selection directly, as a Ctrl and a click would do; the script holds
no keys. The screenshot tool runs it unattended. The keys of the program are one
system:

```rust
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<PickingMode>,
    mut style: ResMut<HoverStyle>,
    mut selected: Query<(Entity, &mut Status, Option<&mut Alarm>), With<Selected>>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        *mode = match *mode {
            PickingMode::Meshes => PickingMode::Colliders,
            PickingMode::Colliders => PickingMode::Meshes,
        };
    }
    if keys.just_pressed(KeyCode::KeyT) {
        *style = match *style {
            HoverStyle::Frame => HoverStyle::Tint,
            HoverStyle::Tint => HoverStyle::Outline,
            HoverStyle::Outline => HoverStyle::Frame,
        };
    }
    for (machine, mut status, alarm) in &mut selected {
        if keys.just_pressed(KeyCode::KeyF) {
            raise_alarm(&mut commands, machine, &mut status);
        }
        if keys.just_pressed(KeyCode::KeyA)
            && let Some(mut alarm) = alarm
        {
            alarm.acknowledged = true;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            commands.entity(machine).remove::<Alarm>();
            *status = Status::Running;
        }
    }
}

fn raise_alarm(commands: &mut Commands, machine: Entity, status: &mut Status) {
    *status = Status::Down;
    commands.entity(machine).insert(Alarm {
        text: "spindle overload".into(),
        acknowledged: false,
    });
}
```



![The cell after the demo's script: M2 and M6 selected, with thick boxes whose hidden edges show dashed, M4 under the pointer with a thin dashed box, M5 in alarm with its marker, and the statuses as surface colors.](../images/screens/ch10_select_cell.png)

M2 and M6 are selected; the edges of their boxes that the housings themselves hide, at
the back and below, show dashed. M4, blocked, is under the pointer. M5's alarm has
turned it red, its status "down", and its marker pulses above it. The panel names the
machines in each state and the cost of the chosen backend.

## The twin, version 2

The highlighting is in `twin2-viz-extras`, beside Chapter 4's touch input and Chapter 7's
station models. Every station becomes a machine whose parts are its model's. Status is the
surface color of the station's own material, in the engineering look of Chapter 13; alarms
are the marker that pulses until acknowledged; hover and selection are this chapter's
boxes. The alarm is new: Volume 2's twin logs breakdowns but keeps no state that anyone
could acknowledge, so `twin2-commands` raises a `StationAlarm` on the station when it
breaks down and keeps it until it is both repaired and acknowledged, the usual rule in
plant alarm systems. Acknowledging is a command, and a client of Chapter 15 receives the
alarm with the station.

Stations are picked by their models' triangle-mesh colliders in both modes: the discrete
mode adds Avian's plugins, with static colliders only. Selection is the `Selected` marker,
by click, toggle and box, and the first station selected is also Volume 2's
`SelectedStation`, which its views, the workbench's tables and the inspector read. When
something else sets it, a click on a body of the physical mode or a row of the station
table, the markers follow:

```rust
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
```

Each window keeps its own selection; a client of Chapter 15 replicates none.

Outlines are in `twin2-viz-extras` too, behind its `outlines` feature, as
`StationOutlinesPlugin`. It is this chapter's plugin with the twin's names: the same
`outline_of`, the same precedence, which the twin's `Highlight` gained as `strongest`,
and a resource, `HighlightStyle`, that turns the boxes off while the outlines are on.
The stations need outline normals in more places than the cell's machines: a station
that the view configuration gives no model is a box, and every station has a stack lamp.
So the plugin gives them to every mesh below a station, when it appears:

```rust
/// Outline normals for every mesh below a station: its model's parts, the
/// boxes of a station without a model, and its stack lamp. Stations that
/// share a model share its meshes, so each mesh gets them once.
fn add_outline_normals(
    added: Query<(Entity, &Mesh3d), Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    machines: Query<(), With<Machine>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (entity, Mesh3d(handle)) in &added {
        let below_a_station = parents
            .iter_ancestors(entity)
            .any(|ancestor| machines.contains(ancestor));
        let missing = meshes
            .get(handle)
            .is_some_and(|mesh| !mesh.contains_attribute(ATTRIBUTE_OUTLINE_NORMAL));
        if !(below_a_station && missing) {
            continue;
        }
        if let Some(mut mesh) = meshes.get_mut(handle)
            && let Err(error) = mesh
                .generate_outline_normals(&GenerateOutlineNormalsSettings::default())
        {
            warn!("no outline normals for {entity}: {error}");
        }
    }
}
```

Each part exists twice, once for each look of Chapter 13, on that look's render layer.
The crate takes an outline's layers from `OutlineRenderLayers` or, without one, from the
entity's own `RenderLayers`, so each look's camera draws the outline of its own parts.
The feature is on by default in the crate, and `cargo run -p twin2-viz-extras --example
twin2_view -- --outlines` shows it. The twin's workspace takes the crate without it: the
engineering tool has outlines only when it is built with `--features outlines`, like
Chapter 12's particles, so the build that Chapter 16 measures is unchanged. In the view's
warm start, the Saw and the Mill carry breakdown alarms that nobody has acknowledged, and
the selected Mill's outline is red, not blue: the alarm wins the outline, the station
inspector names the selection, and a tablet without the inspector would not show it.
That is the case for keeping the boxes as an option.

## When not to use these techniques

**A few simple boxes.** Volume 1's tint or gizmo box is enough when machines are boxes,
statuses are not colors, and one thing is selected at a time.

**2D views.** A schematic changes a symbol's stroke and fill (Chapter 8); boxes
and markers are for 3D, where the object's own drawing cannot change shape.

**Thousands of objects at once.** Highlighting every part of a lot, or every pallet in a
warehouse, is a color change, ideally in one material or one instance buffer. Gizmo boxes
are drawn again every frame, from a walk over each object's descendants, and an outline
draws every outlined mesh a second time or floods its box on the screen: work that grows
with every object highlighted.

**Exact points on the surface.** A measuring tool that reports where the user clicked
needs the visible surface. A triangle-mesh collider gives it too; a hull or a primitive
does not. Without Avian in the application, mesh picking is the answer, with a
`SimplifiedMesh` as a coarser proxy where the triangles cost too much.

**No physics at all.** If the application has no other use for Avian, its picking backend
alone is a large dependency for faster hover on heavy meshes. Measure first: on light
meshes, the mesh backend costs tens of microseconds per frame.

## Common pitfalls

- **Tinting a shared material.** Every entity that holds the handle changes. Give each
  machine its own material for the state it shows, and leave shared materials alone.
- **Deriving with `Changed` filters.** A removal leaves nothing changed to find. Derive
  every frame with `set_if_neq`, or handle removals separately.
- **Selecting the part instead of the machine.** Picking reports the part that was hit.
  Act at the first `Machine` up the hierarchy and stop the bubbling there; use `Hovered`,
  which covers descendants, not `DirectlyHovered`.
- **Selecting on the release of a drag.** `PointerClick` fires after a drag that ends on
  the entity where it began. Compare the release with the press.
- **Boxes before the parts.** A machine's parts arrive with its files, and their `Aabb`
  one frame later. Expect no bounds until then.
- **Hulls for picking hollow parts.** A hull closes openings and fills grooves; rays stop
  hundreds of millimeters short. Use a triangle-mesh collider for picking.
- **Reading Avian's diagnostics in `Update`.** The physics step has reset them by then.
  Read them in `PreUpdate`, after the backend.
- **Moving colliders while physics is paused.** They are found nowhere until the next
  step. Let the step run, or step once after moving them.
- **Extruding a CAD mesh along its own normals.** The vertices of a sharp edge move
  apart, and the outline cracks. Generate outline normals, from mesh data the main world
  still has, or use jump flood.
- **Expecting the floor to hide an outline.** Outlines are drawn after the main pass,
  with a depth buffer of their own; only stencils hide them.

## Summary

- Hover, selection, status and alarm each need a channel of their own, differing in
  more than hue: a surface color, thin and thick boxes, a marker that moves. Where they
  must share a channel, one precedence decides: alarm over selection over hover.
- A machine made of loaded parts is one entity above them. Pointer events bubble up to
  it, and `Hovered` covers its descendants.
- One system derives each machine's `Highlight` from its state every frame and writes it
  only when it differs; the views react to `Changed<Highlight>`, and removals are not
  missed.
- A material handle is shared state: give each machine its own material for its status.
- Gizmo groups give each channel its width, style and depth; a second, dashed pass with
  a depth bias of -1 shows a selection's hidden edges.
- Click selection acts at the machine, ignores drags, and clears on the window; box
  selection projects each machine's box to the screen, as a window from left to right
  and a crossing from right to left.
- A ray through triangles costs about a nanosecond per triangle, after a pass over every
  mesh's box; through a triangle-mesh collider it costs a quarter of a microsecond at any
  detail, and the hit is on the visible surface. Hulls and decompositions stop short in
  openings and grooves.
- Static colliders serve picking with the physics paused, until one moves; running the
  step with no bodies costs about 15 µs.
- `bevy_mod_outline` traces the silhouette. Vertex extrusion draws the mesh again with
  its vertices pushed out along outline normals, which CAD meshes must have generated;
  jump flood needs none and costs a few passes over the outline's box on the screen.
- On the flat plane of the default modes, a machine's parts share one outline; a
  stencil hides the outlines behind it, always or only while its own outline shows.
- As the shared channel, the outline shows the strongest state, and the alarm keeps its
  marker.

## Exercises

1. **Hover for touch.** `Hovered` follows only the mouse. Make a finger resting on a
   machine on a touch screen show the hover box.
   *Hint:* `PointerEnter` and `PointerLeave` observers on the machine work for every
   pointer (Volume 1, Chapter 22); keep a count of the pointers over each machine.

2. **The parallel pass.** Reproduce the probe: time a `par_iter` and an `iter` over the
   cell's mesh boxes in a system of `ch10_select_cell`, and then in a headless app.
   *Hint:* `Query<(&GlobalTransform, &Aabb)>`, `std::hint::black_box` in the closure, and
   the median of a few hundred frames.

3. **A simplified mesh.** Run the cell with `--detail 34`, and give each housing a
   `SimplifiedMesh` with the light housing's mesh. Compare the cost of mesh picking and
   where its hits land.
   *Hint:* `SimplifiedMesh(handle)` on the entity with the detailed `Mesh3d`; the hit
   distances against the detailed triangles come from `ch10_pick_cost`'s `compare`.

4. **Select by status.** Add a key that selects every blocked machine, and one that
   frames the camera on the selection.
   *Hint:* a query over `(Entity, &Status)`; for the framing, the union of the selected
   machines' boxes in world space, and the camera's anchor and distance (Chapter 4).

5. **A tighter crossing.** Make a crossing rectangle take a machine only if it touches
   one of its parts' boxes, not the machine's box.
   *Hint:* project each part's `Aabb` with its own `GlobalTransform`; `screen_rect` takes
   any box and transform.
