//! The arrangement of views on the screen: a default, and saving and
//! restoring it across versions of the application.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui_dock::{DockState, Node, NodeIndex, Surface, SurfaceIndex, Tree};
use serde::{Deserialize, Serialize};

use crate::view::View;

// ANCHOR: default_layout
/// The layout a new user sees, and the one "Reset layout" restores: the
/// scene with trends below it on the left, stations over alarms on the right.
/// The log shares a tab group with the trends.
pub fn default_layout() -> DockState<View> {
    let mut dock = DockState::new(vec![View::Scene]);
    let tree = dock.main_surface_mut();
    let [left, right] = tree.split_right(NodeIndex::root(), 0.64, vec![View::Stations]);
    tree.split_below(left, 0.62, vec![View::Trends, View::Log]);
    tree.split_below(right, 0.5, vec![View::Alarms]);
    dock
}
// ANCHOR_END: default_layout

// ANCHOR: saved_view
/// A view as a layout file names it. `untagged` makes serde try `Known`
/// first; any other name becomes `Unknown` instead of an error. Both write
/// the same text, so a file written with `View` reads back as `SavedView`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedView {
    Known(View),
    Unknown(String),
}

/// A layout as it is saved: the dock state and the version of the format.
#[derive(Serialize, Deserialize)]
pub struct LayoutFile<T> {
    pub version: u32,
    pub dock: DockState<T>,
}

/// Version 1 named the alarm list `Events`; version 2 renamed it and added
/// the log.
pub const LAYOUT_VERSION: u32 = 2;
// ANCHOR_END: saved_view

/// Writes a layout as RON text.
pub fn to_ron(dock: &DockState<View>) -> Result<String, String> {
    let file = LayoutFile {
        version: LAYOUT_VERSION,
        dock: dock.clone(),
    };
    let pretty = ron::ser::PrettyConfig::new().depth_limit(6);
    ron::ser::to_string_pretty(&file, pretty).map_err(|e| e.to_string())
}

// ANCHOR: restore
/// A restored layout, and what had to change to restore it.
pub struct Restored {
    pub dock: DockState<View>,
    /// Views the file named that this version does not have (or names twice).
    pub dropped: Vec<String>,
    /// Views this version has that the file did not name.
    pub added: Vec<View>,
}

/// Reads a layout written by this or an older version of the application.
pub fn from_ron(text: &str) -> Result<Restored, String> {
    let file: LayoutFile<SavedView> = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.version > LAYOUT_VERSION {
        return Err(format!(
            "layout version {} is newer than this tool",
            file.version
        ));
    }
    // Keep the views this version knows, each once; a tab id must be unique.
    let mut seen = HashSet::new();
    let mut dropped = Vec::new();
    let mut dock = file.dock.filter_map_tabs(|saved| match saved {
        SavedView::Known(view) if seen.insert(*view) => Some(*view),
        SavedView::Known(view) => {
            dropped.push(format!("{view:?} (twice)"));
            None
        }
        SavedView::Unknown(name) => {
            dropped.push(name.clone());
            None
        }
    });
    // `filter_map_tabs` keeps an emptied main surface, as a tree of empty
    // nodes; with no tab left in it there is nothing to restore.
    let has_main = matches!(
        dock.get_surface(SurfaceIndex::main()),
        Some(Surface::Main(tree)) if tree.num_tabs() > 0
    );
    if !has_main {
        dock = DockState::new(Vec::new());
    }
    let added: Vec<View> = View::ALL
        .into_iter()
        .filter(|view| dock.find_tab(view).is_none())
        .collect();
    for &view in &added {
        add_view(&mut dock, view);
    }
    Ok(Restored {
        dock,
        dropped,
        added,
    })
}
// ANCHOR_END: restore

// ANCHOR: add_view
/// Opens a view that is not in the layout, next to the view it is usually
/// grouped with, or in the first tab group if that one is closed too.
pub fn add_view(dock: &mut DockState<View>, view: View) {
    if dock.find_tab(&view).is_some() {
        return;
    }
    if dock.main_surface().is_empty() {
        *dock.main_surface_mut() = Tree::new(vec![view]);
        return;
    }
    let neighbor = match view {
        View::Scene => None,
        View::Stations => Some(View::Alarms),
        View::Trends => Some(View::Log),
        View::Alarms => Some(View::Stations),
        View::Log => Some(View::Trends),
    };
    match neighbor.and_then(|n| dock.find_tab(&n)) {
        Some(path) => {
            dock.set_focused_node_and_surface(path.node_path());
            dock.push_to_focused_leaf(view);
        }
        None => dock.push_to_first_leaf(view),
    }
}
// ANCHOR_END: add_view

/// The main surface as indented text, one line per node: splits with the
/// fraction of their first child, tab groups with their views.
pub fn describe(dock: &DockState<View>) -> Vec<String> {
    fn walk(tree: &Tree<View>, node: NodeIndex, depth: usize, out: &mut Vec<String>) {
        let indent = "  ".repeat(depth);
        match &tree[node] {
            Node::Leaf(leaf) => out.push(format!("{indent}{:?}", leaf.tabs)),
            Node::Horizontal(split) | Node::Vertical(split) => {
                let kind = if tree[node].is_horizontal() {
                    "side by side"
                } else {
                    "one above the other"
                };
                out.push(format!("{indent}{kind}, {:.2}", split.fraction));
                walk(tree, node.left(), depth + 1, out);
                walk(tree, node.right(), depth + 1, out);
            }
            Node::Empty => {}
        }
    }
    let mut out = Vec::new();
    let tree = dock.main_surface();
    if !tree.is_empty() {
        walk(tree, NodeIndex::root(), 0, &mut out);
    }
    out
}

/// Where the workbench keeps the layout: next to its settings file, in the
/// user's preferences directory (Volume 1, Chapter 26).
pub fn default_layout_path(app_name: &str) -> Option<PathBuf> {
    bevy::platform::dirs::preferences_dir()
        .map(|dir| dir.join(app_name).join("layout.ron"))
}

/// Writes the layout, creating the directory if needed.
pub fn save(dock: &DockState<View>, path: &Path) -> Result<(), String> {
    let text = to_ron(dock)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}
