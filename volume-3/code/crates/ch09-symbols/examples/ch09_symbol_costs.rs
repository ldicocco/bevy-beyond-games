// harness: headless timeout=120
//! What symbols and labels cost. Part 1 parses every symbol of the chapter
//! with usvg and tessellates it with lyon at three tolerances; part 2
//! rasterizes each with resvg at three sizes; part 3 builds outline labels
//! of three lengths. Every time is the median of repeated runs.
//!
//! Run with: `cargo run -p ch09-symbols --example ch09_symbol_costs`

use std::path::Path;
use std::time::{Duration, Instant};

use bevy::mesh::Mesh;
use ch09_symbols::svg::{self, SymbolSettings};
use ch09_symbols::text::outline_mesh;
use ch09_symbols::{OutlineText, book_fonts, raster};

const SYMBOLS: [&str; 6] = ["saw", "mill", "drill", "wash", "inspect", "tank"];

/// The median time of `runs` calls of `f`, and its last result.
fn median<T>(runs: usize, mut f: impl FnMut() -> T) -> (Duration, T) {
    let mut times = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let started = Instant::now();
        last = Some(f());
        times.push(started.elapsed());
    }
    times.sort();
    (times[runs / 2], last.unwrap())
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn vertices(mesh: &Mesh) -> usize {
    mesh.count_vertices()
}

fn main() {
    let fonts = book_fonts();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/symbols");
    let files: Vec<(&str, Vec<u8>)> = SYMBOLS
        .iter()
        .map(|name| {
            let bytes = std::fs::read(folder.join(format!("{name}.svg"))).unwrap();
            (*name, bytes)
        })
        .collect();

    // ANCHOR: tessellate
    println!("1. Parse with usvg, tessellate with lyon (median of 50)");
    println!("   symbol   parse  tolerance  paths  vertices  triangles  tessellate");
    for (name, bytes) in &files {
        let (parse, tree) = median(50, || svg::parse(bytes, fonts.clone()).unwrap());
        for tolerance in [0.1, 0.02, 0.005] {
            let settings = SymbolSettings {
                tolerance,
                ..Default::default()
            };
            let (time, symbol) = median(50, || svg::tessellate(&tree, &settings));
            println!(
                "   {name:8} {:5.2} ms  {tolerance:9}  {:5}  {:8}  {:9}  {:7.3} ms",
                ms(parse),
                symbol.stats.paths,
                symbol.stats.vertices,
                symbol.stats.triangles,
                ms(time),
            );
        }
    }
    // ANCHOR_END: tessellate

    println!("\n   What the tessellation could not draw as written:");
    for (name, bytes) in &files {
        let tree = svg::parse(bytes, fonts.clone()).unwrap();
        let symbol = svg::tessellate(&tree, &SymbolSettings::default());
        let parts: Vec<&str> = symbol.parts.iter().map(|p| p.0.as_str()).collect();
        if !parts.is_empty() {
            println!("   {name:8} parts: {}", parts.join(", "));
        }
        for note in &symbol.approximations {
            println!("   {name:8} {note}");
        }
    }

    // ANCHOR: rasterize
    println!("\n2. Rasterize with resvg (median of 20)");
    println!("   symbol    64 px            256 px           1024 px");
    for (name, bytes) in &files {
        let tree = svg::parse(bytes, fonts.clone()).unwrap();
        let cells: Vec<String> = [1.0, 4.0, 16.0]
            .iter()
            .map(|&scale| {
                let (time, image) =
                    median(20, || raster::rasterize(&tree, scale).unwrap());
                let kib = image.data.as_ref().map_or(0, Vec::len) as f64 / 1024.0;
                format!("{:6.2} ms {:5.0} KiB", ms(time), kib)
            })
            .collect();
        println!("   {name:8} {}", cells.join("  "));
    }
    // ANCHOR_END: rasterize

    // ANCHOR: labels
    println!("\n3. Outline labels: layout, outlines and tessellation (median of 50)");
    for text in [
        "Mill",
        "Mill  87.5 %  55.0 s",
        "Nozzle 3 replaced on 11 November, 60 \u{b0}C",
    ] {
        let label = OutlineText::new(text, 12.0);
        let (time, mesh) = median(50, || outline_mesh(&label, fonts.clone()).unwrap());
        println!(
            "   {:2} characters  {:5} vertices  {:6.3} ms   {text}",
            text.chars().count(),
            vertices(&mesh),
            ms(time),
        );
    }
    // ANCHOR_END: labels
}
