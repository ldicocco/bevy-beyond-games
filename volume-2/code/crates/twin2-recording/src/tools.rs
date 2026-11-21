//! Work on recording files: recover one whose writer crashed, and trim one
//! to the window that matters (a test fixture, a bug report).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use mcap::records::Record;
use mcap::{Attachment, MessageStream};

use twin2_signals::prelude::ReplayReader;

use crate::RecordingError;
use crate::format::*;
use crate::reader::{McapRecording, Selection};
use crate::recorder::Entry;
use crate::writer::{RecordingHeader, RecordingWriter, WriterCounts};

/// What [`recover`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Recovered {
    pub messages: u64,
    pub attachments: u64,
    pub metadata: u64,
    /// Why reading stopped before the end of the file, if it did.
    pub stopped: Option<String>,
}

// ANCHOR: recover
/// Copies everything readable from a damaged recording into a new, indexed
/// file. A writer that dies leaves every chunk it closed intact, and the
/// chunk it was writing incomplete; reading from the start stops there.
/// MCAP's own `mcap recover` command does the same.
pub fn recover(damaged: &Path, out: &Path) -> Result<Recovered, RecordingError> {
    let bytes = std::fs::read(damaged)?;
    let mut writer = mcap::Writer::new(BufWriter::new(File::create(out)?))?;
    let mut found = Recovered {
        messages: 0,
        attachments: 0,
        metadata: 0,
        stopped: None,
    };
    // Metadata and attachments sit between the chunks, as records of
    // their own: copy them first, so the tag map comes back too.
    for record in mcap::read::LinearReader::new_with_options(
        &bytes,
        mcap::read::Options::IgnoreEndMagic.into(),
    )? {
        match record {
            Ok(Record::Metadata(metadata)) => {
                writer.write_metadata(&metadata)?;
                found.metadata += 1;
            }
            Ok(Record::Attachment { header, data, .. }) => {
                writer.attach(&Attachment {
                    log_time: header.log_time,
                    create_time: header.create_time,
                    name: header.name,
                    media_type: header.media_type,
                    data,
                })?;
                found.attachments += 1;
            }
            Ok(_) => {}
            Err(error) => {
                found.stopped = Some(error.to_string());
                break;
            }
        }
    }
    // The messages, with their channels and schemas, chunk by chunk.
    for message in MessageStream::new_with_options(
        &bytes,
        mcap::read::Options::IgnoreEndMagic.into(),
    )? {
        match message {
            Ok(message) => {
                writer.write(&message)?;
                found.messages += 1;
            }
            Err(_) => break,
        }
    }
    writer.finish()?;
    Ok(found)
}
// ANCHOR_END: recover

// ANCHOR: trim
/// Writes the selection of `recording` into a new file at `out`: the state
/// of its signals at the start, then its samples and events. The result is
/// a recording of its own, small enough to keep next to a test.
pub fn trim(
    recording: &McapRecording,
    selection: &Selection,
    out: &Path,
) -> Result<WriterCounts, RecordingError> {
    let mut info = recording.info().clone();
    for key in ["format", "format_version", "time"] {
        info.remove(key);
    }
    let file = recording.path().file_name().unwrap_or_default();
    info.insert("trimmed_from".into(), file.to_string_lossy().into_owned());
    if let Some(from) = selection.from_s {
        info.insert("trimmed_from_s".into(), from.to_string());
    }
    if let Some(to) = selection.to_s {
        info.insert("trimmed_to_s".into(), to.to_string());
    }
    let wanted = |tag: &str| {
        selection
            .tags
            .as_ref()
            .is_none_or(|t| t.iter().any(|x| x == tag))
    };
    let header = RecordingHeader {
        info,
        tag_rows: recording
            .tag_rows()
            .iter()
            .filter(|row| wanted(&row.tag))
            .cloned()
            .collect(),
    };
    let mut writer = RecordingWriter::create(out, &header, mcap::WriteOptions::new())?;
    let mut entries = Vec::new();
    for signal in recording.signals() {
        if wanted(&signal.channel.tag) {
            entries.push(Entry::Signal(signal.channel.clone()));
        }
    }
    let mut reader = recording.reader(selection)?;
    while let Some(sample) = reader.next_until(f64::INFINITY) {
        entries.push(Entry::Sample(sample));
    }
    // Links: the state each was in at the start, then the changes.
    let mut links: BTreeMap<String, LinkEvent> = BTreeMap::new();
    if let Some(from) = selection.from_s {
        let before = Selection {
            to_s: Some(from),
            ..Selection::all()
        };
        for event in recording.link_events(&before)? {
            links.insert(event.link.clone(), event);
        }
    }
    entries.extend(links.into_values().map(Entry::Link));
    entries.extend(
        recording
            .link_events(selection)?
            .into_iter()
            .map(Entry::Link),
    );
    entries.extend(
        recording
            .quality_events(selection)?
            .into_iter()
            .map(Entry::Quality),
    );
    entries.extend(
        recording
            .command_events(selection)?
            .into_iter()
            .map(Entry::Command),
    );
    // In log-time order, as the recorder wrote them (channels first).
    entries.sort_by(|a, b| {
        let time = |e: &Entry| e.time_s().unwrap_or(f64::NEG_INFINITY);
        time(a).total_cmp(&time(b))
    });
    for entry in &entries {
        writer.write_entry(entry)?;
    }
    let end = BTreeMap::from([("dropped".to_string(), "0".to_string())]);
    writer.finish(end)
}
// ANCHOR_END: trim
