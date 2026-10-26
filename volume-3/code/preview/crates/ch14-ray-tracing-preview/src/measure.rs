//! Measuring frame times offscreen: an image as the camera's target, the
//! CPU waiting for the GPU at the end of every frame, and a warm-up counted
//! in seconds.

use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::render::render_resource::{PollType, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderDevice;
use bevy::render::{Render, RenderApp, RenderSystems};

// ANCHOR: stats
/// Frame times, summarized. The mean is what a run sustains; the median,
/// the 10th and the 90th percentile show how steady it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    pub frames: usize,
    pub mean_ms: f64,
    pub median_ms: f64,
    pub p10_ms: f64,
    pub p90_ms: f64,
}

impl FrameStats {
    pub fn from_times(times_ms: &[f64]) -> Option<FrameStats> {
        if times_ms.is_empty() {
            return None;
        }
        let mut sorted = times_ms.to_vec();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
        Some(FrameStats {
            frames: sorted.len(),
            mean_ms: sorted.iter().sum::<f64>() / sorted.len() as f64,
            median_ms: at(0.5),
            p10_ms: at(0.1),
            p90_ms: at(0.9),
        })
    }
}
// ANCHOR_END: stats

// ANCHOR: wait_for_gpu
/// Makes the CPU wait for the GPU at the end of every frame. A window paces
/// an app through its swap chain; offscreen, nothing does, and the CPU would
/// run ahead of the GPU until some queue fills. With the wait, a frame's
/// time is its CPU time plus its GPU time, without overlap: a little more
/// than in a window, but the same from run to run.
pub struct WaitForGpuPlugin;

impl Plugin for WaitForGpuPlugin {
    fn build(&self, app: &mut App) {
        app.sub_app_mut(RenderApp)
            .add_systems(Render, wait_for_gpu.in_set(RenderSystems::Cleanup));
    }
}

/// The frame's work was submitted in `RenderSystems::Render`, just before.
fn wait_for_gpu(render_device: Res<RenderDevice>) {
    let _ = render_device.poll(PollType::Wait {
        submission_index: None,
        timeout: None,
    });
}
// ANCHOR_END: wait_for_gpu

// ANCHOR: frame_timer
/// Records frame times once the warm-up is over. The warm-up is a duration,
/// not a number of frames: while assets download and pipelines compile, a
/// frame has almost nothing to draw and takes 2 ms, so 300 frames can be
/// over before the scene is.
#[derive(Resource, Debug)]
pub struct FrameTimer {
    pub warmup: Duration,
    pub frames: usize,
    started_at: Option<u32>,
    times_ms: Vec<f64>,
}

impl FrameTimer {
    pub fn new(warmup: Duration, frames: usize) -> FrameTimer {
        FrameTimer {
            warmup,
            frames,
            started_at: None,
            times_ms: Vec::with_capacity(frames),
        }
    }

    /// The frame on which measuring began, once it has.
    pub fn started_at(&self) -> Option<u32> {
        self.started_at
    }

    pub fn is_done(&self) -> bool {
        self.times_ms.len() >= self.frames
    }

    pub fn stats(&self) -> Option<FrameStats> {
        FrameStats::from_times(&self.times_ms)
    }
}

/// Adds `record_frame_times` for a `FrameTimer` resource.
pub struct FrameTimerPlugin;

impl Plugin for FrameTimerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, record_frame_times);
    }
}

fn record_frame_times(
    timer: Option<ResMut<FrameTimer>>,
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
) {
    let Some(mut timer) = timer else {
        return;
    };
    if timer.started_at.is_none() {
        if time.elapsed() >= timer.warmup {
            timer.started_at = Some(frame.0);
        }
        return;
    }
    if !timer.is_done() {
        timer.times_ms.push(time.delta_secs_f64() * 1000.0);
    }
}
// ANCHOR_END: frame_timer

/// An image a camera can render into and a screenshot can copy from.
pub fn offscreen_target(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    let mut target =
        Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    images.add(target)
}
