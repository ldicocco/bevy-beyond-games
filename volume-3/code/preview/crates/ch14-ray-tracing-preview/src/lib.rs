//! Real-time ray tracing on the Mac, a preview (Chapter 14): Solari's
//! real-time lighting with MetalFX ray reconstruction, on Bevy at the head of
//! its pull request #26306.
//!
//! `denoise` holds MetalFX's quality modes and limits; `realtime` turns a
//! camera into one that renders with Solari and denoises with MetalFX;
//! `room` is the demo room of Bevy's own Solari example; `hall_rays` makes
//! Chapter 13's hall ready for rays; `measure` times frames offscreen.
//!
//! The hall is Chapter 13's, compiled from Chapter 13's own source files
//! against this Bevy: `hall`, `sun`, `sky`, `looks` and `photo` are those
//! files, unchanged.

pub mod controls;
pub mod denoise;
pub mod hall_rays;
pub mod measure;
pub mod realtime;
pub mod room;

// ANCHOR: chapter_13
#[path = "../../../../crates/ch13-realistic-views/src/hall.rs"]
pub mod hall;
#[path = "../../../../crates/ch13-realistic-views/src/looks.rs"]
pub mod looks;
#[path = "../../../../crates/ch13-realistic-views/src/photo.rs"]
pub mod photo;
#[path = "../../../../crates/ch13-realistic-views/src/sky.rs"]
pub mod sky;
#[path = "../../../../crates/ch13-realistic-views/src/sun.rs"]
pub mod sun;
// ANCHOR_END: chapter_13
