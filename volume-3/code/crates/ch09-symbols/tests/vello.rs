//! The Vello road, headless: what the chapter's loader keeps that
//! `bevy_vello`'s drops, what Vello leaves out, inks, and how a symbol
//! entity gets its scene.

use std::path::Path;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_vello::prelude::*;
use bevy_vello::vello_svg::usvg;
use ch09_symbols::vello::{inked, to_peniko};
use ch09_symbols::{VelloSymbol, VelloSymbol2d, VelloSymbolPlugin, book_fontdb};

fn bytes(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("assets/symbols/{name}.svg"));
    std::fs::read(path).unwrap()
}

/// Paths in a group and its descendants, text included as its outlines.
fn paths(group: &usvg::Group) -> usize {
    group
        .children()
        .iter()
        .map(|node| match node {
            usvg::Node::Group(group) => paths(group),
            usvg::Node::Text(text) => paths(text.flattened()),
            usvg::Node::Path(_) => 1,
            usvg::Node::Image(_) => 0,
        })
        .sum()
}

// ANCHOR: font_test
/// `bevy_vello`'s loader parses with an empty font database, as
/// `usvg::Options::default()` has it, and the inspection symbol's letters
/// vanish; with the book's font they are one more path, the span's glyphs
/// as one outline.
#[test]
fn the_book_font_keeps_the_letters_of_a_symbol() {
    let with_font = VelloSymbol::from_data(&bytes("inspect"), book_fontdb()).unwrap();
    let empty = Arc::new(usvg::fontdb::Database::new());
    let without = VelloSymbol::from_data(&bytes("inspect"), empty).unwrap();
    assert_eq!(paths(with_font.tree.root()), paths(without.tree.root()) + 1);
}
// ANCHOR_END: font_test

/// The tank's drop shadow is a filter, which Vello skips; its gradients it
/// draws, so the loader reports only the filter. The saw is all lines.
#[test]
fn vello_reports_what_it_leaves_out() {
    let tank = VelloSymbol::from_data(&bytes("tank"), book_fontdb()).unwrap();
    assert_eq!(tank.omissions, ["a filter (blur, shadow): left out"]);
    let saw = VelloSymbol::from_data(&bytes("saw"), book_fontdb()).unwrap();
    assert!(saw.omissions.is_empty());
    assert_eq!(saw.size, Vec2::splat(64.0));
}

/// An ink replaces a paint's color and keeps its opacity; a gradient
/// becomes the ink.
#[test]
fn an_ink_keeps_the_opacity_of_the_paint() {
    let red = to_peniko(Color::srgb(1.0, 0.0, 0.0));
    let half_gray = peniko::Brush::Solid(to_peniko(Color::srgba(0.5, 0.5, 0.5, 0.5)));
    let peniko::Brush::Solid(color) = inked(red, &half_gray) else {
        panic!("not a solid brush");
    };
    assert_eq!(color.components, [1.0, 0.0, 0.0, 0.5]);
    let gradient =
        peniko::Brush::Gradient(peniko::Gradient::new_linear((0.0, 0.0), (1.0, 0.0)));
    assert_eq!(inked(red, &gradient), peniko::Brush::Solid(red));
}

/// The scene an entity shows.
fn scene_of(app: &App, entity: Entity) -> Option<Handle<VelloSvg>> {
    app.world()
        .get::<VelloSvg2d>(entity)
        .map(|svg| svg.0.clone())
}

// ANCHOR: scene_test
/// Loaded through the asset server, a symbol gives its entity a scene;
/// entities with the same ink share one, and a new ink gives another.
#[test]
fn symbols_in_one_ink_share_a_scene() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<VelloSvg>()
        .add_plugins(VelloSymbolPlugin);
    let symbol: Handle<VelloSymbol> = app
        .world()
        .resource::<AssetServer>()
        .load("symbols/wash.svg");
    let [a, b] = [(); 2].map(|()| {
        let symbol = symbol.clone();
        app.world_mut()
            .spawn(VelloSymbol2d { symbol, ink: None })
            .id()
    });
    for _ in 0..200 {
        app.update();
        if scene_of(&app, a).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let own_colors = scene_of(&app, a).expect("never drawn");
    assert_eq!(scene_of(&app, b), Some(own_colors.clone()));
    let red = Color::srgb(0.85, 0.20, 0.15);
    app.world_mut().get_mut::<VelloSymbol2d>(a).unwrap().ink = Some(red);
    app.update();
    let inked = scene_of(&app, a).unwrap();
    assert_ne!(inked, own_colors);
    assert_eq!(scene_of(&app, b), Some(own_colors));
    assert_eq!(app.world().resource::<Assets<VelloSvg>>().len(), 2);
}
// ANCHOR_END: scene_test
