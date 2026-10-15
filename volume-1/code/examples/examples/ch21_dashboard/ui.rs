//! The dashboard's *view*: BSN scene functions that describe the UI tree.

use bevy::{
    ecs::template::{EntityTemplate, OptionTemplate},
    input_focus::tab_navigation::{TabGroup, TabIndex},
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, FontSourceTemplate},
    ui::Checked,
    ui_widgets::{
        Button, Checkbox, ScrollArea, SelectedTab, Slider, SliderRange, SliderStep,
        SliderThumb, SliderValue, Tab, TabList, TextInput, TrackClick,
        tablist_self_update,
    },
};

use crate::{HISTORY_LEN, Page, Station, bindings};

// ANCHOR: palette
pub const BG: Color = Color::srgb(0.067, 0.075, 0.094);
pub const PANEL: Color = Color::srgb(0.106, 0.118, 0.145);
pub const CARD: Color = Color::srgb(0.133, 0.145, 0.180);
pub const BORDER: Color = Color::srgb(0.204, 0.220, 0.267);
pub const RAIL: Color = Color::srgb(0.220, 0.239, 0.290);
pub const TEXT: Color = Color::srgb(0.910, 0.925, 0.950);
pub const DIM: Color = Color::srgb(0.580, 0.620, 0.700);
pub const ACCENT: Color = Color::srgb(0.290, 0.600, 0.980);
pub const GOOD: Color = Color::srgb(0.275, 0.745, 0.475);
pub const WARN: Color = Color::srgb(0.960, 0.690, 0.250);
pub const BAD: Color = Color::srgb(0.910, 0.330, 0.330);
const FONT: &str = "fonts/MonaSans-VariableFont.ttf";
// ANCHOR_END: palette

// ANCHOR: markers
/// Which number a KPI card shows.
#[derive(Component, Clone, Copy, Default)]
pub enum Kpi {
    #[default]
    Throughput,
    Oee,
    Produced,
    OvenTemperature,
}

/// A table cell that displays one column of one station. It refers to the
/// station (model) entity, so it derives `FromTemplate`.
#[derive(Component, FromTemplate)]
pub struct StationCell {
    pub station: Entity,
    pub column: Column,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Column {
    #[default]
    State,
    Rate,
    Temperature,
    Utilization,
}

#[derive(Component, Clone, Copy, Default)]
pub enum LineButton {
    #[default]
    Start,
    Stop,
}

/// The base color of a button, used by the restyling system.
#[derive(Component, Clone, Copy, Default)]
pub struct ButtonColor(pub Color);

#[derive(Component, Clone, Default)]
pub struct PageTab(pub Page);
#[derive(Component, Clone, Default)]
pub struct PageView(pub Page);

#[derive(Component, Clone, Default)]
pub struct TrendBar(pub usize);

/// Marker components for single entities the bindings need to find.
#[derive(Component, Clone, Default)]
pub struct StatusPill;
#[derive(Component, Clone, Default)]
pub struct StatusText;
#[derive(Component, Clone, Default)]
pub struct ClockText;
#[derive(Component, Clone, Default)]
pub struct BatchText;
#[derive(Component, Clone, Default)]
pub struct SpeedSlider;
#[derive(Component, Clone, Default)]
pub struct SpeedLabel;
#[derive(Component, Clone, Default)]
pub struct SliderFill;
#[derive(Component, Clone, Default)]
pub struct HeaterCheckbox;
#[derive(Component, Clone, Default)]
pub struct CheckMark;
#[derive(Component, Clone, Default)]
pub struct TrendMaxLabel;
#[derive(Component, Clone, Default)]
pub struct AlarmList;
// ANCHOR_END: markers

// ANCHOR: spawn
pub fn spawn_dashboard(
    mut commands: Commands,
    stations: Query<(Entity, &Name), With<Station>>,
    start_page: Res<Page>,
) {
    // One table row (a list of cells) per station entity in the model.
    let mut stations: Vec<_> = stations.iter().collect();
    stations.sort_by_key(|(entity, _)| entity.index_u32()); // spawn order
    let rows: Vec<Box<dyn SceneList>> = stations
        .into_iter()
        .map(|(entity, name)| Box::new(station_row(entity, name.to_string())) as _)
        .collect();
    commands.spawn_scene_list(dashboard(rows, *start_page));
}

fn dashboard(rows: Vec<Box<dyn SceneList>>, start_page: Page) -> impl SceneList {
    bsn_list! {
        Camera2d
        --
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            padding: px(20),
            row_gap: px(16),
        }
        BackgroundColor(BG)
        TabGroup
        Children [
            @header()
            --
            @kpi_row()
            --
            Node { flex_grow: 1.0, min_height: px(0), column_gap: px(16) }
            Children [
                @controls_panel()
                --
                @detail_panel(rows, start_page)
            ]
        ]
    }
}
// ANCHOR_END: spawn

// ANCHOR: text
/// Text in the bundled font. Sizes are in `rem`, so `RemSize` scales them all.
fn text(label: impl Into<String>, rem: f32, color: Color) -> impl Scene {
    let label = label.into();
    bsn! {
        Text(label)
        TextFont {
            font: FontSourceTemplate::Handle(FONT),
            font_size: FontSize::Rem(rem),
            weight: FontWeight::MEDIUM,
        }
        TextColor(color)
    }
}
// ANCHOR_END: text

fn panel() -> impl Scene {
    bsn! {
        Node {
            flex_direction: FlexDirection::Column,
            border: px(1),
            border_radius: BorderRadius::all(px(12)),
        }
        BackgroundColor(PANEL)
        BorderColor::all(BORDER)
    }
}

fn header() -> impl Scene {
    bsn! {
        Node { align_items: AlignItems::Center, column_gap: px(14) }
        Children [
            Node { flex_direction: FlexDirection::Column, flex_grow: 1.0 }
            Children [
                @text("Line A", 1.6, TEXT) TextFont { weight: FontWeight::BOLD }
                --
                BatchText @text("-", 0.75, DIM)
            ]
            --
            ClockText @text("--:--:--", 0.85, DIM)
            --
            StatusPill
            Node {
                padding: UiRect::axes(px(14), px(6)),
                border_radius: BorderRadius::MAX,
            }
            BackgroundColor(GOOD)
            Children [ StatusText @text("RUNNING", 0.75, BG) TextFont { weight: FontWeight::BOLD } ]
        ]
    }
}

// ANCHOR: kpi
fn kpi_row() -> impl Scene {
    bsn! {
        Node { column_gap: px(16) }
        Children [
            @kpi_card("THROUGHPUT", "parts / hour", Kpi::Throughput, ACCENT)
            --
            @kpi_card("OEE", "availability x performance x quality", Kpi::Oee, GOOD)
            --
            @kpi_card("PRODUCED", "parts this shift", Kpi::Produced, WARN)
            --
            @kpi_card("OVEN", "degrees Celsius", Kpi::OvenTemperature, BAD)
        ]
    }
}

fn kpi_card(title: &str, unit: &str, kpi: Kpi, accent: Color) -> impl Scene {
    bsn! {
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(18), px(18), px(14), px(16)),
            row_gap: px(2),
            border: UiRect::top(px(3)),
            border_radius: BorderRadius::all(px(12)),
        }
        BackgroundColor(CARD)
        BorderColor::all(accent)
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(0), px(6), px(0), px(14))
        Children [
            @text(title, 0.7, DIM) TextFont { weight: FontWeight::SEMIBOLD }
            --
            kpi @text("-", 2.2, TEXT) TextFont { weight: FontWeight::BOLD }
            --
            @text(unit, 0.7, DIM)
        ]
    }
}
// ANCHOR_END: kpi

// ANCHOR: controls
fn controls_panel() -> impl Scene {
    bsn! {
        @panel()
        Node { width: px(300), padding: px(18), row_gap: px(18) }
        Children [
            @text("Line control", 1.0, TEXT) TextFont { weight: FontWeight::SEMIBOLD }
            --
            Node { column_gap: px(10) }
            Children [
                @line_button("Start", LineButton::Start, GOOD)
                on(bindings::start_line)
                --
                @line_button("Stop", LineButton::Stop, BAD)
                on(bindings::stop_line)
            ]
            --
            Node { flex_direction: FlexDirection::Column, row_gap: px(10) }
            Children [
                Node { justify_content: JustifyContent::SpaceBetween }
                Children [
                    @text("Line speed", 0.85, DIM)
                    --
                    SpeedLabel @text("100 %", 0.85, TEXT)
                ]
                --
                @speed_slider()
                on(bindings::set_speed)
            ]
            --
            @heater_checkbox()
            on(bindings::set_heater)
            --
            @batch_input()
            --
            // A FixedNode is laid out against the window, not against this panel.
            // GlobalZIndex draws it above the panels declared after it.
            FixedNode
            GlobalZIndex(10)
            Node {
                position_type: PositionType::Absolute,
                left: px(38),
                bottom: px(38),
                padding: UiRect::axes(px(12), px(6)),
                border_radius: BorderRadius::all(px(6)),
            }
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5))
            Children [ @text("Tab: move focus    +/-: text size", 0.65, DIM) ]
        ]
    }
}

fn line_button(label: &str, kind: LineButton, color: Color) -> impl Scene {
    bsn! {
        Button
        Hovered
        TabIndex(0)
        kind
        ButtonColor(color)
        Node {
            flex_grow: 1.0,
            height: px(40),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(8)),
        }
        BackgroundColor(color)
        Children [ @text(label, 0.9, BG) TextFont { weight: FontWeight::BOLD } ]
    }
}
// ANCHOR_END: controls

// ANCHOR: slider
fn speed_slider() -> impl Scene {
    bsn! {
        SpeedSlider
        Slider { track_click: TrackClick::Snap }
        SliderValue(1.0)
        SliderRange::new(0.5, 1.5)
        SliderStep(0.05)
        Hovered
        TabIndex(0)
        Node { height: px(24), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center }
        Children [
            // The rail, with a fill that grows from the left.
            Node { height: px(6), border_radius: BorderRadius::all(px(3)) }
            BackgroundColor(RAIL)
            Children [
                SliderFill
                Node { width: percent(50), height: percent(100), border_radius: BorderRadius::all(px(3)) }
                BackgroundColor(ACCENT)
            ]
            --
            // An invisible track, one thumb narrower than the slider, so that
            // `left: percent(..)` maps 0..100 % onto the usable range.
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(18),
                top: px(0),
                bottom: px(0),
            }
            Children [
                SliderThumb
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    top: px(3),
                    width: px(18),
                    height: px(18),
                    border: px(3),
                    border_radius: BorderRadius::MAX,
                }
                BackgroundColor(TEXT)
                BorderColor::all(ACCENT)
            ]
        ]
    }
}
// ANCHOR_END: slider

fn heater_checkbox() -> impl Scene {
    bsn! {
        HeaterCheckbox
        Checkbox
        Checked
        Hovered
        TabIndex(0)
        Node { column_gap: px(10), align_items: AlignItems::Center }
        Children [
            Node {
                width: px(20),
                height: px(20),
                border: px(2),
                border_radius: BorderRadius::all(px(5)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
            }
            BorderColor::all(DIM)
            Children [
                CheckMark
                Node { width: px(10), height: px(10), border_radius: BorderRadius::all(px(2)) }
                BackgroundColor(ACCENT)
            ]
            --
            @text("Oven heater", 0.85, TEXT)
        ]
    }
}

// ANCHOR: text_input
/// A one-line text field: `TextInput` is the behavior, `EditableText` the state.
fn batch_input() -> impl Scene {
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(8) }
        Children [
            @text("Batch ID", 0.85, DIM)
            --
            Node {
                padding: UiRect::axes(px(10), px(8)),
                border: px(1),
                border_radius: BorderRadius::all(px(6)),
            }
            BackgroundColor(BG)
            BorderColor::all(BORDER)
            Children [
                TextInput
                EditableText::new("B-1042")
                EditableText { max_characters: {Some(16)}, visible_width: {Some(16.0)} }
                Node { flex_grow: 1.0 }
                TextFont {
                    font: FontSourceTemplate::Handle(FONT),
                    font_size: FontSize::Rem(0.9),
                }
                TextColor(TEXT)
                TabIndex(0)
                on(bindings::set_batch)
            ]
        ]
    }
}
// ANCHOR_END: text_input

// ANCHOR: tabs
fn detail_panel(rows: Vec<Box<dyn SceneList>>, start_page: Page) -> impl Scene {
    bsn! {
        @panel()
        Node { flex_grow: 1.0, min_width: px(0) }
        Children [
            TabList
            @initial_tab(start_page, #StationsTab, #ThroughputTab, #AlarmsTab)
            on(tablist_self_update)
            Node { border: UiRect::bottom(px(1)), padding: UiRect::horizontal(px(10)) }
            BorderColor::all(BORDER)
            Children [
                #StationsTab @tab("Stations", Page::Stations)
                --
                #ThroughputTab @tab("Throughput", Page::Throughput)
                --
                #AlarmsTab @tab("Alarms", Page::Alarms)
            ]
            --
            Node { flex_grow: 1.0, min_height: px(0), padding: px(18) }
            Children [
                @stations_page(rows)
                --
                @throughput_page()
                --
                @alarms_page()
            ]
        ]
    }
}

/// Picks the initially selected tab from three `#Name` references.
fn initial_tab(
    start: Page,
    stations: EntityTemplate,
    throughput: EntityTemplate,
    alarms: EntityTemplate,
) -> impl Scene {
    let tab = match start {
        Page::Stations => stations,
        Page::Throughput => throughput,
        Page::Alarms => alarms,
    };
    let selected = OptionTemplate::Some(tab);
    bsn! { SelectedTab({selected}) }
}

fn tab(label: &str, page: Page) -> impl Scene {
    bsn! {
        Tab
        PageTab(page)
        Hovered
        Node {
            padding: UiRect::axes(px(18), px(12)),
            border: UiRect::bottom(px(2)),
        }
        BorderColor::all(Color::NONE)
        Children [ @text(label, 0.85, DIM) ]
    }
}
// ANCHOR_END: tabs

// ANCHOR: grid
fn stations_page(rows: Vec<Box<dyn SceneList>>) -> impl Scene {
    bsn! {
        // The page itself is shown and hidden by toggling Display::Flex / None...
        PageView(Page::Stations)
        Node { flex_direction: FlexDirection::Column, flex_grow: 1.0 }
        Children [
            // ...so the grid is a child with its own `display`.
            Node {
                display: Display::Grid,
                width: percent(100),
                grid_template_columns: vec![
                    GridTrack::fr(1.3),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(2.0),
                ],
            }
            Children [
                {header_cells()}
                --
                {rows}
            ]
        ]
    }
}

fn header_cells() -> impl SceneList {
    bsn_list! {
        @cell() Children [ @text("STATION", 0.7, DIM) ]
        --
        @cell() Children [ @text("STATE", 0.7, DIM) ]
        --
        @cell() Children [ @text("RATE (PARTS/H)", 0.7, DIM) ]
        --
        @cell() Children [ @text("TEMP (C)", 0.7, DIM) ]
        --
        @cell() Children [ @text("RATE VS IDEAL", 0.7, DIM) ]
    }
}

fn cell() -> impl Scene {
    bsn! {
        Node {
            padding: UiRect::axes(px(8), px(12)),
            align_items: AlignItems::Center,
            border: UiRect::bottom(px(1)),
        }
        BorderColor::all(BORDER)
    }
}

/// Five grid cells for one station; each live cell points at the station entity.
fn station_row(station: Entity, name: String) -> impl SceneList {
    bsn_list! {
        @cell() Children [ @text(name, 0.9, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::State } @text("-", 0.85, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::Rate } @text("-", 0.9, TEXT) ]
        --
        @cell() Children [ StationCell { station, column: Column::Temperature } @text("-", 0.9, TEXT) ]
        --
        @cell()
        Children [
            Node { width: percent(100), height: px(8), border_radius: BorderRadius::all(px(4)) }
            BackgroundColor(RAIL)
            Children [
                StationCell { station, column: Column::Utilization }
                Node { width: percent(0), height: percent(100), border_radius: BorderRadius::all(px(4)) }
                BackgroundColor(ACCENT)
            ]
        ]
    }
}
// ANCHOR_END: grid

// ANCHOR: trend
fn throughput_page() -> impl Scene {
    let bars: Vec<_> = (0..HISTORY_LEN)
        .map(|i| {
            bsn! {
                TrendBar(i)
                Node {
                    flex_grow: 1.0,
                    height: percent(0),
                    border_radius: BorderRadius::top(px(3)),
                }
                BackgroundColor(ACCENT)
            }
        })
        .collect();
    bsn! {
        PageView(Page::Throughput)
        Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, row_gap: px(10) }
        Children [
            Node { justify_content: JustifyContent::SpaceBetween }
            Children [
                @text("Line throughput, 10 s averages over the last 10 minutes", 0.85, TEXT)
                --
                TrendMaxLabel @text("-", 0.75, DIM)
            ]
            --
            Node {
                flex_grow: 1.0,
                align_items: AlignItems::FlexEnd,
                column_gap: px(4),
                padding: UiRect::top(px(8)),
                border: UiRect::bottom(px(1)),
            }
            BorderColor::all(BORDER)
            Children [ {bars} ]
        ]
    }
}
// ANCHOR_END: trend

fn alarms_page() -> impl Scene {
    bsn! {
        PageView(Page::Alarms)
        Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, min_height: px(0), row_gap: px(8) }
        Children [
            @text("Alarm log (newest first, scroll with the mouse wheel)", 0.85, TEXT)
            --
            AlarmList
            ScrollArea
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                row_gap: px(6),
            }
        ]
    }
}

// ANCHOR: alarm_row
/// One alarm entry; spawned at runtime by the bindings.
pub fn alarm_row(time: String, message: String, color: Color) -> impl Scene {
    bsn! {
        Node {
            column_gap: px(12),
            padding: UiRect::axes(px(12), px(8)),
            border: UiRect::left(px(3)),
            border_radius: BorderRadius::all(px(4)),
        }
        BackgroundColor(CARD)
        BorderColor::all(color)
        Children [
            @text(time, 0.8, DIM)
            --
            @text(message, 0.8, TEXT)
        ]
    }
}
// ANCHOR_END: alarm_row
