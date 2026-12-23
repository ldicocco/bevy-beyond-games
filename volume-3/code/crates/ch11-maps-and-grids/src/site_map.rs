//! The site map: Web Mercator's scale, a local origin for map tiles, and tile
//! requests that follow a tile server's usage policy. The arithmetic is plain
//! `f64` and testable without a window; `ch11_site_map` puts it on screen.

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

use bevy::math::DVec2;
use bevy::prelude::*;
use bevy_slippy_tiles::{
    SlippyTileCoordinates, SlippyTilesSettings, TileSize, ZoomLevel,
};

/// The edge of a tile in pixels.
pub const TILE_PIXELS: f64 = 256.0;

// ANCHOR: scale
/// Meters of ground per pixel at the equator at zoom 0: the equator's
/// 40,075,016.686 m over the 256 pixels of the single tile.
pub const EQUATOR_METERS_PER_PIXEL: f64 = 40_075_016.686 / TILE_PIXELS;

/// Meters of ground one map pixel covers at `latitude` (degrees), zoom `zoom`.
pub fn ground_resolution(latitude: f64, zoom: ZoomLevel) -> f64 {
    EQUATOR_METERS_PER_PIXEL * latitude.to_radians().cos()
        / f64::from(1_u32 << zoom.to_u8())
}

/// How much Web Mercator stretches a length at `latitude`: 1 / cos(latitude).
pub fn mercator_stretch(latitude: f64) -> f64 {
    latitude.to_radians().cos().recip()
}
// ANCHOR_END: scale

// ANCHOR: world_pixel
/// A point's position in pixels from the top-left corner of the world map at
/// `zoom`: x east from the 180th meridian, y south from about 85 degrees north.
/// The chapter's tile formula, before the floor.
pub fn world_pixel(latitude: f64, longitude: f64, zoom: ZoomLevel) -> DVec2 {
    let world = TILE_PIXELS * f64::from(1_u32 << zoom.to_u8());
    let phi = latitude.to_radians();
    let x = (longitude + 180.0) / 360.0;
    let y = (1.0 - (phi.tan() + phi.cos().recip()).ln() / std::f64::consts::PI) / 2.0;
    DVec2::new(x, y) * world
}
// ANCHOR_END: world_pixel

// ANCHOR: map_origin
/// The site map's local origin: a reference point, kept in world pixels as
/// `f64`, and the zoom level of the tiles. At zoom 17 the world is 33,554,432
/// pixels wide; the view gets `f32` offsets from the reference point instead,
/// in Bevy's 2D axes (x east, y north), one unit per map pixel.
#[derive(Resource, Clone, Copy, Debug)]
pub struct MapOrigin {
    pub zoom: ZoomLevel,
    latitude: f64,
    pixel: DVec2,
}

impl MapOrigin {
    pub fn new(latitude: f64, longitude: f64, zoom: ZoomLevel) -> Self {
        let pixel = world_pixel(latitude, longitude, zoom);
        Self {
            zoom,
            latitude,
            pixel,
        }
    }

    /// The top-left corner of `tile`, relative to the reference point.
    pub fn tile_corner(&self, tile: SlippyTileCoordinates) -> Vec2 {
        let corner = DVec2::new(f64::from(tile.x), f64::from(tile.y)) * TILE_PIXELS;
        self.to_local(corner)
    }

    /// The point `east` and `north` meters from the reference point.
    pub fn meters(&self, east: f64, north: f64) -> Vec2 {
        let per_pixel = ground_resolution(self.latitude, self.zoom);
        (DVec2::new(east, north) / per_pixel).as_vec2()
    }

    /// The same point, computed as if map units were meters: the common
    /// mistake, which forgets Web Mercator's stretch.
    pub fn meters_as_map_units(&self, east: f64, north: f64) -> Vec2 {
        let per_pixel = ground_resolution(0.0, self.zoom);
        (DVec2::new(east, north) / per_pixel).as_vec2()
    }

    /// A world pixel (y south) as an offset from the reference point (y north).
    fn to_local(self, world: DVec2) -> Vec2 {
        let d = world - self.pixel;
        DVec2::new(d.x, -d.y).as_vec2()
    }
}
// ANCHOR_END: map_origin

// ANCHOR: tiles_in_view
impl MapOrigin {
    /// The tiles a view of `size` pixels, centered on `center` (relative to
    /// the reference point), shows at least in part.
    pub fn tiles_in_view(
        &self,
        center: Vec2,
        size: Vec2,
    ) -> impl Iterator<Item = SlippyTileCoordinates> + use<> {
        let half = (size / 2.0).as_dvec2();
        let center = DVec2::new(f64::from(center.x), -f64::from(center.y));
        let last = f64::from((1_u32 << self.zoom.to_u8()) - 1);
        // Tile indices of the view's top-left and bottom-right corners.
        let index = |pixel: DVec2| {
            (pixel / TILE_PIXELS)
                .floor()
                .clamp(DVec2::ZERO, DVec2::splat(last))
        };
        let min = index(self.pixel + center - half);
        let max = index(self.pixel + center + half);
        let (x0, x1) = (min.x as u32, max.x as u32);
        let (y0, y1) = (min.y as u32, max.y as u32);
        (y0..=y1)
            .flat_map(move |y| (x0..=x1).map(move |x| SlippyTileCoordinates { x, y }))
    }
}
// ANCHOR_END: tiles_in_view

// ANCHOR: tile_source
/// Where tiles come from, and the name the application gives when it asks.
/// OpenStreetMap's tile usage policy wants a User-Agent that names the
/// application, and blocks the default ones of HTTP libraries.
#[derive(Resource, Clone, Debug)]
pub struct TileSource {
    /// The server's URL up to the zoom level: `https://tile.openstreetmap.org`.
    pub endpoint: String,
    /// The application's name and version, with a contact if it has one.
    pub user_agent: String,
}

impl TileSource {
    /// The request for one tile: its URL, the User-Agent, and no Referer
    /// (a native application must not send one).
    pub fn request(
        &self,
        zoom: ZoomLevel,
        tile: SlippyTileCoordinates,
    ) -> ehttp::Request {
        let url = format!(
            "{}/{}/{}/{}.png",
            self.endpoint,
            zoom.to_u8(),
            tile.x,
            tile.y
        );
        let headers = [
            ("User-Agent", self.user_agent.as_str()),
            ("Accept", "image/png"),
        ];
        ehttp::Request::new(ehttp::Method::GET, url, &headers)
    }

    /// Fetches one tile's PNG. Every status but 200 is an error: a client that
    /// the server blocks gets 403 or 429, and must not try again at once.
    pub async fn fetch(
        &self,
        zoom: ZoomLevel,
        tile: SlippyTileCoordinates,
    ) -> Result<Vec<u8>, FetchError> {
        // ehttp runs the request on a thread of its own and hands the answer
        // over through a channel. Its `fetch_async` unwraps that send, which
        // panics if the program has quit while a tile was on its way; here a
        // closed channel only means that nobody waits for the tile any more.
        let (answer, received) = async_channel::bounded(1);
        ehttp::fetch(self.request(zoom, tile), move |result| {
            let _ = answer.send_blocking(result);
        });
        let response = received
            .recv()
            .await
            .map_err(|closed| FetchError::Network(closed.to_string()))?
            .map_err(FetchError::Network)?;
        match response.status {
            200 => Ok(response.bytes),
            status => Err(FetchError::Status(status, response.status_text)),
        }
    }
}
// ANCHOR_END: tile_source

/// Why a tile could not be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// No answer: no network, a refused connection, a timeout.
    Network(String),
    /// An answer other than 200 OK, with its status text.
    Status(u16, String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(reason) => write!(f, "no answer: {reason}"),
            Self::Status(status, text) => write!(f, "HTTP {status} {text}"),
        }
    }
}

impl Error for FetchError {}

// ANCHOR: cache_file
/// The file in which bevy_slippy_tiles looks for a tile, relative to the
/// assets folder: its tiles directory, then `zoom.x.y.pixels.tile.png`. The
/// crate does not export this name, so it is repeated here, and the tests
/// check that the crate finds a tile stored under it.
pub fn cache_file(
    settings: &SlippyTilesSettings,
    zoom: ZoomLevel,
    tile: SlippyTileCoordinates,
) -> PathBuf {
    let name = format!(
        "{}.{}.{}.{}.tile.png",
        zoom.to_u8(),
        tile.x,
        tile.y,
        TileSize::Normal.to_pixels()
    );
    PathBuf::from(format!("{}{name}", settings.get_tiles_directory_string()))
}
// ANCHOR_END: cache_file
