//! Chapter 19, Virtual Commissioning and Hardware in the Loop: the pieces
//! the chapter's programs share.
//!
//! - [`twin`]: the twin for commissioning: the physical mode at real time,
//!   with its robot cell under outside control and a Modbus server;
//! - [`monitor`]: the cell seen from the plant, while a controller outside
//!   the twin runs it;
//! - [`soft_plc`]: the cell's sequence run against the twin over Modbus, as
//!   a PLC's Modbus master runs a program against remote I/O;
//! - [`faults`]: faults on purpose, a commissioning test suite for any
//!   controller of the cell;
//! - [`cable`]: a TCP proxy that can be cut, between a controller and the
//!   twin.

pub mod cable;
pub mod faults;
pub mod monitor;
pub mod soft_plc;
pub mod twin;
