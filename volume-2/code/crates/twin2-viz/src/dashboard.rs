//! The KPI dashboard: a top bar with KPI cards and run controls, an alarm
//! list and a color legend. Layout is declared with BSN (Volume 1, Chapter 15);
//! values are written by small systems that read the core's resources.

use bevy::feathers::constants::fonts;
use bevy::feathers::controls::{ButtonVariant, FeathersButton};
use bevy::feathers::display::{caption, label, label_dim};
use bevy::feathers::rounded_corners::RoundedCorners;
use bevy::prelude::*;
use bevy::text::FontSourceTemplate;
use bevy::ui_widgets::Activate;
use twin2_core::prelude::*;

use crate::scene3d::status_color;

const PANEL_BG: Color = Color::srgba(0.06, 0.07, 0.09, 0.92);
const CARD_BG: Color = Color::srgb(0.13, 0.15, 0.18);
const VALUE_COLOR: Color = Color::srgb(0.93, 0.95, 0.97);
const DIM_COLOR: Color = Color::srgb(0.62, 0.66, 0.72);
const CONTROLS_HINT: &str =
    "Click: inspect  Right drag: orbit  Middle drag: pan  Wheel: zoom  Space: pause";

/// Which KPI a value text shows.
#[derive(Component, Default, Clone, Copy, PartialEq, Debug)]
pub(crate) enum KpiField {
    #[default]
    Throughput,
    Wip,
    LeadTime,
    Oee,
    Output,
}

#[derive(Component, Default, Clone)]
pub(crate) struct LineTitle;

#[derive(Component, Default, Clone)]
pub(crate) struct ClockText;

#[derive(Component, Default, Clone)]
pub(crate) struct PauseCaption;

#[derive(Component, Default, Clone)]
pub(crate) struct AlarmText;

/// What became of the last save or load (`ScenarioStatus`).
#[derive(Component, Default, Clone)]
pub(crate) struct ScenarioText;

/// A speed preset button; the value is the `SimSpeed` it selects.
#[derive(Component, Default, Clone, Copy)]
pub(crate) struct SpeedButton(f64);

// ANCHOR: dashboard_scene
/// The whole dashboard as a list of root UI entities.
pub(crate) fn dashboard() -> impl SceneList {
    bsn_list! {
        @top_bar()
        --
        @alarm_panel()
        --
        @legend()
    }
}

fn top_bar() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            right: px(0),
            padding: UiRect::axes(px(16), px(10)),
            column_gap: px(10),
            align_items: AlignItems::Center,
        }
        BackgroundColor(PANEL_BG)
        Children [
            Node {
                flex_direction: FlexDirection::Column,
                min_width: px(230),
                row_gap: px(4),
            }
            Children [
                @value_text("Digital twin", 18.0) LineTitle
                --
                @value_text("--", 14.0) ClockText TextColor(DIM_COLOR)
            ]
            --
            @kpi_card("Throughput / h", KpiField::Throughput)
            --
            @kpi_card("WIP now / avg", KpiField::Wip)
            --
            @kpi_card("Lead time", KpiField::LeadTime)
            --
            @kpi_card("Line OEE", KpiField::Oee)
            --
            @kpi_card("Good / scrap", KpiField::Output)
            --
            Node { flex_grow: 1.0 }
            --
            @run_controls()
        ]
    }
}
// ANCHOR_END: dashboard_scene

/// Monospaced value text (digits do not jump around while they change).
fn value_text(text: &'static str, size: f32) -> impl Scene {
    bsn! {
        Text(text)
        TextFont {
            font: FontSourceTemplate::Handle(fonts::MONO),
            font_size: FontSize::Px(size),
        }
        TextColor(VALUE_COLOR)
    }
}

// ANCHOR: kpi_card
fn kpi_card(title: &'static str, field: KpiField) -> impl Scene {
    bsn! {
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(12), px(6)),
            row_gap: px(2),
            min_width: px(128),
            border_radius: BorderRadius::all(px(6)),
        }
        BackgroundColor(CARD_BG)
        Children [
            @label_dim(title)
            --
            @value_text("--", 20.0) field
        ]
    }
}
// ANCHOR_END: kpi_card

// ANCHOR: run_controls
fn run_controls() -> impl Scene {
    bsn! {
        Node { column_gap: px(12), align_items: AlignItems::Center }
        Children [
            @FeathersButton {
                @caption: bsn! { @caption("Pause") PauseCaption },
                @variant: ButtonVariant::Primary,
            }
            Node { min_width: px(80) }
            on(toggle_pause)
            --
            // A segmented control: four buttons that touch each other.
            Node { column_gap: px(1) }
            Children [
                @speed_button(1.0, RoundedCorners::Left)
                --
                @speed_button(10.0, RoundedCorners::None)
                --
                @speed_button(60.0, RoundedCorners::None)
                --
                @speed_button(600.0, RoundedCorners::Right)
            ]
        ]
    }
}

fn speed_button(speed: f64, corners: RoundedCorners) -> impl Scene {
    let text = format!("{speed}x");
    bsn! {
        @FeathersButton {
            @caption: bsn! { @caption(text.clone()) },
            @corners: corners,
        }
        SpeedButton(speed)
        on(set_speed)
    }
}

// ANCHOR: toggle_pause
/// Observer on the pause button. Like the Space key and remote clients, it
/// writes the line's `RunState`; `SimState` follows it.
fn toggle_pause(_activate: On<Activate>, mut run_state: Single<&mut RunState>) {
    **run_state = toggled(**run_state);
}

fn toggled(run_state: RunState) -> RunState {
    match run_state {
        RunState::Running => RunState::Paused,
        RunState::Paused => RunState::Running,
    }
}
// ANCHOR_END: toggle_pause

/// Observer on every speed button: the button entity carries its speed.
fn set_speed(
    activate: On<Activate>,
    buttons: Query<&SpeedButton>,
    mut speed: ResMut<SimSpeed>,
) {
    if let Ok(button) = buttons.get(activate.entity) {
        speed.0 = button.0;
    }
}
// ANCHOR_END: run_controls

fn alarm_panel() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            width: px(360),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(10)),
            row_gap: px(6),
            border_radius: BorderRadius::all(px(6)),
        }
        BackgroundColor(PANEL_BG)
        Children [
            @label_dim("Recent alarms")
            --
            @value_text("none yet", 13.0) AlarmText
        ]
    }
}

fn legend() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            left: px(384),
            right: px(404),
            bottom: px(12),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
        }
        Children [
            Node { column_gap: px(14) }
            Children [
                @legend_chip(StationStatus::Working, "Working")
                --
                @legend_chip(StationStatus::Starved, "Starved")
                --
                @legend_chip(StationStatus::Blocked, "Blocked")
                --
                @legend_chip(StationStatus::Down, "Down")
                --
                @legend_chip(StationStatus::Maintenance, "Service")
            ]
            --
            @label_dim(CONTROLS_HINT)
            --
            @scenario_controls()
        ]
    }
}

// ANCHOR: scenario_controls
/// Save and load (Volume 2, Chapter 3): two buttons, the S and L keys, and a
/// line that says what became of the last request. Like the pause button,
/// they only express what the user wants, as an event that any front end can
/// trigger; `twin2-scenarios` performs it.
fn scenario_controls() -> impl Scene {
    bsn! {
        Node { column_gap: px(8), align_items: AlignItems::Center }
        Children [
            @FeathersButton { @caption: bsn! { @caption("Save scenario") } }
            on(|_: On<Activate>, mut commands: Commands| {
                commands.trigger(SaveScenario::default());
            })
            --
            @FeathersButton { @caption: bsn! { @caption("Load newest") } }
            on(|_: On<Activate>, mut commands: Commands| {
                commands.trigger(LoadScenario::default());
            })
            --
            @value_text("S: save  L: load", 12.0) ScenarioText TextColor(DIM_COLOR)
        ]
    }
}

/// S saves and L loads the newest scenario, just like the buttons.
pub(crate) fn keyboard_scenarios(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::KeyS) {
        commands.trigger(SaveScenario::default());
    }
    if keys.just_pressed(KeyCode::KeyL) {
        commands.trigger(LoadScenario::default());
    }
}

pub(crate) fn update_scenario_status(
    status: Res<ScenarioStatus>,
    mut text: Single<&mut Text, With<ScenarioText>>,
) {
    text.0.clone_from(&status.message);
}
// ANCHOR_END: scenario_controls

fn legend_chip(status: StationStatus, text: &'static str) -> impl Scene {
    let color = status_color(status);
    bsn! {
        Node { column_gap: px(6), align_items: AlignItems::Center }
        Children [
            Node {
                width: px(14),
                height: px(14),
                border_radius: BorderRadius::all(px(3)),
            }
            BackgroundColor(color)
            --
            @label(text)
        ]
    }
}

// ANCHOR: update_kpis
/// Writes the line KPIs into the cards. Runs only when the KPIs changed.
pub(crate) fn update_kpi_cards(
    kpis: Res<LineKpis>,
    mut texts: Query<(&KpiField, &mut Text)>,
) {
    for (field, mut text) in &mut texts {
        text.0 = match field {
            KpiField::Throughput => format!("{:.1}", kpis.throughput_per_hour),
            KpiField::Wip => format!("{} / {:.1}", kpis.wip, kpis.avg_wip),
            KpiField::LeadTime => format!("{:.1} min", kpis.avg_lead_time_min),
            KpiField::Oee => format!("{:.1} %", kpis.line_oee * 100.0),
            KpiField::Output => format!("{} / {}", kpis.completed, kpis.scrapped),
        };
    }
}
// ANCHOR_END: update_kpis

pub(crate) fn update_header(
    kpis: Res<LineKpis>,
    config: Res<LineConfig>,
    state: Res<State<SimState>>,
    speed: Res<SimSpeed>,
    mut title: Single<&mut Text, (With<LineTitle>, Without<ClockText>)>,
    mut clock: Single<&mut Text, (With<ClockText>, Without<LineTitle>)>,
) {
    title.0.clone_from(&config.name);
    let state = match state.get() {
        SimState::Running => "RUNNING",
        SimState::Paused => "PAUSED",
    };
    clock.0 = format!("{}  {}  x{}", hms(kpis.sim_seconds), state, speed.0);
}

/// Keeps the controls in sync with the model, whoever changed it
/// (a button, the keyboard, a remote client).
pub(crate) fn sync_controls(
    state: Res<State<SimState>>,
    speed: Res<SimSpeed>,
    mut pause_caption: Single<&mut Text, With<PauseCaption>>,
    mut speed_buttons: Query<(&SpeedButton, &mut ButtonVariant)>,
) {
    pause_caption.0 = match state.get() {
        SimState::Running => "Pause".into(),
        SimState::Paused => "Resume".into(),
    };
    for (button, mut variant) in &mut speed_buttons {
        variant.set_if_neq(ButtonVariant::selected(button.0 == speed.0));
    }
}

pub(crate) fn update_alarms(
    log: Res<AlarmLog>,
    mut text: Single<&mut Text, With<AlarmText>>,
) {
    if log.recent.is_empty() {
        // A new run starts with an empty log.
        text.0 = "none yet".into();
        return;
    }
    let lines: Vec<String> = log
        .recent
        .iter()
        .take(5)
        .map(|alarm| format!("{}  {:<8}{}", hms(alarm.at_s), alarm.station, alarm.text))
        .collect();
    text.0 = lines.join("\n");
}

/// Space toggles pause, just like the button.
pub(crate) fn keyboard_pause(
    keys: Res<ButtonInput<KeyCode>>,
    mut run_state: Single<&mut RunState>,
) {
    if keys.just_pressed(KeyCode::Space) {
        **run_state = toggled(**run_state);
    }
}

/// Formats simulated seconds as `hh:mm:ss`.
pub(crate) fn hms(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
