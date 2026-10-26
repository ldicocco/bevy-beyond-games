use bevy::math::UVec2;
use ch14_ray_tracing_preview::denoise::{MAX_UPSCALE, Upscale, accepts, usable};

// ANCHOR: render_sizes_test
#[test]
fn render_sizes_follow_the_presets() {
    let hd = UVec2::new(1920, 1080);
    assert_eq!(Upscale::Native.render_size(hd), UVec2::new(1920, 1080));
    assert_eq!(Upscale::Quality.render_size(hd), UVec2::new(1280, 720));
    assert_eq!(Upscale::Balanced.render_size(hd), UVec2::new(960, 540));
    assert_eq!(Upscale::Performance.render_size(hd), UVec2::new(640, 360));
}
// ANCHOR_END: render_sizes_test

// ANCHOR: limits_test
#[test]
fn performance_mode_breaks_on_sizes_one_above_a_multiple_of_three() {
    // 1920 and 1080 divide by 3; MetalFX upscales by exactly 3.
    let hd = UVec2::new(1920, 1080);
    assert!(accepts(hd, Upscale::Performance.render_size(hd)));

    // 2560 = 3 * 853 + 1: the render width rounds down to 853, and
    // 2560 / 853 = 3.0012 is more than MetalFX allows.
    let qhd = UVec2::new(2560, 1440);
    let render = Upscale::Performance.render_size(qhd);
    assert_eq!(render, UVec2::new(853, 480));
    assert!(qhd.x as f32 / render.x as f32 > MAX_UPSCALE);
    assert!(!accepts(qhd, render));

    // So do other common widths: 1600, 1366, 1024.
    for width in [1600, 1366, 1024] {
        let output = UVec2::new(width, 900);
        assert!(!accepts(output, Upscale::Performance.render_size(output)));
    }
    // Above about 3,000 pixels the rounding error falls within the
    // tolerance: 3025 / 1008 = 3.0010.
    let wide = UVec2::new(3025, 1890);
    assert!(accepts(wide, Upscale::Performance.render_size(wide)));
}

#[test]
fn usable_falls_back_to_the_next_finer_mode() {
    let qhd = UVec2::new(2560, 1440);
    assert_eq!(usable(qhd, Upscale::Performance), Upscale::Balanced);
    assert_eq!(usable(qhd, Upscale::Balanced), Upscale::Balanced);
    let hd = UVec2::new(1920, 1080);
    assert_eq!(usable(hd, Upscale::Performance), Upscale::Performance);
}
// ANCHOR_END: limits_test

#[test]
fn every_other_mode_is_accepted_at_common_sizes() {
    let sizes = [
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (1600, 900),
        (1366, 768),
        (3024, 1964),
        (3456, 2234),
        (3840, 2160),
    ];
    for (w, h) in sizes {
        let output = UVec2::new(w, h);
        for mode in [Upscale::Native, Upscale::Quality, Upscale::Balanced] {
            assert!(
                accepts(output, mode.render_size(output)),
                "{mode:?} at {w}x{h}"
            );
        }
    }
}

#[test]
fn names_round_trip_and_modes_cycle() {
    for mode in Upscale::ALL {
        assert_eq!(Upscale::from_name(mode.name()), Some(mode));
    }
    assert_eq!(Upscale::Performance.next(), Upscale::Native);
}
