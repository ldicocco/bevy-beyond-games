//! The arrangement of views: a default per role, and saving and restoring
//! it across versions of the workbench (Chapter 2's `layout`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui_dock::{DockState, Node, NodeIndex, Surface, SurfaceIndex, Tree};
use serde::{Deserialize, Serialize};
use twin2_commands::prelude::Role;

use crate::view::View;

// ANCHOR: default_layout
/// The layout a new user sees, and the one "Reset layout" restores: the
/// scene with trends below it on the left, stations over alarms on the
/// right. A viewer gets no desk; an engineer gets the inspector and the
/// signals beside the stations and the alarms.
pub fn default_layout(role: Role) -> DockState<View> {
    let engineer = role >= Role::Engineer;
    let mut dock = DockState::new(vec![View::Scene]);
    let tree = dock.main_surface_mut();
    let right = match engineer {
        true => vec![View::Stations, View::Inspector],
        false => vec![View::Stations],
    };
    let [left, right] = tree.split_right(NodeIndex::root(), 0.62, right);
    let below = match role {
        Role::Viewer => vec![View::Trends],
        _ => vec![View::Trends, View::Desk],
    };
    tree.split_below(left, 0.64, below);
    let alarms = match engineer {
        true => vec![View::Alarms, View::Signals],
        false => vec![View::Alarms],
    };
    tree.split_below(right, 0.55, alarms);
    dock
}
// ANCHOR_END: default_layout

/// The role's default layout with the views this build adds: in builds
/// with `schematic`, the schematic in front of the trends, below the scene.
pub fn starting_layout(role: Role) -> DockState<View> {
    let mut dock = default_layout(role);
    if View::Schematic.available() {
        add_view(&mut dock, View::Schematic);
    }
    dock
}

/// A view as a layout file names it: one this version does not know is
/// `Unknown`, not an error.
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

pub const LAYOUT_VERSION: u32 = 1;

pub fn to_ron(dock: &DockState<View>) -> Result<String, String> {
    let file = LayoutFile {
        version: LAYOUT_VERSION,
        dock: dock.clone(),
    };
    let pretty = ron::ser::PrettyConfig::new().depth_limit(6);
    ron::ser::to_string_pretty(&file, pretty).map_err(|e| e.to_string())
}

/// A restored layout, and what had to change to restore it.
pub struct Restored {
    pub dock: DockState<View>,
    /// Views the file named that this version does not have (or names twice).
    pub dropped: Vec<String>,
}

/// Reads a layout written by this or an older version of the workbench.
/// Views the file does not name stay closed: they are in the View menu.
pub fn from_ron(text: &str) -> Result<Restored, String> {
    let file: LayoutFile<SavedView> = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.version > LAYOUT_VERSION {
        return Err(format!(
            "layout version {} is newer than this workbench",
            file.version
        ));
    }
    let mut seen = HashSet::new();
    let mut dropped = Vec::new();
    let mut dock = file.dock.filter_map_tabs(|saved| match saved {
        SavedView::Known(view) if view.available() && seen.insert(*view) => Some(*view),
        SavedView::Known(view) => {
            dropped.push(format!("{view:?}"));
            None
        }
        SavedView::Unknown(name) => {
            dropped.push(name.clone());
            None
        }
    });
    let has_main = matches!(
        dock.get_surface(SurfaceIndex::main()),
        Some(Surface::Main(tree)) if tree.num_tabs() > 0
    );
    if !has_main {
        dock = DockState::new(vec![View::Scene]);
    }
    Ok(Restored { dock, dropped })
}

/// Opens a view that is not in the layout, next to the view it is usually
/// grouped with, or in the first tab group.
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
        View::Stations | View::Developer => Some(View::Inspector),
        View::Inspector => Some(View::Stations),
        View::Alarms => Some(View::Signals),
        View::Signals => Some(View::Alarms),
        View::Trends => Some(View::Desk),
        View::Desk | View::Recording | View::Schematic => Some(View::Trends),
    };
    match neighbor.and_then(|n| dock.find_tab(&n)) {
        Some(path) => {
            dock.set_focused_node_and_surface(path.node_path());
            dock.push_to_focused_leaf(view);
        }
        None => dock.push_to_first_leaf(view),
    }
}

/// The main surface as indented text, one line per node.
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

// ANCHOR: layout_path
/// Where the workbench keeps a user's layout: one file per role, in the
/// user's preferences directory (Volume 1, Chapter 26), so that an engineer
/// who also operates keeps both arrangements.
pub fn default_layout_path(app_name: &str, role: Role) -> Option<PathBuf> {
    let file = format!("layout-{}.ron", format!("{role:?}").to_lowercase());
    bevy::platform::dirs::preferences_dir().map(|dir| dir.join(app_name).join(file))
}
// ANCHOR_END: layout_path

pub fn save(dock: &DockState<View>, path: &Path) -> Result<(), String> {
    let text = to_ron(dock)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}
