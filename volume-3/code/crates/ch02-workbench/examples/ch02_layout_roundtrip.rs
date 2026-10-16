// harness: headless
//! Saves the default layout and restores it; then restores a layout saved
//! by an older version of the workbench, and refuses one from a newer one.
//!
//! Run with: `cargo run -p ch02-workbench --example ch02_layout_roundtrip`

use std::path::Path;

use ch02_workbench::layout::{self, Restored};

fn main() {
    // ANCHOR: roundtrip
    let default = layout::default_layout();
    println!("default layout:");
    print_tree(&layout::describe(&default));

    let text = layout::to_ron(&default).expect("a layout serializes");
    let Restored {
        dock,
        dropped,
        added,
    } = layout::from_ron(&text).expect("it reads back");
    println!(
        "saved as {} bytes of RON; read back {}, {} dropped, {} added",
        text.len(),
        if layout::describe(&dock) == layout::describe(&default) {
            "unchanged"
        } else {
            "CHANGED"
        },
        dropped.len(),
        added.len()
    );
    // ANCHOR_END: roundtrip

    // ANCHOR: older
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/layouts");
    let old =
        std::fs::read_to_string(dir.join("layout_v1.ron")).expect("the file exists");
    let restored = layout::from_ron(&old).expect("a version 1 layout reads");
    println!("\nlayout_v1.ron:");
    print_tree(&layout::describe(&restored.dock));
    println!("  dropped: {:?}", restored.dropped);
    println!("  added:   {:?}", restored.added);

    let newer = old.replace("version: 1", "version: 3");
    match layout::from_ron(&newer) {
        Ok(_) => println!("\na version 3 layout was read"),
        Err(reason) => println!("\na version 3 layout is refused: {reason}"),
    }
    // ANCHOR_END: older
}

fn print_tree(lines: &[String]) {
    for line in lines {
        println!("  {line}");
    }
}
