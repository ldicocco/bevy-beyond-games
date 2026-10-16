//! # twin2-recording: signals recorded to MCAP files, and replayed
//!
//! The twin's recorder and its replay files (Volume 2, Chapter 17), on top of
//! the signal layer of `twin2-signals` (Chapter 6):
//!
//! - [`recorder`]: [`McapRecorderPlugin`] copies every sample the layer
//!   applies (in `SignalSystems::Publish`), every quality change, command
//!   state and link state to a thread that writes an MCAP file. Start and stop
//!   it with [`start_recording`] and [`stop_recording`].
//! - [`reader`]: [`McapRecording`] opens a file: its tag map, its signals,
//!   samples and events over a time range, the state of the signals at any
//!   moment, and an [`McapReader`] that plugs into Chapter 6's
//!   `ReplaySource` unchanged.
//! - [`replay`]: [`LinkReplay`] replays the recorded states of a link.
//! - [`tools`]: recover a file whose writer crashed, trim one to a window.
//! - [`format`]: the layout of the file: one channel per signal, JSON
//!   messages with JSON Schemas, the tag map as an attachment.
//!
//! The crate depends on `twin2-signals` and `twin2-io` only, never on the
//! twin's core.
//!
//! ```ignore
//! app.add_plugins((SignalsPlugin::default(), McapRecorderPlugin));
//! start_recording(app.world_mut(), "run.mcap", info, RecorderSettings::default())?;
//! // ... run ...
//! let stats = stop_recording(app.world_mut())?;
//!
//! let recording = McapRecording::open("run.mcap")?;
//! let reader = recording.reader(&Selection::from(120.0))?;
//! commands.spawn(ReplaySource::new(reader, 120.0, now));
//! ```

pub mod format;
pub mod reader;
pub mod recorder;
pub mod replay;
pub mod tools;
pub mod writer;

pub use format::{CommandEvent, LinkEvent, QualityEvent, SampleMessage, SignalChannel};
pub use reader::{
    McapReader, McapRecording, RecordedSignal, RecordedSource, Selection,
};
pub use recorder::{
    Entry, FinishOnExit, McapRecorder, McapRecorderPlugin, RecorderSettings,
    RecordingFinished, RecordingStats, StartRecording, StopRecording, start_recording,
    stop_recording,
};
pub use replay::{LinkReplay, LinkReplayPlugin};
pub use tools::{Recovered, recover, trim};
pub use writer::{RecordingHeader, RecordingWriter, WriterCounts};

/// Everything a user of the recorder and replay usually needs.
pub mod prelude {
    pub use crate::{
        LinkReplay, LinkReplayPlugin, McapReader, McapRecorder, McapRecorderPlugin,
        McapRecording, RecorderSettings, RecordingError, RecordingStats, Selection,
        StartRecording, StopRecording, start_recording, stop_recording,
    };
}

/// Everything that can go wrong with a recording file.
#[derive(Debug, thiserror::Error)]
pub enum RecordingError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("MCAP: {0}")]
    Mcap(#[from] mcap::McapError),
    #[error("JSON message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("tag map: {0}")]
    Csv(#[from] csv::Error),
    #[error("{0}")]
    Format(String),
    #[error("the file has no index (its writer did not finish it): recover it first")]
    NoSummary,
    #[error("{0}")]
    Thread(String),
    #[error("no recording in progress")]
    NotRecording,
}
