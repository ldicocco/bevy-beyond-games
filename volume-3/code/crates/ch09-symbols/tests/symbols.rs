//! Symbols and labels, headless: what the loader makes of the chapter's SVG
//! files, what it reports, and how a symbol becomes entities.

use std::path::Path;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use ch09_symbols::svg::{self, SymbolSettings};
use ch09_symbols::text::outline_mesh;
use ch09_symbols::{
    AnnotatePlugin, BookFont, Dimension, Leader, OutlineText, SharpText, Symbol,
    SymbolMesh, SymbolPlugin, SymbolSpawned, TextPlugin, VectorSymbol, ZoomLevel,
    ZoomTarget, raster,
};

fn read(name: &str) -> usvg::Tree {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("assets/symbols/{name}.svg"));
    svg::parse(&std::fs::read(path).unwrap(), &BookFont).unwrap()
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
    // usvg's default resolvers have no fonts at all.
    let no_fonts = usvg::Resolvers::default().font;
    let without = svg::tessellate(
        &svg::parse(&bytes, no_fonts).unwrap(),
        &SymbolSettings::default(),
    );
    assert_eq!(with_font.stats.paths, without.stats.paths + 1);
    assert!(with_font.stats.vertices > without.stats.vertices + 50);
}

/// The book's font stands for its family and for the generic `monospace`
/// and `sans-serif`; text in any other family finds no font and is left out.
#[test]
fn only_the_book_family_and_two_generic_ones_find_the_font() {
    let paths = |family: &str| {
        let document = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
            <text x="2" y="15" font-family="{family}" font-size="12">QC</text>
            </svg>"#
        );
        let tree = svg::parse(document.as_bytes(), &BookFont).unwrap();
        svg::tessellate(&tree, &SymbolSettings::default())
            .stats
            .paths
    };
    for family in ["Fira Mono", "monospace", "sans-serif", "Arial, monospace"] {
        assert_eq!(paths(family), 1, "{family}");
    }
    for family in ["serif", "cursive", "Arial"] {
        assert_eq!(paths(family), 0, "{family}");
    }
}

#[test]
fn outline_labels_grow_with_their_text_and_anchor_left() {
    let short = outline_mesh(&OutlineText::new("Mill", 12.0), &BookFont).unwrap();
    let long = outline_mesh(&OutlineText::new("Mill 87.5 %", 12.0), &BookFont).unwrap();
    assert!(long.count_vertices() > 2 * short.count_vertices());
    let left = outline_mesh(&OutlineText::new("Mill", 12.0).anchored(-0.5), &BookFont)
        .unwrap();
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

fn tessellate_str(document: &str) -> svg::Tessellated {
    let tree = svg::parse(document.as_bytes(), &BookFont).unwrap();
    svg::tessellate(&tree, &SymbolSettings::default())
}

fn points(mesh: &Mesh) -> Vec<Vec2> {
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("no positions");
    };
    positions.iter().map(|p| Vec2::new(p[0], p[1])).collect()
}

fn bounds(mesh: &Mesh) -> (Vec2, Vec2) {
    let points = points(mesh);
    let min = points.iter().copied().reduce(Vec2::min).unwrap();
    let max = points.iter().copied().reduce(Vec2::max).unwrap();
    (min, max)
}

#[test]
fn the_drawing_is_centered_with_y_up_and_opacities_multiply() {
    // A square in the top left corner of a drawing 100 wide and 50 high.
    let symbol = tessellate_str(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50">
            <g opacity="0.5">
              <rect width="10" height="10" fill="#ffffff" fill-opacity="0.5"/>
            </g>
        </svg>"##,
    );
    assert_eq!(
        bounds(&symbol.body),
        (Vec2::new(-50.0, 15.0), Vec2::new(-40.0, 25.0))
    );
    let Some(VertexAttributeValues::Float32x4(colors)) =
        symbol.body.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("no colors");
    };
    assert!(colors.iter().all(|c| *c == [1.0, 1.0, 1.0, 0.25]));
}

#[test]
fn strokes_scale_with_their_transform_and_dashes_are_cut() {
    let line = |dashes: &str| {
        tessellate_str(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
                <g transform="scale(2)">
                  <line x1="10" y1="25" x2="40" y2="25" stroke="#000000"
                        stroke-width="3" {dashes}/>
                </g>
            </svg>"##
        ))
    };
    // From (20, 50) to (80, 50) after the transform, 6 units wide.
    let solid = line("");
    let (min, max) = bounds(&solid.body);
    assert!(min.abs_diff_eq(Vec2::new(-30.0, -3.0), 1e-4), "{min}");
    assert!(max.abs_diff_eq(Vec2::new(30.0, 3.0), 1e-4), "{max}");
    // Dashes of 10 with gaps of 10 along 30 units of the file: 2 dashes.
    let dashed = line(r#"stroke-dasharray="10 10""#);
    assert_eq!(dashed.stats.triangles, 2 * solid.stats.triangles);
}

#[test]
fn a_part_inside_a_part_belongs_to_the_outer_one() {
    let symbol = tessellate_str(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
            <rect width="64" height="8" fill="#000000"/>
            <g id="part-arm">
              <rect x="16" y="16" width="32" height="8" fill="#000000"/>
              <g id="part-hand">
                <rect x="40" y="24" width="8" height="8" fill="#000000"/>
              </g>
            </g>
        </svg>"##,
    );
    let names: Vec<&str> = symbol.parts.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(names, ["arm"]);
    // The arm's pivot is the middle of both its rectangles, from x 16 to
    // 48 and y 16 to 32: (32, 24) in the file, (0, 8) in the symbol.
    let (_, pivot, _) = &symbol.parts[0];
    assert!(pivot.abs_diff_eq(Vec2::new(0.0, 8.0), 1e-4), "{pivot}");
    assert_eq!(symbol.stats.paths, 3);
}

#[test]
fn labels_with_markup_characters_are_escaped_and_empty_ones_have_no_mesh() {
    let label = OutlineText::new("<A & B>", 12.0);
    assert!(outline_mesh(&label, &BookFont).is_some());
    assert!(outline_mesh(&OutlineText::new("", 12.0), &BookFont).is_none());
}

#[test]
fn rasterized_pixels_have_straight_alpha() {
    let tree = svg::parse(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2">
            <rect width="4" height="2" fill="#ff0000" fill-opacity="0.5"/>
        </svg>"##,
        &BookFont,
    )
    .unwrap();
    let image = raster::rasterize(&tree, 2.0).unwrap();
    assert_eq!((image.width(), image.height()), (8, 4));
    let data = image.data.unwrap();
    assert_eq!(data.len(), 8 * 4 * 4);
    // Premultiplied, red would be about 128; straight, it stays 255.
    for pixel in data.as_chunks::<4>().0 {
        assert_eq!(pixel[..3], [255, 0, 0]);
        assert!((127..=128).contains(&pixel[3]), "alpha {}", pixel[3]);
    }
}

#[test]
fn sharp_text_follows_the_zoom_in_powers_of_two() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<ColorMaterial>()
        .add_plugins(TextPlugin);
    let projection = |scale| {
        Projection::Orthographic(OrthographicProjection {
            scale,
            ..OrthographicProjection::default_2d()
        })
    };
    let camera = app.world_mut().spawn((ZoomTarget, projection(0.3))).id();
    let label = app.world_mut().spawn(SharpText { size: 10.0 }).id();
    // A magnification of 3.3 is rasterized at 4, 100 at the most, 8, and
    // a camera zoomed out at 1.
    for (scale, level) in [(0.3, 4.0), (0.01, 8.0), (3.0, 1.0)] {
        *app.world_mut().get_mut::<Projection>(camera).unwrap() = projection(scale);
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ZoomLevel>().level, level);
        let font = world.get::<TextFont>(label).unwrap();
        assert_eq!(font.font_size, FontSize::Px(10.0 * level));
        let scale = world.get::<Transform>(label).unwrap().scale;
        assert_eq!(scale, Vec3::new(1.0 / level, 1.0 / level, 1.0));
    }
}

/// The annotation's label: where it stands and which way its text runs.
fn label_of(app: &App, annotation: Entity) -> (Vec3, Vec3) {
    let world = app.world();
    let label = world
        .get::<Children>(annotation)
        .unwrap()
        .iter()
        .find(|child| world.get::<OutlineText>(*child).is_some())
        .unwrap();
    let transform = world.get::<Transform>(label).unwrap();
    (transform.translation, transform.rotation * Vec3::X)
}

#[test]
fn annotations_never_read_upside_down() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins(AnnotatePlugin);
    // The same dimension both ways: its line runs to the left of the
    // direction, so below the points when it points to the left.
    let dimension = |from, to| Dimension {
        from,
        to,
        offset: 10.0,
        label: "2.00 m".into(),
    };
    let (a, b) = (Vec2::ZERO, Vec2::new(100.0, 0.0));
    let rightward = app.world_mut().spawn(dimension(a, b)).id();
    let leftward = app.world_mut().spawn(dimension(b, a)).id();
    // A leader bent to the left of its point ends its note at the bend.
    let leader = app
        .world_mut()
        .spawn(Leader {
            at: Vec2::ZERO,
            bend: Vec2::new(-40.0, 30.0),
            note: "note".into(),
        })
        .id();
    app.update();

    let (at, reads) = label_of(&app, rightward);
    assert!(
        at.truncate().abs_diff_eq(Vec2::new(50.0, 19.0), 1e-4),
        "{at}"
    );
    assert!(reads.abs_diff_eq(Vec3::X, 1e-6), "{reads}");
    let (at, reads) = label_of(&app, leftward);
    // Turned half a turn more than its direction, it reads left to right,
    // above its line at y = -10.
    assert!(
        at.truncate().abs_diff_eq(Vec2::new(50.0, -1.0), 1e-4),
        "{at}"
    );
    assert!(reads.abs_diff_eq(Vec3::X, 1e-5), "{reads}");

    let world = app.world();
    let note = world
        .get::<Children>(leader)
        .unwrap()
        .iter()
        .find_map(|child| Some((child, world.get::<OutlineText>(child)?)))
        .unwrap();
    assert_eq!(note.1.anchor, 0.5, "right edge at the shoulder");
    let at = world.get::<Transform>(note.0).unwrap().translation;
    assert_eq!(at.truncate(), Vec2::new(-58.0, 30.0));
}
