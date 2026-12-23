// harness: window frame=300 args="--from 290 --speed 10"
//! A replay panel: the recording of `ch17_record` played back into the
//! signal layer, with a timeline to play, pause, change the speed and jump.
//! The overview at the top shows the whole recording from the file, with
//! the moments where something happened; the table and the plots below show
//! what the replayed signals show now, as Chapter 6's panel did for the
//! live cell.
//!
//! Controls: Play/Pause, the speed buttons, the moments (each jumps to five
//! seconds before it), and a click in the overview, which jumps there.
//! Options: `--from SECONDS` (where to start), `--speed FACTOR`.
//!
//! Run with: `cargo run -p ch17-recording --example ch17_replay_panel`

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use ch06_signals::cell::STEP_S;
use ch17_recording::open_or_record;
use ch17_recording::replay::{Replayed, seek, spawn_replay};
use egui_plot::{
    Corner, Legend, Line, LineStyle, Plot, PlotPoints, PlotUi, Span, VLine,
};
use twin2_recording::CommandEvent;
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 200, 140);
const UNCERTAIN: egui::Color32 = egui::Color32::from_rgb(235, 180, 70);
const BAD: egui::Color32 = egui::Color32::from_rgb(230, 90, 90);
const CURSOR: egui::Color32 = egui::Color32::from_rgb(120, 170, 255);

/// The recording, and what the overview and the moments show of it.
#[derive(Resource)]
struct Timeline {
    recording: McapRecording,
    oven: Vec<[f64; 2]>,
    belt: Vec<[f64; 2]>,
    moments: Vec<(f64, String)>,
    /// The commands of the recorded run, for the table.
    commands: Vec<CommandEvent>,
}

/// A jump the panel asked for; applied with the world in hand.
#[derive(Resource, Default)]
struct SeekTo(Option<f64>);

fn main() -> Result {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str, default: f64| -> f64 {
        let at = args.iter().position(|a| a == name);
        at.and_then(|i| args.get(i + 1)?.parse().ok())
            .unwrap_or(default)
    };
    let (from, speed) = (option("--from", 0.0), option("--speed", 1.0));
    let timeline = load_timeline(open_or_record()?)?;

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Replay panel".into(),
            resolution: (1280, 800).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        EguiPlugin::default(),
        SignalsPlugin::default(),
        ReplaySourcePlugin,
    ))
    .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
    .init_resource::<SeekTo>()
    .add_systems(Startup, |mut commands: Commands| {
        commands.spawn(Camera2d);
    })
    .add_systems(PreUpdate, apply_seek)
    .add_systems(EguiPrimaryContextPass, panel);
    // ANCHOR: start
    // The replay starts at `--from`, at the app's time 0, at `--speed`.
    let selection = Selection::from(from);
    spawn_replay(app.world_mut(), &timeline.recording, &selection, 0.0)?;
    let mut time = app.world_mut().resource_mut::<Time<Virtual>>();
    time.set_relative_speed_f64(speed);
    // The virtual clock advances at most `max_delta` per frame, 250 ms by
    // default, after the speed is applied: at 60x and 60 frames per second
    // (1 s per frame) the replay would quietly run at 15x.
    time.set_max_delta(Duration::from_secs(2));
    // ANCHOR_END: start
    app.insert_resource(timeline);
    app.run();
    Ok(())
}

// ANCHOR: overview
/// The overview and the moments come from the file, not from the replay:
/// two signals over the whole recording, and the events worth a jump.
fn load_timeline(recording: McapRecording) -> Result<Timeline> {
    let series = |tag: &str| -> Result<Vec<[f64; 2]>> {
        let samples = recording.samples(&Selection::all().tags([tag]))?;
        Ok(samples.iter().map(|s| [s.at_s, s.value.to_f64()]).collect())
    };
    let mut moments: Vec<(f64, String)> = Vec::new();
    for q in recording.quality_events(&Selection::all())? {
        if q.from != Quality::Bad(Cause::NoValue) && !q.to.is_good() {
            moments.push((q.at_s, format!("{} {}", short(&q.tag), q.to)));
        }
    }
    let commands = recording.command_events(&Selection::all())?;
    for c in &commands {
        if c.to.0 == CommandState::TimedOut {
            moments.push((c.at_s, format!("{} timed out", short(&c.tag))));
        }
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Timeline {
        oven: series("cell.oven_temp")?,
        belt: series("cell.belt_drive")?,
        moments,
        commands,
        recording,
    })
}
// ANCHOR_END: overview

fn short(tag: &str) -> &str {
    tag.strip_prefix("cell.").unwrap_or(tag)
}

// ANCHOR: apply_seek
/// Jumps need the whole world: a new replay source, and signals that start
/// again from the state at the target time.
fn apply_seek(world: &mut World) {
    let Some(to_s) = world.resource_mut::<SeekTo>().0.take() else {
        return;
    };
    world.resource_scope(|world, timeline: Mut<Timeline>| {
        if let Err(error) = seek(world, &timeline.recording, to_s) {
            error!("cannot jump to {to_s:.1} s: {error}");
        }
    });
}
// ANCHOR_END: apply_seek

/// What the panel shows: the replay's clock, timeline and source, the rows.
#[derive(SystemParam)]
struct ReplayView<'w, 's> {
    clock: Res<'w, SignalClock>,
    timeline: Res<'w, Timeline>,
    replayed: Res<'w, Replayed>,
    sources: Query<'w, 's, &'static ReplaySource>,
    rows: Query<
        'w,
        's,
        (
            &'static Signal,
            &'static Reading,
            &'static History,
            Option<&'static ActuatorCommand>,
        ),
    >,
}

/// The whole panel, rebuilt every frame.
fn panel(
    mut contexts: EguiContexts,
    view: ReplayView,
    mut time: ResMut<Time<Virtual>>,
    mut seek_to: ResMut<SeekTo>,
) -> Result {
    let ReplayView {
        clock,
        timeline,
        replayed,
        sources,
        rows,
    } = view;
    let ctx = contexts.ctx_mut()?;
    let offset = sources.get(replayed.source).map_or(0.0, |s| s.offset_s);
    let now = clock.now_s - offset; // recording time
    let end = timeline.recording.end_s();
    if now >= end && !time.is_paused() {
        time.pause();
    }
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    // ANCHOR: controls
    egui::Panel::top("timeline").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.strong("Replay of cell.mcap");
            ui.monospace(format!(
                "{now:7.2} s of {end:.0} s, x{:.1}",
                time.effective_speed_f64()
            ));
            let label = if time.is_paused() { "Play" } else { "Pause" };
            if ui.button(label).clicked() {
                if time.is_paused() {
                    time.unpause();
                } else {
                    time.pause();
                }
            }
            for speed in [1.0, 10.0, 60.0] {
                let current = (time.relative_speed_f64() - speed).abs() < 1e-9;
                if ui.selectable_label(current, format!("{speed}x")).clicked() {
                    time.set_relative_speed_f64(speed);
                }
            }
            ui.separator();
            ui.label("moments:");
            for (at_s, what) in timeline.moments.iter().take(5) {
                if ui.small_button(format!("{at_s:.1} {what}")).clicked() {
                    seek_to.0 = Some((at_s - 5.0).max(0.0));
                }
            }
        });
        // ANCHOR_END: controls
        // ANCHOR: overview_plot
        let response = Plot::new("overview")
            .height(110.0)
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .show_y(false)
            .legend(Legend::default().position(Corner::LeftTop))
            .show(ui, |plot| {
                plot.line(Line::new(
                    "oven, degC",
                    PlotPoints::from(timeline.oven.clone()),
                ));
                let belt: Vec<[f64; 2]> =
                    timeline.belt.iter().map(|&[t, v]| [t, v * 400.0]).collect();
                plot.line(Line::new("belt speed x 400", PlotPoints::from(belt)));
                for (at_s, _) in &timeline.moments {
                    plot.vline(
                        VLine::new("moments", *at_s)
                            .color(BAD)
                            .style(LineStyle::dotted_dense()),
                    );
                }
                plot.vline(VLine::new("now", now).color(CURSOR).width(2.0));
                plot.pointer_coordinate()
            });
        if response.response.clicked()
            && let Some(point) = response.inner
        {
            seek_to.0 = Some(point.x.clamp(0.0, end));
        }
        // ANCHOR_END: overview_plot
    });

    egui::Panel::left("table")
        .default_size(560.0)
        .show(&mut root, |ui| {
            ui.heading("Replayed signals");
            signal_table(ui, &replayed, &rows, &timeline.commands, offset, now);
            ui.add_space(12.0);
            ui.label(
                "This app replays readings only. Commands that a controller gave \
                 to replayed actuators would go to the replay's log and fail with \
                 Failure::Replay: a replay never writes to the plant.",
            );
        });

    egui::CentralPanel::default().show(&mut root, |ui| {
        let height = ((ui.available_height() - 3.0 * 26.0) / 3.0).max(80.0);
        let find = |tag: &str| {
            replayed
                .signals
                .iter()
                .copied()
                .find(|&e| rows.get(e).is_ok_and(|(s, ..)| s.tag == tag))
        };
        for (tag, title) in [
            ("cell.oven_temp", "oven, degC (replayed)"),
            ("cell.belt_drive", "belt speed feedback, m/s (replayed)"),
            ("cell.heater", "heater contactor (replayed)"),
        ] {
            let Some((signal, _, history, _)) =
                find(tag).and_then(|e| rows.get(e).ok())
            else {
                continue;
            };
            ui.label(title);
            Plot::new(title)
                .height(height)
                .link_axis("time", [true, false])
                .show(ui, |plot| plot_history(plot, signal, history, offset, now));
        }
    });
    Ok(())
}

// ANCHOR: table
/// One row per signal: value (struck through unless good), device time and
/// quality as replayed; for an actuator, the command the recorded run had
/// given by now, from the file (this app has no controller of its own).
fn signal_table(
    ui: &mut egui::Ui,
    replayed: &Replayed,
    rows: &Query<(&Signal, &Reading, &History, Option<&ActuatorCommand>)>,
    commands: &[CommandEvent],
    offset: f64,
    now: f64,
) {
    egui::Grid::new("signals")
        .striped(true)
        .num_columns(5)
        .show(ui, |ui| {
            for header in ["signal", "value", "at (s)", "quality", "recorded command"] {
                ui.strong(header);
            }
            ui.end_row();
            for &entity in &replayed.signals {
                let Ok((signal, reading, _, command)) = rows.get(entity) else {
                    continue;
                };
                ui.label(&signal.tag);
                let mut text =
                    egui::RichText::new(show(reading.value, &signal.unit)).monospace();
                if !reading.quality.is_good() {
                    text = text.color(color(reading.quality)).strikethrough();
                }
                ui.label(text);
                if reading.has_value() {
                    ui.label(format!("{:.2}", reading.at_s - offset));
                } else {
                    ui.label("-");
                }
                ui.colored_label(color(reading.quality), reading.quality.to_string());
                let recorded = (commands.iter())
                    .rfind(|c| c.tag == signal.tag && c.at_s <= now + 1e-9);
                match (command, recorded) {
                    (Some(_), Some(c)) => {
                        let value =
                            c.value.map_or("-".into(), |v| show(v, &signal.unit));
                        let tone = match c.to.0 {
                            CommandState::Confirmed => GOOD,
                            CommandState::TimedOut | CommandState::Failed(_) => BAD,
                            _ => UNCERTAIN,
                        };
                        ui.colored_label(tone, format!("{value}: {}", c.to));
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}
// ANCHOR_END: table

/// A value with its unit; numbers that round to zero lose their sign.
fn show(value: Value, unit: &str) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Number(x) if x.abs() < 0.005 => format!("0.00 {unit}"),
        Value::Number(x) => format!("{x:.2} {unit}"),
    }
}

fn color(quality: Quality) -> egui::Color32 {
    match quality {
        Quality::Good => GOOD,
        Quality::Uncertain(_) => UNCERTAIN,
        Quality::Bad(_) => BAD,
    }
}

/// A signal's replayed history on the recording's timeline: solid while
/// good, dashed while uncertain, shaded while bad (as in Chapter 6).
fn plot_history(
    plot: &mut PlotUi,
    signal: &Signal,
    history: &History,
    offset: f64,
    now: f64,
) {
    let points: Vec<&HistoryPoint> = history.points.iter().collect();
    let steps = signal.value == ValueKind::Bool;
    // Runs of points of the same quality level, as in Chapter 6.
    let mut runs = points
        .chunk_by(|a, b| a.quality.level() == b.quality.level())
        .peekable();
    while let Some(run) = runs.next() {
        let (first, last) = (run[0], run[run.len() - 1]);
        // A run lasts until the next point, or until now if it is the last.
        let until = runs.peek().map_or(now, |next| next[0].at_s - offset);
        if first.quality.is_bad() {
            let range = first.at_s - offset..=until;
            plot.span(Span::new("bad", range).fill(BAD.gamma_multiply(0.25)));
        } else {
            let mut xy: Vec<[f64; 2]> = Vec::new();
            for point in run {
                if steps && let Some(&[_, y]) = xy.last() {
                    xy.push([point.at_s - offset, y]);
                }
                xy.push([point.at_s - offset, point.value]);
            }
            xy.push([until, last.value]);
            let line = Line::new(signal.tag.as_str(), PlotPoints::from(xy));
            plot.line(match first.quality {
                Quality::Good => line.color(GOOD),
                _ => line.color(UNCERTAIN).style(LineStyle::dashed_loose()),
            });
        }
    }
}
