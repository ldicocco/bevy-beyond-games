//! What each view draws (Chapter 2's `views`), from the twin's world. The
//! functions know nothing about tabs: they draw into the `Ui` they are
//! given. They take the world itself, since the inspector's tab needs it.

use bevy::prelude::*;
use bevy_egui::egui;
use egui_plot::{Legend, Line, Plot, PlotPoints};
use egui_table::{CellInfo, Column, HeaderCellInfo, HeaderRow, Table, TableDelegate};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_signals::prelude::{MountedSignals, Quality, Reading, Signal, Value};
use twin2_viz::SelectedStation;
use twin2_viz_extras::prelude::PointerGate;

use crate::i18n::Localization;
use crate::trend::Trend;
use crate::user_role;
use crate::view::View;

/// Draws one view.
pub fn show(view: View, ui: &mut egui::Ui, world: &mut World) {
    match view {
        View::Scene => scene(ui, world),
        View::Stations => stations(ui, world),
        View::Trends => trends(ui, world),
        View::Alarms => alarms(ui, world),
        View::Inspector => crate::inspector::station_tab(world, ui),
        View::Signals => signals(ui, world),
        View::Desk => desk(ui, world),
        View::Recording => crate::timeline::recording_view(ui, world),
        #[cfg(feature = "schematic")]
        View::Schematic => schematic(ui, world),
        #[cfg(not(feature = "schematic"))]
        View::Schematic => {}
        #[cfg(feature = "dev-tools")]
        View::Developer => crate::inspector::developer_tab(world, ui),
        #[cfg(not(feature = "dev-tools"))]
        View::Developer => {}
    }
}

pub fn status_id(status: StationStatus) -> &'static str {
    match status {
        StationStatus::Working => "status-working",
        StationStatus::Starved => "status-starved",
        StationStatus::Blocked => "status-blocked",
        StationStatus::Down => "status-down",
        StationStatus::Maintenance => "status-maintenance",
    }
}

/// The color of a status in tables: Chapter 10's, as in the 3D view.
pub(crate) fn status_color(status: StationStatus) -> egui::Color32 {
    let [r, g, b, _] = twin2_viz_extras::highlight::status_color(status)
        .to_srgba()
        .to_u8_array();
    egui::Color32::from_rgb(r, g, b)
}

/// A run's time as hours, minutes and seconds.
pub fn clock_text(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

// ANCHOR: scene
/// Where the 3D view is, from the last egui pass (Chapter 4's `SceneView`).
#[derive(Resource, Default)]
pub struct SceneTab {
    pub rect: Option<egui::Rect>,
    pub pixels_per_point: f32,
}

/// Claims the rest of the tab for the 3D view. The rectangle senses clicks
/// and drags, so egui treats a press on it as its own, and its response
/// says whether the pointer is the view's: the gate the camera and picking
/// follow.
fn scene(ui: &mut egui::Ui, world: &mut World) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    let mut tab = world.resource_mut::<SceneTab>();
    tab.rect = Some(rect);
    tab.pixels_per_point = ui.ctx().pixels_per_point();
    world.resource_mut::<PointerGate>().open = response.hovered();
}
// ANCHOR_END: scene

// ANCHOR: schematic
/// Where the schematic is, from the last egui pass, and whether the pointer
/// is over it: as the scene's tab, for the schematic's camera.
#[cfg(feature = "schematic")]
#[derive(Resource, Default)]
pub struct SchematicTab {
    pub rect: Option<egui::Rect>,
    pub pixels_per_point: f32,
    pub hovered: bool,
}

/// Claims the rest of the tab for the schematic, as `scene` does for the 3D
/// view.
#[cfg(feature = "schematic")]
fn schematic(ui: &mut egui::Ui, world: &mut World) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    let mut tab = world.resource_mut::<SchematicTab>();
    tab.rect = Some(rect);
    tab.pixels_per_point = ui.ctx().pixels_per_point();
    tab.hovered = response.hovered();
}
// ANCHOR_END: schematic

struct StationRow {
    entity: Entity,
    name: String,
    status: StationStatus,
    utilization: f64,
    oee: f64,
    good: u32,
    scrapped: u32,
    failures: u32,
    alarm: bool,
}

// ANCHOR: station_table
/// The station table: one row per station, in line order. A click selects
/// the station everywhere: in the 3D view, the inspector and the signals.
struct StationTable<'a> {
    rows: Vec<StationRow>,
    localization: &'a Localization,
    selected: Option<Entity>,
    clicked: Option<Entity>,
}

const STATION_COLUMNS: [&str; 7] = [
    "col-station",
    "col-status",
    "col-utilization",
    "col-oee",
    "col-good",
    "col-scrap",
    "col-failures",
];

impl TableDelegate for StationTable<'_> {
    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let id = STATION_COLUMNS[cell.group_index];
        cell_frame().show(ui, |ui| ui.strong(self.localization.text(id)));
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
            0 if row.alarm => egui::RichText::new(format!("{} !", row.name))
                .color(ui.visuals().error_fg_color),
            0 => egui::RichText::new(&row.name),
            1 => egui::RichText::new(l.text(status_id(row.status)))
                .color(status_color(row.status)),
            2 => egui::RichText::new(format!(
                "{} %",
                l.number(100.0 * row.utilization, 1)
            )),
            3 => egui::RichText::new(format!("{} %", l.number(100.0 * row.oee, 1))),
            4 => egui::RichText::new(row.good.to_string()),
            5 => egui::RichText::new(row.scrapped.to_string()),
            _ => egui::RichText::new(row.failures.to_string()),
        };
        cell_frame().show(ui, |ui| ui.label(text));
    }

    fn default_row_height(&self) -> f32 {
        22.0
    }
}
// ANCHOR_END: station_table

fn cell_frame() -> egui::Frame {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 2))
}

fn stations(ui: &mut egui::Ui, world: &mut World) {
    let mut query = world.query::<(
        Entity,
        &Station,
        &Name,
        &StationStatus,
        &StationParams,
        &StationStats,
        Has<StationAlarm>,
    )>();
    let mut rows: Vec<(usize, StationRow)> = query
        .iter(world)
        .map(|(entity, station, name, status, params, stats, alarm)| {
            (
                station.index,
                StationRow {
                    entity,
                    name: name.to_string(),
                    status: *status,
                    utilization: stats.utilization(),
                    oee: stats.oee(params.ideal_cycle_s).overall(),
                    good: stats.good,
                    scrapped: stats.scrapped,
                    failures: stats.failures,
                    alarm,
                },
            )
        })
        .collect();
    rows.sort_by_key(|(index, _)| *index);
    let mut table = StationTable {
        rows: rows.into_iter().map(|(_, row)| row).collect(),
        localization: world.resource::<Localization>(),
        selected: world.resource::<SelectedStation>().0,
        clicked: None,
    };
    ui.style_mut().interaction.selectable_labels = false;
    Table::new()
        .id_salt("stations")
        .num_rows(table.rows.len() as u64)
        .columns(vec![
            Column::new(92.0).resizable(true);
            STATION_COLUMNS.len()
        ])
        .num_sticky_cols(1)
        .headers([HeaderRow::new(22.0)])
        .show(ui, &mut table);
    if let Some(entity) = table.clicked {
        world.resource_mut::<SelectedStation>().0 = Some(entity);
    }
}

// ANCHOR: trends
/// The line's figures over the run, sampled once per simulated minute.
#[derive(Resource)]
pub struct TwinTrends {
    pub run: Option<u32>,
    pub throughput: Trend,
    pub wip: Trend,
    /// Parts on each belt, by the station it feeds.
    pub belts: Vec<(String, Trend)>,
    next_s: f64,
}

/// About two weeks of minutes.
const TREND_CAPACITY: usize = 20_000;

impl Default for TwinTrends {
    fn default() -> Self {
        Self {
            run: None,
            throughput: Trend::with_capacity(TREND_CAPACITY),
            wip: Trend::with_capacity(TREND_CAPACITY),
            belts: Vec::new(),
            next_s: 0.0,
        }
    }
}

/// One sample a simulated minute, in the run's hours; a new run starts
/// over.
pub(crate) fn sample_trends(
    mut trends: ResMut<TwinTrends>,
    line: Single<(&LineRun, &SimClock, &LineKpis)>,
    conveyors: Query<(&Conveyor, &ToStation)>,
    names: Query<&Name>,
) {
    let (run, clock, kpis) = *line;
    if trends.run != Some(run.number) {
        *trends = TwinTrends {
            run: Some(run.number),
            ..default()
        };
    }
    let now = clock.now_s - run.started_at_s;
    if now < trends.next_s {
        return;
    }
    trends.next_s = (now / 60.0).floor() * 60.0 + 60.0;
    let hour = now / 3600.0;
    trends.throughput.push(hour, kpis.throughput_per_hour);
    trends.wip.push(hour, kpis.wip as f64);
    let mut belts: Vec<(String, f64)> = conveyors
        .iter()
        .map(|(conveyor, to)| {
            let name = names.get(to.0).map_or_else(|_| "?".into(), Name::to_string);
            (name, conveyor.load.len() as f64)
        })
        .collect();
    belts.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, load) in belts {
        match trends.belts.iter_mut().find(|(n, _)| *n == name) {
            Some((_, trend)) => trend.push(hour, load),
            None => {
                let mut trend = Trend::with_capacity(TREND_CAPACITY);
                trend.push(hour, load);
                trends.belts.push((name, trend));
            }
        }
    }
}

const SERIES_COLORS: [egui::Color32; 5] = [
    egui::Color32::from_rgb(90, 160, 230),
    egui::Color32::from_rgb(120, 200, 120),
    egui::Color32::from_rgb(230, 180, 80),
    egui::Color32::from_rgb(190, 130, 220),
    egui::Color32::from_rgb(220, 110, 110),
];

/// Chapter 2's linked trend plot, over the run's hours: the whole history
/// in auto-bounds mode, only what is visible once the user zooms.
fn trend_plot(ui: &mut egui::Ui, id: &str, series: &[(&str, &Trend)], height: f32) {
    Plot::new(id)
        .height(height)
        .legend(Legend::default())
        .link_axis("twin-trends", [true, false])
        .link_cursor("twin-trends", [true, false])
        .show(ui, |plot_ui| {
            let bounds = plot_ui.plot_bounds();
            let columns = plot_ui.transform().frame().width().max(1.0) as usize;
            for (i, (name, trend)) in series.iter().enumerate() {
                let (t0, t1) = if plot_ui.auto_bounds().x {
                    trend.span().unwrap_or((0.0, 1.0))
                } else {
                    (bounds.min()[0], bounds.max()[0])
                };
                let points = trend.envelope(t0, t1, columns);
                let color = SERIES_COLORS[i % SERIES_COLORS.len()];
                plot_ui.line(Line::new(*name, PlotPoints::new(points)).color(color));
            }
        });
}

fn trends(ui: &mut egui::Ui, world: &mut World) {
    let trends = world.resource::<TwinTrends>();
    let l = world.resource::<Localization>();
    let height = ((ui.available_height() - 8.0) / 3.0).max(60.0);
    let throughput = l.text("trend-throughput");
    let wip = l.text("trend-wip");
    trend_plot(
        ui,
        "throughput",
        &[(&throughput, &trends.throughput)],
        height,
    );
    trend_plot(ui, "wip", &[(&wip, &trends.wip)], height);
    let belts: Vec<(String, &Trend)> = trends
        .belts
        .iter()
        .map(|(name, trend)| (format!("{} {name}", l.text("trend-belt")), trend))
        .collect();
    let belts: Vec<(&str, &Trend)> =
        belts.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    trend_plot(ui, "belts", &belts, height);
}
// ANCHOR_END: trends

// ANCHOR: alarms
/// The stations' alarms, with a button to acknowledge each, and the line's
/// alarm log below them.
fn alarms(ui: &mut egui::Ui, world: &mut World) {
    let role = user_role(world);
    let mut query = world.query::<(Entity, &Station, &Name, &StationAlarm)>();
    let mut active: Vec<(usize, Entity, String, StationAlarm)> = query
        .iter(world)
        .map(|(e, s, n, a)| (s.index, e, n.to_string(), a.clone()))
        .collect();
    active.sort_by_key(|(index, ..)| *index);
    // Nothing until the plant is loaded and the line exists.
    let mut logs = world.query::<&AlarmLog>();
    let log = logs
        .iter(world)
        .next()
        .map(|log| log.recent.clone())
        .unwrap_or_default();
    let l = world.resource::<Localization>();
    let mut issue = None;
    if active.is_empty() {
        ui.weak(l.text("alarms-none"));
    }
    for (_, station, name, alarm) in &active {
        ui.horizontal(|ui| {
            ui.monospace(clock_text(alarm.raised_s));
            ui.strong(name);
            let state = match (alarm.is_acknowledged(), alarm.cleared) {
                (false, false) => l.text("alarm-active"),
                (false, true) => l.text("alarm-cleared"),
                (true, _) => l.text("alarm-acknowledged"),
            };
            ui.colored_label(ui.visuals().error_fg_color, state);
            ui.label(&alarm.text);
            let can = role >= Role::Operator && !alarm.is_acknowledged();
            let button = egui::Button::new(l.text("alarm-acknowledge"));
            if ui.add_enabled(can, button).clicked() {
                issue = Some(TwinCommand::Acknowledge { station: *station });
            }
        });
    }
    ui.separator();
    ui.strong(l.text("alarms-log"));
    egui_extras::TableBuilder::new(ui)
        .id_salt("alarm_log")
        .striped(true)
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::auto().at_least(64.0))
        .column(egui_extras::Column::remainder().clip(true))
        .header(20.0, |mut header| {
            for id in ["col-time", "col-station", "col-message"] {
                header.col(|ui| {
                    ui.strong(l.text(id));
                });
            }
        })
        .body(|body| {
            body.rows(20.0, log.len(), |mut row| {
                let alarm = &log[row.index()];
                row.col(|ui| {
                    ui.monospace(clock_text(alarm.at_s));
                });
                row.col(|ui| {
                    ui.label(&alarm.station);
                });
                row.col(|ui| {
                    ui.label(&alarm.text);
                });
            });
        });
    if let Some(command) = issue {
        world.write_message(Issue(command));
    }
}
// ANCHOR_END: alarms

// ANCHOR: signals
/// The selected station's sensors and actuators (Volume 2, Chapter 6),
/// with their values and how far they can be trusted.
fn signals(ui: &mut egui::Ui, world: &mut World) {
    let selected = world.resource::<SelectedStation>().0;
    let mounted: Vec<Entity> = selected
        .and_then(|s| world.get::<MountedSignals>(s))
        .map(|m| m.iter().collect())
        .unwrap_or_default();
    let mut rows: Vec<(String, String, Quality)> = mounted
        .iter()
        .filter_map(|e| {
            let signal = world.get::<Signal>(*e)?;
            let reading = world.get::<Reading>(*e)?;
            let value = match reading.value {
                Value::Bool(b) => b.to_string(),
                ref other => format!("{:.2} {}", other.to_f64(), signal.unit),
            };
            Some((signal.tag.clone(), value, reading.quality))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let l = world.resource::<Localization>();
    if selected.is_none() {
        ui.weak(l.text("inspector-none"));
        return;
    }
    egui_extras::TableBuilder::new(ui)
        .id_salt("signals")
        .striped(true)
        .column(egui_extras::Column::auto().at_least(140.0))
        .column(egui_extras::Column::auto().at_least(80.0))
        .column(egui_extras::Column::remainder())
        .header(20.0, |mut header| {
            for id in ["col-tag", "col-value", "col-quality"] {
                header.col(|ui| {
                    ui.strong(l.text(id));
                });
            }
        })
        .body(|body| {
            body.rows(20.0, rows.len(), |mut row| {
                let (tag, value, quality) = &rows[row.index()];
                row.col(|ui| {
                    ui.monospace(tag);
                });
                row.col(|ui| {
                    ui.label(value);
                });
                row.col(|ui| {
                    let text = format!("{quality:?}");
                    match quality.level() {
                        2 => ui.label(text),
                        1 => ui.colored_label(ui.visuals().warn_fg_color, text),
                        _ => ui.colored_label(ui.visuals().error_fg_color, text),
                    };
                });
            });
        });
}
// ANCHOR_END: signals

/// The commands this workbench sent, newest first, and what came of them.
fn desk(ui: &mut egui::Ui, world: &mut World) {
    let desk = world.resource::<Desk>();
    let l = world.resource::<Localization>();
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for entry in desk.entries.iter().rev() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(entry.command.verb());
                    match &entry.state {
                        DeskState::Pending => {
                            ui.weak(l.text("desk-pending"));
                        }
                        DeskState::Applied { after } => {
                            let ms = format!("{:.0} ms", after.as_secs_f64() * 1000.0);
                            ui.weak(format!("{} ({ms})", l.text("desk-applied")));
                        }
                        DeskState::Rejected { reason } => {
                            let text = format!("{}: {reason}", l.text("desk-rejected"));
                            ui.colored_label(ui.visuals().error_fg_color, text);
                        }
                    }
                });
            }
        });
}
