//! The recording view: a recording of the twin's signals (Volume 2, Chapter
//! 17) on a timeline, with the moments where stations broke down, and the
//! line as its sensors saw it at any moment (Chapter 16).
//!
//! A recording holds the plant's signals, not the model: every sample of
//! every sensor and actuator, the changes of their quality, the actuators'
//! commands and the links. So this view reads the file, as that chapter's
//! replay panel does, and leaves the live twin alone: the other views keep
//! showing the line as it runs now. At its cursor, the view shows what the
//! sensors said then, station by station; a click on a station selects it
//! in the live twin too, since it is the same station.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;
use egui_plot::{Corner, Legend, Line, LineStyle, Plot, PlotPoints, VLine};
use twin2_core::prelude::*;
use twin2_core::signals::suffix;
use twin2_recording::prelude::*;
use twin2_signals::prelude::{Cause, Quality, RecordedSample};
use twin2_viz::SelectedStation;

use crate::StatusLine;
use crate::files::{FileChosen, FileRequest};
use crate::i18n::Localization;
use crate::view::View;
use crate::views::{clock_text, status_color, status_id};

// ANCHOR: timeline
/// An open recording, its moments, and where the cursor stands.
#[derive(Resource)]
pub struct RecordingTimeline {
    pub recording: McapRecording,
    /// The file's name, for the view's title.
    pub name: String,
    /// The stations in the recording: the equipment with a `busy` sensor.
    pub stations: Vec<String>,
    /// The moments worth a jump, in the recording's time.
    pub marks: Vec<Mark>,
    /// Good parts out of the last station, for the overview.
    pub output: Vec<[f64; 2]>,
    /// The cursor, in the recording's time: seconds since its start.
    pub cursor_s: f64,
    /// Every signal's last sample before the cursor, by tag.
    pub state: BTreeMap<String, RecordedSample>,
    pub playing: bool,
    /// Recorded seconds per real second while playing.
    pub speed: f64,
    /// What the last move of the cursor cost.
    pub last_move: Option<Move>,
}

/// A moment in the recording: a station broke down, went into maintenance,
/// or one of its signals lost its quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at_s: f64,
    pub station: String,
    pub kind: MarkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Breakdown,
    Maintenance,
    BadSignal,
}

/// How the cursor got where it is, and what that cost.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    /// A step reads the samples between the old and the new cursor; a jump
    /// reads the state of every signal at the new one.
    pub jump: bool,
    pub samples: usize,
    pub took: Duration,
}
// ANCHOR_END: timeline

/// A move forward by less than this is a step; anything else is a jump.
pub const STEP_LIMIT_S: f64 = 600.0;

impl RecordingTimeline {
    // ANCHOR: open
    /// Opens a recording made by Volume 2's recorder and finds its moments:
    /// the rising edges of the stations' `fault` and `maintenance` sensors,
    /// and every signal that turned uncertain or bad after its first value.
    pub fn open(path: &Path) -> Result<Self, String> {
        let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let recording = McapRecording::open(path).map_err(|e| failed(&e))?;
        let mut stations: Vec<String> = Vec::new();
        let mut station_of = HashMap::new();
        for row in recording.tag_rows() {
            // Belts carry signals too; stations are what can be busy.
            let busy = format!("{}.{}", station_prefix(&row.station), suffix::BUSY);
            if row.tag == busy && !stations.contains(&row.station) {
                stations.push(row.station.clone());
            }
            station_of.insert(row.tag.clone(), row.station.clone());
        }
        let start = recording.start_s();
        let tags = |end: &str| -> Vec<String> {
            let tags = stations
                .iter()
                .map(|s| format!("{}.{end}", station_prefix(s)));
            tags.filter(|tag| recording.signal(tag).is_some()).collect()
        };
        let mut marks = Vec::new();
        for (end, kind) in [
            (suffix::FAULT, MarkKind::Breakdown),
            (suffix::MAINTENANCE, MarkKind::Maintenance),
        ] {
            let selection = Selection::all().tags(tags(end));
            let samples = recording.samples(&selection).map_err(|e| failed(&e))?;
            let mut on: HashMap<&str, bool> = HashMap::new();
            for sample in &samples {
                let now = sample.value.as_bool() == Some(true);
                let was = on.insert(&sample.tag, now).unwrap_or(false);
                if now && !was {
                    marks.push(Mark {
                        at_s: sample.arrived_s - start,
                        station: station_of
                            .get(&sample.tag)
                            .cloned()
                            .unwrap_or_default(),
                        kind,
                    });
                }
            }
        }
        let events = recording.quality_events(&Selection::all());
        for event in events.map_err(|e| failed(&e))? {
            if event.from != Quality::Bad(Cause::NoValue) && !event.to.is_good() {
                marks.push(Mark {
                    at_s: event.at_s - start,
                    station: station_of.get(&event.tag).cloned().unwrap_or_default(),
                    kind: MarkKind::BadSignal,
                });
            }
        }
        marks.sort_by(|a, b| a.at_s.total_cmp(&b.at_s));
        let name = path
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let mut timeline = Self {
            recording,
            name,
            stations,
            marks,
            output: Vec::new(),
            cursor_s: 0.0,
            state: BTreeMap::new(),
            playing: false,
            speed: 60.0,
            last_move: None,
        };
        timeline.order_like(&[]).map_err(|e| failed(&e))?;
        Ok(timeline)
    }
    // ANCHOR_END: open

    /// Puts the stations in the line's order, which the tag map does not
    /// keep: the live twin's, for those it has, the others after them. The
    /// overview then shows the good parts of the last one, the line's output.
    pub fn order_like(&mut self, line: &[String]) -> Result<(), RecordingError> {
        let place = |s: &String| line.iter().position(|n| n == s).unwrap_or(usize::MAX);
        self.stations.sort_by_key(place);
        let start = self.recording.start_s();
        self.output = match self.stations.last() {
            Some(last) => {
                let tag = format!("{}.{}", station_prefix(last), suffix::GOOD_COUNT);
                let samples = self.recording.samples(&Selection::all().tags([tag]))?;
                let point = |s: &RecordedSample| {
                    [(s.arrived_s - start) / 3600.0, s.value.to_f64()]
                };
                samples.iter().map(point).collect()
            }
            None => Vec::new(),
        };
        Ok(())
    }

    /// The recording's length in seconds.
    pub fn length_s(&self) -> f64 {
        self.recording.end_s() - self.recording.start_s()
    }

    // ANCHOR: seek
    /// Moves the cursor. A short move forward reads only the samples in
    /// between, as playing does; a move back, or far ahead, asks the file
    /// for the state of every signal at the new cursor: one read backwards
    /// through the index per signal, which stops at its last sample.
    pub fn seek(&mut self, to_s: f64) -> Result<Move, RecordingError> {
        let to_s = to_s.clamp(0.0, self.length_s());
        let start = self.recording.start_s();
        let started = Instant::now();
        let ahead = to_s - self.cursor_s;
        let jump = !(0.0..STEP_LIMIT_S).contains(&ahead) || self.state.is_empty();
        let samples = if jump {
            let state = self.recording.state_at(start + to_s, &Selection::all())?;
            self.state.clear();
            state
        } else {
            let between = Selection::between(start + self.cursor_s, start + to_s);
            self.recording.samples(&between)?
        };
        let count = samples.len();
        for sample in samples {
            self.state.insert(sample.tag.clone(), sample);
        }
        self.cursor_s = to_s;
        let moved = Move {
            jump,
            samples: count,
            took: started.elapsed(),
        };
        self.last_move = Some(moved);
        Ok(moved)
    }
    // ANCHOR_END: seek

    /// The first mark of `kind` after the cursor, or before it.
    pub fn next_mark(&self, kind: MarkKind, forward: bool) -> Option<&Mark> {
        let mut marks = self.marks.iter().filter(|m| m.kind == kind);
        // A jump lands just after its mark, so that the mark's sample is in.
        if forward {
            marks.find(|m| m.at_s > self.cursor_s - LAND_AFTER_S + 1e-6)
        } else {
            marks.rfind(|m| m.at_s < self.cursor_s - LAND_AFTER_S - 1e-6)
        }
    }

    // ANCHOR: station_at
    /// A station as its sensors saw it at the cursor: its status, by the
    /// model's names, and its good parts.
    pub fn station_at(&self, station: &str) -> (StationStatus, u64) {
        let prefix = station_prefix(station);
        let sample = |end: &str| self.state.get(&format!("{prefix}.{end}"));
        let on = |end: &str| sample(end).and_then(|s| s.value.as_bool()) == Some(true);
        let status = if on(suffix::FAULT) {
            StationStatus::Down
        } else if on(suffix::MAINTENANCE) {
            StationStatus::Maintenance
        } else if on(suffix::BLOCKED) {
            StationStatus::Blocked
        } else if on(suffix::BUSY) {
            StationStatus::Working
        } else {
            StationStatus::Starved
        };
        let good = sample(suffix::GOOD_COUNT).map_or(0.0, |s| s.value.to_f64());
        (status, good as u64)
    }
    // ANCHOR_END: station_at
}

/// Where a jump to a mark lands: one step of the discrete mode after it.
pub const LAND_AFTER_S: f64 = 0.5;

/// Where the cursor of a recording opened by a script starts, if not at
/// the beginning (the engineering tool's `--recording-at`).
#[derive(Resource, Default)]
pub struct RecordingStart(pub Option<f64>);

/// A view the workbench brings to the front in its next pass.
#[derive(Resource, Default)]
pub struct Reveal(pub Option<View>);

pub struct TimelinePlugin;

impl Plugin for TimelinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RecordingStart>()
            .init_resource::<Reveal>()
            .add_systems(Update, (open_recordings, order_by_line, play).chain());
    }
}

// ANCHOR: open_recordings
/// A recording chosen in the File menu's dialog, or by a script, opens in
/// the recording view, which comes to the front.
fn open_recordings(
    mut chosen: MessageReader<FileChosen>,
    mut start: ResMut<RecordingStart>,
    mut reveal: ResMut<Reveal>,
    mut status: ResMut<StatusLine>,
    mut commands: Commands,
) {
    for FileChosen { request, path } in chosen.read() {
        if *request != FileRequest::OpenRecording {
            continue;
        }
        match RecordingTimeline::open(path) {
            Ok(mut timeline) => {
                let at = start.0.take().unwrap_or(0.0);
                if let Err(error) = timeline.seek(at) {
                    status.0 = format!("{}: {error}", path.display());
                    continue;
                }
                let breakdowns = (timeline.marks.iter())
                    .filter(|m| m.kind == MarkKind::Breakdown)
                    .count();
                status.0 = format!(
                    "{}: {} signals, {}, {breakdowns} breakdowns",
                    timeline.name,
                    timeline.recording.signals().len(),
                    clock_text(timeline.length_s())
                );
                commands.insert_resource(timeline);
                reveal.0 = Some(View::Recording);
            }
            Err(error) => status.0 = error,
        }
    }
}
// ANCHOR_END: open_recordings

/// The recording's stations follow the live line's order: when a recording
/// opens, and when the line is built, which may be later, while the plant
/// loads.
fn order_by_line(
    timeline: Option<ResMut<RecordingTimeline>>,
    stations: Query<(&Station, &Name)>,
    built: Query<(), Added<Station>>,
) {
    let Some(mut timeline) = timeline else {
        return;
    };
    if !timeline.is_added() && built.is_empty() {
        return;
    }
    let mut line: Vec<(usize, String)> = stations
        .iter()
        .map(|(s, n)| (s.index, n.to_string()))
        .collect();
    line.sort();
    let names: Vec<String> = line.into_iter().map(|(_, name)| name).collect();
    if let Err(error) = timeline.order_like(&names) {
        warn!("recording: {error}");
    }
}

/// Playing moves the cursor forward in steps, one per frame.
fn play(time: Res<Time<Real>>, timeline: Option<ResMut<RecordingTimeline>>) {
    let Some(mut timeline) = timeline else {
        return;
    };
    if !timeline.playing {
        return;
    }
    let to_s = timeline.cursor_s + time.delta_secs_f64() * timeline.speed;
    if to_s >= timeline.length_s() {
        timeline.playing = false;
    }
    if let Err(error) = timeline.seek(to_s) {
        warn!("recording: {error}");
        timeline.playing = false;
    }
}

const BREAKDOWN: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);
const MAINTENANCE: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD_SIGNAL: egui::Color32 = egui::Color32::from_rgb(190, 130, 220);
const CURSOR: egui::Color32 = egui::Color32::from_rgb(120, 170, 255);
const OUTPUT: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);

/// What the user asked for in one pass, carried out after it.
#[derive(Default)]
struct Asked {
    seek_to: Option<f64>,
    toggle_play: bool,
    speed: Option<f64>,
    select: Option<String>,
}

// ANCHOR: view
/// The recording view: controls, the overview with the moments, then the
/// stations and the selected station's signals at the cursor.
pub fn recording_view(ui: &mut egui::Ui, world: &mut World) {
    let Some(mut timeline) = world.remove_resource::<RecordingTimeline>() else {
        let l = world.resource::<Localization>();
        ui.weak(l.text("recording-none"));
        return;
    };
    let selected = world.resource::<SelectedStation>().0;
    let selected = selected.and_then(|e| world.get::<Name>(e).map(ToString::to_string));
    let mut asked = Asked::default();
    let l = world.resource::<Localization>();
    controls(ui, l, &timeline, &mut asked);
    overview(ui, &timeline, &mut asked);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.columns(2, |columns| {
                let selected = selected.as_deref();
                stations_at(&mut columns[0], l, &timeline, selected, &mut asked);
                signals_at(&mut columns[1], l, &timeline, selected);
            });
        });
    if asked.toggle_play {
        timeline.playing.toggle();
    }
    if let Some(speed) = asked.speed {
        timeline.speed = speed;
    }
    if let Some(to_s) = asked.seek_to {
        timeline.playing = false;
        if let Err(error) = timeline.seek(to_s) {
            world.resource_mut::<StatusLine>().0 =
                format!("{}: {error}", timeline.name);
        }
    }
    world.insert_resource(timeline);
    // The same station in the live twin.
    if let Some(name) = asked.select {
        let mut stations = world.query_filtered::<(Entity, &Name), With<Station>>();
        let found = stations.iter(world).find(|(_, n)| n.as_str() == name);
        if let Some((entity, _)) = found {
            world.resource_mut::<SelectedStation>().0 = Some(entity);
        }
    }
}
// ANCHOR_END: view

fn controls(
    ui: &mut egui::Ui,
    l: &Localization,
    timeline: &RecordingTimeline,
    asked: &mut Asked,
) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(&timeline.name);
        ui.monospace(format!(
            "{} / {}",
            clock_text(timeline.cursor_s),
            clock_text(timeline.length_s())
        ));
        let play = if timeline.playing {
            l.text("recording-pause")
        } else {
            l.text("recording-play")
        };
        if ui.button(play).clicked() {
            asked.toggle_play = true;
        }
        for speed in [60.0, 600.0, 3600.0] {
            let current = (timeline.speed - speed).abs() < 1e-9;
            if ui.selectable_label(current, format!("{speed}x")).clicked() {
                asked.speed = Some(speed);
            }
        }
        ui.separator();
        let back = timeline.next_mark(MarkKind::Breakdown, false);
        let ahead = timeline.next_mark(MarkKind::Breakdown, true);
        let jump = |ui: &mut egui::Ui, id: &str, mark: Option<&Mark>| {
            let button = egui::Button::new(l.text(id));
            ui.add_enabled(mark.is_some(), button).clicked()
        };
        if jump(ui, "recording-previous", back) {
            asked.seek_to = back.map(|m| m.at_s + LAND_AFTER_S);
        }
        if jump(ui, "recording-next", ahead) {
            asked.seek_to = ahead.map(|m| m.at_s + LAND_AFTER_S);
        }
        if let Some(moved) = timeline.last_move {
            let how = if moved.jump {
                l.text("recording-jump")
            } else {
                l.text("recording-step")
            };
            ui.weak(format!(
                "{how}: {} {}, {:.1} ms",
                moved.samples,
                l.text("recording-samples"),
                moved.took.as_secs_f64() * 1000.0
            ));
        }
    });
}

/// The whole recording: the line's output, the moments, and the cursor; a
/// click jumps there.
fn overview(ui: &mut egui::Ui, timeline: &RecordingTimeline, asked: &mut Asked) {
    let response = Plot::new("timeline_overview")
        .height(90.0)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .show_y(false)
        .legend(Legend::default().position(Corner::LeftTop))
        .show(ui, |plot| {
            let output = PlotPoints::from(timeline.output.clone());
            plot.line(Line::new("good parts", output).color(OUTPUT));
            for mark in &timeline.marks {
                let (name, color) = match mark.kind {
                    MarkKind::Breakdown => ("breakdowns", BREAKDOWN),
                    MarkKind::Maintenance => ("maintenance", MAINTENANCE),
                    MarkKind::BadSignal => ("bad signals", BAD_SIGNAL),
                };
                plot.vline(
                    VLine::new(name, mark.at_s / 3600.0)
                        .color(color)
                        .style(LineStyle::dotted_dense()),
                );
            }
            let now = timeline.cursor_s / 3600.0;
            plot.vline(VLine::new("cursor", now).color(CURSOR).width(2.0));
            plot.pointer_coordinate()
        });
    if response.response.clicked()
        && let Some(point) = response.inner
    {
        asked.seek_to = Some(point.x * 3600.0);
    }
}

/// The stations at the cursor: status, good parts, and whether a breakdown
/// is in progress. A click selects the station, here and in the twin.
fn stations_at(
    ui: &mut egui::Ui,
    l: &Localization,
    timeline: &RecordingTimeline,
    selected: Option<&str>,
    asked: &mut Asked,
) {
    egui::Grid::new("recorded-stations")
        .striped(true)
        .num_columns(3)
        .show(ui, |ui| {
            for id in ["col-station", "col-status", "col-good"] {
                ui.strong(l.text(id));
            }
            ui.end_row();
            for station in &timeline.stations {
                let (status, good) = timeline.station_at(station);
                let mine = selected == Some(station.as_str());
                if ui.selectable_label(mine, station).clicked() {
                    asked.select = Some(station.clone());
                }
                let text = egui::RichText::new(l.text(status_id(status)));
                ui.label(text.color(status_color(status)));
                ui.label(good.to_string());
                ui.end_row();
            }
        });
}

/// The selected station's signals at the cursor, with their quality.
fn signals_at(
    ui: &mut egui::Ui,
    l: &Localization,
    timeline: &RecordingTimeline,
    selected: Option<&str>,
) {
    let Some(station) = selected else {
        ui.weak(l.text("inspector-none"));
        return;
    };
    let prefix = format!("{}.", station_prefix(station));
    egui::Grid::new("recorded-signals")
        .striped(true)
        .num_columns(3)
        .show(ui, |ui| {
            for id in ["col-tag", "col-value", "col-quality"] {
                ui.strong(l.text(id));
            }
            ui.end_row();
            let rows = timeline.state.range(prefix.clone()..);
            for (tag, sample) in rows.take_while(|(tag, _)| tag.starts_with(&prefix)) {
                ui.monospace(tag);
                ui.label(match sample.value.as_bool() {
                    Some(on) => on.to_string(),
                    None => format!("{:.2}", sample.value.to_f64()),
                });
                let text = format!("{:?}", sample.quality);
                match sample.quality.level() {
                    2 => ui.label(text),
                    1 => ui.colored_label(ui.visuals().warn_fg_color, text),
                    _ => ui.colored_label(ui.visuals().error_fg_color, text),
                };
                ui.end_row();
            }
        });
}
