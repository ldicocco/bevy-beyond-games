//! Symbols and labels, headless: what the loader makes of the chapter's SVG
//! files, what it reports, and how a symbol becomes entities.

use std::path::Path;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use ch09_symbols::svg::{self, SymbolSettings};
use ch09_symbols::text::outline_mesh;
use ch09_symbols::{
    OutlineText, Symbol, SymbolMesh, SymbolPlugin, SymbolSpawned, VectorSymbol,
    book_fonts,
};

fn read(name: &str) -> usvg::Tree {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("assets/symbols/{name}.svg"));
    svg::parse(&std::fs::read(path).unwrap(), book_fonts()).unwrap()
}

// ANCHOR: parts_test
/// A group whose id starts with `part-` becomes a mesh of its own, centered
/// on the middle of its bounding box: the saw's blade turns around its
/// hub, two units above the drawing's middle (SVG's y points down).
#[test]
fn a_named_group_becomes_a_part_around_its_pivot() {
    let symbol = svg::tessellate(&read("saw"), &SymbolSettings::default());
    assert_eq!(symbol.size, Vec2::splat(64.0));
    assert_eq!(symbol.parts.len(), 1);
    let (name, pivot, mesh) = &symbol.parts[0];
    assert_eq!(name, "blade");
    assert!(pivot.distance(Vec2::new(0.0, 2.0)) < 0.01, "pivot {pivot}");
    // The blade's vertices lie around its pivot, within its 22-unit teeth
    // and half the stroke.
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("no positions");
    };
    let farthest = positions
        .iter()
        .map(|p| Vec2::new(p[0], p[1]).length())
        .fold(0.0, f32::max);
    assert!((22.0..23.5).contains(&farthest), "farthest {farthest}");
    assert!(symbol.approximations.is_empty());
}
// ANCHOR_END: parts_test

// ANCHOR: approximations_test
/// What a mesh cannot show is reported, not silently dropped.
#[test]
fn gradients_and_filters_are_reported() {
    let symbol = svg::tessellate(&read("tank"), &SymbolSettings::default());
    assert_eq!(
        symbol.approximations,
        [
            "a filter (blur, shadow): left out",
            "a linear gradient: drawn in the average of its stops",
        ]
    );
}
// ANCHOR_END: approximations_test

#[test]
fn monochrome_symbols_are_white_and_keep_their_opacity() {
    let settings = SymbolSettings {
        monochrome: true,
        ..default()
    };
    let symbol = svg::tessellate(&read("wash"), &settings);
    let Some(VertexAttributeValues::Float32x4(colors)) =
        symbol.body.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("no colors");
    };
    assert!(
        colors
            .iter()
            .all(|c| c[..3] == [1.0, 1.0, 1.0] && c[3] == 1.0)
    );
}

#[test]
fn text_in_a_symbol_becomes_outlines() {
    // The inspection symbol's "QC", laid out with the book's font, adds
    // paths to the symbol; without the font it would be missing.
    let with_font = svg::tessellate(&read("inspect"), &SymbolSettings::default());
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/symbols/inspect.svg"),
    )
    .unwrap();
    let no_fonts = std::sync::Arc::new(usvg::fontdb::Database::new());
    let without = svg::tessellate(
        &svg::parse(&bytes, no_fonts).unwrap(),
        &SymbolSettings::default(),
    );
    assert_eq!(with_font.stats.paths, without.stats.paths + 1);
    assert!(with_font.stats.vertices > without.stats.vertices + 50);
}

#[test]
fn outline_labels_grow_with_their_text_and_anchor_left() {
    let fonts = book_fonts();
    let short = outline_mesh(&OutlineText::new("Mill", 12.0), fonts.clone()).unwrap();
    let long =
        outline_mesh(&OutlineText::new("Mill 87.5 %", 12.0), fonts.clone()).unwrap();
    assert!(long.count_vertices() > 2 * short.count_vertices());
    let left =
        outline_mesh(&OutlineText::new("Mill", 12.0).anchored(-0.5), fonts).unwrap();
    let Some(VertexAttributeValues::Float32x3(positions)) =
        left.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("no positions");
    };
    let min_x = positions.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    assert!(min_x.abs() < 1e-3, "left edge at {min_x}");
}

// ANCHOR: spawn_test
/// Loaded through the asset server, a symbol becomes a body and a part as
/// children of its entity, each with a material of its own.
#[test]
fn a_symbol_entity_gets_its_meshes_as_children() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<ColorMaterial>()
        .add_plugins(SymbolPlugin);
    let handle: Handle<VectorSymbol> = app
        .world()
        .resource::<AssetServer>()
        .load("symbols/wash.svg");
    let entity = app.world_mut().spawn(Symbol(handle)).id();
    for _ in 0..200 {
        app.update();
        if app.world().get::<SymbolSpawned>(entity).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.update();
    let spawned = app
        .world()
        .get::<SymbolSpawned>(entity)
        .expect("never spawned");
    assert_eq!(spawned.parts.len(), 1);
    let mut names: Vec<String> = app
        .world()
        .get::<Children>(entity)
        .unwrap()
        .iter()
        .map(|child| app.world().get::<SymbolMesh>(child).unwrap().part.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["", "fan"]);
}
// ANCHOR_END: spawn_test
