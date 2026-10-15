//! For readers without boards: Chapter 14's node, on the computer.
//!
//! - [`SimNode`]: the node's logic and MQTT session (`ch14-node-logic`, the
//!   firmware's code) against a simulated bench, on a thread of its own;
//! - [`Operator`]: a stand-in for the bench's operator panel, which sends
//!   the heartbeat the node watches and switches its relay;
//! - [`SimSht40`]: the simulated SHT40 on a simulated I2C bus;
//! - [`start_broker`]: an MQTT 5 broker in the process.
//!
//! The bench and the sensor are copies of Chapter 14's (`ch14-esp32`'s
//! `sim` module), which this crate cannot depend on without the workspace's
//! full Bevy.

mod bench;
mod broker;
mod node;
mod operator;
mod sht40;

pub use bench::{AMBIENT_C, Bench, HEATED_C, SimIo, TIME_CONSTANT_S};
pub use broker::start_broker;
pub use node::{SimNode, SimNodeConfig};
pub use operator::Operator;
pub use sht40::{Air, NoWait, SimSht40};
