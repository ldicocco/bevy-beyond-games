// harness: headless
//! Appendix B - the Bevy 0.20 cheat sheet, as code that compiles.
//!
//! Every snippet in Appendix B is an excerpt of this file, so the compiler checks
//! all of them. Most functions are never called; `main` runs only the headless
//! parts (the ECS sections and the testing section) and prints a short summary.
//!
//! Run with: `cargo run --example appendix_b_cheat_sheet`
#![allow(dead_code)]

use std::time::Duration;

use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::ecs::system::RunSystemOnce;
use bevy::ecs::world::DeferredWorld;
use bevy::ecs::{bail, ensure};
use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::time::common_conditions::on_timer;
use bevy::ui_widgets::{Activate, Button};

// ---------------------------------------------------------------------------------
// App and plugins
// ---------------------------------------------------------------------------------

// ANCHOR: app
/// A headless app: no window, no GPU; the schedule runner drives the loop.
fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(LinePlugin { stations: 3 });
    app
}

/// A windowed app: DefaultPlugins brings window, input, renderer, UI, text...
fn windowed_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Line monitor".into(),
            ..default()
        }),
        ..default()
    }));
    app
}
// ANCHOR_END: app

// ANCHOR: plugin
/// A configurable plugin: the unit of organization for your own code.
struct LinePlugin {
    stations: usize,
}

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LineConfig {
            stations: self.stations,
        })
        .add_message::<PartDone>()
        .add_systems(Startup, spawn_line)
        .add_systems(FixedUpdate, (heat_up, finish_parts).chain());
    }
}
// ANCHOR_END: plugin

// ---------------------------------------------------------------------------------
// Components and resources
// ---------------------------------------------------------------------------------

// ANCHOR: components
/// A marker; inserting it also inserts the required components (with defaults).
#[derive(Component, Default, Clone)]
#[require(Temperature, Status)]
struct Station;

#[derive(Component, Default, Clone, Copy, PartialEq, Debug)]
struct Temperature(f32);

#[derive(Component, Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    #[default]
    Idle,
    Running,
    Down,
}

/// Added and removed often: sparse-set storage avoids moving table rows.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct Selected;

/// Cannot be mutated in place: only inserted, replaced or removed.
#[derive(Component)]
#[component(immutable)]
struct SerialNumber(u32);

#[derive(Component)]
struct Part {
    id: u32,
}

/// Global data: one value per World.
#[derive(Resource, Default)]
struct LineConfig {
    stations: usize,
}
// ANCHOR_END: components

// ---------------------------------------------------------------------------------
// Spawning and commands
// ---------------------------------------------------------------------------------

// ANCHOR: spawn
fn spawn_line(mut commands: Commands, config: Res<LineConfig>) {
    // Spawn returns EntityCommands; .id() gives the Entity.
    let line = commands.spawn(Name::new("Line A")).id();
    for i in 0..config.stations {
        commands.spawn((Station, Name::new(format!("A{i}")), ChildOf(line)));
    }
    // Children inline.
    commands.spawn((
        Name::new("Line B"),
        children![(Station, Name::new("B1")), (Station, Name::new("B2"))],
    ));
    // Many entities of the same shape at once.
    commands.spawn_batch((0..100).map(|id| (Part { id }, Temperature(20.0))));
    // Change an existing entity.
    commands.entity(line).insert(Selected);
    commands.entity(line).remove::<Selected>();
    // Run later (in virtual time).
    commands
        .delayed()
        .secs(5.0)
        .spawn(Name::new("Late arrival"));
}

fn cleanup(mut commands: Commands, parts: Query<Entity, With<Part>>) {
    for part in &parts {
        commands.entity(part).despawn(); // also despawns its children
    }
    commands.despawn_all::<With<Selected>>(); // bulk despawn by filter
}
// ANCHOR_END: spawn

// ---------------------------------------------------------------------------------
// Queries and system parameters
// ---------------------------------------------------------------------------------

// ANCHOR: queries
fn query_forms(
    // Data: references, Entity, Option, Has. Filters: With, Without, Or, Changed...
    stations: Query<(Entity, &Name, &Temperature), With<Station>>,
    flags: Query<(&Name, Option<&Status>, Has<Selected>)>,
    recent: Query<Entity, Or<(Added<Station>, Changed<Status>)>>,
    // Exactly one match, otherwise the system is skipped.
    line: Single<&Name, (Without<Station>, With<Children>)>,
) {
    for (entity, name, temperature) in &stations {
        println!("{entity} {name}: {:.1}", temperature.0);
    }
    for [(_, a, _), (_, b, _)] in stations.iter_combinations() {
        println!("pair {a} - {b}");
    }
    if let Some(first) = recent.iter().next()
        && let Ok((name, status, selected)) = flags.get(first)
    {
        println!("{name}: {status:?}, selected: {selected}");
    }
    println!("line {}", *line);
}

fn mutate(mut temps: Query<&mut Temperature, With<Part>>) {
    for mut t in &mut temps {
        t.0 += 0.1;
    }
    // Parallel iteration over all cores.
    temps.par_iter_mut().for_each(|mut t| t.0 *= 0.99);
}

/// Two queries touching the same component mutably must be provably disjoint...
fn disjoint(
    mut stations: Query<&mut Temperature, With<Station>>,
    mut parts: Query<&mut Temperature, Without<Station>>,
) {
    stations.iter_mut().for_each(|mut t| t.0 = 20.0);
    parts.iter_mut().for_each(|mut t| t.0 = 15.0);
}

/// ...or combined in a ParamSet (only one can be used at a time).
fn param_set(mut set: ParamSet<(Query<&mut Temperature>, Query<&Temperature>)>) {
    for mut t in &mut set.p0() {
        t.0 = 20.0;
    }
    let total: f32 = set.p1().iter().map(|t| t.0).sum();
    println!("total {total}");
}
// ANCHOR_END: queries

// ANCHOR: params
fn params(
    time: Res<Time>,                    // read a resource
    mut config: ResMut<LineConfig>,     // write a resource
    optional: Option<Res<ExtraLimits>>, // a resource that may not exist
    mut runs: Local<u32>,               // private state that persists between runs
    mut commands: Commands,             // deferred structural changes
    mut done: MessageWriter<PartDone>,  // send messages
) {
    *runs += 1;
    config.stations = config.stations.max(1);
    if optional.is_none() {
        commands.insert_resource(ExtraLimits { max_celsius: 90.0 });
    }
    println!("t = {:.2} s, run {}", time.elapsed_secs(), *runs);
    done.write_default();
}

#[derive(Resource)]
struct ExtraLimits {
    max_celsius: f32,
}

/// Exclusive system: full access to the World, never runs in parallel.
fn exclusive(world: &mut World) {
    let stations = world
        .query_filtered::<Entity, With<Station>>()
        .iter(world)
        .count();
    world.resource_mut::<LineConfig>().stations = stations;
}
// ANCHOR_END: params

// ---------------------------------------------------------------------------------
// Scheduling
// ---------------------------------------------------------------------------------

// ANCHOR: schedule
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
enum SimSet {
    Input,
    Physics,
    Output,
}

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Report;

fn configure_schedules(app: &mut App) {
    app.configure_sets(
        Update,
        (SimSet::Input, SimSet::Physics, SimSet::Output).chain(),
    )
    .add_systems(Update, read_sensors.in_set(SimSet::Input))
    .add_systems(
        Update,
        (heat_up, check_limits).chain().in_set(SimSet::Physics),
    )
    .add_systems(
        Update,
        publish
            .in_set(SimSet::Output)
            .run_if(on_timer(Duration::from_secs(1))),
    )
    .add_systems(
        Update,
        show_config
            .run_if(resource_changed::<LineConfig>.and_then(in_state(Mode::Running))),
    )
    .add_systems(Update, read_sensors.after(heat_up).before(publish))
    // Fixed-rate simulation (64 Hz by default).
    .insert_resource(Time::<Fixed>::from_hz(100.0))
    .add_systems(FixedUpdate, heat_up)
    // A custom schedule, run on demand.
    .init_schedule(Report)
    .add_systems(Report, publish);
}

fn run_report(world: &mut World) {
    world.run_schedule(Report);
}
// ANCHOR_END: schedule

fn read_sensors() {}
fn check_limits() {}
fn publish() {}
fn show_config() {}

// ---------------------------------------------------------------------------------
// Change detection
// ---------------------------------------------------------------------------------

// ANCHOR: change_detection
fn react_to_changes(
    temps: Query<(&Name, Ref<Temperature>)>,
    changed: Query<&Name, Changed<Status>>,
    mut removed: RemovedComponents<Selected>,
) {
    for (name, temperature) in &temps {
        if temperature.is_changed() && !temperature.is_added() {
            println!("{name} changed to {:.1}", temperature.0);
        }
    }
    for name in &changed {
        println!("{name} changed status");
    }
    for entity in removed.read() {
        println!("{entity} was deselected");
    }
}

/// Only mark as changed when the value really differs.
fn set_status(mut statuses: Query<&mut Status>) {
    for mut status in &mut statuses {
        status.set_if_neq(Status::Running);
    }
}
// ANCHOR_END: change_detection

// ---------------------------------------------------------------------------------
// Messages, events and observers
// ---------------------------------------------------------------------------------

// ANCHOR: messages
#[derive(Message, Debug, Clone, Default)]
struct PartDone {
    part: Option<Entity>,
}

fn finish_parts(parts: Query<Entity, Added<Part>>, mut done: MessageWriter<PartDone>) {
    for part in &parts {
        done.write(PartDone { part: Some(part) });
    }
}

fn count_parts(mut done: MessageReader<PartDone>, mut total: Local<usize>) {
    *total += done.read().count();
}
// ANCHOR_END: messages

// ANCHOR: observers
/// A global event: every matching observer runs when it is triggered.
#[derive(Event)]
struct ShiftStarted {
    shift: u32,
}

/// An event that targets one entity.
#[derive(EntityEvent)]
struct Fault {
    entity: Entity,
    code: u16,
}

fn register_observers(app: &mut App) {
    app.add_observer(|started: On<ShiftStarted>| {
        println!("shift {} started", started.shift);
    })
    // Lifecycle events: Add, Insert, Discard, Remove, Despawn.
    .add_observer(|add: On<Add<Station>>, names: Query<&Name>| {
        if let Ok(name) = names.get(add.entity) {
            println!("new station {name}");
        }
    });
}

fn raise_events(mut commands: Commands, station: Single<Entity, With<Station>>) {
    commands.trigger(ShiftStarted { shift: 2 });
    // An observer attached to one entity...
    commands.entity(*station).observe(|fault: On<Fault>| {
        println!("fault {} on {}", fault.code, fault.entity);
    });
    // ...runs when an event targets that entity.
    commands.trigger(Fault {
        entity: *station,
        code: 17,
    });
}

/// A component hook: runs immediately, for every entity, to keep invariants.
#[derive(Component)]
#[component(on_add = count_tracked)]
struct Tracked;

fn count_tracked(mut world: DeferredWorld, context: HookContext) {
    world.resource_mut::<TrackedCount>().0 += 1;
    println!("tracking {}", context.entity);
}

#[derive(Resource, Default)]
struct TrackedCount(u32);
// ANCHOR_END: observers

// ---------------------------------------------------------------------------------
// Relationships
// ---------------------------------------------------------------------------------

// ANCHOR: relationships
/// One-to-many link: a consumer is fed by one feeder; Bevy maintains `Feeds`.
#[derive(Component)]
#[relationship(relationship_target = Feeds)]
struct FedBy(Entity);

#[derive(Component)]
#[relationship_target(relationship = FedBy)]
struct Feeds(Vec<Entity>);

fn walk(
    parents: Query<&ChildOf>,
    feeds: Query<&Feeds>,
    station: Single<Entity, With<Station>>,
) {
    for ancestor in parents.iter_ancestors(*station) {
        println!("inside {ancestor}");
    }
    for feeds in &feeds {
        println!("feeds {} consumers", feeds.len());
    }
}
// ANCHOR_END: relationships

// ---------------------------------------------------------------------------------
// States and time
// ---------------------------------------------------------------------------------

// ANCHOR: states
#[derive(States, Default, Debug, Clone, PartialEq, Eq, Hash)]
enum Mode {
    #[default]
    Idle,
    Running,
    Paused,
}

fn register_states(app: &mut App) {
    // With MinimalPlugins, add StatesPlugin first.
    app.init_state::<Mode>()
        .add_systems(OnEnter(Mode::Running), announce)
        .add_systems(Update, heat_up.run_if(in_state(Mode::Running)));
}

fn announce(mut commands: Commands) {
    // Despawned automatically when leaving Running.
    commands.spawn((Name::new("banner"), DespawnOnExit(Mode::Running)));
}

fn pause(mut next: ResMut<NextState<Mode>>) {
    next.set(Mode::Paused);
}
// ANCHOR_END: states

// ANCHOR: time
#[derive(Resource)]
struct SampleTimer(Timer);

fn sample(time: Res<Time>, mut timer: ResMut<SampleTimer>) {
    // `Time` is virtual time in Update and fixed time in FixedUpdate.
    if timer.0.tick(time.delta()).just_finished() {
        println!("sample at {:.2} s", time.elapsed_secs());
    }
}

fn fast_forward(mut virtual_time: ResMut<Time<Virtual>>) {
    virtual_time.set_max_delta(Duration::from_secs(60)); // allow large steps
    virtual_time.set_relative_speed(100.0);
}
// ANCHOR_END: time

// ---------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------

// ANCHOR: errors
/// Systems may return `Result`; errors go to the fallback error handler.
fn validate(config: Res<LineConfig>, stations: Query<&Name, With<Station>>) -> Result {
    ensure!(config.stations > 0, "the line has no stations");
    let first = stations.iter().next().context("no station spawned yet")?;
    let limit: f32 = "85.0".parse().context("bad limit")?;
    if limit < 0.0 {
        bail!("negative temperature limit");
    }
    println!("{first}: limit {limit} C");
    Ok(())
}
// ANCHOR_END: errors

// ---------------------------------------------------------------------------------
// Assets, reflection and BSN
// ---------------------------------------------------------------------------------

// ANCHOR: assets
#[derive(Asset, TypePath, Debug)]
struct Dataset {
    values: Vec<f32>,
}

#[derive(Default, TypePath)]
struct DatasetLoader;

impl AssetLoader for DatasetLoader {
    type Asset = Dataset;
    type Settings = ();
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Dataset, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let values = String::from_utf8(bytes)?
            .lines()
            .map(|line| line.trim().parse::<f32>())
            .collect::<Result<_, _>>()?;
        Ok(Dataset { values })
    }

    fn extensions(&self) -> &[&str] {
        &["values"]
    }
}

fn register_assets(app: &mut App) {
    app.init_asset::<Dataset>()
        .init_asset_loader::<DatasetLoader>();
}

#[derive(Resource)]
struct CurrentDataset(Handle<Dataset>);

fn load_dataset(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(CurrentDataset(asset_server.load("data/run1.values")));
}

fn on_loaded(
    mut events: MessageReader<AssetEvent<Dataset>>,
    datasets: Res<Assets<Dataset>>,
) {
    for event in events.read() {
        if let AssetEvent::LoadedWithDependencies { id } = event
            && let Some(dataset) = datasets.get(*id)
        {
            println!("{} values", dataset.values.len());
        }
    }
}
// ANCHOR_END: assets

// ANCHOR: reflect
/// Reflection: runtime type information for inspectors, BRP and serialization.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
struct Setpoint {
    celsius: f32,
}
// ANCHOR_END: reflect

// ANCHOR: bsn
/// BSN: scenes as composable, patchable values (needs the ScenePlugin).
fn station_scene(name: &'static str) -> impl Scene {
    bsn! {
        Station
        Name(name)
        Temperature(21.0)
    }
}

fn line_scene() -> impl Scene {
    bsn! {
        Name("Line C")
        Children [
            @station_scene("C1")
            --
            @station_scene("C2")
            Temperature(25.0)
        ]
    }
}

fn spawn_with_bsn(mut commands: Commands) {
    commands.spawn_scene(line_scene());
}
// ANCHOR_END: bsn

// ---------------------------------------------------------------------------------
// Rendering, gizmos, UI and picking (need DefaultPlugins)
// ---------------------------------------------------------------------------------

// ANCHOR: rendering_3d
fn setup_3d(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        // Built-in orbit camera (needs DefaultPanOrbitCameraPlugins and
        // MeshPickingPlugin).
        PanOrbitCamera::default(),
        Transform::from_xyz(4.0, 3.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3.0, 6.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
            MeshMaterial3d(materials.add(Color::srgb(0.8, 0.3, 0.2))),
            Transform::from_xyz(0.0, 0.5, 0.0),
        ))
        // Picking: observe pointer events on the entity.
        .observe(|click: On<PointerClick>| println!("clicked {}", click.entity));
}

fn camera_plugins(app: &mut App) {
    // The controller has no input bindings of its own in 0.20: add an input
    // plugin as well (Chapter 20 shows one).
    app.add_plugins((MeshPickingPlugin, DefaultPanOrbitCameraPlugins));
}
// ANCHOR_END: rendering_3d

// ANCHOR: rendering_2d
fn setup_2d(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn(Camera2d);
    commands.spawn((
        Mesh2d(meshes.add(Circle::new(40.0))),
        MeshMaterial2d(materials.add(Color::srgb(0.2, 0.6, 0.9))),
        Transform::from_xyz(-100.0, 0.0, 0.0),
    ));
    commands.spawn((
        Sprite::from_color(Color::srgb(0.9, 0.5, 0.2), Vec2::new(80.0, 50.0)),
        Transform::from_xyz(100.0, 0.0, 0.0),
    ));
    commands.spawn((Text2d::new("label"), Transform::from_xyz(0.0, 80.0, 1.0)));
}

/// Gizmos are redrawn every frame: ideal for plots and debug overlays.
fn draw(mut gizmos: Gizmos, time: Res<Time>) {
    gizmos.line_2d(Vec2::ZERO, Vec2::new(200.0, 0.0), Color::WHITE);
    gizmos.circle_2d(Vec2::new(0.0, 100.0), 20.0, Color::srgb(1.0, 0.8, 0.2));
    let points = (0..100).map(|i| {
        let x = i as f32 * 4.0;
        Vec2::new(x, 50.0 * (x * 0.05 + time.elapsed_secs()).sin())
    });
    gizmos.linestrip_2d(points, Color::srgb(0.3, 0.9, 0.5));
}
// ANCHOR_END: rendering_2d

// ANCHOR: ui
fn setup_ui(mut commands: Commands) {
    commands.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(8),
            ..default()
        },
        BackgroundColor(Color::srgb(0.12, 0.13, 0.16)),
        children![(
            Text::new("Throughput: 461 parts/h"),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::WHITE),
        )],
    ));
    // A headless widget: the observer receives `Activate` when it is clicked.
    commands
        .spawn((
            Button,
            Node {
                padding: UiRect::axes(px(16), px(8)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.2, 0.5, 0.3)),
            children![Text::new("Start")],
        ))
        .observe(|_: On<Activate>, mut next: ResMut<NextState<Mode>>| {
            next.set(Mode::Running);
        });
}
// ANCHOR_END: ui

// ---------------------------------------------------------------------------------
// Remote protocol and testing
// ---------------------------------------------------------------------------------

// ANCHOR: remote
fn remote_control(app: &mut App) {
    // JSON-RPC over HTTP on 127.0.0.1:15702; components need Reflect.
    app.add_plugins((RemotePlugin::default(), RemoteHttpPlugin::default()));
}
// ANCHOR_END: remote

fn heat_up(mut temps: Query<&mut Temperature, With<Station>>) {
    for mut t in &mut temps {
        t.0 += 1.0;
    }
}

// ANCHOR: testing
fn test_a_system() {
    // Unit level: a bare World and one system.
    let mut world = World::new();
    let oven = world.spawn((Station, Temperature(19.0))).id();
    world.run_system_once(heat_up).unwrap();
    assert_eq!(world.get::<Temperature>(oven), Some(&Temperature(20.0)));

    // App level: plugins, schedules and a controlled clock.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, LinePlugin { stations: 2 }))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )));
    for _ in 0..10 {
        app.update();
    }
    let mut stations = app
        .world_mut()
        .query_filtered::<&Temperature, With<Station>>();
    let warmed = stations.iter(app.world()).filter(|t| t.0 > 0.0).count();
    assert_eq!(warmed, 4); // two from the plugin config, two in Line B
}
// ANCHOR_END: testing

fn main() {
    test_a_system();

    let mut app = headless_app();
    register_observers(&mut app);
    register_states(&mut app);
    app.init_resource::<TrackedCount>()
        .insert_resource(SampleTimer(Timer::from_seconds(0.5, TimerMode::Repeating)))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Tracked, Name::new("tracked part")));
        })
        .add_systems(
            Update,
            (validate, count_parts, set_status, react_to_changes),
        )
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )));
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    let stations = world
        .query_filtered::<(), With<Station>>()
        .iter(world)
        .count();
    let parts = world.query_filtered::<(), With<Part>>().iter(world).count();
    println!(
        "cheat sheet OK: {stations} stations, {parts} parts, {} tracked",
        world.resource::<TrackedCount>().0
    );
}

#[cfg(test)]
mod tests {
    /// The "testing" snippet of the cheat sheet, run as a real test.
    #[test]
    fn cheat_sheet_testing_section() {
        super::test_a_system();
    }
}
