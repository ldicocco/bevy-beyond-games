//! What each view draws. The functions here know nothing about tabs, splits
//! or docking crates: they draw into whatever `Ui` they are given.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::egui;
use egui_plot::{
    GridInput, GridMark, HLine, Legend, Line, Plot, PlotPoints, uniform_grid_spacer,
};
use egui_table::{CellInfo, Column, HeaderCellInfo, HeaderRow, Table, TableDelegate};

use crate::cell::{
    ActivityLog, Alarms, DAY_S, DeviceClock, History, Quantity, Reading, Selected,
    Sensor, Sensors, Station, StationState,
};
use crate::files::{Recording, alarm_message};
use crate::i18n::Localization;
use crate::scene::{SceneTab, state_color};
use crate::view::View;

// ANCHOR: view_data
/// Everything the views read and write, borrowed for one egui pass. A
/// `SystemParam` bundles it, so a system takes all of it with one parameter.
#[derive(SystemParam)]
pub struct ViewData<'w, 's> {
    pub localization: Res<'w, Localization>,
    pub clock: Res<'w, DeviceClock>,
    pub selected: ResMut<'w, Selected>,
    pub scene: ResMut<'w, SceneTab>,
    pub alarms: Res<'w, Alarms>,
    pub log: ResMut<'w, ActivityLog>,
    pub recording: Option<Res<'w, Recording>>,
    pub stations: Query<
        'w,
        's,
        (
            Entity,
            &'static Station,
            &'static StationState,
            &'static Sensors,
        ),
    >,
    pub sensors: Query<'w, 's, (&'static Sensor, &'static Reading, &'static History)>,
    /// Whether the trends show live data or the recording.
    pub show_recording: Local<'s, bool>,
}

/// Draws one view.
pub fn show(view: View, ui: &mut egui::Ui, data: &mut ViewData) {
    match view {
        View::Scene => data.scene.show(ui),
        View::Stations => stations(ui, data),
        View::Trends => trends(ui, data),
        View::Alarms => alarms(ui, data),
        View::Log => log(ui, data),
    }
}
// ANCHOR_END: view_data

/// Device time as a time of day.
pub fn clock_text(t: f64, seconds: bool) -> String {
    let s = t.rem_euclid(DAY_S) as u64;
    if seconds {
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 3600, s / 60 % 60)
    }
}

/// The id of a station state's name in the translation files.
pub fn state_id(state: StationState) -> &'static str {
    match state {
        StationState::Running => "state-running",
        StationState::Starved => "state-starved",
        StationState::Blocked => "state-blocked",
        StationState::Down => "state-down",
    }
}

/// One row of the station table, fetched before the table is drawn.
struct StationRow {
    entity: Entity,
    label: String,
    state: StationState,
    /// Temperature and vibration: value and limit.
    readings: [Option<(f64, f64, &'static str)>; 2],
}

// ANCHOR: station_table
/// The station table: two header rows, the upper one grouping the columns
/// of each sensor, and a sticky first column with the station.
struct StationTable<'a> {
    rows: Vec<StationRow>,
    localization: &'a Localization,
    selected: Option<Entity>,
    clicked: Option<Entity>,
}

impl TableDelegate for StationTable<'_> {
    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let id = match (cell.row_nr, cell.group_index) {
            (0, 0) => "",
            (0, 1) => "col-temperature",
            (0, 2) => "col-vibration",
            (_, 0) => "col-station",
            (_, 1) => "col-state",
            (_, column) if column % 2 == 0 => "col-value",
            _ => "col-limit",
        };
        if !id.is_empty() {
            cell_frame().show(ui, |ui| ui.strong(self.localization.text(id)));
        }
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row_nr: u64) {
        let row = &self.rows[row_nr as usize];
        if Some(row.entity) == self.selected {
            ui.painter().rect_filled(
                ui.max_rect(),
                0.0,
                ui.visuals().selection.bg_fill,
            );
        }
        // The whole row is one click target. It is registered before the
        // cells, whose labels are not interactive, so it gets the click.
        let click =
            ui.interact(ui.max_rect(), ui.id().with("click"), egui::Sense::click());
        if click.clicked() {
            self.clicked = Some(row.entity);
        }
    }

    fn cell_ui(&mut self, ui: &mut egui::Ui, cell: &CellInfo) {
        let row = &self.rows[cell.row_nr as usize];
        let l = self.localization;
        let text = match cell.col_nr {
            0 => egui::RichText::new(&row.label),
            1 => {
                let [r, g, b, _] = state_color(row.state).to_srgba().to_u8_array();
                egui::RichText::new(l.text(state_id(row.state)))
                    .color(egui::Color32::from_rgb(r, g, b))
            }
            column => {
                let sensor = row.readings[(column - 2) / 2];
                match (sensor, column % 2 == 0) {
                    (Some((value, limit, unit)), true) => {
                        let text = egui::RichText::new(format!(
                            "{} {unit}",
                            l.number(value, 1)
                        ));
                        if value > limit {
                            text.color(ui.visuals().error_fg_color)
                        } else {
                            text
                        }
                    }
                    (Some((_, limit, unit)), false) => {
                        egui::RichText::new(format!("{} {unit}", l.number(limit, 1)))
                            .weak()
                    }
                    (None, _) => egui::RichText::new("-"),
                }
            }
        };
        cell_frame().show(ui, |ui| ui.label(text));
    }

    fn default_row_height(&self) -> f32 {
        22.0
    }
}
// ANCHOR_END: station_table

/// egui_table adds no margins of its own.
fn cell_frame() -> egui::Frame {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 2))
}

fn stations(ui: &mut egui::Ui, data: &mut ViewData) {
    let mut rows: Vec<StationRow> = data
        .stations
        .iter()
        .map(|(entity, station, state, sensors)| {
            let mut readings = [None, None];
            for (sensor, reading, _) in
                sensors.iter().filter_map(|e| data.sensors.get(e).ok())
            {
                let slot = match sensor.quantity {
                    Quantity::Temperature => 0,
                    Quantity::Vibration => 1,
                };
                readings[slot] = Some((reading.value, sensor.high_limit, sensor.unit));
            }
            StationRow {
                entity,
                label: format!("{} {}", station.code, station.name),
                state: *state,
                readings,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));

    let mut table = StationTable {
        rows,
        localization: &data.localization,
        selected: data.selected.0,
        clicked: None,
    };
    ui.style_mut().interaction.selectable_labels = false;
    // ANCHOR: table_show
    Table::new()
        .id_salt("stations")
        .num_rows(table.rows.len() as u64)
        .columns(vec![Column::new(110.0).resizable(true); 6])
        .num_sticky_cols(1)
        .headers([
            HeaderRow {
                height: 22.0,
                groups: vec![0..2, 2..4, 4..6],
            },
            HeaderRow::new(22.0),
        ])
        .show(ui, &mut table);
    // ANCHOR_END: table_show
    if let Some(entity) = table.clicked {
        data.selected.0 = Some(entity);
    }
}

const SERIES_COLORS: [egui::Color32; 4] = [
    egui::Color32::from_rgb(90, 160, 230),
    egui::Color32::from_rgb(120, 200, 120),
    egui::Color32::from_rgb(230, 180, 80),
    egui::Color32::from_rgb(190, 130, 220),
];

/// Grid lines on a time axis at whole seconds, minutes and hours, rather
/// than at powers of ten of seconds.
fn time_grid(input: GridInput) -> [f64; 3] {
    const STEPS: [f64; 13] = [
        1.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0, 1800.0, 3600.0, 10_800.0, 21_600.0,
        43_200.0, DAY_S,
    ];
    let i = STEPS
        .iter()
        .position(|&step| step >= input.base_step_size)
        .unwrap_or(STEPS.len() - 1);
    let at = |k: usize| STEPS[(i + k).min(STEPS.len() - 1)];
    [at(0), at(1), at(2)]
}

// ANCHOR: trend_plot
/// One linked trend plot. In auto-bounds mode the plot shows the whole
/// history; once the user zooms or pans, only what is visible is reduced.
/// Returns the number of points handed to egui.
fn trend_plot(
    ui: &mut egui::Ui,
    id: &str,
    series: &[(&str, &crate::trend::Trend)],
    limit: Option<(&str, f64)>,
    height: f32,
    time_of_day: bool,
) -> usize {
    let mut drawn = 0;
    let mut plot = Plot::new(id)
        .height(height)
        .legend(Legend::default())
        .link_axis("trends", [true, false])
        .link_cursor("trends", [true, false]);
    if time_of_day {
        plot = plot
            .x_grid_spacer(uniform_grid_spacer(time_grid))
            .x_axis_formatter(|mark: GridMark, range| {
                clock_text(mark.value, range.end() - range.start() < 600.0)
            });
    }
    plot.show(ui, |plot_ui| {
        let bounds = plot_ui.plot_bounds();
        let columns = plot_ui.transform().frame().width().max(1.0) as usize;
        for (i, (name, trend)) in series.iter().enumerate() {
            let (t0, t1) = if plot_ui.auto_bounds().x {
                trend.span().unwrap_or((0.0, 1.0))
            } else {
                (bounds.min()[0], bounds.max()[0])
            };
            let points = trend.envelope(t0, t1, columns);
            drawn += points.len();
            let color = SERIES_COLORS[i % SERIES_COLORS.len()];
            plot_ui.line(Line::new(*name, PlotPoints::new(points)).color(color));
        }
        if let Some((name, limit)) = limit {
            plot_ui.hline(
                HLine::new(name, limit).color(egui::Color32::from_rgb(200, 60, 50)),
            );
        }
    });
    drawn
}
// ANCHOR_END: trend_plot

fn trends(ui: &mut egui::Ui, data: &mut ViewData) {
    let l = &data.localization;
    ui.horizontal(|ui| {
        ui.label(l.text("trends-source"));
        ui.selectable_value(&mut *data.show_recording, false, l.text("trends-live"));
        if let Some(recording) = &data.recording {
            ui.selectable_value(&mut *data.show_recording, true, &recording.name);
        }
    });
    let footer = 20.0;
    if *data.show_recording
        && let Some(recording) = &data.recording
    {
        let series: Vec<(&str, &crate::trend::Trend)> = recording
            .series
            .iter()
            .map(|(n, t)| (n.as_str(), t))
            .collect();
        let height = (ui.available_height() - footer).max(60.0);
        trend_plot(ui, "recording", &series, None, height, false);
        return;
    }
    let Some(sensors) = data
        .selected
        .0
        .and_then(|e| data.stations.get(e).ok())
        .map(|s| s.3)
    else {
        ui.label(l.text("trends-none"));
        return;
    };
    let mut samples = 0;
    let mut drawn = 0;
    let sensors: Vec<_> = sensors
        .iter()
        .filter_map(|e| data.sensors.get(e).ok())
        .collect();
    let height = ((ui.available_height() - footer) / sensors.len().max(1) as f32 - 4.0)
        .max(60.0);
    let limit_name = l.text("col-limit");
    for (sensor, _, history) in sensors {
        let name = format!("{} ({})", sensor.tag, sensor.unit);
        let limit = Some((limit_name.as_str(), sensor.high_limit));
        drawn +=
            trend_plot(ui, &sensor.tag, &[(&name, &history.0)], limit, height, true);
        samples += history.0.len();
    }
    let mut args = fluent_bundle::FluentArgs::new();
    args.set("samples", samples);
    args.set("drawn", drawn);
    ui.weak(l.text_with("trends-samples", &args));
}

// ANCHOR: alarm_list
/// The alarm list, newest first: a small table, so `egui_extras`'s
/// `TableBuilder` is enough. It lays out only the rows that are visible.
fn alarms(ui: &mut egui::Ui, data: &mut ViewData) {
    let l = &data.localization;
    let alarms = &data.alarms.0;
    egui_extras::TableBuilder::new(ui)
        .id_salt("alarms")
        .striped(true)
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::remainder().clip(true))
        .header(20.0, |mut header| {
            for id in ["col-time", "col-source", "col-state", "col-message"] {
                header.col(|ui| {
                    ui.strong(l.text(id));
                });
            }
        })
        .body(|body| {
            body.rows(20.0, alarms.len(), |mut row| {
                let alarm = &alarms[alarms.len() - 1 - row.index()];
                row.col(|ui| {
                    ui.monospace(clock_text(alarm.at_s, true));
                });
                row.col(|ui| {
                    ui.label(&alarm.source);
                });
                row.col(|ui| {
                    if alarm.active {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            l.text("alarm-active"),
                        );
                    } else {
                        ui.weak(l.text("alarm-cleared"));
                    }
                });
                row.col(|ui| {
                    ui.label(alarm_message(alarm, l));
                });
            });
        });
}
// ANCHOR_END: alarm_list

fn log(ui: &mut egui::Ui, data: &mut ViewData) {
    let l = &data.localization;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for entry in &data.log.0 {
                let text = l.text_with(entry.id, &l.args(&entry.args));
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(clock_text(entry.at_s, true));
                    ui.label(text);
                });
            }
        });
}
