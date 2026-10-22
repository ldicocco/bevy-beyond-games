// harness: window frame=360 args=--demo
//! Two grids as tilemaps, one tile entity per cell. On the left, an agent-based
//! SIR epidemic on 100 x 100 cells, ten days a second; each tile carries its
//! cell's counts and is colored by them. On the right, a warehouse floor plan
//! read from text, one tile per square meter, with zones and rack locations as
//! components; the building is L-shaped, and outside it there are no tiles.
//! Click a cell of either map to inspect it in the panel.
//!
//! Controls: click a cell; [Space] pauses the epidemic. `--demo` selects a
//! cell of each map at start, for a run without input.
//!
//! Run with: `cargo run -p ch11-maps-and-grids --example ch11_cell_grid`

mod panel;

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;
use bevy_ecs_tilemap::prelude::*;
use bevy_egui::EguiPlugin;
use bevy_egui::input::EguiWantsInput;
use ch11_maps_and_grids::epidemic::{CellCounts, Epidemic, EpidemicParams};
use ch11_maps_and_grids::floor::{FloorPlan, LAYOUT, Location, Zone};
use ch11_maps_and_grids::tiles::{MapShape, cell_color, tile_image, zone_color};

/// The epidemic, as a resource.
#[derive(Resource)]
struct Model(Epidemic);

/// How many tiles the last day changed.
#[derive(Resource, Default)]
struct TileWrites(usize);

/// One day every 0.1 s of virtual time.
#[derive(Resource)]
struct DayTimer(Timer);

/// Marks the map entities.
#[derive(Component)]
struct EpidemicMap;
#[derive(Component)]
struct FloorMap;

/// Marks the selected tile of a map; each map has at most one.
#[derive(Component)]
struct Selected;

/// The tile under the cursor, and its map.
#[derive(Resource, Default)]
struct Hover(Option<Hovered>);

#[derive(Clone, Copy)]
struct Hovered {
    map: Entity,
    position: TilePos,
    tile: Entity,
}

/// `--demo`: select a cell of each map at start.
#[derive(Resource)]
struct Demo(bool);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "ch11 - cell grids".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((TilemapPlugin, EguiPlugin::default()))
        .insert_resource(ClearColor(Color::srgb(0.06, 0.07, 0.09)))
        .insert_resource(Model(Epidemic::new(EpidemicParams::default())))
        .insert_resource(DayTimer(Timer::from_seconds(0.1, TimerMode::Repeating)))
        .insert_resource(Demo(std::env::args().any(|a| a == "--demo")))
        .init_resource::<TileWrites>()
        .init_resource::<Hover>()
        .add_systems(Startup, setup)
        .add_systems(PostStartup, demo_selection)
        .add_systems(
            Update,
            (
                (pause, advance_days, show_counts).chain(),
                (hover_tile, select_tile, draw_highlights).chain(),
            ),
        )
        .add_plugins(panel::PanelPlugin)
        .run();
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, model: Res<Model>) {
    commands.spawn(Camera2d);
    // Solid 5 px cells for the epidemic, 11 px cells with a margin for the
    // floor, so that its square meters show as a grid.
    let solid = images.add(tile_image(5, 0));
    let outlined = images.add(tile_image(11, 1));
    spawn_epidemic_map(&mut commands, solid, &model.0);
    spawn_floor_map(&mut commands, outlined, &FloorPlan::parse(LAYOUT, 7));
    label(
        &mut commands,
        "Epidemic: 100 x 100 cells, 30,000 agents",
        -635.0,
    );
    label(
        &mut commands,
        "Warehouse floor: one cell per square meter",
        -104.5,
    );
    legend(&mut commands);
}

// ANCHOR: spawn_epidemic
fn spawn_epidemic_map(
    commands: &mut Commands,
    texture: Handle<Image>,
    model: &Epidemic,
) {
    let size = TilemapSize::new(model.params.width, model.params.height);
    // The map entity first: every tile names it in its `TilemapId`.
    let map = commands.spawn(EpidemicMap).id();
    let mut storage = TileStorage::empty(size);
    for y in 0..size.y {
        for x in 0..size.x {
            let position = TilePos::new(x, y);
            let counts = model.counts(x, y);
            let tile = commands
                .spawn((
                    TileBundle {
                        position,
                        tilemap_id: TilemapId(map),
                        color: TileColor(cell_color(&counts)),
                        ..default()
                    },
                    // The cell's data, on the tile.
                    counts,
                    ChildOf(map),
                ))
                .id();
            storage.set(&position, tile);
        }
    }
    let tile_size = TilemapTileSize::new(5.0, 5.0);
    commands.entity(map).insert(TilemapBundle {
        size,
        storage,
        tile_size,
        grid_size: tile_size.into(),
        map_type: TilemapType::Square,
        texture: TilemapTexture::Single(texture),
        anchor: TilemapAnchor::Center,
        transform: Transform::from_xyz(-385.0, 0.0, 0.0),
        ..default()
    });
}
// ANCHOR_END: spawn_epidemic

// ANCHOR: spawn_floor
fn spawn_floor_map(commands: &mut Commands, texture: Handle<Image>, plan: &FloorPlan) {
    let size = TilemapSize::new(plan.width, plan.height);
    let map = commands.spawn(FloorMap).id();
    let mut storage = TileStorage::empty(size);
    // Only the cells inside the building get a tile; the storage keeps
    // `None` for the others.
    for cell in &plan.cells {
        let position = TilePos::new(cell.x, cell.y);
        let mut tile = commands.spawn((
            TileBundle {
                position,
                tilemap_id: TilemapId(map),
                color: TileColor(zone_color(cell.zone, cell.location.as_ref())),
                ..default()
            },
            cell.zone,
            ChildOf(map),
        ));
        // Only rack locations have a `Location`.
        if let Some(location) = &cell.location {
            tile.insert(location.clone());
        }
        storage.set(&position, tile.id());
    }
    let tile_size = TilemapTileSize::new(11.0, 11.0);
    commands.entity(map).insert(TilemapBundle {
        size,
        storage,
        tile_size,
        grid_size: tile_size.into(),
        texture: TilemapTexture::Single(texture),
        anchor: TilemapAnchor::TopLeft,
        transform: Transform::from_xyz(-104.5, 250.0, 0.0),
        ..default()
    });
}
// ANCHOR_END: spawn_floor

fn label(commands: &mut Commands, text: &str, left: f32) {
    commands.spawn((
        Text2d::new(text),
        TextFont::from_font_size(FontSize::Px(15.0)),
        TextColor(Color::srgb(0.80, 0.83, 0.87)),
        Anchor::CENTER_LEFT,
        Transform::from_xyz(left, 268.0, 1.0),
    ));
}

/// The floor's zones, as colored squares with names, under the floor plan.
fn legend(commands: &mut Commands) {
    let zones = [
        Zone::Receiving,
        Zone::Aisle,
        Zone::Picking,
        Zone::Shipping,
        Zone::Charging,
        Zone::Restricted,
        Zone::Office,
        Zone::Wall,
    ];
    for (i, zone) in zones.into_iter().enumerate() {
        let (column, row) = ((i % 2) as f32, (i / 2) as f32);
        let at = Vec2::new(-104.5 + 220.0 * column, 20.0 - 24.0 * row);
        commands.spawn((
            Sprite::from_color(zone_color(zone, None), Vec2::splat(12.0)),
            Transform::from_translation((at + Vec2::new(6.0, 0.0)).extend(0.0)),
        ));
        commands.spawn((
            Text2d::new(zone.name()),
            TextFont::from_font_size(FontSize::Px(14.0)),
            TextColor(Color::srgb(0.75, 0.78, 0.82)),
            Anchor::CENTER_LEFT,
            Transform::from_translation((at + Vec2::new(20.0, 0.0)).extend(1.0)),
        ));
    }
    let at = Vec2::new(-104.5, 20.0 - 24.0 * 4.0);
    for (i, pallets) in (0..=4u8).enumerate() {
        let location = Location {
            code: String::new(),
            pallets,
            capacity: 4,
        };
        commands.spawn((
            Sprite::from_color(
                zone_color(Zone::Rack, Some(&location)),
                Vec2::splat(12.0),
            ),
            Transform::from_translation(
                (at + Vec2::new(6.0 + 14.0 * i as f32, 0.0)).extend(0.0),
            ),
        ));
    }
    commands.spawn((
        Text2d::new("rack locations, empty to full"),
        TextFont::from_font_size(FontSize::Px(14.0)),
        TextColor(Color::srgb(0.75, 0.78, 0.82)),
        Anchor::CENTER_LEFT,
        Transform::from_translation((at + Vec2::new(78.0, 0.0)).extend(1.0)),
    ));
}

fn pause(keys: Res<ButtonInput<KeyCode>>, mut time: ResMut<Time<Virtual>>) {
    if keys.just_pressed(KeyCode::Space) {
        if time.is_paused() {
            time.unpause();
        } else {
            time.pause();
        }
    }
}

fn advance_days(
    time: Res<Time>,
    mut timer: ResMut<DayTimer>,
    mut model: ResMut<Model>,
) {
    timer.0.tick(time.delta());
    for _ in 0..timer.0.times_finished_this_tick() {
        model.0.step();
    }
}

// ANCHOR: show_counts
/// Copies the model's counts into the tiles, touching only the tiles whose
/// cell changed: the map re-extracts a tile, and rebuilds its chunk's mesh,
/// whenever one of its tile components is changed, even to the same value.
fn show_counts(
    model: Res<Model>,
    mut tiles: Query<(&TilePos, &mut CellCounts, &mut TileColor)>,
    mut writes: ResMut<TileWrites>,
) {
    if !model.is_changed() {
        return;
    }
    let mut written = 0;
    for (position, mut counts, mut color) in &mut tiles {
        let now = model.0.counts(position.x, position.y);
        if counts.set_if_neq(now) {
            color.0 = cell_color(&now);
            written += 1;
        }
    }
    writes.0 = written;
}
// ANCHOR_END: show_counts

// ANCHOR: pick
/// The tile under the cursor, in either map.
fn hover_tile(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    egui: Res<EguiWantsInput>,
    maps: Query<(Entity, &TileStorage, MapShape)>,
    mut hover: ResMut<Hover>,
) {
    hover.0 = None;
    // Tiles are not meshes or sprites: Bevy's picking does not see them, and
    // the maps are asked directly. The panel takes the pointer first.
    if egui.wants_any_pointer_input() {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(world) = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok())
    else {
        return;
    };
    for (map, storage, shape) in &maps {
        // Inside the map's rectangle, but maybe a cell without a tile.
        if let Some(position) = shape.tile_at(world)
            && let Some(tile) = storage.get(&position)
        {
            hover.0 = Some(Hovered {
                map,
                position,
                tile,
            });
        }
    }
}

/// A click selects the hovered tile, in place of its map's previous one.
fn select_tile(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    hover: Res<Hover>,
    selected: Query<(Entity, &TilemapId), With<Selected>>,
) {
    let Some(hovered) = hover.0 else {
        return;
    };
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    for (previous, map) in &selected {
        if map.0 == hovered.map {
            commands.entity(previous).remove::<Selected>();
        }
    }
    commands.entity(hovered.tile).insert(Selected);
}
// ANCHOR_END: pick

/// Outlines the hovered tile in white and the selected ones in yellow.
fn draw_highlights(
    mut gizmos: Gizmos,
    hover: Res<Hover>,
    selected: Query<(&TilePos, &TilemapId), With<Selected>>,
    maps: Query<MapShape>,
) {
    let outlines = hover
        .0
        .map(|h| (h.map, h.position, Color::WHITE))
        .into_iter()
        .chain(
            selected
                .iter()
                .map(|(position, id)| (id.0, *position, Color::srgb(1.0, 0.85, 0.1))),
        );
    for (map, position, color) in outlines {
        let Ok(shape) = maps.get(map) else {
            continue;
        };
        let extent = Vec2::from(shape.grid) * shape.transform.scale().truncate() + 2.0;
        gizmos.rect_2d(shape.tile_center(&position), extent, color);
    }
}

/// `--demo`: cell (76, 49) of the epidemic, which the front reaches on day
/// 50, and rack location C07 of the floor.
fn demo_selection(
    mut commands: Commands,
    demo: Res<Demo>,
    epidemic: Single<&TileStorage, With<EpidemicMap>>,
    floor: Single<&TileStorage, With<FloorMap>>,
) {
    if !demo.0 {
        return;
    }
    for (storage, position) in [
        (*epidemic, TilePos::new(76, 49)),
        (*floor, TilePos::new(9, 11)),
    ] {
        if let Some(tile) = storage.get(&position) {
            commands.entity(tile).insert(Selected);
        }
    }
}
