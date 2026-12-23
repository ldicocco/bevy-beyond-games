// harness: window frame=120
//! A Feathers parameter panel driving a harmonograph (a damped Lissajous figure)
//! drawn with gizmos.
//!
//! Demonstrates: `FeathersPlugins` and `UiTheme`, Feathers containers (pane, group),
//! `FeathersNumberInput` (drag to scrub, click to type), `FeathersSlider`,
//! `FeathersCheckbox`, `FeathersToggleSwitch`, `FeathersColorInput`, `FeathersButton`,
//! controlled widgets with one source of truth (a resource), and syncing only the
//! fields that changed.
//!
//! Controls: drag the number fields left/right (or click and type), drag the phase
//! slider, toggle the checkboxes, click the color swatch, Reset / Preset buttons.
//!
//! Run with: `cargo run --example ch21_feathers_panel`

use std::f32::consts::TAU;

use bevy::{
    feathers::{
        FeathersPlugins,
        containers::{group, group_body, group_header, pane, pane_body, pane_header},
        controls::{
            ButtonVariant, ColorInputValue, FeathersButton, FeathersCheckbox,
            FeathersColorInput, FeathersNumberInput, FeathersSlider,
            FeathersToggleSwitch, HardLimit, NumberInputPrecision, NumberInputRange,
            NumberInputValue, SoftLimit,
        },
        dark_theme::create_dark_theme,
        display::{caption, label},
        theme::UiTheme,
    },
    input_focus::tab_navigation::TabGroup,
    prelude::*,
    ui::Checked,
    ui_widgets::{Activate, SliderPrecision, SliderValue, ValueChange},
};

// ANCHOR: params
/// The single source of truth. Widgets propose changes; systems and the plot read it.
#[derive(Resource, Clone, PartialEq)]
struct Params {
    freq_x: i32,
    freq_y: i32,
    /// Phase offset of the x oscillator, in turns (0..1).
    phase: f32,
    amplitude: f32,
    /// Exponential decay per turn of the slower oscillator.
    damping: f32,
    animate: bool,
    grid: bool,
    color: Color,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            freq_x: 3,
            freq_y: 2,
            phase: 0.15,
            amplitude: 0.9,
            damping: 0.08,
            animate: true,
            grid: true,
            color: Color::srgb(0.35, 0.75, 1.0),
        }
    }
}

/// Which parameter a widget edits. Used to push model values back into widgets.
#[derive(Component, Clone, Copy, Default, PartialEq)]
enum ParamWidget {
    #[default]
    FreqX,
    FreqY,
    Phase,
    Amplitude,
    Damping,
    Animate,
    Grid,
    Color,
}
// ANCHOR_END: params

#[derive(Component, Default, Clone)]
struct FormulaText;

/// Where the plot is centered, to the right of the panel (world units = pixels).
const PLOT_CENTER: Vec2 = Vec2::new(170.0, 0.0);
const PLOT_RADIUS: f32 = 290.0;

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Harmonograph - Feathers panel".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
            // Note the plural: the group adds the core plugin and tab navigation.
            FeathersPlugins,
        ))
        .insert_resource(UiTheme(create_dark_theme()))
        .insert_resource(ClearColor(Color::srgb(0.035, 0.04, 0.05)))
        .init_resource::<Params>()
        .add_systems(Startup, scene.spawn())
        .add_systems(
            Update,
            (
                animate_phase,
                sync_widgets.run_if(resource_changed::<Params>),
                update_formula.run_if(resource_changed::<Params>),
                draw_plot,
            )
                .chain(),
        )
        .run();
}
// ANCHOR_END: main

fn scene() -> impl SceneList {
    bsn_list! {
        Camera2d
        --
        Node {
            width: percent(100),
            height: percent(100),
            padding: px(16),
            column_gap: px(16),
        }
        TabGroup
        Children [
            @parameter_panel()
            --
            // The rest of the window stays transparent: the gizmo plot shows through.
            Node { flex_grow: 1.0, justify_content: JustifyContent::End }
            Children [
                FormulaText
                Text("")
                TextFont { font_size: FontSize::Px(15.0) }
                TextColor(Color::srgb(0.6, 0.65, 0.72))
            ]
        ]
    }
}

// ANCHOR: panel
fn parameter_panel() -> impl Scene {
    bsn! {
        @pane()
        Node { width: px(320), align_self: AlignSelf::Start }
        Children [
            @pane_header()
            Children [ @label("Harmonograph") ]
            --
            @pane_body()
            Node { row_gap: px(10) }
            Children [
                @oscillator_group()
                --
                @row("Amplitude")
                Children [
                    @FeathersNumberInput
                    ParamWidget::Amplitude
                    NumberInputValue::F32(0.9)
                    // A soft limit turns the field into a slider-like scrubber.
                    SoftLimit(NumberInputRange::F32(0.1..=1.0))
                    NumberInputPrecision(2)
                    Node { flex_grow: 1.0 }
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.amplitude = change.value;
                    })
                ]
                --
                @row("Damping")
                Children [
                    @FeathersNumberInput
                    ParamWidget::Damping
                    NumberInputValue::F32(0.08)
                    HardLimit(NumberInputRange::F32(0.0..=1.0))
                    NumberInputPrecision(3)
                    Node { flex_grow: 1.0 }
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.damping = change.value;
                    })
                ]
                --
                @row("Curve color")
                Children [
                    @FeathersColorInput
                    ParamWidget::Color
                    ColorInputValue(Color::srgb(0.35, 0.75, 1.0))
                    on(|change: On<ValueChange<Color>>, mut p: ResMut<Params>| {
                        p.color = change.value;
                    })
                ]
                --
                {display_options()}
                --
                @action_buttons()
            ]
        ]
    }
}

/// A labeled row; the caller adds the editor widget as a child.
fn row(text: &'static str) -> impl Scene {
    bsn! {
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8),
        }
        Children [ @label(text) Node { width: px(110) } ]
    }
}
// ANCHOR_END: panel

// ANCHOR: oscillators
/// A Feathers group: a header plus a body drawn on a higher surface level.
fn oscillator_group() -> impl Scene {
    bsn! {
        @group()
        Children [
            @group_header() Children [ @label("Oscillators") ]
            --
            @group_body()
            Node { row_gap: px(6) }
            Children [
                @row("Frequency x")
                Children [ @int_input(ParamWidget::FreqX, 3) ]
                --
                @row("Frequency y")
                Children [ @int_input(ParamWidget::FreqY, 2) ]
                --
                @row("Phase (turns)")
                Children [
                    @FeathersSlider { @min: 0.0, @max: 1.0 }
                    ParamWidget::Phase
                    SliderValue(0.15)
                    SliderPrecision(2)
                    on(|change: On<ValueChange<f32>>, mut p: ResMut<Params>| {
                        p.phase = change.value;
                    })
                ]
            ]
        ]
    }
}

/// An integer field with a hard limit; writes into `Params` through `ParamWidget`.
fn int_input(widget: ParamWidget, value: i32) -> impl Scene {
    bsn! {
        @FeathersNumberInput
        widget
        NumberInputValue::I32(value)
        HardLimit(NumberInputRange::I32(1..=9))
        Node { flex_grow: 1.0 }
        on(move |change: On<ValueChange<i32>>, mut p: ResMut<Params>| match widget {
            ParamWidget::FreqX => p.freq_x = change.value,
            _ => p.freq_y = change.value,
        })
    }
}
// ANCHOR_END: oscillators

// ANCHOR: buttons
/// Two boolean options: a checkbox and a toggle switch. The panel splices this
/// `SceneList` into its children with `{display_options()}`.
fn display_options() -> impl SceneList {
    bsn_list! {
        @FeathersCheckbox { @caption: bsn! { @caption("Animate phase") } }
        ParamWidget::Animate
        Checked
        on(|change: On<ValueChange<bool>>, mut p: ResMut<Params>| {
            p.animate = change.value;
        })
        --
        @row("Show grid")
        Children [
            @FeathersToggleSwitch
            ParamWidget::Grid
            Checked
            on(|change: On<ValueChange<bool>>, mut p: ResMut<Params>| {
                p.grid = change.value;
            })
        ]
    }
}

fn action_buttons() -> impl Scene {
    bsn! {
        Node { column_gap: px(8), margin: UiRect::top(px(4)) }
        Children [
            @FeathersButton { @caption: bsn! { @caption("Reset") } }
            Node { flex_grow: 1.0 }
            on(|_: On<Activate>, mut p: ResMut<Params>| *p = Params::default())
            --
            @FeathersButton {
                @caption: bsn! { @caption("Preset 5 : 4") },
                @variant: ButtonVariant::Primary,
            }
            Node { flex_grow: 1.0 }
            on(|_: On<Activate>, mut p: ResMut<Params>| {
                *p = Params { freq_x: 5, freq_y: 4, phase: 0.0, damping: 0.03, ..default() };
            })
        ]
    }
}
// ANCHOR_END: buttons

// ANCHOR: sync
/// Model -> widgets. Feathers widgets are *controlled*: they show whatever value
/// component they carry, so after each accepted change we write the value back.
/// Only fields that differ from the last sync are written, so a widget the user
/// is currently editing is not disturbed by changes to other fields.
fn sync_widgets(
    params: Res<Params>,
    mut last: Local<Option<Params>>,
    widgets: Query<(Entity, &ParamWidget)>,
    mut commands: Commands,
) {
    let p = &*params;
    let previous = last.replace(p.clone());
    // `true` on the first run, or if the field differs from the last synced value.
    let changed = |same: fn(&Params, &Params) -> bool| {
        previous.as_ref().is_none_or(|o| !same(o, p))
    };
    for (entity, widget) in &widgets {
        let mut entity = commands.entity(entity);
        match widget {
            ParamWidget::FreqX if changed(|o, p| o.freq_x == p.freq_x) => {
                entity.insert(NumberInputValue::I32(p.freq_x));
            }
            ParamWidget::FreqY if changed(|o, p| o.freq_y == p.freq_y) => {
                entity.insert(NumberInputValue::I32(p.freq_y));
            }
            // The phase animates every frame; only sync when the shown value changes.
            ParamWidget::Phase
                if changed(|o, p| round2(o.phase) == round2(p.phase)) =>
            {
                entity.insert(SliderValue(round2(p.phase)));
            }
            ParamWidget::Amplitude if changed(|o, p| o.amplitude == p.amplitude) => {
                entity.insert(NumberInputValue::F32(p.amplitude));
            }
            ParamWidget::Damping if changed(|o, p| o.damping == p.damping) => {
                entity.insert(NumberInputValue::F32(p.damping));
            }
            ParamWidget::Color if changed(|o, p| o.color == p.color) => {
                entity.insert(ColorInputValue(p.color));
            }
            ParamWidget::Animate if changed(|o, p| o.animate == p.animate) => {
                set_checked(&mut entity, p.animate);
            }
            ParamWidget::Grid if changed(|o, p| o.grid == p.grid) => {
                set_checked(&mut entity, p.grid);
            }
            _ => {}
        }
    }
}

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

fn set_checked(entity: &mut EntityCommands, checked: bool) {
    if checked {
        entity.insert(Checked);
    } else {
        entity.remove::<Checked>();
    }
}
// ANCHOR_END: sync

fn animate_phase(time: Res<Time>, mut params: ResMut<Params>) {
    // Reading `params.animate` does not mark the resource as changed; only the
    // write does (Chapter 5), so `resource_changed::<Params>` stays quiet when
    // the animation is off.
    if params.animate {
        params.phase = (params.phase + 0.04 * time.delta_secs()).fract();
    }
}

fn update_formula(params: Res<Params>, text: Single<&mut Text, With<FormulaText>>) {
    let p = &*params;
    text.into_inner().0 = format!(
        "x = {a:.2} e^(-{d:.3} t) sin({fx} t + {ph:.2} * 2pi)\ny = {a:.2} e^(-{d:.3} t) sin({fy} t)",
        a = p.amplitude,
        d = p.damping,
        fx = p.freq_x,
        fy = p.freq_y,
        ph = p.phase,
    );
}

// ANCHOR: plot
fn draw_plot(params: Res<Params>, mut gizmos: Gizmos) {
    if params.grid {
        gizmos
            .grid_2d(
                Isometry2d::from_translation(PLOT_CENTER),
                UVec2::splat(16),
                Vec2::splat(PLOT_RADIUS * 2.0 / 16.0),
                Color::srgb(0.10, 0.11, 0.13),
            )
            .outer_edges();
        let (x, y) = (Vec2::X * PLOT_RADIUS, Vec2::Y * PLOT_RADIUS);
        let axis = Color::srgb(0.25, 0.27, 0.31);
        gizmos.line_2d(PLOT_CENTER - x, PLOT_CENTER + x, axis);
        gizmos.line_2d(PLOT_CENTER - y, PLOT_CENTER + y, axis);
    }
    // Sample the curve over 6 turns of the slower oscillator; fade older parts.
    const SAMPLES: usize = 3000;
    let turns = 6.0;
    let slow = params.freq_x.min(params.freq_y) as f32;
    let t_end = turns * TAU / slow;
    let points = (0..=SAMPLES).map(|i| {
        let s = i as f32 / SAMPLES as f32;
        let t = s * t_end;
        let decay = (-params.damping * t).exp();
        let r = params.amplitude * decay * PLOT_RADIUS;
        let x = (params.freq_x as f32 * t + params.phase * TAU).sin();
        let y = (params.freq_y as f32 * t).sin();
        let color = params.color.with_alpha(1.0 - 0.85 * s);
        (PLOT_CENTER + r * Vec2::new(x, y), color)
    });
    gizmos.linestrip_gradient_2d(points);
}
// ANCHOR_END: plot

#[cfg(test)]
mod tests {
    use bevy::ecs::system::{RunSystemOnce, SystemId};

    use super::*;

    const WIDGETS: [ParamWidget; 8] = [
        ParamWidget::FreqX,
        ParamWidget::FreqY,
        ParamWidget::Phase,
        ParamWidget::Amplitude,
        ParamWidget::Damping,
        ParamWidget::Animate,
        ParamWidget::Grid,
        ParamWidget::Color,
    ];

    /// A world with every widget and a registered `sync_widgets`, whose `Local`
    /// (the last synced `Params`) persists between runs.
    fn panel() -> (World, SystemId) {
        let mut world = World::new();
        world.init_resource::<Params>();
        for widget in WIDGETS {
            world.spawn(widget);
        }
        let system = world.register_system(sync_widgets);
        (world, system)
    }

    /// Runs `sync_widgets` and returns the widgets that received a value, then
    /// removes those values again so the next run starts clean.
    fn sync(world: &mut World, system: SystemId) -> Vec<ParamWidget> {
        world.run_system(system).unwrap();
        let mut widgets = world.query::<(Entity, &ParamWidget)>();
        let found: Vec<_> = widgets.iter(world).map(|(e, w)| (e, *w)).collect();
        let mut synced = Vec::new();
        for (entity, widget) in found {
            let mut entity = world.entity_mut(entity);
            // `|`, not `||`: every `take` must run so no value is left behind.
            let written = entity.take::<NumberInputValue>().is_some()
                | entity.take::<SliderValue>().is_some()
                | entity.take::<ColorInputValue>().is_some()
                | entity.take::<Checked>().is_some();
            if written {
                synced.push(widget);
            }
        }
        synced
    }

    #[test]
    fn only_changed_fields_are_written_back() {
        let (mut world, system) = panel();
        // The first run writes every widget (both checkboxes start checked).
        assert_eq!(sync(&mut world, system).len(), WIDGETS.len());
        // Nothing changed: nothing is written.
        assert!(sync(&mut world, system).is_empty());

        world.resource_mut::<Params>().amplitude = 0.5;
        // (`ParamWidget` is not `Debug`, hence `assert!` instead of `assert_eq!`.)
        assert!(sync(&mut world, system) == [ParamWidget::Amplitude]);

        // The phase only syncs when its displayed (rounded) value changes.
        world.resource_mut::<Params>().phase = 0.152;
        assert!(sync(&mut world, system).is_empty());
        world.resource_mut::<Params>().phase = 0.16;
        assert!(sync(&mut world, system) == [ParamWidget::Phase]);
    }

    #[test]
    fn unchecking_removes_the_checked_marker() {
        let mut world = World::new();
        world.init_resource::<Params>();
        let grid = world.spawn(ParamWidget::Grid).id();
        world.run_system_once(sync_widgets).unwrap();
        assert!(world.entity(grid).contains::<Checked>());
        world.resource_mut::<Params>().grid = false;
        world.run_system_once(sync_widgets).unwrap();
        assert!(!world.entity(grid).contains::<Checked>());
    }

    #[test]
    fn round2_rounds_to_hundredths() {
        assert_eq!(round2(0.154), 0.15);
        assert_eq!(round2(0.156), 0.16);
        assert_eq!(round2(1.0), 1.0);
    }
}
