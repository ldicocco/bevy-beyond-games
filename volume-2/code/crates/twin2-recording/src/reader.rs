//! Reading a recording: what it holds ([`McapRecording`]), its samples and
//! events over a time range, the state of every signal at a moment, and a
//! [`ReplayReader`] for Chapter 6's `ReplaySource`.
//!
//! Messages are read through MCAP's index (the summary at the end of the
//! file): chunk by chunk, in log-time order, only the channels and the time
//! range asked for. A file without a summary (its writer crashed) must be
//! recovered first ([`crate::tools::recover`]).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bevy::log::warn;
use mcap::Summary;
use mcap::records::Record;
use mcap::sans_io::indexed_reader::ReadOrder;
use mcap::sans_io::{
    IndexedReadEvent, IndexedReader, IndexedReaderOptions, SummaryReadEvent,
    SummaryReader,
};
use serde::de::DeserializeOwned;
use twin2_signals::prelude::*;
use twin2_signals::tags::{Problems, parse_tag_rows};

use crate::RecordingError;
use crate::format::*;

/// A signal as the recording knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedSignal {
    pub channel: SignalChannel,
    pub topic: String,
    /// Samples recorded for it.
    pub samples: u64,
}

/// A source of the recorded signals: what fed them while they were recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedSource {
    /// The source entity's name: a device's link, `simulation`, ...
    pub name: String,
    /// `simulation`, `device`, `replay` or `other`.
    pub kind: String,
    /// The signals it fed, in tag order.
    pub tags: Vec<String>,
}

// ANCHOR: selection
/// Which part of a recording to read: a time range of arrivals (log time),
/// `[from_s, to_s)`, and optionally only some signals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub from_s: Option<f64>,
    pub to_s: Option<f64>,
    pub tags: Option<Vec<String>>,
}

impl Selection {
    /// Everything.
    pub fn all() -> Self {
        Self::default()
    }

    /// Arrivals in `[from_s, to_s)`.
    pub fn between(from_s: f64, to_s: f64) -> Self {
        Self {
            from_s: Some(from_s),
            to_s: Some(to_s),
            tags: None,
        }
    }

    /// Arrivals from `from_s` on.
    pub fn from(from_s: f64) -> Self {
        Self {
            from_s: Some(from_s),
            ..Self::default()
        }
    }

    /// Only these signals.
    pub fn tags<S: Into<String>>(mut self, tags: impl IntoIterator<Item = S>) -> Self {
        self.tags = Some(tags.into_iter().map(Into::into).collect());
        self
    }

    fn wants(&self, tag: &str) -> bool {
        self.tags
            .as_ref()
            .is_none_or(|tags| tags.iter().any(|t| t == tag))
    }
}
// ANCHOR_END: selection

/// An open recording: its summary, metadata and tag map. Opening reads
/// only the end of the file and the records the index points at.
pub struct McapRecording {
    path: PathBuf,
    summary: Summary,
    info: BTreeMap<String, String>,
    end: Option<BTreeMap<String, String>>,
    tag_rows: Vec<TagRow>,
    signals: Vec<RecordedSignal>,
}

impl McapRecording {
    // ANCHOR: open
    /// Opens a recording made by this crate.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, RecordingError> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path)?;
        let summary = read_summary(&mut file)?.ok_or(RecordingError::NoSummary)?;

        let mut info = BTreeMap::new();
        let mut end = None;
        for index in &summary.metadata_indexes {
            if let Record::Metadata(record) =
                read_record(&mut file, index.offset, index.length)?
            {
                match record.name.as_str() {
                    INFO_METADATA => info = record.metadata,
                    END_METADATA => end = Some(record.metadata),
                    _ => {}
                }
            }
        }
        if info.get("format").map(String::as_str) != Some(FORMAT) {
            return Err(RecordingError::Format(format!(
                "{} is not a {FORMAT} file",
                path.display()
            )));
        }
        let mut tag_rows = Vec::new();
        for index in &summary.attachment_indexes {
            if index.name != TAG_MAP_ATTACHMENT {
                continue;
            }
            if let Record::Attachment { data, .. } =
                read_record(&mut file, index.offset, index.length)?
            {
                let text = String::from_utf8_lossy(&data);
                tag_rows = parse_tag_rows(&text)?;
            }
        }

        let counts = summary
            .stats
            .as_ref()
            .map(|s| s.channel_message_counts.clone())
            .unwrap_or_default();
        let mut signals: Vec<RecordedSignal> = summary
            .channels
            .values()
            .filter(|c| c.topic.starts_with(SIGNALS_PREFIX))
            .filter_map(|c| {
                Some(RecordedSignal {
                    channel: SignalChannel::from_metadata(&c.metadata)?,
                    topic: c.topic.clone(),
                    samples: counts.get(&c.id).copied().unwrap_or(0),
                })
            })
            .collect();
        signals.sort_by(|a, b| a.channel.tag.cmp(&b.channel.tag));
        Ok(Self {
            path,
            summary,
            info,
            end,
            tag_rows,
            signals,
        })
    }
    // ANCHOR_END: open

    /// The file the recording was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The metadata written when the recording started.
    pub fn info(&self) -> &BTreeMap<String, String> {
        &self.info
    }

    /// Whether the recorder finished the file (a recovered file was not).
    pub fn is_complete(&self) -> bool {
        self.end.is_some()
    }

    /// Entries the recorder dropped because it could not keep up.
    pub fn dropped(&self) -> Option<u64> {
        self.end.as_ref()?.get("dropped")?.parse().ok()
    }

    /// The rows of the tag map stored in the recording, as written.
    pub fn tag_rows(&self) -> &[TagRow] {
        &self.tag_rows
    }

    /// The tag map stored in the recording, checked.
    pub fn tag_map(&self) -> Result<TagMap, Problems> {
        TagMap::new(&self.tag_rows)
    }

    /// The recorded signals, in tag order.
    pub fn signals(&self) -> &[RecordedSignal] {
        &self.signals
    }

    /// The recorded signal with this tag, if there is one.
    pub fn signal(&self, tag: &str) -> Option<&RecordedSignal> {
        self.signals.iter().find(|s| s.channel.tag == tag)
    }

    // ANCHOR: sources
    /// The sources that fed the recorded signals, by name, each with its
    /// signals: a replay that keeps them apart can give each its own link
    /// states ([`LinkReplay`](crate::LinkReplay)).
    pub fn sources(&self) -> Vec<RecordedSource> {
        let mut sources: Vec<RecordedSource> = Vec::new();
        for signal in &self.signals {
            let channel = &signal.channel;
            match sources.iter_mut().find(|s| s.name == channel.source) {
                Some(source) => source.tags.push(channel.tag.clone()),
                None => sources.push(RecordedSource {
                    name: channel.source.clone(),
                    kind: channel.source_kind.clone(),
                    tags: vec![channel.tag.clone()],
                }),
            }
        }
        sources
    }
    // ANCHOR_END: sources

    /// Messages in the file.
    pub fn message_count(&self) -> u64 {
        self.summary.stats.as_ref().map_or(0, |s| s.message_count)
    }

    /// The log time of the first message, in seconds (0 for an empty file).
    pub fn start_s(&self) -> f64 {
        to_seconds(
            self.summary
                .stats
                .as_ref()
                .map_or(0, |s| s.message_start_time),
        )
    }

    /// The log time of the last message, in seconds.
    pub fn end_s(&self) -> f64 {
        to_seconds(
            self.summary
                .stats
                .as_ref()
                .map_or(0, |s| s.message_end_time),
        )
    }

    /// Chunks in the file.
    pub fn chunk_count(&self) -> usize {
        self.summary.chunk_indexes.len()
    }

    /// Bytes of the chunks (compressed).
    pub fn chunk_bytes(&self) -> u64 {
        self.summary
            .chunk_indexes
            .iter()
            .map(|c| c.chunk_length)
            .sum()
    }

    /// Bytes of the message indexes.
    pub fn index_bytes(&self) -> u64 {
        self.summary
            .chunk_indexes
            .iter()
            .map(|c| c.message_index_length)
            .sum()
    }

    fn signal_topics(&self, selection: &Selection) -> Vec<String> {
        self.signals
            .iter()
            .filter(|s| selection.wants(&s.channel.tag))
            .map(|s| s.topic.clone())
            .collect()
    }

    /// A cursor over the messages of `topics`, in log-time order.
    fn cursor(
        &self,
        topics: Vec<String>,
        selection: &Selection,
        order: ReadOrder,
    ) -> Result<Cursor, RecordingError> {
        // ANCHOR: time_range
        let mut options = IndexedReaderOptions::new()
            .with_order(order)
            .include_topics(topics);
        if let Some(from) = selection.from_s {
            options = options.starting_at(to_nanos(from));
        }
        if let Some(to) = selection.to_s {
            options = options.ending_before(to_nanos(to));
        }
        let reader = IndexedReader::new_with_options(&self.summary, options)?;
        // ANCHOR_END: time_range
        let channels = self
            .summary
            .channels
            .values()
            .map(|c| {
                let kind = match c.topic.as_str() {
                    QUALITY_TOPIC => Kind::Quality,
                    COMMANDS_TOPIC => Kind::Command,
                    LINKS_TOPIC => Kind::Link,
                    _ => match SignalChannel::from_metadata(&c.metadata) {
                        Some(channel) => Kind::Signal(channel.tag),
                        None => Kind::Other,
                    },
                };
                (c.id, kind)
            })
            .collect();
        Ok(Cursor {
            file: File::open(&self.path)?,
            reader,
            buffer: Vec::new(),
            channels,
        })
    }

    // ANCHOR: state_at
    /// The state of the signals at `t_s`: for each, the last sample that
    /// arrived before it. One reverse read through the index per signal,
    /// which stops at the first message it finds.
    pub fn state_at(
        &self,
        t_s: f64,
        selection: &Selection,
    ) -> Result<Vec<RecordedSample>, RecordingError> {
        let before = Selection {
            from_s: None,
            to_s: Some(t_s),
            tags: None,
        };
        let mut state = Vec::new();
        for topic in self.signal_topics(selection) {
            let mut cursor =
                self.cursor(vec![topic], &before, ReadOrder::ReverseLogTime)?;
            if let Some(sample) = cursor.next_sample()? {
                state.push(sample);
            }
        }
        state.sort_by(|a, b| a.arrived_s.total_cmp(&b.arrived_s));
        Ok(state)
    }
    // ANCHOR_END: state_at

    /// The samples of the selection, in the order they arrived.
    pub fn samples(
        &self,
        selection: &Selection,
    ) -> Result<Vec<RecordedSample>, RecordingError> {
        let topics = self.signal_topics(selection);
        let mut cursor = self.cursor(topics, selection, ReadOrder::LogTime)?;
        let mut samples = Vec::new();
        while let Some(sample) = cursor.next_sample()? {
            samples.push(sample);
        }
        Ok(samples)
    }

    /// The quality changes of the selected signals.
    pub fn quality_events(
        &self,
        selection: &Selection,
    ) -> Result<Vec<QualityEvent>, RecordingError> {
        let events: Vec<QualityEvent> = self.events(QUALITY_TOPIC, selection)?;
        Ok(events
            .into_iter()
            .filter(|e| selection.wants(&e.tag))
            .collect())
    }

    /// The command states of the selected signals.
    pub fn command_events(
        &self,
        selection: &Selection,
    ) -> Result<Vec<CommandEvent>, RecordingError> {
        let events: Vec<CommandEvent> = self.events(COMMANDS_TOPIC, selection)?;
        Ok(events
            .into_iter()
            .filter(|e| selection.wants(&e.tag))
            .collect())
    }

    /// The link states (the selection's tags do not apply).
    pub fn link_events(
        &self,
        selection: &Selection,
    ) -> Result<Vec<LinkEvent>, RecordingError> {
        self.events(LINKS_TOPIC, selection)
    }

    fn events<T: DeserializeOwned>(
        &self,
        topic: &str,
        selection: &Selection,
    ) -> Result<Vec<T>, RecordingError> {
        let mut cursor =
            self.cursor(vec![topic.to_string()], selection, ReadOrder::LogTime)?;
        let mut events = Vec::new();
        while let Some((_, data)) = cursor.next_message()? {
            events.push(serde_json::from_slice(&data)?);
        }
        Ok(events)
    }

    // ANCHOR: reader
    /// A reader for `ReplaySource`: first the state of the selected signals
    /// at `from_s` (so that a replay that starts in the middle starts with
    /// values), then every sample of the selection as it arrived.
    pub fn reader(&self, selection: &Selection) -> Result<McapReader, RecordingError> {
        let state = match selection.from_s {
            Some(from) => self.state_at(from, selection)?,
            None => Vec::new(),
        };
        let topics = self.signal_topics(selection);
        let cursor = self.cursor(topics, selection, ReadOrder::LogTime)?;
        Ok(McapReader {
            state: state.into(),
            cursor: Some(cursor),
            next: None,
            read: 0,
            failure: None,
        })
    }
    // ANCHOR_END: reader

    /// The whole selection as a recording in memory (Chapter 6's type).
    pub fn to_recording(
        &self,
        selection: &Selection,
    ) -> Result<Recording, RecordingError> {
        Ok(Recording {
            samples: self.samples(selection)?,
        })
    }
}

#[derive(Clone, Debug)]
enum Kind {
    Signal(String),
    Quality,
    Command,
    Link,
    Other,
}

/// Messages from the file through MCAP's index. The index reader does no
/// I/O itself: it asks for the bytes of the next chunk it needs, and this
/// cursor reads them from the file.
struct Cursor {
    file: File,
    reader: IndexedReader,
    buffer: Vec<u8>,
    channels: HashMap<u16, Kind>,
}

impl Cursor {
    // ANCHOR: next_message
    fn next_message(&mut self) -> Result<Option<(u16, Vec<u8>)>, RecordingError> {
        loop {
            let (offset, length) = match self.reader.next_event() {
                None => return Ok(None),
                Some(Err(error)) => return Err(error.into()),
                Some(Ok(IndexedReadEvent::Message { header, data })) => {
                    return Ok(Some((header.channel_id, data.to_vec())));
                }
                Some(Ok(IndexedReadEvent::ReadChunkRequest { offset, length })) => {
                    (offset, length)
                }
            };
            self.file.seek(SeekFrom::Start(offset))?;
            self.buffer.resize(length, 0);
            self.file.read_exact(&mut self.buffer)?;
            self.reader.insert_chunk_record_data(offset, &self.buffer)?;
        }
    }
    // ANCHOR_END: next_message

    /// The next sample of a signal channel, skipping anything else.
    fn next_sample(&mut self) -> Result<Option<RecordedSample>, RecordingError> {
        while let Some((channel, data)) = self.next_message()? {
            if let Some(Kind::Signal(tag)) = self.channels.get(&channel) {
                let message: SampleMessage = serde_json::from_slice(&data)?;
                return Ok(Some(message.into_sample(tag)));
            }
        }
        Ok(None)
    }
}

// ANCHOR: mcap_reader
/// Plays a recording file through Chapter 6's `ReplaySource`, unchanged:
/// the state at the start of the selection, then the samples in the order
/// they arrived. It reads one chunk at a time, so the file's size does not
/// matter.
pub struct McapReader {
    state: VecDeque<RecordedSample>,
    cursor: Option<Cursor>,
    /// The next sample, read ahead to compare its arrival with `until_s`.
    next: Option<RecordedSample>,
    read: u64,
    /// The read error that ended the replay early, if one did.
    failure: Option<String>,
}

impl ReplayReader for McapReader {
    fn next_until(&mut self, until_s: f64) -> Option<RecordedSample> {
        if !self.state.is_empty() {
            return self.state.pop_front_if(|first| first.arrived_s <= until_s);
        }
        if self.next.is_none() {
            self.next = self.read_next();
        }
        if self.next.as_ref()?.arrived_s > until_s {
            return None;
        }
        self.read += 1;
        self.next.take()
    }

    fn is_finished(&self) -> bool {
        self.state.is_empty() && self.next.is_none() && self.cursor.is_none()
    }

    fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
}
// ANCHOR_END: mcap_reader

impl McapReader {
    fn read_next(&mut self) -> Option<RecordedSample> {
        let cursor = self.cursor.as_mut()?;
        match cursor.next_sample() {
            Ok(Some(sample)) => Some(sample),
            Ok(None) => {
                self.cursor = None;
                None
            }
            Err(error) => {
                warn!("replay stopped: {error}");
                self.failure = Some(error.to_string());
                self.cursor = None;
                None
            }
        }
    }

    /// Samples handed out so far, after the state.
    pub fn read(&self) -> u64 {
        self.read
    }
}

/// Reads the summary section through the file's footer.
pub(crate) fn read_summary(file: &mut File) -> Result<Option<Summary>, RecordingError> {
    let size = file.seek(SeekFrom::End(0))?;
    // A finished file ends with the magic bytes; one whose writer died does not.
    let mut end = [0; 8];
    if size < 16
        || file
            .seek(SeekFrom::End(-8))
            .and_then(|_| file.read_exact(&mut end))
            .is_err()
        || end != mcap::MAGIC
    {
        return Ok(None);
    }
    let mut reader = SummaryReader::new_with_options(
        mcap::sans_io::SummaryReaderOptions::default().with_file_size(size),
    );
    while let Some(event) = reader.next_event() {
        match event? {
            SummaryReadEvent::ReadRequest(n) => {
                let read = file.read(reader.insert(n))?;
                reader.notify_read(read);
            }
            SummaryReadEvent::SeekRequest(to) => {
                let position = file.seek(to)?;
                reader.notify_seeked(position);
            }
        }
    }
    Ok(reader.finish())
}

/// Reads the one record at `offset` (from an index).
fn read_record(
    file: &mut File,
    offset: u64,
    length: u64,
) -> Result<Record<'static>, RecordingError> {
    let mut bytes = vec![0; length as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut bytes)?;
    let record = mcap::read::LinearReader::sans_magic(&bytes)
        .next()
        .ok_or_else(|| {
            RecordingError::Format("no record at the index's offset".into())
        })??;
    Ok(match record {
        Record::Metadata(metadata) => Record::Metadata(metadata),
        Record::Attachment { header, data, crc } => Record::Attachment {
            header,
            data: data.into_owned().into(),
            crc,
        },
        _ => return Err(RecordingError::Format("unexpected record".into())),
    })
}
