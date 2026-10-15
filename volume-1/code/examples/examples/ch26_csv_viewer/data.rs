//! Loading CSV data from files or text.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::settings::SaveSettingsDeferred;
use bevy::window::PrimaryWindow;

use crate::{Toast, ViewerSettings};

pub struct DataPlugin;

impl Plugin for DataPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dataset>()
            .add_message::<LoadCsv>()
            .add_systems(Update, load_requested);
    }
}

/// Where the CSV text comes from.
pub enum CsvSource {
    File(PathBuf),
    Text(String),
}

/// Request to (re)load the data set. Drops, the clipboard and startup all
/// go through this one message.
#[derive(Message)]
pub struct LoadCsv(pub CsvSource);

pub struct Column {
    pub name: String,
    pub values: Vec<f64>,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

/// The loaded table: the first numeric column is the x axis, every other
/// numeric column becomes one plotted series.
#[derive(Resource, Default)]
pub struct Dataset {
    pub source: String,
    pub x_name: String,
    pub x: Vec<f64>,
    pub columns: Vec<Column>,
}

impl Dataset {
    pub fn x_range(&self) -> (f64, f64) {
        let min = self.x.iter().copied().fold(f64::INFINITY, f64::min);
        let max = self.x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (min, max)
    }

    /// Tab-separated statistics, ready to paste into a spreadsheet.
    pub fn summary(&self) -> String {
        let mut text = String::from("column\tmin\tmax\tmean\n");
        for c in &self.columns {
            text += &format!("{}\t{:.3}\t{:.3}\t{:.3}\n", c.name, c.min, c.max, c.mean);
        }
        text
    }
}

// ANCHOR: parse
pub fn parse_csv(
    reader: impl std::io::Read,
    source: String,
) -> anyhow::Result<Dataset> {
    let mut csv = csv::Reader::from_reader(reader);
    let headers: Vec<String> = csv
        .headers()?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();
    let mut table = vec![Vec::new(); headers.len()];
    for record in csv.records() {
        for (column, field) in table.iter_mut().zip(record?.iter()) {
            column.push(field.trim().parse::<f64>().unwrap_or(f64::NAN));
        }
    }
    // Keep only the columns in which every value is a number.
    let mut numeric = headers.into_iter().zip(table).filter(|(_, values)| {
        !values.is_empty() && values.iter().all(|v| v.is_finite())
    });
    let (x_name, x) = numeric
        .next()
        .ok_or_else(|| anyhow::anyhow!("no numeric columns"))?;
    let columns: Vec<Column> = numeric
        .map(|(name, values)| {
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            Column {
                name,
                values,
                min,
                max,
                mean,
            }
        })
        .collect();
    anyhow::ensure!(
        !columns.is_empty() && x.len() >= 2,
        "need two numeric columns and two rows"
    );
    Ok(Dataset {
        source,
        x_name,
        x,
        columns,
    })
}
// ANCHOR_END: parse

fn load(source: &CsvSource) -> anyhow::Result<Dataset> {
    match source {
        CsvSource::File(path) => {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            parse_csv(std::fs::File::open(path)?, name)
        }
        CsvSource::Text(text) => parse_csv(text.as_bytes(), "clipboard".to_string()),
    }
}

// ANCHOR: load
fn load_requested(
    mut requests: MessageReader<LoadCsv>,
    mut dataset: ResMut<Dataset>,
    mut settings: ResMut<ViewerSettings>,
    mut toast: ResMut<Toast>,
    mut reveal: ResMut<crate::plot::Reveal>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    time: Res<Time>,
    mut commands: Commands,
) {
    for LoadCsv(source) in requests.read() {
        let now = time.elapsed_secs();
        match load(source) {
            Ok(loaded) => {
                let message = format!(
                    "Loaded {}: {} rows, {} series (x = {})",
                    loaded.source,
                    loaded.x.len(),
                    loaded.columns.len(),
                    loaded.x_name
                );
                println!("{message}");
                window.title = format!("CSV Viewer - {}", loaded.source);
                *dataset = loaded;
                *toast = Toast {
                    text: message,
                    since: now,
                };
                reveal.since = now;
                // Remember the file for the next start (debounced save).
                if let CsvSource::File(path) = source {
                    let path = absolute(path);
                    if settings.last_file.as_deref() != Some(path.as_str()) {
                        settings.last_file = Some(path);
                        commands.queue(SaveSettingsDeferred(Duration::from_secs(1)));
                    }
                }
            }
            Err(error) => {
                let message = format!("Could not load the data: {error}");
                println!("{message}");
                *toast = Toast {
                    text: message,
                    since: now,
                };
            }
        }
    }
}
// ANCHOR_END: load

fn absolute(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}
