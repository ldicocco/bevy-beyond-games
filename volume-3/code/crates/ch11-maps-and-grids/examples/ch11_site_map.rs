// harness: window frame=240
//! A site map: an invented plant of three halls on OpenStreetMap's tiles, on
//! the open ground of Munich's Theresienwiese. The layout, given in meters, is
//! drawn twice: at the map's ground resolution (blue, the right size) and with
//! meters taken as map units (orange, a third too small). The program fetches
//! only the tiles in view, two at a time, under its own name, into
//! bevy_slippy_tiles' cache; the crate takes them from there, and the program
//! places them around a local origin.
//!
//! Needs the internet once: the tiles stay in `assets/tiles/osm/`. Set
//! `TILE_ENDPOINT` to use another tile server. Map data: (c) OpenStreetMap
//! contributors, <https://www.openstreetmap.org/copyright>.
//!
//! Controls: the arrow keys pan the map.
//!
//! Run with: `cargo run -p ch11-maps-and-grids --example ch11_site_map`

use std::collections::{HashSet, VecDeque};
use std::error::Error;
use std::path::PathBuf;

use bevy::asset::io::AssetSourceId;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::tasks::{IoTaskPool, Task, futures_lite::future};
use bevy_slippy_tiles::{
    Coordinates, DownloadSlippyTilesMessage, Radius, SlippyTileCoordinates,
    SlippyTileDownloadedMessage, SlippyTilesPlugin, SlippyTilesSettings, TileSize,
    ZoomLevel,
};
use ch11_maps_and_grids::site_map::{
    MapOrigin, TileSource, cache_file, ground_resolution,
};

// ANCHOR: site
/// The plant's south-west corner, the site map's reference point.
const LATITUDE: f64 = 48.1307;
const LONGITUDE: f64 = 11.5492;
/// 0.80 m of ground per pixel here.
const ZOOM: ZoomLevel = ZoomLevel::L17;
/// Three halls of 100 x 40 m, 20 m apart: east and north of the corner,
/// width and depth, in meters.
const HALLS: [[f64; 4]; 3] = [
    [0.0, 0.0, 100.0, 40.0],
    [0.0, 60.0, 100.0, 40.0],
    [0.0, 120.0, 100.0, 40.0],
];
// ANCHOR_END: site

/// Downloads at a time: the policy names no number, a small one is polite.
const DOWNLOADS_AT_A_TIME: usize = 2;
const RIGHT_SIZE: Color = Color::srgb(0.10, 0.35, 0.85);
const WRONG_SIZE: Color = Color::srgb(0.95, 0.45, 0.05);
const INK: Color = Color::srgb(0.10, 0.11, 0.13);
const PAPER: Color = Color::srgba(1.0, 1.0, 1.0, 0.85);

fn main() {
    let endpoint = std::env::var("TILE_ENDPOINT")
        .unwrap_or_else(|_| "https://tile.openstreetmap.org".into());
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Site map".into(),
                        ..default()
                    }),
                    ..default()
                })
                // A cached tile never changes: without this, the workspace's
                // `dev` feature would watch the folder and load every tile
                // the program writes a second time.
                .set(AssetPlugin {
                    watch_for_changes_override: Some(false),
                    ..default()
                }),
        )
        // ANCHOR: plugin
        .insert_resource(SlippyTilesSettings {
            // The crate's own downloads go nowhere: should it miss a tile in
            // its cache, it fails instead of asking a server under its name.
            endpoint: "http://127.0.0.1:9".into(),
            tiles_directory: "tiles/osm/".into(),
            ..default()
        })
        .add_plugins(SlippyTilesPlugin)
        .insert_resource(TileSource {
            endpoint,
            user_agent: "bevy-beyond-games-ch11-site-map/0.1".into(),
        })
        // ANCHOR_END: plugin
        .insert_resource(MapOrigin::new(LATITUDE, LONGITUDE, ZOOM))
        .init_resource::<Fetches>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                pan,
                request_tiles_in_view,
                start_fetches,
                finish_fetches,
                place_tiles,
                draw_layout,
                show_status,
            )
                .chain(),
        )
        .run();
}

// ANCHOR: fetches
/// The program's side of the tile cache: the tiles it has asked for, those
/// waiting for a download slot, and those on their way.
#[derive(Resource, Default)]
struct Fetches {
    requested: HashSet<SlippyTileCoordinates>,
    waiting: VecDeque<SlippyTileCoordinates>,
    running: Vec<(SlippyTileCoordinates, Task<Result<Fetched, FetchFailed>>)>,
    from_cache: usize,
    downloaded: usize,
    failed: usize,
}

/// How a tile got into the cache.
enum Fetched {
    AlreadyThere,
    Downloaded,
}

type FetchFailed = Box<dyn Error + Send + Sync>;

/// Every tile the camera sees, once: a tile goes to the queue the first time
/// it comes into view, and never again.
fn request_tiles_in_view(
    origin: Res<MapOrigin>,
    camera: Single<(&Transform, &Camera)>,
    mut fetches: ResMut<Fetches>,
) {
    let (transform, camera) = *camera;
    let Some(view) = camera.logical_viewport_size() else {
        return;
    };
    for tile in origin.tiles_in_view(transform.translation.truncate(), view) {
        if fetches.requested.insert(tile) {
            fetches.waiting.push_back(tile);
        }
    }
}
// ANCHOR_END: fetches

// ANCHOR: start_fetches
fn start_fetches(
    mut fetches: ResMut<Fetches>,
    source: Res<TileSource>,
    settings: Res<SlippyTilesSettings>,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    while fetches.running.len() < DOWNLOADS_AT_A_TIME
        && let Some(tile) = fetches.waiting.pop_front()
    {
        let path = cache_file(&settings, origin.zoom, tile);
        let fetch = fetch_into_cache(
            source.clone(),
            asset_server.clone(),
            origin.zoom,
            tile,
            path,
        );
        fetches.running.push((tile, IoTaskPool::get().spawn(fetch)));
    }
}

/// Puts one tile into bevy_slippy_tiles' cache, unless it is there already,
/// through the assets folder's own reader and writer.
async fn fetch_into_cache(
    source: TileSource,
    assets: AssetServer,
    zoom: ZoomLevel,
    tile: SlippyTileCoordinates,
    path: PathBuf,
) -> Result<Fetched, FetchFailed> {
    let files = assets.get_source(AssetSourceId::Default)?;
    if files.reader().read(&path).await.is_ok() {
        return Ok(Fetched::AlreadyThere);
    }
    let png = source.fetch(zoom, tile).await?;
    files.writer()?.write_bytes(&path, &png).await?;
    Ok(Fetched::Downloaded)
}
// ANCHOR_END: start_fetches

// ANCHOR: finish_fetches
/// A tile in the cache goes to bevy_slippy_tiles as a request for that one
/// tile, which the crate answers from its cache. A tile that failed is not
/// asked for again: a server that refuses is not to be hammered.
fn finish_fetches(
    mut fetches: ResMut<Fetches>,
    origin: Res<MapOrigin>,
    mut requests: MessageWriter<DownloadSlippyTilesMessage>,
) {
    let Fetches {
        running,
        from_cache,
        downloaded,
        failed,
        ..
    } = &mut *fetches;
    running.retain_mut(|(tile, task)| {
        let Some(result) = future::block_on(future::poll_once(task)) else {
            return true;
        };
        match result {
            Ok(fetched) => {
                match fetched {
                    Fetched::AlreadyThere => *from_cache += 1,
                    Fetched::Downloaded => *downloaded += 1,
                }
                requests.write(DownloadSlippyTilesMessage {
                    tile_size: TileSize::Normal,
                    zoom_level: origin.zoom,
                    coordinates: Coordinates::SlippyTile(*tile),
                    radius: Radius(0),
                    use_cache: true,
                });
            }
            Err(error) => {
                *failed += 1;
                warn!("tile {}/{}: {error}", tile.x, tile.y);
            }
        }
        false
    });
}
// ANCHOR_END: finish_fetches

// ANCHOR: place_tiles
/// Each tile the crate reports becomes a sprite whose top-left corner sits
/// where the tile's corner is, relative to the reference point.
fn place_tiles(
    mut commands: Commands,
    mut ready: MessageReader<SlippyTileDownloadedMessage>,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    for tile in ready.read() {
        let corner = origin.tile_corner(tile.get_slippy_tile_coordinates());
        commands.spawn((
            Sprite::from_image(asset_server.load(tile.path.clone())),
            Anchor::TOP_LEFT,
            Transform::from_translation(corner.extend(0.0)),
        ));
    }
}
// ANCHOR_END: place_tiles

// ANCHOR: draw_layout
/// The halls, once at the ground resolution and once with meters as map units.
fn draw_layout(mut gizmos: Gizmos, origin: Res<MapOrigin>) {
    for [east, north, width, depth] in HALLS {
        let right = (
            origin.meters(east, north),
            origin.meters(east + width, north + depth),
        );
        let wrong = (
            origin.meters_as_map_units(east, north),
            origin.meters_as_map_units(east + width, north + depth),
        );
        for ((min, max), color) in [(right, RIGHT_SIZE), (wrong, WRONG_SIZE)] {
            gizmos.rect_2d((min + max) / 2.0, max - min, color);
        }
    }
}
// ANCHOR_END: draw_layout

fn pan(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut camera: Single<&mut Transform, With<Camera2d>>,
) {
    let direction: Vec2 = [
        (KeyCode::ArrowLeft, Vec2::NEG_X),
        (KeyCode::ArrowRight, Vec2::X),
        (KeyCode::ArrowDown, Vec2::NEG_Y),
        (KeyCode::ArrowUp, Vec2::Y),
    ]
    .into_iter()
    .filter(|(key, _)| keys.pressed(*key))
    .map(|(_, direction)| direction)
    .sum();
    camera.translation += (direction * 400.0 * time.delta_secs()).extend(0.0);
}

#[derive(Component)]
struct Status;

// ANCHOR: attribution
fn setup(
    mut commands: Commands,
    origin: Res<MapOrigin>,
    asset_server: Res<AssetServer>,
) {
    // The camera looks at the middle of the plant.
    let middle = origin.meters(50.0, 80.0);
    commands.spawn((Camera2d, Transform::from_translation(middle.extend(0.0))));
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
        font_size: FontSize::Px(14.0),
        ..default()
    };
    // The policy's attribution, on the map in its bottom-right corner.
    commands.spawn((
        Text::new("© OpenStreetMap contributors"),
        font.clone(),
        TextColor(INK),
        BackgroundColor(PAPER),
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            bottom: px(0),
            padding: UiRect::axes(px(6), px(3)),
            ..default()
        },
    ));
    // ANCHOR_END: attribution
    // A scale bar of 100 m at the reference point's ground resolution.
    let bar = (100.0 / ground_resolution(LATITUDE, ZOOM)) as f32;
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            padding: UiRect::all(px(6)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(PAPER),
        children![
            (Text::new("100 m"), font.clone(), TextColor(INK)),
            (
                Node {
                    width: px(bar),
                    height: px(5),
                    ..default()
                },
                BackgroundColor(INK),
            ),
        ],
    ));
    commands.spawn((
        Status,
        Text::default(),
        font,
        TextColor(INK),
        BackgroundColor(PAPER),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(12),
            padding: UiRect::all(px(6)),
            ..default()
        },
    ));
}

fn show_status(fetches: Res<Fetches>, mut status: Single<&mut Text, With<Status>>) {
    status.0 = format!(
        "An invented plant: three halls of 100 x 40 m\n\
         blue: meters at the ground resolution (right size)\n\
         orange: meters as map units (a third too small)\n\
         tiles: {} from the cache, {} downloaded, {} failed\n\
         arrow keys: pan",
        fetches.from_cache, fetches.downloaded, fetches.failed
    );
}
