//! Saving and loading graphs as RON.

use std::path::Path;

use egui_snarl::Snarl;
use serde::{Deserialize, Serialize};

use crate::nodes::SignalNode;

// ANCHOR: graph_file
/// A graph as it is saved: the snarl (nodes with their positions, and the
/// wires) and the version of the format, so that a later version of the
/// application can tell an old file from a new one.
#[derive(Serialize, Deserialize)]
pub struct GraphFile {
    pub version: u32,
    pub graph: Snarl<SignalNode>,
}

pub const FORMAT_VERSION: u32 = 2;

pub fn save(graph: &Snarl<SignalNode>, path: &Path) -> Result<(), String> {
    let file = GraphFile {
        version: FORMAT_VERSION,
        graph: graph.clone(),
    };
    // One line per node and per wire.
    let pretty = ron::ser::PrettyConfig::new().depth_limit(4);
    let text = ron::ser::to_string_pretty(&file, pretty).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(path: &Path) -> Result<Snarl<SignalNode>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let file: GraphFile = ron::from_str(&text).map_err(|e| e.to_string())?;
    if file.version > FORMAT_VERSION {
        return Err(format!(
            "format version {} is newer than this tool",
            file.version
        ));
    }
    Ok(file.graph)
}
// ANCHOR_END: graph_file
