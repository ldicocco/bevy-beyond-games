//! Native file dialogs with `rfd`, without blocking a frame (Chapter 2's
//! `files`), for the twin's scenarios and its alarm list.
//!
//! Volume 2's scenarios live in one folder (`ScenarioFolder`), and the
//! commands that save and load them name a file in it. The dialogs open in
//! that folder; a file chosen elsewhere is refused, with a message, rather
//! than copied in behind the user's back.

use std::path::{Path, PathBuf};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, futures::check_ready};
use bevy::window::{PrimaryWindow, RawHandleWrapper};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::ScenarioFolder;

use crate::StatusLine;
use crate::i18n::Localization;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRequest {
    OpenScenario,
    SaveScenarioAs,
    ExportAlarms,
    /// A recording of the signals, for the recording view (`timeline`).
    OpenRecording,
}

/// Asks for a file dialog.
#[derive(Message, Clone, Copy)]
pub struct OpenDialog(pub FileRequest);

/// A file was chosen: in a dialog, or by a script or a test.
#[derive(Message, Clone, Debug)]
pub struct FileChosen {
    pub request: FileRequest,
    pub path: PathBuf,
}

#[derive(Resource, Default)]
struct PendingDialog(Option<(FileRequest, Task<Option<PathBuf>>)>);

pub struct FileDialogPlugin;

impl Plugin for FileDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<OpenDialog>()
            .add_message::<FileChosen>()
            .init_resource::<PendingDialog>()
            .add_systems(Update, (show_dialogs, finish_dialogs, handle_files).chain());
    }
}

/// The scenario file's extension, after the name the commands use.
const SCENARIO: &str = ".scn.ron";

/// Opens the dialogs that were asked for, on the main thread (Chapter 2).
fn show_dialogs(
    _main_thread: NonSendMarker,
    mut requests: MessageReader<OpenDialog>,
    mut pending: ResMut<PendingDialog>,
    window: Query<&RawHandleWrapper, With<PrimaryWindow>>,
    folder: Option<Res<ScenarioFolder>>,
    localization: Res<Localization>,
) {
    for &OpenDialog(request) in requests.read() {
        if pending.0.is_some() {
            continue;
        }
        let folder = folder
            .as_ref()
            .map_or_else(|| PathBuf::from("scenarios"), |f| f.0.clone());
        let mut dialog = rfd::AsyncFileDialog::new();
        if let Ok(handle) = window.single() {
            // SAFETY: on the main thread, where a window handle may be used.
            let handle = unsafe { handle.get_handle() };
            dialog = dialog.set_parent(&handle);
        }
        let l = |id: &str| localization.text(id);
        let pool = IoTaskPool::get();
        let task = match request {
            FileRequest::OpenScenario => {
                let chosen = dialog
                    .set_title(l("dialog-open-scenario"))
                    .set_directory(&folder)
                    .add_filter(l("filter-scenario"), &["ron"])
                    .pick_file();
                pool.spawn(async move { chosen.await.map(|f| f.path().to_owned()) })
            }
            FileRequest::SaveScenarioAs => {
                let chosen = dialog
                    .set_title(l("dialog-save-scenario"))
                    .set_directory(&folder)
                    .set_file_name(format!("scenario{SCENARIO}"))
                    .save_file();
                pool.spawn(async move { chosen.await.map(|f| f.path().to_owned()) })
            }
            FileRequest::ExportAlarms => {
                let chosen = dialog
                    .set_title(l("dialog-export-alarms"))
                    .add_filter(l("filter-csv"), &["csv"])
                    .set_file_name("alarms.csv")
                    .save_file();
                pool.spawn(async move { chosen.await.map(|f| f.path().to_owned()) })
            }
            FileRequest::OpenRecording => {
                let chosen = dialog
                    .set_title(l("dialog-open-recording"))
                    .add_filter(l("filter-recording"), &["mcap"])
                    .pick_file();
                pool.spawn(async move { chosen.await.map(|f| f.path().to_owned()) })
            }
        };
        pending.0 = Some((request, task));
    }
}

fn finish_dialogs(
    mut pending: ResMut<PendingDialog>,
    mut chosen: MessageWriter<FileChosen>,
) {
    let Some((request, task)) = &mut pending.0 else {
        return;
    };
    let Some(result) = check_ready(task) else {
        return;
    };
    let request = *request;
    pending.0 = None;
    if let Some(path) = result {
        chosen.write(FileChosen { request, path });
    }
}

// ANCHOR: scenario_name
/// The name a command uses for a scenario file, if the file is in the
/// scenario folder: `scenarios/shift-2.scn.ron` is `shift-2`.
pub fn scenario_name(path: &Path, folder: &Path) -> Result<String, String> {
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let parent = path.parent().map(canonical);
    if parent.as_deref() != Some(canonical(folder).as_path()) {
        return Err(format!("{}: not in {}", path.display(), folder.display()));
    }
    let file = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = file.strip_suffix(SCENARIO).unwrap_or(&file);
    let name = name.strip_suffix(".ron").unwrap_or(name);
    if name.is_empty() || name.contains('.') {
        return Err(format!("{file}: not a scenario's name"));
    }
    Ok(name.to_string())
}
// ANCHOR_END: scenario_name

/// What happens to a chosen file does not depend on how it was chosen.
fn handle_files(
    mut chosen: MessageReader<FileChosen>,
    folder: Option<Res<ScenarioFolder>>,
    stations: Query<(&Name, &StationAlarm)>,
    lines: Query<&AlarmLog>,
    mut issue: MessageWriter<Issue>,
    mut status: ResMut<StatusLine>,
) {
    let folder = folder.map_or_else(|| PathBuf::from("scenarios"), |f| f.0.clone());
    for FileChosen { request, path } in chosen.read() {
        match request {
            FileRequest::OpenScenario | FileRequest::SaveScenarioAs => {
                match scenario_name(path, &folder) {
                    Ok(name) if *request == FileRequest::OpenScenario => {
                        issue.write(Issue(TwinCommand::LoadScenario { name }));
                    }
                    Ok(name) => {
                        issue.write(Issue(TwinCommand::SaveScenario { name }));
                    }
                    Err(reason) => status.0 = reason,
                }
            }
            FileRequest::ExportAlarms => {
                let log = lines.iter().next();
                status.0 = match write_alarms(path, &stations, log) {
                    Ok(count) => format!("{count} alarms: {}", path.display()),
                    Err(reason) => reason,
                };
            }
            // The recording view opens it (`timeline`).
            FileRequest::OpenRecording => {}
        }
    }
}

/// The stations' alarms, then the line's log, as CSV.
fn write_alarms(
    path: &Path,
    stations: &Query<(&Name, &StationAlarm)>,
    log: Option<&AlarmLog>,
) -> Result<usize, String> {
    let mut writer = csv::Writer::from_path(path).map_err(|e| e.to_string())?;
    writer
        .write_record(["time_s", "station", "message", "state"])
        .map_err(|e| e.to_string())?;
    let mut count = 0;
    for (name, alarm) in stations {
        let state = match (alarm.acknowledged_by.as_deref(), alarm.cleared) {
            (Some(by), _) => format!("acknowledged by {by}"),
            (None, true) => "cleared".to_string(),
            (None, false) => "active".to_string(),
        };
        writer
            .write_record([
                format!("{:.0}", alarm.raised_s),
                name.to_string(),
                alarm.text.clone(),
                state,
            ])
            .map_err(|e| e.to_string())?;
        count += 1;
    }
    for alarm in log.into_iter().flat_map(|log| &log.recent) {
        writer
            .write_record([
                format!("{:.0}", alarm.at_s),
                alarm.station.clone(),
                alarm.text.clone(),
                "logged".to_string(),
            ])
            .map_err(|e| e.to_string())?;
        count += 1;
    }
    writer.flush().map_err(|e| e.to_string())?;
    Ok(count)
}
