//! The serial link: the `twin2-io` driver for COBS frames, in
//! `twin2-protocols` (feature `serial`) since the twin's turn of Chapter 14.

pub use twin2_protocols::node::{
    ESPRESSIF_VID, FindPort, SerialNode, USB_SERIAL_JTAG_PID, find_esp32,
};
