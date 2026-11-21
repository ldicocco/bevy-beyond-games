//! Writing a recording: an MCAP file in the layout of [`crate::format`].
//!
//! [`RecordingWriter`] is synchronous and knows nothing about Bevy; the
//! recorder thread ([`crate::recorder`]) owns one, and so do the tools that
//! trim recordings.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

use mcap::records::{MessageHeader, Metadata};
use mcap::{Attachment, WriteOptions};
use serde::Serialize;
use twin2_signals::prelude::*;

use crate::RecordingError;
use crate::format::*;

/// What a recording says about itself before its first sample.
#[derive(Clone, Debug, Default)]
pub struct RecordingHeader {
    /// Free-form facts: the application, its version, the run's seed...
    /// The format's own keys are added by the writer.
    pub info: BTreeMap<String, String>,
    /// The tag map of the recorded signals.
    pub tag_rows: Vec<TagRow>,
}

/// Counts of what was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriterCounts {
    pub samples: u64,
    pub events: u64,
    pub chunks: u32,
}

/// Writes one recording. Samples go to their signal's channel, which must
/// have been added first with [`add_signal`](Self::add_signal).
pub struct RecordingWriter<W: Write + Seek = BufWriter<File>> {
    mcap: mcap::Writer<W>,
    number_schema: u16,
    bool_schema: u16,
    signals: HashMap<String, u16>,
    quality: u16,
    commands: u16,
    links: u16,
    sequence: u32,
    counts: WriterCounts,
}

impl RecordingWriter<BufWriter<File>> {
    /// Creates `path` and writes the header: metadata, tag map, schemas.
    pub fn create(
        path: &Path,
        header: &RecordingHeader,
        options: WriteOptions,
    ) -> Result<Self, RecordingError> {
        let file = BufWriter::new(File::create(path)?);
        Self::new(file, header, options)
    }
}

impl<W: Write + Seek> RecordingWriter<W> {
    // ANCHOR: writer_new
    /// Starts a recording in `out`. Everything that explains the numbers is
    /// written first, so that even a file whose writer crashed keeps it.
    pub fn new(
        out: W,
        header: &RecordingHeader,
        options: WriteOptions,
    ) -> Result<Self, RecordingError> {
        let library = format!("{FORMAT}/{FORMAT_VERSION} {}", mcap::LIBRARY_IDENTIFIER);
        let mut mcap = options.library(library).create(out)?;

        // ANCHOR: writer_header
        let mut info = header.info.clone();
        info.insert("format".into(), FORMAT.into());
        info.insert("format_version".into(), FORMAT_VERSION.into());
        info.insert(
            "time".into(),
            "nanoseconds since the application started; \
             log time = arrival, publish time = when the value was true"
                .into(),
        );
        mcap.write_metadata(&Metadata {
            name: INFO_METADATA.into(),
            metadata: info,
        })?;
        mcap.attach(&Attachment {
            log_time: 0,
            create_time: 0,
            name: TAG_MAP_ATTACHMENT.into(),
            media_type: "text/csv".into(),
            data: tag_map_csv(&header.tag_rows)?.into(),
        })?;
        // ANCHOR_END: writer_header

        let json = |mcap: &mut mcap::Writer<W>, name: &str, schema: &str| {
            mcap.add_schema(name, SCHEMA_ENCODING, schema.as_bytes())
        };
        let number_schema =
            json(&mut mcap, "twin2.NumberSample", NUMBER_SAMPLE_SCHEMA)?;
        let bool_schema = json(&mut mcap, "twin2.BoolSample", BOOL_SAMPLE_SCHEMA)?;
        let quality_schema = json(&mut mcap, "twin2.QualityChanged", QUALITY_SCHEMA)?;
        let command_schema =
            json(&mut mcap, "twin2.CommandStateChanged", COMMAND_SCHEMA)?;
        let link_schema = json(&mut mcap, "twin2.LinkStateChanged", LINK_SCHEMA)?;
        let none = BTreeMap::new();
        let quality =
            mcap.add_channel(quality_schema, QUALITY_TOPIC, MESSAGE_ENCODING, &none)?;
        let commands =
            mcap.add_channel(command_schema, COMMANDS_TOPIC, MESSAGE_ENCODING, &none)?;
        let links =
            mcap.add_channel(link_schema, LINKS_TOPIC, MESSAGE_ENCODING, &none)?;
        mcap.flush()?;
        // ANCHOR_END: writer_new
        Ok(Self {
            mcap,
            number_schema,
            bool_schema,
            signals: HashMap::new(),
            quality,
            commands,
            links,
            sequence: 0,
            counts: WriterCounts::default(),
        })
    }

    /// Adds the channel of a signal (once per tag; later calls are ignored).
    pub fn add_signal(
        &mut self,
        channel: &SignalChannel,
    ) -> Result<(), RecordingError> {
        if self.signals.contains_key(&channel.tag) {
            return Ok(());
        }
        let schema = match channel.value {
            ValueKind::Number => self.number_schema,
            ValueKind::Bool => self.bool_schema,
        };
        let id = self.mcap.add_channel(
            schema,
            &channel.topic(),
            MESSAGE_ENCODING,
            &channel.metadata(),
        )?;
        self.signals.insert(channel.tag.clone(), id);
        Ok(())
    }

    // ANCHOR: write_sample
    /// Writes a sample on its signal's channel: logged at its arrival,
    /// published at the time its value was true.
    pub fn write_sample(
        &mut self,
        sample: &RecordedSample,
    ) -> Result<(), RecordingError> {
        let Some(&channel) = self.signals.get(&sample.tag) else {
            return Err(RecordingError::Format(format!(
                "no channel for `{}`: add the signal first",
                sample.tag
            )));
        };
        let message = SampleMessage::from_sample(sample);
        self.write(channel, sample.arrived_s, sample.at_s, &message)?;
        self.counts.samples += 1;
        Ok(())
    }
    // ANCHOR_END: write_sample

    /// Writes a quality change on the quality channel.
    pub fn write_quality(
        &mut self,
        event: &QualityEvent,
    ) -> Result<(), RecordingError> {
        self.write(self.quality, event.at_s, event.at_s, event)?;
        self.counts.events += 1;
        Ok(())
    }

    /// Writes a command's change of state on the commands channel.
    pub fn write_command(
        &mut self,
        event: &CommandEvent,
    ) -> Result<(), RecordingError> {
        self.write(self.commands, event.at_s, event.at_s, event)?;
        self.counts.events += 1;
        Ok(())
    }

    /// Writes a link's change of state on the links channel.
    pub fn write_link(&mut self, event: &LinkEvent) -> Result<(), RecordingError> {
        self.write(self.links, event.at_s, event.at_s, event)?;
        self.counts.events += 1;
        Ok(())
    }

    /// Writes any entry of the recorder's queue.
    pub fn write_entry(
        &mut self,
        entry: &crate::recorder::Entry,
    ) -> Result<(), RecordingError> {
        use crate::recorder::Entry;
        match entry {
            Entry::Signal(channel) => self.add_signal(channel),
            Entry::Sample(sample) => self.write_sample(sample),
            Entry::Quality(event) => self.write_quality(event),
            Entry::Command(event) => self.write_command(event),
            Entry::Link(event) => self.write_link(event),
        }
    }

    fn write(
        &mut self,
        channel_id: u16,
        log_s: f64,
        publish_s: f64,
        message: &impl Serialize,
    ) -> Result<(), RecordingError> {
        let data = serde_json::to_vec(message)?;
        self.sequence = self.sequence.wrapping_add(1);
        let header = MessageHeader {
            channel_id,
            sequence: self.sequence,
            log_time: to_nanos(log_s),
            publish_time: to_nanos(publish_s),
        };
        self.mcap.write_to_known_channel(&header, &data)?;
        Ok(())
    }

    /// Closes the current chunk and flushes it to the file: whatever
    /// happens to the process later, a reader can recover everything
    /// written up to here.
    pub fn flush(&mut self) -> Result<(), RecordingError> {
        self.mcap.flush()?;
        Ok(())
    }

    /// Finishes the file: a last metadata record that marks it complete,
    /// then MCAP's summary and index.
    pub fn finish(
        mut self,
        end: BTreeMap<String, String>,
    ) -> Result<WriterCounts, RecordingError> {
        self.mcap.write_metadata(&Metadata {
            name: END_METADATA.into(),
            metadata: end,
        })?;
        let summary = self.mcap.finish()?;
        self.counts.chunks = summary.stats.map_or(0, |s| s.chunk_count);
        Ok(self.counts)
    }

    /// What has been written so far (chunks are counted at the end).
    pub fn counts(&self) -> WriterCounts {
        self.counts
    }
}
