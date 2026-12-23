//! Loading CSV data from files or text.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::settings::SaveSettingsDeferred;
use bevy::window::PrimaryWindow;

use crate::{Notifier, Toast, ViewerSettings};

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
            writeln!(
                text,
                "{}\t{:.3}\t{:.3}\t{:.3}",
                c.name, c.min, c.max, c.mean
            )
            .expect("writing to a String cannot fail");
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
                .into_owned();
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
    notifier: Notifier,
    mut reveal: ResMut<crate::plot::Reveal>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let Notifier { mut toast, time } = notifier;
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

#[cfg(test)]
mod tests {
    use bevy::ecs::system::SystemId;

    use super::*;

    const SAMPLE: &str = "\
time_s, station ,temp_c,status
0, Saw, 20.0, ok
1, Mill, 22.0, ok
2, Drill, 27.0, alarm
";

    #[test]
    fn non_numeric_columns_are_dropped_and_the_first_numeric_one_is_x() {
        let dataset = parse_csv(SAMPLE.as_bytes(), "sample".into()).unwrap();
        assert_eq!(dataset.source, "sample");
        assert_eq!(dataset.x_name, "time_s");
        assert_eq!(dataset.x, [0.0, 1.0, 2.0]);
        assert_eq!(dataset.x_range(), (0.0, 2.0));
        let [temp] = dataset.columns.as_slice() else {
            panic!("expected one series");
        };
        assert_eq!(temp.name, "temp_c");
        assert_eq!((temp.min, temp.max, temp.mean), (20.0, 27.0, 23.0));
        assert_eq!(
            dataset.summary(),
            "column\tmin\tmax\tmean\ntemp_c\t20.000\t27.000\t23.000\n"
        );
    }

    #[test]
    fn a_column_with_one_bad_value_is_not_numeric() {
        let text = "x,a,b\n0,1,2\n1,n/a,3\n";
        let dataset = parse_csv(text.as_bytes(), String::new()).unwrap();
        let names: Vec<&str> =
            dataset.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["b"]);
    }

    #[test]
    fn unusable_tables_are_errors() {
        let error = |text: &str| {
            parse_csv(text.as_bytes(), String::new())
                .err()
                .expect("should fail")
                .to_string()
        };
        assert_eq!(error("name,place\nSaw,A\nMill,B\n"), "no numeric columns");
        assert_eq!(error("x\n0\n1\n"), "need two numeric columns and two rows");
        assert_eq!(error("x,y\n0,1\n"), "need two numeric columns and two rows");
    }

    /// A world with everything `load_requested` reads and writes, and the
    /// registered system (its message cursor persists between runs).
    fn viewer() -> (World, SystemId) {
        let mut world = World::new();
        world.init_resource::<Dataset>();
        world.init_resource::<ViewerSettings>();
        world.init_resource::<Toast>();
        world.init_resource::<Time>();
        world.init_resource::<crate::plot::Reveal>();
        world.init_resource::<Messages<LoadCsv>>();
        world.spawn((Window::default(), PrimaryWindow));
        let load = world.register_system(load_requested);
        (world, load)
    }

    fn paste(world: &mut World, load: SystemId, text: &str) {
        world.write_message(LoadCsv(CsvSource::Text(text.to_string())));
        world.run_system(load).unwrap();
    }

    fn window_title(world: &mut World) -> String {
        let mut windows = world.query::<&Window>();
        windows.single(world).unwrap().title.clone()
    }

    #[test]
    fn pasted_text_replaces_the_data_set_and_is_announced() {
        let (mut world, load) = viewer();
        paste(&mut world, load, SAMPLE);

        let dataset = world.resource::<Dataset>();
        assert_eq!((dataset.source.as_str(), dataset.x.len()), ("clipboard", 3));
        assert_eq!(
            world.resource::<Toast>().text,
            "Loaded clipboard: 3 rows, 1 series (x = time_s)"
        );
        assert_eq!(window_title(&mut world), "CSV Viewer - clipboard");
        // Only files are remembered for the next start.
        assert_eq!(world.resource::<ViewerSettings>().last_file, None);
    }

    #[test]
    fn a_failed_load_keeps_the_data_and_says_why() {
        let (mut world, load) = viewer();
        paste(&mut world, load, SAMPLE);
        paste(&mut world, load, "name\nSaw\nMill\n");

        assert_eq!(world.resource::<Dataset>().x.len(), 3);
        assert_eq!(
            world.resource::<Toast>().text,
            "Could not load the data: no numeric columns"
        );
        assert_eq!(window_title(&mut world), "CSV Viewer - clipboard");
    }
}
