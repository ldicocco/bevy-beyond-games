//! Volume 3, Chapter 15: multi-user tools.
//!
//! One process runs the line and decides what happens (the authority);
//! clients mirror its world through replication and send it commands.
//! `model`, `sim` and `commands` know nothing about networking; the
//! adapters carry the same model over `bevy_replicon` with a transport, or
//! over lightyear.

pub mod chute;
pub mod chute_trial;
pub mod commands;
pub mod desk;
pub mod identity;
pub mod local;
pub mod model;
pub mod net_lightyear;
pub mod net_replicon;
pub mod relay;
pub mod sim;
pub mod smooth;
pub mod stack;
pub mod trial;
pub mod view;
