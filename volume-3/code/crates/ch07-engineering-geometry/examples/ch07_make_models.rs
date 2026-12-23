// harness: headless
//! The chapter's sample models, made by code so that they are reproducible
//! and their license is clear: a station housing (binary STL), a shaft
//! fixture (OBJ with an MTL file) and a bracket (ASCII STL, in inches),
//! with the `.meta` files that state their units.
//!
//! Without arguments, checks that `assets/models` holds exactly what the
//! generator makes. `--write` writes the files; `--heavy K DIR` writes a
//! detailed housing, every face split into K x K pairs of triangles, with
//! its `.meta` file, into DIR (not committed: K = 34 makes 508,364
//! triangles, 25 MB).
//!
//! Run with: `cargo run -p ch07-engineering-geometry --example ch07_make_models`

use std::path::{Path, PathBuf};

use ch07_engineering_geometry::samples::{
    binary_stl, heavy_housing, meta, sample_files,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let write = args.iter().any(|a| a == "--write");
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");

    let mut stale = 0;
    for file in sample_files() {
        let path = assets.join(file.path);
        let status = if write {
            std::fs::write(&path, &file.bytes).expect("cannot write a model");
            "written"
        } else if std::fs::read(&path).is_ok_and(|bytes| bytes == file.bytes) {
            "up to date"
        } else {
            stale += 1;
            "DIFFERS (run with --write)"
        };
        println!("{:<26} {:>7} bytes  {status}", file.path, file.bytes.len());
    }

    if let Some(i) = args.iter().position(|a| a == "--heavy") {
        let k = args.get(i + 1).and_then(|k| k.parse::<usize>().ok());
        let (Some(k), Some(dir)) = (k, args.get(i + 2)) else {
            eprintln!("usage: ch07_make_models --heavy K DIR");
            std::process::exit(2);
        };
        write_heavy(k, &PathBuf::from(dir));
    }
    if stale > 0 {
        std::process::exit(1);
    }
}

/// The detailed housing, with a `.meta` file like the light one's.
fn write_heavy(k: usize, dir: &Path) {
    let triangles = heavy_housing(k);
    let bytes = binary_stl("Detailed station housing, mm, Z up", &triangles);
    std::fs::create_dir_all(dir).expect("cannot create the folder");
    let path = dir.join("housing_heavy.stl");
    std::fs::write(&path, &bytes).expect("cannot write the heavy model");
    let settings = "            unit: Millimeter,\n            up: Z,\n";
    let loader = "ch07_engineering_geometry::stl::StlLoader";
    std::fs::write(dir.join("housing_heavy.stl.meta"), meta(loader, settings))
        .expect("cannot write the meta file");
    println!(
        "{}: {} triangles, {:.1} MB",
        path.display(),
        triangles.len(),
        bytes.len() as f64 / 1e6
    );
}
