//! The serial link: a `twin2-io` driver that speaks COBS frames on a serial
//! port, the ESP32's USB port or the simulated node's pseudo-terminal.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_serial::{SerialPortBuilderExt, SerialStream};
use twin2_io::prelude::*;
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::{HostMessage, NodeMessage};
use twin2_signals::prelude::*;

use crate::mapping::NodeMap;

/// Espressif's USB vendor ID, and the product ID of the USB-Serial-JTAG port
/// of the ESP32-C3, C6 and S3 (the same numbers `espflash` looks for).
pub const ESPRESSIF_VID: u16 = 0x303a;
pub const USB_SERIAL_JTAG_PID: u16 = 0x1001;

/// Finds the port to open: it may change between connections, since a USB
/// port disappears when its cable is pulled and may come back under
/// another name.
pub type FindPort = Box<dyn FnMut() -> Result<String, DriverError> + Send>;

// ANCHOR: driver
/// A node on a serial port. The driver only translates: frames to
/// `DeviceUpdate`s and `DeviceCommand`s to frames. Clocks, quality,
/// acknowledgments and heartbeats are the device source's job (Chapter 6).
pub struct SerialNode {
    find: FindPort,
    /// The port's speed. USB-Serial-JTAG ignores it; a pseudo-terminal on
    /// macOS refuses to have one set, so the simulated node's port uses 0.
    baud: u32,
    /// The node refreshes every point each second: this much silence means
    /// it is gone, even if the port is still there.
    silence: Duration,
}

/// An open port, the node's map from its `Hello`, and the messages that
/// arrived with the `Hello`.
pub struct Connection {
    port: SerialStream,
    map: NodeMap,
    deframer: Deframer<NodeMessage>,
    early: Vec<NodeMessage>,
}
// ANCHOR_END: driver

impl SerialNode {
    pub fn new(find: FindPort, baud: u32) -> Self {
        Self {
            find,
            baud,
            silence: Duration::from_secs(3),
        }
    }

    /// The port at `path`.
    pub fn at(path: impl Into<String>) -> Self {
        let path = path.into();
        Self::new(Box::new(move || Ok(path.clone())), 115_200)
    }

    /// The first ESP32 on USB, found by its vendor and product IDs.
    pub fn first_esp32() -> Self {
        Self::new(Box::new(find_esp32), 115_200)
    }
}

/// The port of the first USB-Serial-JTAG device.
pub fn find_esp32() -> Result<String, DriverError> {
    for port in serialport::available_ports()? {
        if let serialport::SerialPortType::UsbPort(usb) = &port.port_type
            && (usb.vid, usb.pid) == (ESPRESSIF_VID, USB_SERIAL_JTAG_PID)
        {
            return Ok(port.port_name);
        }
    }
    Err("no ESP32 on USB".into())
}

/// Encodes one message as a frame and writes it. No flush: on a serial port,
/// flushing waits until the bytes have left (`tcdrain`) and blocks a thread.
async fn send(
    port: &mut SerialStream,
    message: &HostMessage,
) -> Result<(), DriverError> {
    let mut buf = [0u8; MAX_FRAME];
    let bytes = frame::encode(message, &mut buf)?;
    port.write_all(bytes).await?;
    Ok(())
}

// ANCHOR: connect
impl Driver for SerialNode {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Connection;

    /// Opens the port, asks the node to introduce itself, and waits for its
    /// `Hello`: a link is up when the node has answered, not when a port
    /// opened. Whatever the port held from before is skipped.
    async fn connect(&mut self) -> Result<Connection, DriverError> {
        let path = (self.find)()?;
        let mut port = tokio_serial::new(&path, self.baud).open_native_async()?;
        send(&mut port, &HostMessage::Describe).await?;
        let mut deframer = Deframer::new();
        let mut received = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let n = timeout(deadline - Instant::now(), port.read(&mut buf))
                .await
                .map_err(|_| "no Hello from the node")??;
            if n == 0 {
                return Err("end of stream".into());
            }
            deframer.feed(&buf[..n], |m| received.extend(m.ok()));
            let hello = received
                .iter()
                .position(|m| matches!(m, NodeMessage::Hello(_)));
            if let Some(index) = hello {
                let early = received.split_off(index + 1);
                let Some(NodeMessage::Hello(hello)) = received.pop() else {
                    unreachable!("found above")
                };
                let map = NodeMap::from_hello(&hello)?;
                return Ok(Connection {
                    port,
                    map,
                    deframer,
                    early,
                });
            }
        }
    }
    // ANCHOR_END: connect

    // ANCHOR: run
    async fn run(
        &mut self,
        mut connection: Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let mut map = connection.map;
        let mut received = std::mem::take(&mut connection.early);
        let mut buf = [0u8; 256];
        let mut deadline = Instant::now() + self.silence;
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            for message in received.drain(..) {
                if let NodeMessage::Hello(hello) = &message {
                    map = NodeMap::from_hello(hello)?; // the node restarted
                }
                if let Some(update) = map.update(message) {
                    session.send(update).await?;
                }
            }
            tokio::select! {
                read = connection.port.read(&mut buf) => {
                    let n = read?;
                    if n == 0 {
                        return Err("end of stream".into());
                    }
                    deadline = Instant::now() + self.silence;
                    connection.deframer.feed(&buf[..n], |m| received.extend(m.ok()));
                }
                Some(command) = session.next_command() => match map.command(command) {
                    Ok(message) => send(&mut connection.port, &message).await?,
                    Err(refusal) => session.send(refusal).await?,
                },
                _ = sleep_until(deadline) => return Err("node silent".into()),
                _ = &mut stopping => return Ok(()),
            }
        }
    }
    // ANCHOR_END: run
}
