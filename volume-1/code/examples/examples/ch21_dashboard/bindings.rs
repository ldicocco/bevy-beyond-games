//! The glue between model and view: model -> UI with change detection,
//! UI -> model with widget events and observers.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, TextEditChange},
    ui::{Checked, InteractionDisabled, Pressed, Selected},
    ui_widgets::{
        Activate, SelectedTab, SliderRange, SliderThumb, SliderValue, ValueChange,
    },
};

use crate::{
    AlarmLog, BatchId, Kpis, LineControl, SimClock, Station, clock_text,
    ui::{self, *},
};

pub struct BindingsPlugin;

// ANCHOR: plugin
impl Plugin for BindingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                // Model -> view. Each system only does work when its source changed.
                update_kpi_cards.run_if(resource_changed::<Kpis>),
                update_station_cells.run_if(resource_changed::<Kpis>),
                update_trend.run_if(resource_changed::<Kpis>),
                update_clock.run_if(resource_changed::<SimClock>),
                update_batch_text.run_if(resource_changed::<BatchId>),
                append_alarm_rows.run_if(resource_changed::<AlarmLog>),
                sync_controls.run_if(resource_changed::<LineControl>),
                // Widget state -> widget visuals.
                position_slider_thumb,
                show_selected_page,
                restyle_buttons,
                restyle_checkbox,
                restyle_tabs,
                adjust_rem_size,
            ),
        );
    }
}
// ANCHOR_END: plugin

// ANCHOR: observers
// UI -> model: observers attached in the scene with `on(...)`.

pub fn start_line(
    _activate: On<Activate>,
    mut control: ResMut<LineControl>,
    mut log: ResMut<AlarmLog>,
    clock: Res<SimClock>,
) {
    control.running = true;
    log.0.push((clock.0, "Line started by operator".into()));
}

pub fn stop_line(
    _activate: On<Activate>,
    mut control: ResMut<LineControl>,
    mut log: ResMut<AlarmLog>,
    clock: Res<SimClock>,
) {
    control.running = false;
    log.0.push((clock.0, "Line stopped by operator".into()));
}

/// The slider is a *controlled* widget: it only proposes a value. We store it in
/// the model, and `sync_controls` writes it back into the slider.
pub fn set_speed(change: On<ValueChange<f32>>, mut control: ResMut<LineControl>) {
    control.speed = change.value;
}

pub fn set_heater(change: On<ValueChange<bool>>, mut control: ResMut<LineControl>) {
    control.heater_on = change.value;
}

/// Text inputs manage their own (large) state; we copy the text out after edits.
pub fn set_batch(
    change: On<TextEditChange>,
    inputs: Query<&EditableText>,
    mut batch: ResMut<BatchId>,
) {
    let Ok(input) = inputs.get(change.event_target()) else {
        return;
    };
    let text = input.value().to_string();
    // TextEditChange also fires for cursor moves: only write real changes.
    if batch.0 != text {
        batch.0 = text;
    }
}
// ANCHOR_END: observers

// ANCHOR: sync_controls
/// Model -> widgets: runs only when `LineControl` changed.
fn sync_controls(
    control: Res<LineControl>,
    mut commands: Commands,
    slider: Single<Entity, With<SpeedSlider>>,
    heater: Single<Entity, With<HeaterCheckbox>>,
    buttons: Query<(Entity, &LineButton)>,
    pill: Single<&mut BackgroundColor, With<StatusPill>>,
    status: Single<&mut Text, With<StatusText>>,
) {
    // SliderValue is an immutable component: we replace it instead of mutating it.
    commands.entity(*slider).insert(SliderValue(control.speed));
    if control.heater_on {
        commands.entity(*heater).insert(Checked);
    } else {
        commands.entity(*heater).remove::<Checked>();
    }
    // Only the button that makes sense is enabled.
    for (entity, kind) in &buttons {
        let enabled = match kind {
            LineButton::Start => !control.running,
            LineButton::Stop => control.running,
        };
        if enabled {
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
    }
    let (label, color) = if control.running {
        ("RUNNING", GOOD)
    } else {
        ("STOPPED", BAD)
    };
    pill.into_inner().0 = color;
    status.into_inner().0 = label.to_string();
}
// ANCHOR_END: sync_controls

// ANCHOR: kpi_cards
fn update_kpi_cards(kpis: Res<Kpis>, mut cards: Query<(&Kpi, &mut Text)>) {
    for (kpi, mut text) in &mut cards {
        text.0 = match kpi {
            Kpi::Throughput => format!("{:.0}", kpis.throughput_pph),
            Kpi::Oee => format!("{:.1} %", kpis.oee * 100.0),
            Kpi::Produced => format!("{:.0}", kpis.produced.floor()),
            Kpi::OvenTemperature => format!("{:.0}", kpis.oven_c),
        };
    }
}
// ANCHOR_END: kpi_cards

// ANCHOR: station_cells
fn update_station_cells(
    stations: Query<&Station>,
    mut texts: Query<(&StationCell, &mut Text, &mut TextColor)>,
    mut bars: Query<(&StationCell, &mut Node, &mut BackgroundColor), Without<Text>>,
) {
    for (cell, mut text, mut color) in &mut texts {
        let Ok(station) = stations.get(cell.station) else {
            continue;
        };
        let ratio = station.actual_pph / station.ideal_pph;
        (text.0, color.0) = match cell.column {
            Column::State if station.down_for_s > 0.0 => ("JAMMED".into(), BAD),
            Column::State if ratio == 0.0 => ("IDLE".into(), DIM),
            Column::State if ratio < 0.9 => ("SLOW".into(), WARN),
            Column::State => ("RUNNING".into(), GOOD),
            Column::Rate => (format!("{:.0}", station.actual_pph), TEXT),
            Column::Temperature => (format!("{:.0}", station.temperature_c), TEXT),
            Column::Utilization => continue,
        };
    }
    for (cell, mut node, mut color) in &mut bars {
        let Ok(station) = stations.get(cell.station) else {
            continue;
        };
        let ratio = (station.actual_pph / station.ideal_pph).clamp(0.0, 1.5);
        node.width = percent(ratio / 1.5 * 100.0);
        color.0 = if ratio < 0.9 { WARN } else { ACCENT };
    }
}
// ANCHOR_END: station_cells

fn update_trend(
    kpis: Res<Kpis>,
    mut bars: Query<(&TrendBar, &mut Node, &mut BackgroundColor)>,
    label: Single<&mut Text, With<TrendMaxLabel>>,
) {
    let max = kpis.history.iter().copied().fold(1.0, f32::max);
    // Right-align the history: the newest sample is the last bar.
    let offset = crate::HISTORY_LEN - kpis.history.len();
    for (bar, mut node, mut color) in &mut bars {
        let value = bar.0.checked_sub(offset).map_or(0.0, |i| kpis.history[i]);
        node.height = percent(value / max * 100.0);
        color.0 = if value < 0.8 * max { WARN } else { ACCENT };
    }
    label.into_inner().0 = format!("max {max:.0} parts/h");
}

fn update_batch_text(batch: Res<BatchId>, text: Single<&mut Text, With<BatchText>>) {
    text.into_inner().0 = format!("Batch {} - simulated plant, 20x real time", batch.0);
}

fn update_clock(clock: Res<SimClock>, text: Single<&mut Text, With<ClockText>>) {
    text.into_inner().0 = format!("sim time {}", clock_text(clock.0));
}

// ANCHOR: alarm_rows
/// Spawns a row for every alarm that is not on screen yet, newest at the top.
fn append_alarm_rows(
    log: Res<AlarmLog>,
    mut shown: Local<usize>,
    list: Single<Entity, With<AlarmList>>,
    mut commands: Commands,
) {
    for (t, message) in &log.0[*shown..] {
        let color = if message.contains("cleared") || message.contains("back at") {
            GOOD
        } else if message.contains("operator") {
            ACCENT
        } else {
            BAD
        };
        let row = commands
            .spawn_scene(ui::alarm_row(clock_text(*t), message.clone(), color))
            .id();
        commands.entity(*list).insert_child(0, row);
    }
    *shown = log.0.len();
}
// ANCHOR_END: alarm_rows

// ANCHOR: slider_visuals
/// Widget state -> visuals: move the thumb whenever the slider's value changed.
fn position_slider_thumb(
    sliders: Query<(Entity, &SliderValue, &SliderRange), Changed<SliderValue>>,
    children: Query<&Children>,
    mut thumbs: Query<&mut Node, (With<SliderThumb>, Without<SliderFill>)>,
    mut fills: Query<&mut Node, (With<SliderFill>, Without<SliderThumb>)>,
    label: Single<&mut Text, With<SpeedLabel>>,
) {
    for (slider, value, range) in &sliders {
        let position = range.thumb_position(value.0) * 100.0;
        for descendant in children.iter_descendants(slider) {
            if let Ok(mut thumb) = thumbs.get_mut(descendant) {
                thumb.left = percent(position);
            }
            if let Ok(mut fill) = fills.get_mut(descendant) {
                fill.width = percent(position);
            }
        }
    }
    if let Some((_, value, _)) = sliders.iter().next() {
        label.into_inner().0 = format!("{:.0} %", value.0 * 100.0);
    }
}
// ANCHOR_END: slider_visuals

// ANCHOR: show_page
fn show_selected_page(
    tab_lists: Query<&SelectedTab, Changed<SelectedTab>>,
    tabs: Query<&PageTab>,
    mut views: Query<(&PageView, &mut Node)>,
) {
    for selected in &tab_lists {
        let Some(page) = selected.0.and_then(|tab| tabs.get(tab).ok()) else {
            continue;
        };
        for (view, mut node) in &mut views {
            node.display = if view.0 == page.0 {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}
// ANCHOR_END: show_page

// ANCHOR: restyle
/// Hover / press / disabled feedback. With a handful of buttons, recomputing
/// every frame is simpler than tracking each state change.
fn restyle_buttons(
    mut buttons: Query<(
        &ButtonColor,
        &Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        &mut BackgroundColor,
    )>,
) {
    for (base, hovered, pressed, disabled, mut background) in &mut buttons {
        background.0 = match (disabled, pressed, hovered.get()) {
            (true, _, _) => RAIL,
            (false, true, _) => base.0.darker(0.12),
            (false, false, true) => base.0.lighter(0.08),
            _ => base.0,
        };
    }
}
// ANCHOR_END: restyle

fn restyle_checkbox(
    checkbox: Single<(Has<Checked>, &Hovered), With<HeaterCheckbox>>,
    mark: Single<&mut BackgroundColor, With<CheckMark>>,
) {
    let (checked, hovered) = *checkbox;
    mark.into_inner().0 = match (checked, hovered.get()) {
        (true, _) => ACCENT,
        (false, true) => RAIL,
        (false, false) => Color::NONE,
    };
}

fn restyle_tabs(
    tabs: Query<(&Hovered, Has<Selected>, &Children, Entity), With<PageTab>>,
    mut borders: Query<&mut BorderColor>,
    mut colors: Query<&mut TextColor>,
) {
    for (hovered, selected, children, tab) in &tabs {
        if let Ok(mut border) = borders.get_mut(tab) {
            border.set_all(if selected { ACCENT } else { Color::NONE });
        }
        if let Ok(mut color) = colors.get_mut(children[0]) {
            color.0 = if selected || hovered.get() { TEXT } else { DIM };
        }
    }
}

// ANCHOR: rem_size
/// All text sizes are in rem: changing one resource rescales the whole UI's text.
fn adjust_rem_size(keys: Res<ButtonInput<KeyCode>>, mut rem: ResMut<RemSize>) {
    if keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        rem.0 = (rem.0 + 2.0).min(32.0);
    }
    if keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        rem.0 = (rem.0 - 2.0).max(10.0);
    }
}
// ANCHOR_END: rem_size

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::HISTORY_LEN;

    #[test]
    fn station_cells_show_the_state_and_the_rate_vs_ideal() {
        let mut world = World::new();
        // (actual parts/h of an ideal 500, seconds still down, state, color)
        let cases = [
            (0.0, 25.0, "JAMMED", BAD),
            (0.0, 0.0, "IDLE", DIM),
            (400.0, 0.0, "SLOW", WARN),
            (500.0, 0.0, "RUNNING", GOOD),
            (900.0, 0.0, "RUNNING", GOOD),
        ];
        let cells: Vec<(Entity, Entity, Entity)> = cases
            .iter()
            .map(|&(actual_pph, down_for_s, ..)| {
                let station = world
                    .spawn(Station {
                        ideal_pph: 500.0,
                        actual_pph,
                        temperature_c: 40.0,
                        down_for_s,
                    })
                    .id();
                let cell = |column| StationCell { station, column };
                let mut text_cell = |column| {
                    let text = (cell(column), Text::default(), TextColor::default());
                    world.spawn(text).id()
                };
                let (state, rate) = (text_cell(Column::State), text_cell(Column::Rate));
                let bar = world
                    .spawn((
                        cell(Column::Utilization),
                        Node::default(),
                        BackgroundColor::default(),
                    ))
                    .id();
                (state, rate, bar)
            })
            .collect();

        world.run_system_once(update_station_cells).unwrap();

        for ((actual, _, label, color), (state, rate, bar)) in
            cases.into_iter().zip(cells)
        {
            assert_eq!(world.get::<Text>(state).unwrap().0, label, "{actual}");
            assert_eq!(world.get::<TextColor>(state).unwrap().0, color, "{actual}");
            assert_eq!(world.get::<Text>(rate).unwrap().0, format!("{actual:.0}"));
            assert_eq!(world.get::<TextColor>(rate).unwrap().0, TEXT);
            // The bar spans 0..150 % of the ideal rate.
            let ratio: f32 = actual / 500.0;
            let width = world.get::<Node>(bar).unwrap().width;
            assert_eq!(width, percent(ratio.min(1.5) / 1.5 * 100.0), "{actual}");
            let bar_color = world.get::<BackgroundColor>(bar).unwrap().0;
            assert_eq!(bar_color, if ratio < 0.9 { WARN } else { ACCENT });
        }
    }

    #[test]
    fn the_trend_is_right_aligned_and_scaled_to_its_maximum() {
        let mut world = World::new();
        world.insert_resource(Kpis {
            history: VecDeque::from([200.0, 400.0, 300.0]),
            ..default()
        });
        let bars: Vec<Entity> = (0..HISTORY_LEN)
            .map(|i| {
                let bar = (TrendBar(i), Node::default(), BackgroundColor::default());
                world.spawn(bar).id()
            })
            .collect();
        let label = world.spawn((TrendMaxLabel, Text::default())).id();

        world.run_system_once(update_trend).unwrap();

        let heights: Vec<Val> = bars
            .iter()
            .map(|&bar| world.get::<Node>(bar).unwrap().height)
            .collect();
        let (empty, newest) = heights.split_at(HISTORY_LEN - 3);
        assert!(empty.iter().all(|&height| height == percent(0.0)));
        assert_eq!(newest, [percent(50.0), percent(100.0), percent(75.0)]);
        // Samples at 80 % of the maximum or above get the accent color.
        let colors: Vec<Color> = bars[HISTORY_LEN - 3..]
            .iter()
            .map(|&bar| world.get::<BackgroundColor>(bar).unwrap().0)
            .collect();
        assert_eq!(colors, [WARN, ACCENT, WARN]);
        assert_eq!(world.get::<Text>(label).unwrap().0, "max 400 parts/h");
    }
}
