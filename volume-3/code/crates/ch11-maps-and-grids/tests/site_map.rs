//! The site map's arithmetic against the chapter's numbers, its tile requests
//! against a local server, and bevy_slippy_tiles' cache against the program's
//! file names. No test needs the internet.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevy::prelude::*;
use bevy::tasks::block_on;
use bevy_slippy_tiles::{
    Coordinates, DownloadSlippyTilesMessage, Radius, SlippyTileCoordinates,
    SlippyTileDownloadedMessage, SlippyTilesPlugin, SlippyTilesSettings, TileSize,
    ZoomLevel,
};
use ch11_maps_and_grids::site_map::{
    FetchError, MapOrigin, TILE_PIXELS, TileSource, cache_file, ground_resolution,
    mercator_stretch, world_pixel,
};

/// The site map's reference point, on the Theresienwiese in Munich.
const SITE: (f64, f64) = (48.1307, 11.5492);

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[test]
fn munich_is_in_the_tile_the_chapter_names() {
    let tile =
        SlippyTileCoordinates::from_latitude_longitude(48.14, 11.58, ZoomLevel::L15);
    assert_eq!(tile, SlippyTileCoordinates { x: 17438, y: 11371 });
    // The chapter's formula, before the floor, agrees with the crate.
    let pixel = world_pixel(48.14, 11.58, ZoomLevel::L15) / TILE_PIXELS;
    assert_eq!((pixel.x.floor(), pixel.y.floor()), (17438.0, 11371.0));
}

#[test]
fn ground_resolution_and_stretch_are_the_chapters() {
    assert_eq!(round2(ground_resolution(48.14, ZoomLevel::L17)), 0.80);
    assert_eq!(round2(ground_resolution(0.0, ZoomLevel::L17)), 1.19);
    assert_eq!(round2(mercator_stretch(48.14)), 1.50);
    assert_eq!(round2(mercator_stretch(50.0)), 1.56);
    assert_eq!(round2(mercator_stretch(53.55)), 1.68);
    // Across a hall 100 m long, north to south, the stretch changes by less
    // than 0.002 percent (100 m is 0.0009 degrees of latitude).
    let change =
        mercator_stretch(48.14 + 100.0 / 111_195.0) / mercator_stretch(48.14) - 1.0;
    assert!(change > 0.0 && change < 0.000_02, "{change}");
}

#[test]
fn tiles_sit_around_the_reference_point() {
    let origin = MapOrigin::new(SITE.0, SITE.1, ZoomLevel::L17);
    let home =
        SlippyTileCoordinates::from_latitude_longitude(SITE.0, SITE.1, ZoomLevel::L17);
    // The reference point is inside its tile, so that tile's top-left corner
    // is at most a tile west of it and at most a tile north of it.
    let corner = origin.tile_corner(home);
    assert!((-256.0..=0.0).contains(&corner.x), "{corner}");
    assert!((0.0..=256.0).contains(&corner.y), "{corner}");
    // Neighbors are exactly a tile away, east and south.
    let east = origin.tile_corner(SlippyTileCoordinates {
        x: home.x + 1,
        ..home
    });
    let south = origin.tile_corner(SlippyTileCoordinates {
        y: home.y + 1,
        ..home
    });
    assert_eq!(east - corner, Vec2::new(256.0, 0.0));
    assert_eq!(south - corner, Vec2::new(0.0, -256.0));
}

#[test]
fn meters_as_map_units_come_out_a_third_too_small() {
    let origin = MapOrigin::new(SITE.0, SITE.1, ZoomLevel::L17);
    let right = origin.meters(100.0, 40.0);
    let wrong = origin.meters_as_map_units(100.0, 40.0);
    // A 100 m hall is 125 pixels long at 0.80 m per pixel...
    assert_eq!(right.x.round(), 125.0);
    // ...and cos(48.13 degrees) = 0.667 of that when meters are taken as map units.
    let ratio = f64::from(wrong.x / right.x);
    assert!((ratio - SITE.0.to_radians().cos()).abs() < 1e-6, "{ratio}");
}

#[test]
fn a_view_asks_only_for_the_tiles_it_shows() {
    let origin = MapOrigin::new(SITE.0, SITE.1, ZoomLevel::L17);
    let tiles: Vec<_> = origin
        .tiles_in_view(Vec2::ZERO, Vec2::new(1280.0, 720.0))
        .collect();
    let columns: HashSet<_> = tiles.iter().map(|tile| tile.x).collect();
    let rows: HashSet<_> = tiles.iter().map(|tile| tile.y).collect();
    // 1280 pixels across a tile boundary make 6 columns, 720 make 4 rows.
    assert_eq!((columns.len(), rows.len(), tiles.len()), (6, 4, 24));
    // Every tile overlaps the view.
    for tile in tiles {
        let corner = origin.tile_corner(tile);
        assert!(corner.x < 640.0 && corner.x + 256.0 > -640.0, "{corner}");
        assert!(corner.y > -360.0 && corner.y - 256.0 < 360.0, "{corner}");
    }
}

/// A server for one request: answers with `response` and returns the
/// request's head, one line per element.
fn serve_once(response: &'static [u8]) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let head: Vec<String> = BufReader::new(stream.try_clone().unwrap())
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect();
        stream.write_all(response).unwrap();
        head
    });
    (endpoint, server)
}

/// The values of the request's headers named `name`, any case.
fn header<'a>(head: &'a [String], name: &str) -> Vec<&'a str> {
    head.iter()
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
        .collect()
}

const SITE_TILE: SlippyTileCoordinates = SlippyTileCoordinates { x: 69740, y: 45491 };

#[test]
fn a_tile_request_names_the_application_and_sends_no_referer() {
    let (endpoint, server) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 4\r\n\
          Connection: close\r\n\r\nPNG!",
    );
    let source = TileSource {
        endpoint,
        user_agent: "site-map-test/1.0 (+https://example.org)".into(),
    };
    let png = block_on(source.fetch(ZoomLevel::L17, SITE_TILE)).unwrap();
    assert_eq!(png, b"PNG!");
    let head = server.join().unwrap();
    assert_eq!(head[0], "GET /17/69740/45491.png HTTP/1.1");
    // One User-Agent, the application's, not the HTTP library's.
    assert_eq!(
        header(&head, "user-agent"),
        ["site-map-test/1.0 (+https://example.org)"]
    );
    assert!(header(&head, "referer").is_empty());
}

#[test]
fn a_refusal_is_an_error_not_a_tile() {
    let (endpoint, server) = serve_once(
        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    let source = TileSource {
        endpoint,
        user_agent: "site-map-test/1.0".into(),
    };
    let result = block_on(source.fetch(ZoomLevel::L17, SITE_TILE));
    assert_eq!(result, Err(FetchError::Status(403, "Forbidden".into())));
    server.join().unwrap();
}

#[derive(Resource, Default)]
struct Reported(Vec<(SlippyTileCoordinates, PathBuf)>);

#[test]
fn bevy_slippy_tiles_finds_a_tile_stored_under_cache_file() {
    // A tile server that is never to be called: it accepts no connection, and
    // the test checks that nobody tried.
    let unused = TcpListener::bind("127.0.0.1:0").unwrap();
    unused.set_nonblocking(true).unwrap();
    let settings = SlippyTilesSettings {
        endpoint: format!("http://{}", unused.local_addr().unwrap()),
        tiles_directory: "tiles/osm/".into(),
        ..default()
    };
    // The assets folder, with one tile in the cache.
    let assets =
        std::env::temp_dir().join(format!("ch11-site-map-{}", std::process::id()));
    let file = cache_file(&settings, ZoomLevel::L17, SITE_TILE);
    std::fs::create_dir_all(assets.join(&file).parent().unwrap()).unwrap();
    std::fs::write(assets.join(&file), b"PNG!").unwrap();

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: assets.to_string_lossy().into_owned(),
            ..default()
        },
    ))
    .insert_resource(settings)
    .add_plugins(SlippyTilesPlugin)
    .init_resource::<Reported>()
    .add_systems(
        Update,
        |mut ready: MessageReader<SlippyTileDownloadedMessage>,
         mut reported: ResMut<Reported>| {
            reported.0.extend(
                ready.read().map(|tile| {
                    (tile.get_slippy_tile_coordinates(), tile.path.clone())
                }),
            );
        },
    );
    app.world_mut().write_message(DownloadSlippyTilesMessage {
        tile_size: TileSize::Normal,
        zoom_level: ZoomLevel::L17,
        coordinates: Coordinates::SlippyTile(SITE_TILE),
        radius: Radius(0),
        use_cache: true,
    });
    for _ in 0..100 {
        app.update();
        if !app.world().resource::<Reported>().0.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.world().resource::<Reported>().0, [(SITE_TILE, file)]);
    assert!(
        unused.accept().is_err(),
        "bevy_slippy_tiles called the tile server"
    );
    std::fs::remove_dir_all(&assets).unwrap();
}
