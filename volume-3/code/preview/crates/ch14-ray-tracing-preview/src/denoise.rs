//! The denoiser: Apple's MetalFX temporal denoised scaler, which Bevy calls
//! ray reconstruction, and the sizes Solari renders at in front of it.
//!
//! Nothing here needs a GPU: the rules are plain arithmetic, so that the
//! tests document them on any machine.

use bevy::prelude::*;

// ANCHOR: upscale
/// MetalFX's quality modes: how much smaller than the output Solari renders,
/// per axis, before MetalFX denoises the image and scales it up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Upscale {
    /// The output's size: denoising only.
    #[default]
    Native,
    /// Two thirds per axis, 44 % of the pixels.
    Quality,
    /// Half per axis, a quarter of the pixels.
    Balanced,
    /// A third per axis, a ninth of the pixels.
    Performance,
}

impl Upscale {
    pub const ALL: [Upscale; 4] = [
        Upscale::Native,
        Upscale::Quality,
        Upscale::Balanced,
        Upscale::Performance,
    ];

    /// The render size per axis, as a share of the output: the presets of
    /// `metalfx_wgpu` at the commit this chapter was tested with.
    pub fn scale(self) -> f32 {
        match self {
            Upscale::Native => 1.0,
            Upscale::Quality => 2.0 / 3.0,
            Upscale::Balanced => 0.5,
            Upscale::Performance => 1.0 / 3.0,
        }
    }

    /// The size Solari renders at for an output size, rounded per axis as
    /// `metalfx_wgpu` rounds it.
    pub fn render_size(self, output: UVec2) -> UVec2 {
        let s = self.scale();
        UVec2::new(
            (output.x as f32 * s).round().max(1.0) as u32,
            (output.y as f32 * s).round().max(1.0) as u32,
        )
    }

    /// The next mode that renders more pixels, if there is one.
    pub fn finer(self) -> Option<Upscale> {
        match self {
            Upscale::Native => None,
            Upscale::Quality => Some(Upscale::Native),
            Upscale::Balanced => Some(Upscale::Quality),
            Upscale::Performance => Some(Upscale::Balanced),
        }
    }
    // ANCHOR_END: upscale

    /// The next mode in `ALL`, round and round (for a key that cycles).
    pub fn next(self) -> Upscale {
        let i = Upscale::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Upscale::ALL[(i + 1) % Upscale::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Upscale::Native => "native",
            Upscale::Quality => "quality",
            Upscale::Balanced => "balanced",
            Upscale::Performance => "performance",
        }
    }

    pub fn from_name(name: &str) -> Option<Upscale> {
        Upscale::ALL.into_iter().find(|m| m.name() == name)
    }
}

// ANCHOR: limits
/// The largest upscale per axis that MetalFX's temporal denoised scaler
/// accepts on the author's M4 Pro, as macOS reports it
/// (`supportedInputContentMaxScaleForDevice`); the smallest is 1.
pub const MAX_UPSCALE: f32 = 3.0;
/// How far beyond the limits `metalfx_wgpu` lets a rounded size go.
pub const SCALE_TOLERANCE: f32 = 1e-3;

/// Whether MetalFX accepts rendering at `render` for an output of `output`.
pub fn accepts(output: UVec2, render: UVec2) -> bool {
    let per_axis = [
        output.x as f32 / render.x as f32,
        output.y as f32 / render.y as f32,
    ];
    per_axis
        .iter()
        .all(|s| *s + SCALE_TOLERANCE >= 1.0 && *s - SCALE_TOLERANCE <= MAX_UPSCALE)
}

/// The mode to use for an output size: the one asked for, or the next one
/// with more pixels whose rounded size MetalFX accepts. Bevy at the pull
/// request's head does not fall back: it panics with "Failed to create
/// MetalFxRenderContext: UnsupportedScale".
pub fn usable(output: UVec2, wanted: Upscale) -> Upscale {
    let mut mode = wanted;
    while !accepts(output, mode.render_size(output))
        && let Some(finer) = mode.finer()
    {
        mode = finer;
    }
    mode
}
// ANCHOR_END: limits

// ANCHOR: denoiser
/// What cleans up Solari's real-time image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Denoiser {
    /// Nothing: the raw image, one sample per pixel and frame.
    None,
    /// MetalFX ray reconstruction, in one of its quality modes.
    #[default]
    MetalFx,
}
// ANCHOR_END: denoiser

impl Denoiser {
    pub fn name(self) -> &'static str {
        match self {
            Denoiser::None => "none",
            Denoiser::MetalFx => "MetalFX",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finer_modes_render_more_pixels_down_to_native() {
        for mode in Upscale::ALL {
            let mut current = mode;
            while let Some(finer) = current.finer() {
                assert!(
                    finer.scale() > current.scale(),
                    "{finer:?} after {current:?}"
                );
                current = finer;
            }
            assert_eq!(current, Upscale::Native);
        }
    }

    #[test]
    fn next_visits_every_mode_once() {
        let mut mode = Upscale::Native;
        let mut seen = Vec::new();
        for _ in Upscale::ALL {
            seen.push(mode);
            mode = mode.next();
        }
        assert_eq!(seen, Upscale::ALL);
        assert_eq!(mode, Upscale::Native);
        assert_eq!(Upscale::from_name("ultra"), None);
    }

    #[test]
    fn metal_fx_scales_up_never_down() {
        let output = UVec2::new(1280, 720);
        assert!(accepts(output, output));
        assert!(!accepts(output, output * 2));
        // The smallest render size is one pixel, never zero.
        assert_eq!(Upscale::Performance.render_size(UVec2::ONE), UVec2::ONE);
    }

    #[test]
    fn usable_always_gives_a_size_metal_fx_accepts() {
        for width in (64..4000).step_by(37) {
            for height in (64..2400).step_by(53) {
                let output = UVec2::new(width, height);
                for wanted in Upscale::ALL {
                    let mode = usable(output, wanted);
                    assert!(accepts(output, mode.render_size(output)), "{output}");
                    assert!(mode.scale() >= wanted.scale());
                }
            }
        }
    }
}
