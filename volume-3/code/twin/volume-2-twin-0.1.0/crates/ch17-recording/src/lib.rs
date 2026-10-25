//! Chapter 17, Recording and Replay: the recorded scenario and the replay
//! apps that the chapter's programs share.
//!
//! The recorder and the replay files are the crate `twin2-recording`; the
//! plant is Chapter 6's cell (`ch06-signals`). This library holds the
//! scenario that is recorded ([`scenario`]) and builds the apps that replay
//! it ([`replay`]).

pub mod replay;
pub mod scenario;

use std::path::PathBuf;

use bevy::prelude::*;
use twin2_recording::prelude::*;

/// Where the programs keep their files: a folder in the system's temporary
/// directory, so that running them leaves nothing in the repository.
pub fn work_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("ch17");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The ten-minute recording that `ch17_record` writes.
pub fn recording_path() -> PathBuf {
    work_dir().join("cell.mcap")
}

/// Opens the recording of `ch17_record`, recording it first if it is not
/// there yet (so that every program also runs on its own).
pub fn open_or_record() -> Result<McapRecording> {
    let path = recording_path();
    if !path.exists() {
        println!(
            "(no recording yet: recording the scenario first, as ch17_record does)"
        );
        let mut app = scenario::record_app(path.clone());
        scenario::run_to_end(&mut app)?;
    }
    Ok(McapRecording::open(&path)?)
}

/// Seconds as the programs print them: `121.55`.
pub fn secs(t: f64) -> String {
    format!("{t:6.2}")
}
