//! Realistic views (Chapter 13): the twin's hall drawn twice, as an
//! engineering drawing and as it looks, from one world.
//!
//! `hall` builds the hall and the line on two render layers; `sun` computes
//! where the sun stands for a site and a moment; `sky` puts Bevy's atmosphere
//! and that sun over the hall; `looks` holds the two cameras and the quality
//! levels of the realistic one; `photo` turns the scene into one that
//! Solari's path tracer can render. `register` places a scanned hall in the
//! twin's coordinates, and `capture` makes a stand-in for one.

pub mod capture;
pub mod hall;
pub mod looks;
pub mod photo;
pub mod register;
pub mod sky;
pub mod sun;
