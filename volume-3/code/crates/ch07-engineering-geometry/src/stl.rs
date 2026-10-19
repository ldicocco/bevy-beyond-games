//! An asset loader for STL files, binary and ASCII, over `stl_io`.

use std::io::Cursor;
use std::time::Instant;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;

use crate::geometry::{Triangles, merge_corners};
use crate::loader::{CadLoadError, ParsedPart, finish_model};
use crate::model::{CadModel, CadSettings};

// ANCHOR: sniff
/// What the first bytes and the length say about an STL file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StlKind {
    Binary { triangles: u32 },
    Ascii,
}

/// Binary STL is an 80-byte header, a triangle count and 50 bytes per
/// triangle; ASCII STL starts with `solid`. Some exporters write binary
/// files whose header also starts with `solid`, so the length decides.
pub fn sniff(bytes: &[u8]) -> Result<StlKind, CadLoadError> {
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
        if 84 + 50 * count as usize == bytes.len() {
            return Ok(StlKind::Binary { triangles: count });
        }
    }
    if bytes.starts_with(b"solid") {
        return Ok(StlKind::Ascii);
    }
    match bytes.len() {
        0..84 => Err(CadLoadError::TooShort(bytes.len())),
        len => {
            let count =
                u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
            Err(CadLoadError::StlSize {
                triangles: count,
                expected: 84 + 50 * count as usize,
                actual: len,
            })
        }
    }
}
// ANCHOR_END: sniff

// ANCHOR: parse
/// Reads an STL file into triangles in the file's numbers. `stl_io` tells
/// binary from ASCII by the first word alone, so the header is adjusted
/// to what `sniff` found before the bytes reach it.
pub fn parse_stl(
    mut bytes: Vec<u8>,
) -> Result<(Triangles, usize, StlKind), CadLoadError> {
    let kind = sniff(&bytes)?;
    match kind {
        // A binary header is free text: make sure it does not look ASCII.
        StlKind::Binary { .. } => bytes[..5].fill(b' '),
        // `stl_io` wants a name after `solid`, which the format leaves optional.
        StlKind::Ascii if !bytes.starts_with(b"solid ") => {
            bytes = [b"solid unnamed".as_slice(), &bytes[5..]].concat();
        }
        StlKind::Ascii => {}
    }
    let mut cursor = Cursor::new(bytes);
    let reader = stl_io::create_stl_reader(&mut cursor).map_err(CadLoadError::Stl)?;
    // The facet normals are not used: the corners' order defines them, and
    // many exporters write zeros.
    let mut corners = Vec::new();
    for triangle in reader {
        let triangle = triangle.map_err(CadLoadError::Stl)?;
        corners.push(triangle.vertices.map(|v| Vec3::from_array(v.0)));
    }
    let (triangles, degenerate) = merge_corners(corners);
    Ok((triangles, degenerate, kind))
}
// ANCHOR_END: parse

// ANCHOR: loader
#[derive(Default, TypePath)]
pub struct StlLoader;

impl AssetLoader for StlLoader {
    type Asset = CadModel;
    type Settings = CadSettings;
    type Error = CadLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &CadSettings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<CadModel, CadLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let file_bytes = bytes.len();
        let started = Instant::now();
        let (triangles, degenerate, kind) = parse_stl(bytes)?;
        let parse_ms = started.elapsed().as_secs_f64() * 1e3;

        // One file, one part, named after the file.
        let name = load_context
            .path()
            .path()
            .file_stem()
            .map_or("model".into(), |stem| stem.to_string_lossy().into_owned());
        let part = ParsedPart {
            name,
            triangles,
            normals: None,
            material: None,
        };
        let format = match kind {
            StlKind::Binary { .. } => "binary STL",
            StlKind::Ascii => "ASCII STL",
        };
        let mut model = finish_model(vec![part], settings, load_context, format)?;
        model.stats.file_bytes = file_bytes;
        model.stats.parse_ms = parse_ms;
        model.stats.degenerate = degenerate;
        Ok(model)
    }

    fn extensions(&self) -> &[&str] {
        &["stl", "STL"]
    }
}
// ANCHOR_END: loader
