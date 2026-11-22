//! Native file dialogs with `rfd`, without blocking a frame; reading sensor
//! recordings and writing the alarm list as CSV.

use std::path::{Path, PathBuf};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, futures::check_ready};
use bevy::window::{PrimaryWindow, RawHandleWrapper};

use crate::cell::{Alarm, AlarmKind};
use crate::i18n::Localization;
use crate::trend::Trend;

/// What a file is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRequest {
    OpenRecording,
    ExportAlarms,
}

/// Asks for a file dialog.
#[derive(Message, Clone, Copy)]
pub struct OpenDialog(pub FileRequest);

/// A file was chosen: in a dialog, from the recent files, or by a script.
#[derive(Message, Clone, Debug)]
pub struct FileChosen {
    pub request: FileRequest,
    pub path: PathBuf,
}

/// The dialog that is open, if any, and the task waiting for it.
#[derive(Resource, Default)]
struct PendingDialog(Option<(FileRequest, Task<Option<PathBuf>>)>);

/// Native file dialogs: `OpenDialog` in, `FileChosen` out.
pub struct FileDialogPlugin;

impl Plugin for FileDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<OpenDialog>()
            .add_message::<FileChosen>()
            .init_resource::<PendingDialog>()
            .add_systems(Update, (show_dialogs, finish_dialogs).chain());
    }
}

// ANCHOR: show_dialogs
/// Opens the dialogs that were asked for. `NonSendMarker` keeps the system
/// on the main thread: on macOS, rfd shows the dialog during the call to
/// `pick_file` or `save_file`, not when the future is first polled, and
/// AppKit accepts windows only from the main thread. What the future waits
/// for, the user, can then be awaited anywhere.
fn show_dialogs(
    _main_thread: NonSendMarker,
    mut requests: MessageReader<OpenDialog>,
    mut pending: ResMut<PendingDialog>,
    window: Query<&RawHandleWrapper, With<PrimaryWindow>>,
    localization: Res<Localization>,
) {
    for &OpenDialog(request) in requests.read() {
        if pending.0.is_some() {
            continue; // one dialog at a time
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .add_filter(localization.text("filter-csv"), &["csv"]);
        if let Ok(handle) = window.single() {
            // SAFETY: this system runs on the main thread, where a window
            // handle may be used on every platform.
            let handle = unsafe { handle.get_handle() };
            dialog = dialog.set_parent(&handle);
        }
        let pool = IoTaskPool::get();
        let task = match request {
            FileRequest::OpenRecording => {
                let chosen = dialog
                    .set_title(localization.text("dialog-open-recording"))
                    .pick_file();
                pool.spawn(
                    async move { chosen.await.map(|file| file.path().to_owned()) },
                )
            }
            FileRequest::ExportAlarms => {
                let chosen = dialog
                    .set_title(localization.text("dialog-export-alarms"))
                    .set_file_name("alarms.csv")
                    .save_file();
                pool.spawn(
                    async move { chosen.await.map(|file| file.path().to_owned()) },
                )
            }
        };
        pending.0 = Some((request, task));
    }
}

/// Checks once per frame whether the open dialog was closed.
fn finish_dialogs(
    mut pending: ResMut<PendingDialog>,
    mut chosen: MessageWriter<FileChosen>,
) {
    let Some((request, task)) = &mut pending.0 else {
        return;
    };
    let Some(result) = check_ready(task) else {
        return; // still open
    };
    let request = *request;
    pending.0 = None;
    // `None` means the user cancelled.
    if let Some(path) = result {
        chosen.write(FileChosen { request, path });
    }
}
// ANCHOR_END: show_dialogs

/// A recording of sensor values: a time column in seconds, then one column
/// per signal, like the sample of Volume 1, Chapter 26.
#[derive(Resource)]
pub struct Recording {
    pub name: String,
    pub rows: usize,
    pub series: Vec<(String, Trend)>,
}

/// Reads a recording. The files the workbench opens are small, so this runs
/// on the main thread; a large file would be read on the `IoTaskPool` and
/// delivered by a message, like the dialog's result.
pub fn read_recording(path: &Path) -> Result<Recording, String> {
    let mut reader = csv::Reader::from_path(path).map_err(|e| e.to_string())?;
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    if headers.len() < 2 {
        return Err("expected a time column and at least one signal".to_owned());
    }
    let mut series: Vec<(String, Trend)> = headers
        .iter()
        .skip(1)
        .map(|name| (name.to_owned(), Trend::with_capacity(4096)))
        .collect();
    let mut rows = 0;
    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        let number = |i: usize| -> Result<f64, String> {
            let field = record.get(i).unwrap_or("");
            field
                .trim()
                .parse()
                .map_err(|_| format!("row {}: {field:?} is not a number", rows + 2))
        };
        let t = number(0)?;
        for (i, (_, trend)) in series.iter_mut().enumerate() {
            trend.push(t, number(i + 1)?);
        }
        rows += 1;
    }
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    Ok(Recording { name, rows, series })
}

/// Writes the alarm list. Messages are written in the language in use, next
/// to their source and time, which stay the same in every language.
pub fn write_alarms(
    path: &Path,
    alarms: &[Alarm],
    localization: &Localization,
) -> Result<usize, String> {
    let mut writer = csv::Writer::from_path(path).map_err(|e| e.to_string())?;
    writer
        .write_record(["time_s", "source", "message", "active"])
        .map_err(|e| e.to_string())?;
    for alarm in alarms {
        writer
            .write_record([
                format!("{:.0}", alarm.at_s),
                alarm.source.clone(),
                alarm_message(alarm, localization),
                alarm.active.to_string(),
            ])
            .map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    Ok(alarms.len())
}

// ANCHOR: alarm_message
/// An alarm's message, built from its facts in the language in use.
pub fn alarm_message(alarm: &Alarm, localization: &Localization) -> String {
    match alarm.kind {
        AlarmKind::High { value, limit } => {
            let mut args = fluent_bundle::FluentArgs::new();
            args.set("value", localization.number(value, 1));
            args.set("limit", localization.number(limit, 1));
            args.set("unit", alarm.unit);
            localization.text_with("alarm-high", &args)
        }
        AlarmKind::Down => localization.text("alarm-down"),
    }
}
// ANCHOR_END: alarm_message
