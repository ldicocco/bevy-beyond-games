// harness: headless
//! Exports the recording of `ch17_record` to Parquet, the columnar format
//! that pandas, Polars, DuckDB and Spark read directly: one table per value
//! type (numbers and switches), with the signal's tag, both times, the value
//! and the quality as columns, and the recording's metadata and tag map in
//! the file's key-value metadata. Then it compares the sizes of the same
//! samples as MCAP, Parquet and CSV, and reads two columns of one table
//! back, as an analysis would.
//!
//! Demonstrates: `parquet`'s `ArrowWriter` with Arrow record batches,
//! writer properties (compression, metadata), reading a column projection.
//!
//! Run with: `cargo run -p ch17-recording --example ch17_to_parquet`

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, BooleanArray, Float64Array, StringArray};
use arrow::datatypes::{DataType, Field, Float64Type, Schema};
use arrow::record_batch::RecordBatch;
use bevy::prelude::*;
use ch17_recording::{open_or_record, work_dir};
use parquet::arrow::ArrowWriter;
use parquet::arrow::ProjectionMask;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use twin2_recording::format::tag_map_csv;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

fn main() -> Result {
    let recording = open_or_record()?;
    let samples = recording.samples(&Selection::all())?;
    let (numbers, switches): (Vec<_>, Vec<_>) = samples
        .iter()
        .partition(|s| matches!(s.value, Value::Number(_)));

    let numbers_path = work_dir().join("cell-numbers.parquet");
    let switches_path = work_dir().join("cell-switches.parquet");
    let metadata = file_metadata(&recording)?;
    let (rows, groups) = write_table(&numbers_path, &numbers, &metadata)?;
    println!("cell-numbers.parquet:  {rows:>5} rows in {groups} row group");
    let (rows, groups) = write_table(&switches_path, &switches, &metadata)?;
    println!("cell-switches.parquet: {rows:>5} rows in {groups} row group");

    // The same samples in three files.
    let mut csv = Vec::new();
    Recording { samples }.write_csv(&mut csv)?;
    let kib = |bytes: u64| bytes / 1024;
    let mcap = std::fs::metadata(recording.path())?.len();
    let parquet = std::fs::metadata(&numbers_path)?.len()
        + std::fs::metadata(&switches_path)?.len();
    println!(
        "sizes: MCAP {} KiB (chunks {} KiB, message indexes {} KiB), \
         Parquet {} KiB, CSV {} KiB",
        kib(mcap),
        kib(recording.chunk_bytes()),
        kib(recording.index_bytes()),
        kib(parquet),
        kib(csv.len() as u64)
    );
    mean_by_signal(&numbers_path)?;
    Ok(())
}

// ANCHOR: schema
/// The columns of a table: one row per sample.
fn schema(value: DataType) -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("tag", DataType::Utf8, false),
        Field::new("at_s", DataType::Float64, false),
        Field::new("arrived_s", DataType::Float64, false),
        Field::new("value", value, false),
        Field::new("quality", DataType::Utf8, false),
    ]))
}
// ANCHOR_END: schema

// ANCHOR: write_table
/// Writes samples of one value type as a Parquet file: Arrow arrays, one
/// per column, in a record batch, compressed column by column.
fn write_table(
    path: &Path,
    samples: &[&RecordedSample],
    metadata: &[KeyValue],
) -> Result<(i64, usize)> {
    let column = |f: fn(&RecordedSample) -> f64| -> ArrayRef {
        Arc::new(samples.iter().map(|s| f(s)).collect::<Float64Array>())
    };
    let text = |f: fn(&RecordedSample) -> String| -> ArrayRef {
        Arc::new(samples.iter().map(|s| Some(f(s))).collect::<StringArray>())
    };
    let (kind, values): (DataType, ArrayRef) = match samples.first().map(|s| s.value) {
        Some(Value::Bool(_)) => (
            DataType::Boolean,
            Arc::new(
                (samples.iter())
                    .map(|s| s.value.as_bool())
                    .collect::<BooleanArray>(),
            ),
        ),
        _ => (DataType::Float64, column(|s| s.value.to_f64())),
    };
    let batch = RecordBatch::try_new(
        schema(kind),
        vec![
            text(|s| s.tag.clone()),
            column(|s| s.at_s),
            column(|s| s.arrived_s),
            values,
            text(|s| s.quality.to_string()),
        ],
    )?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .set_key_value_metadata(Some(metadata.to_vec()))
        .build();
    let mut writer =
        ArrowWriter::try_new(File::create(path)?, batch.schema(), Some(properties))?;
    writer.write(&batch)?;
    let written = writer.close()?;
    Ok((written.file_metadata().num_rows(), written.num_row_groups()))
}
// ANCHOR_END: write_table

/// What the numbers mean travels with them: the recording's metadata and
/// its tag map, as key-value pairs in the Parquet file's footer.
fn file_metadata(recording: &McapRecording) -> Result<Vec<KeyValue>> {
    let mut pairs: BTreeMap<String, String> = recording.info().clone();
    let tags = tag_map_csv(recording.tag_rows())?;
    pairs.insert("tags.csv".into(), String::from_utf8(tags)?);
    Ok(pairs
        .into_iter()
        .map(|(k, v)| KeyValue::new(k, v))
        .collect())
}

// ANCHOR: read_columns
/// An analysis reads only the columns it needs: here the tag and the value,
/// two of five, for the mean of every numeric signal.
fn mean_by_signal(path: &Path) -> Result {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
    let columns = ProjectionMask::leaves(builder.parquet_schema(), [0, 3]);
    let mut sums: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for batch in builder.with_projection(columns).build()? {
        let batch = batch?;
        let tags = batch.column(0).as_string::<i32>();
        let values = batch.column(1).as_primitive::<Float64Type>();
        for (tag, value) in tags.iter().zip(values.iter()) {
            let (Some(tag), Some(value)) = (tag, value) else {
                continue;
            };
            let entry = sums.entry(tag.to_string()).or_default();
            entry.0 += value;
            entry.1 += 1;
        }
    }
    for (tag, (sum, n)) in sums {
        println!(
            "  mean of {tag:<18} {:>12.3} over {n} samples",
            sum / n as f64
        );
    }
    Ok(())
}
// ANCHOR_END: read_columns
