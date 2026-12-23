//! # twin2-protocols: industrial protocols over the signal layer
//!
//! The twin's version 2 speaks the plant's languages (Volume 2, Chapter 13)
//! in two roles:
//!
//! - **as a source** of the signal layer: a protocol client is a `twin2-io`
//!   driver whose values are `twin2_signals` [`DeviceUpdate`]s and whose
//!   commands are [`DeviceCommand`]s, so it feeds sensors and actuators
//!   through Chapter 6's device source: [`MqttSource`], [`OpcUaSource`],
//!   [`ModbusSource`], and for the book's ESP32 nodes (Chapter 14) the
//!   drivers of [`node`];
//! - **as a server** of its own signals: a [`ProcessImage`] is built in
//!   `SignalSystems::Publish` once per step, the servers answer from the
//!   latest one, and writes from clients come back as
//!   `ActuatorCommand::set` in `SignalSystems::Control`: [`MqttPublisher`],
//!   [`OpcUaServer`], [`ModbusServer`].
//!
//! Names follow one convention, so that a tag map is the only contract
//! between the twin and its clients:
//!
//! | | from the tag | example for `cell.oven_temp` |
//! |---|---|---|
//! | MQTT topic | root + tag, `.` as `/` | `plant/cell/oven_temp` |
//! | OPC UA node | the tag as string id | `ns=2;s=cell.oven_temp` |
//! | Modbus | the tag map's `address` column | `ir:2:f32` |
//!
//! Of the twin's crates, it depends on `twin2-io` and `twin2-signals`, and
//! for the nodes on the firmware's `twin2-messages`, `twin2-node-logic` and
//! `twin2-cell-logic`; never on `twin2-core`, `twin2-viz` or `twin2-app`.
//!
//! [`DeviceUpdate`]: twin2_signals::device::DeviceUpdate
//! [`DeviceCommand`]: twin2_signals::device::DeviceCommand

use std::collections::HashSet;

use bevy::prelude::*;
use twin2_io::{Driver, IoRuntime, LinkConfig, SpawnLinkExt};
use twin2_signals::{SignalSchedule, SignalSystems};

pub mod image;
pub mod modbus;
pub mod mqtt;
pub mod node;
pub mod opcua;
mod time;

pub use image::{
    ClientRequest, ClientWrote, Layout, Point, ProcessImage, ServedSignal,
    ServerWrites, Snapshot, WatchdogTripped, Writes,
};
pub use modbus::{ModbusServer, ModbusSource};
pub use mqtt::{MqttPublisher, MqttSource, Topics};
pub use opcua::{OpcUaServer, OpcUaSource};
pub use time::{system_time, unix_seconds};

/// Everything a user of the protocols usually needs.
pub mod prelude {
    pub use crate::image::{
        ClientRequest, ClientWrote, ProcessImage, ServerWrites, Snapshot,
        WatchdogTripped, Writes,
    };
    pub use crate::modbus::{ModbusAddress, ModbusServer, ModbusSource};
    pub use crate::mqtt::{MqttPublisher, MqttSource, Topics};
    pub use crate::opcua::{OpcUaServer, OpcUaSource};
    pub use crate::{ProtocolServer, ProtocolsPlugin, SpawnServerExt};
}

// ANCHOR: plugin
/// The server side of the protocols: the process image and the path of
/// client writes. Add it after `SignalsPlugin` and `TwinIoPlugin`. The
/// sources need no plugin of their own: they are drivers for Chapter 6's
/// `DeviceSourcePlugin`.
pub struct ProtocolsPlugin;

impl Plugin for ProtocolsPlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world().contains_resource::<IoRuntime>(),
            "add twin2_io::TwinIoPlugin before ProtocolsPlugin"
        );
        let schedule = app
            .world()
            .get_resource::<SignalSchedule>()
            .expect("add twin2_signals::SignalsPlugin before ProtocolsPlugin")
            .0;
        app.init_resource::<ProcessImage>().add_systems(
            schedule,
            (
                image::apply_client_writes.in_set(SignalSystems::Control),
                image::publish_image.in_set(SignalSystems::Publish),
            ),
        );
    }
}
// ANCHOR_END: plugin

// ANCHOR: protocol_server
/// A server over the process image: a `twin2-io` driver whose session runs
/// the server, and whose values are the requests of its clients.
pub trait ProtocolServer: Driver<In = ClientRequest, Out = ()> {
    /// Which actuators its clients may write.
    fn writes(&self) -> Writes;
    /// The watchdog of [`ServerWrites`], if any.
    fn watchdog_s(&self) -> Option<f64> {
        None
    }
    /// The actuators that keep their last command when it trips.
    fn watchdog_holds(&self) -> HashSet<String> {
        HashSet::new()
    }
}

/// Spawns servers from `Commands`.
pub trait SpawnServerExt {
    /// Spawns the server's link, as `spawn_link` does, with the
    /// [`ServerWrites`] that let its clients' writes into the world.
    fn spawn_server<S: ProtocolServer>(
        &mut self,
        name: impl Into<String>,
        server: S,
        config: LinkConfig,
    ) -> EntityCommands<'_>;
}

impl SpawnServerExt for Commands<'_, '_> {
    fn spawn_server<S: ProtocolServer>(
        &mut self,
        name: impl Into<String>,
        server: S,
        config: LinkConfig,
    ) -> EntityCommands<'_> {
        let writes = ServerWrites::new(server.writes(), server.watchdog_s())
            .holding(server.watchdog_holds());
        let mut link = self.spawn_link(name, server, config);
        link.insert(writes);
        link
    }
}
// ANCHOR_END: protocol_server
