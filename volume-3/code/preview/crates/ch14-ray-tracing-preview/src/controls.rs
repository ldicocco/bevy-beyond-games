//! Keys and an overlay for a window with a `RealtimeCamera`: switch the
//! denoiser, its quality mode and ReSTIR while the scene runs, and see what
//! each costs.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

use crate::denoise::Denoiser;
use crate::realtime::{AppliedDenoiser, DenoiserSupport, RealtimeCamera};

/// Adds the keys and the overlay.
pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, spawn_overlay)
            .add_systems(Update, (keys, overlay));
    }
}

#[derive(Component)]
struct Overlay;

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        Overlay,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(12.0),
            bottom: px(12.0),
            padding: px(6.0).all(),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
    ));
}

// ANCHOR: keys
/// 1: denoiser on or off; 2: the next quality mode; R: ReSTIR on or off.
/// Not D or M: Bevy's free camera flies sideways with D and grabs the
/// cursor with M.
fn keys(input: Res<ButtonInput<KeyCode>>, mut cameras: Query<&mut RealtimeCamera>) {
    for mut camera in &mut cameras {
        if input.just_pressed(KeyCode::Digit1) {
            camera.denoiser = match camera.denoiser {
                Denoiser::None => Denoiser::MetalFx,
                Denoiser::MetalFx => Denoiser::None,
            };
        }
        if input.just_pressed(KeyCode::Digit2) {
            camera.upscale = camera.upscale.next();
        }
        if input.just_pressed(KeyCode::KeyR) {
            camera.restir = !camera.restir;
        }
    }
}
// ANCHOR_END: keys

fn overlay(
    mut text: Single<&mut Text, With<Overlay>>,
    cameras: Query<(&RealtimeCamera, Option<&AppliedDenoiser>)>,
    support: Option<Res<DenoiserSupport>>,
    diagnostics: Res<DiagnosticsStore>,
) {
    let Ok((settings, applied)) = cameras.single() else {
        return;
    };
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let mut lines = vec![format!("frame {frame_ms:.1} ms")];
    match applied {
        Some(applied) if applied.denoiser == Denoiser::MetalFx => {
            let render = applied.upscale.render_size(applied.output);
            lines.push(format!(
                "[1] MetalFX {} : {}x{} -> {}x{}",
                applied.upscale.name(),
                render.x,
                render.y,
                applied.output.x,
                applied.output.y
            ));
        }
        _ if support.is_some_and(|s| !s.0) => {
            lines.push("no denoiser on this machine".into());
        }
        _ => lines.push(format!(
            "[1] no denoiser (MetalFX {})",
            settings.upscale.name()
        )),
    }
    lines.push("[2] next quality mode".into());
    lines.push(format!(
        "[R] ReSTIR {}",
        if settings.restir { "on" } else { "off" }
    ));
    text.0 = lines.join("\n");
}
