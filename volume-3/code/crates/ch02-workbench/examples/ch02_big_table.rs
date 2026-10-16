// harness: window frame=200
//! Ten thousand sensor entities in an `egui_table`, sorted by any column.
//!
//! The table asks its delegate to `prepare` the rows it is about to draw,
//! so only the visible rows are fetched from the query, whatever the number
//! of entities. The sorted order is kept in a resource and rebuilt when the
//! sort column changes, and at most twice a second when the values it sorts
//! by changed. The line above the table shows how many rows were fetched,
//! what the last sort cost, and the frame time.
//!
//! Controls: click a column header to sort by it, click again to reverse;
//! scroll the table; drag a column border to resize it.
//!
//! Run with: `cargo run -p ch02-workbench --example ch02_big_table`

use std::time::Instant;

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use chacha20::ChaCha8Rng;
use egui_table::{
    CellInfo, Column, HeaderCellInfo, PrefetchInfo, Table, TableDelegate,
};
use rand::{RngExt, SeedableRng};

const SENSORS: usize = 10_000;
const AREAS: [(&str, &str, f64); 5] = [
    ("Press shop", "bar", 180.0),
    ("Body shop", "°C", 45.0),
    ("Paint shop", "°C", 60.0),
    ("Assembly", "Nm", 25.0),
    ("Utilities", "kW", 300.0),
];

#[derive(Component)]
struct Signal {
    tag: String,
    area: &'static str,
    unit: &'static str,
}

/// The latest value and its device time.
#[derive(Component)]
struct Value {
    value: f64,
    at_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortColumn {
    Tag,
    Area,
    Value,
    Unit,
    Updated,
}

const COLUMNS: [(SortColumn, &str); 5] = [
    (SortColumn::Tag, "Tag"),
    (SortColumn::Area, "Area"),
    (SortColumn::Value, "Value"),
    (SortColumn::Unit, "Unit"),
    (SortColumn::Updated, "Updated"),
];

// ANCHOR: order
/// The rows in display order. Sorting ten thousand entities takes about a
/// millisecond: cheap once, wasteful in every frame, and confusing when rows
/// jump under the user's pointer at frame rate.
#[derive(Resource)]
struct Order {
    column: SortColumn,
    ascending: bool,
    entities: Vec<Entity>,
    /// Set when the column or the direction changed.
    stale: bool,
    sorted_at_s: f64,
    sort_ms: f64,
}
// ANCHOR_END: order

/// The random stream of the simulated updates, and every sensor entity.
#[derive(Resource)]
struct Updates {
    rng: ChaCha8Rng,
    sensors: Vec<Entity>,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Ten thousand sensors".into(),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((EguiPlugin::default(), FrameTimeDiagnosticsPlugin::default()))
        .insert_resource(Order {
            column: SortColumn::Updated,
            ascending: false,
            entities: Vec::new(),
            stale: true,
            sorted_at_s: 0.0,
            sort_ms: 0.0,
        })
        .insert_resource(Updates {
            rng: ChaCha8Rng::seed_from_u64(7),
            sensors: Vec::new(),
        })
        .add_systems(Startup, spawn_sensors)
        .add_systems(Update, (update_values, sort_rows).chain())
        .add_systems(EguiPrimaryContextPass, table_ui)
        .run();
}

fn spawn_sensors(mut commands: Commands, mut updates: ResMut<Updates>) {
    commands.spawn(Camera2d);
    for i in 0..SENSORS {
        let (area, unit, scale) = AREAS[i % AREAS.len()];
        let value = scale * updates.rng.random_range(0.2..1.0);
        let entity = commands.spawn((
            Signal {
                tag: format!("{}-{:05}", &area[..1], i),
                area,
                unit,
            },
            Value { value, at_s: 0.0 },
        ));
        updates.sensors.push(entity.id());
    }
}

/// About two percent of the sensors report a new value in every frame, each
/// stamped by its device at some moment since the last frame.
fn update_values(
    time: Res<Time>,
    mut updates: ResMut<Updates>,
    mut values: Query<&mut Value>,
) {
    let now = time.elapsed_secs_f64();
    let frame = time.delta_secs_f64().max(1e-6);
    let Updates { rng, sensors } = &mut *updates;
    for _ in 0..sensors.len() / 50 {
        let entity = sensors[rng.random_range(0..sensors.len())];
        if let Ok(mut value) = values.get_mut(entity) {
            value.value *= rng.random_range(0.97..1.03);
            value.at_s = now - rng.random_range(0.0..frame);
        }
    }
}

// ANCHOR: sort_rows
fn sort_rows(
    time: Res<Time>,
    mut order: ResMut<Order>,
    sensors: Query<(Entity, &Signal, &Value)>,
    changed: Query<(), Changed<Value>>,
    added: Query<(), Added<Signal>>,
    mut removed: RemovedComponents<Signal>,
) {
    let now = time.elapsed_secs_f64();
    let rows_changed = !added.is_empty() || removed.read().count() > 0;
    let keys_changed = matches!(order.column, SortColumn::Value | SortColumn::Updated)
        && !changed.is_empty();
    let due = now - order.sorted_at_s >= 0.5;
    if !(order.stale || rows_changed || (keys_changed && due)) {
        return;
    }
    let start = Instant::now();
    let mut rows: Vec<_> = sensors.iter().collect();
    let column = order.column;
    rows.sort_by(|(_, a, va), (_, b, vb)| {
        let ordering = match column {
            SortColumn::Tag => a.tag.cmp(&b.tag),
            SortColumn::Area => a.area.cmp(b.area),
            SortColumn::Value => va.value.total_cmp(&vb.value),
            SortColumn::Unit => a.unit.cmp(b.unit),
            SortColumn::Updated => va.at_s.total_cmp(&vb.at_s),
        };
        // Ties broken by tag, so that equal keys keep a stable order.
        ordering.then_with(|| a.tag.cmp(&b.tag))
    });
    if !order.ascending {
        rows.reverse();
    }
    order.entities = rows.into_iter().map(|(entity, ..)| entity).collect();
    order.stale = false;
    order.sorted_at_s = now;
    order.sort_ms = start.elapsed().as_secs_f64() * 1000.0;
}
// ANCHOR_END: sort_rows

// ANCHOR: delegate
/// The visible rows, borrowed from the query for this pass.
struct Row<'a> {
    signal: &'a Signal,
    value: &'a Value,
}

struct SensorTable<'a, 'w, 's> {
    order: &'a Order,
    sensors: &'a Query<'w, 's, (&'static Signal, &'static Value)>,
    now_s: f64,
    /// Filled by `prepare`: the rows from `first` on that are about to be drawn.
    first: u64,
    rows: Vec<Row<'a>>,
    clicked: Option<SortColumn>,
}

impl<'a> TableDelegate for SensorTable<'a, '_, '_> {
    fn prepare(&mut self, info: &PrefetchInfo) {
        self.first = info.visible_rows.start;
        self.rows = info
            .visible_rows
            .clone()
            .filter_map(|row| self.order.entities.get(row as usize))
            .filter_map(|&entity| self.sensors.get(entity).ok())
            .map(|(signal, value)| Row { signal, value })
            .collect();
    }

    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let (column, name) = COLUMNS[cell.group_index];
        let arrow = match (column == self.order.column, self.order.ascending) {
            (false, _) => "",
            (true, true) => " ^",
            (true, false) => " v",
        };
        ui.add_space(6.0);
        if ui.button(format!("{name}{arrow}")).clicked() {
            self.clicked = Some(column);
        }
    }

    fn cell_ui(&mut self, ui: &mut egui::Ui, cell: &CellInfo) {
        let Some(row) = self.rows.get((cell.row_nr - self.first) as usize) else {
            return;
        };
        ui.add_space(6.0);
        match COLUMNS[cell.col_nr].0 {
            SortColumn::Tag => ui.monospace(&row.signal.tag),
            SortColumn::Area => ui.label(row.signal.area),
            SortColumn::Value => ui.monospace(format!("{:9.2}", row.value.value)),
            SortColumn::Unit => ui.label(row.signal.unit),
            SortColumn::Updated => ui.label(format!(
                "{:.2} s ago",
                (self.now_s - row.value.at_s).max(0.0)
            )),
        };
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row_nr: u64) {
        if row_nr % 2 == 1 {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, ui.visuals().faint_bg_color);
        }
    }
}
// ANCHOR_END: delegate

// ANCHOR: table_ui
fn table_ui(
    mut contexts: EguiContexts,
    mut order: ResMut<Order>,
    sensors: Query<(&'static Signal, &'static Value)>,
    time: Res<Time>,
    diagnostics: Res<DiagnosticsStore>,
    mut last_pass: Local<(usize, f64)>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::CentralPanel::default().show(&mut root, |ui| {
        let mut table = SensorTable {
            order: &order,
            sensors: &sensors,
            now_s: time.elapsed_secs_f64(),
            first: 0,
            rows: Vec::new(),
            clicked: None,
        };
        let frame_ms = diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0);
        let (fetched, table_ms) = *last_pass;
        ui.label(format!(
            "{} sensors. Last pass: {fetched} rows fetched in prepare, table drawn in \
             {table_ms:.2} ms. Last sort: by {:?}, {:.2} ms. Frame: {frame_ms:.1} ms.",
            order.entities.len(),
            order.column,
            order.sort_ms,
        ));
        let start = Instant::now();
        // On its first frame, egui_table sizes every column to its content
        // in an invisible pass; a range keeps the columns from getting
        // narrower than that.
        Table::new()
            .id_salt("sensors")
            .num_rows(order.entities.len() as u64)
            .columns(vec![Column::new(140.0).range(120.0..=400.0); COLUMNS.len()])
            .num_sticky_cols(1)
            .show(ui, &mut table);
        *last_pass = (table.rows.len(), start.elapsed().as_secs_f64() * 1000.0);
        if let Some(column) = table.clicked {
            let ascending = if column == order.column {
                !order.ascending
            } else {
                true
            };
            order.column = column;
            order.ascending = ascending;
            order.stale = true;
        }
    });
    Ok(())
}
// ANCHOR_END: table_ui
