//! A Modbus TCP device as a source of signals: a poll loop.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval, timeout};
use tokio_modbus::client::{Client, Context, Reader, Writer, tcp};
use tokio_modbus::{ExceptionCode, Slave};
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;

use super::{ModbusAddress, Table};

/// One signal the source reads: its address in the tag map, parsed.
#[derive(Clone, Debug)]
struct Point {
    address: String,
    modbus: ModbusAddress,
}

/// One request of the poll: adjacent points of one table.
#[derive(Clone, Debug, PartialEq)]
struct Block {
    table: Table,
    start: u16,
    count: u16,
    points: Vec<usize>,
}

// ANCHOR: modbus_source
/// Polls a Modbus device and feeds its signals: every point the tag map
/// names, adjacent points of a table in one request. Modbus has no clock
/// and no quality, so values are stamped on arrival and good unless the
/// device answers with an exception.
pub struct ModbusSource {
    transport: Transport,
    unit: u8,
    points: Vec<Point>,
    blocks: Vec<Block>,
    poll: Duration,
    timeout: Duration,
    heartbeat: Option<u16>,
}

/// How the source reaches its device.
#[derive(Clone, Debug)]
pub enum Transport {
    /// Modbus TCP.
    Tcp(SocketAddr),
    /// Modbus RTU on a serial port (feature `rtu`).
    #[cfg(feature = "rtu")]
    Rtu { path: String, baud_rate: u32 },
}

impl ModbusSource {
    /// A source for the given signals of the device at `addr`, unit 1,
    /// polled every 100 ms with a 500 ms timeout per request.
    pub fn new<'a>(
        addr: SocketAddr,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Result<Self, String> {
        Self::with_transport(Transport::Tcp(addr), signals)
    }

    // ANCHOR: rtu
    /// A source for a device on a serial line (RS-485, usually through a
    /// USB adapter), with Modbus RTU framing: `/dev/ttyUSB0` at 19200 baud.
    #[cfg(feature = "rtu")]
    pub fn rtu<'a>(
        path: impl Into<String>,
        baud_rate: u32,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Result<Self, String> {
        let path = path.into();
        Self::with_transport(Transport::Rtu { path, baud_rate }, signals)
    }
    // ANCHOR_END: rtu

    fn with_transport<'a>(
        transport: Transport,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Result<Self, String> {
        let points = signals
            .into_iter()
            .map(|signal| {
                let modbus = signal.address.parse::<ModbusAddress>();
                modbus.map(|modbus| Point {
                    address: signal.address.clone(),
                    modbus,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let blocks = plan(&points);
        Ok(Self {
            transport,
            unit: 1,
            points,
            blocks,
            poll: Duration::from_millis(100),
            timeout: Duration::from_millis(500),
            heartbeat: None,
        })
    }

    pub fn unit(mut self, unit: u8) -> Self {
        self.unit = unit;
        self
    }

    pub fn poll_every(mut self, poll: Duration) -> Self {
        self.poll = poll;
        self
    }

    /// How long one request may take before the session counts as broken.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Writes heartbeats (`DeviceCommand::Heartbeat`) to this holding
    /// register, for a device with a communication watchdog.
    pub fn heartbeat_register(mut self, register: u16) -> Self {
        self.heartbeat = Some(register);
        self
    }

    /// The requests of one poll: (table, first, count).
    pub fn requests(&self) -> Vec<(Table, u16, u16)> {
        self.blocks
            .iter()
            .map(|b| (b.table, b.start, b.count))
            .collect()
    }
}
// ANCHOR_END: modbus_source

// ANCHOR: plan
/// Groups the points into requests: per table, adjacent points (no gap)
/// in one request, up to the most one request may carry. A gap starts a
/// new request, because many devices refuse to read registers they do not
/// have.
fn plan(points: &[Point]) -> Vec<Block> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by_key(|&i| (points[i].modbus.table, points[i].modbus.number));
    let mut blocks: Vec<Block> = Vec::new();
    for i in order {
        let address = points[i].modbus;
        let max = if address.table.holds_bits() {
            2000
        } else {
            125
        };
        if let Some(block) = blocks.last_mut()
            && block.table == address.table
            && u32::from(block.start) + u32::from(block.count)
                == u32::from(address.number)
            && block.count + address.width() <= max
        {
            block.count += address.width();
            block.points.push(i);
            continue;
        }
        blocks.push(Block {
            table: address.table,
            start: address.number,
            count: address.width(),
            points: vec![i],
        });
    }
    blocks
}
// ANCHOR_END: plan

impl ModbusSource {
    /// Reads one block. The outer error is the transport's (the session is
    /// over); the inner one the device's exception (the values are bad).
    async fn read(
        &self,
        context: &mut Context,
        block: &Block,
    ) -> Result<Result<Vec<u16>, ExceptionCode>, DriverError> {
        let (start, count) = (block.start, block.count);
        let request = async {
            let raw: Result<Vec<u16>, ExceptionCode> = match block.table {
                Table::Coil => (context.read_coils(start, count).await?).map(bits),
                Table::DiscreteInput => {
                    (context.read_discrete_inputs(start, count).await?).map(bits)
                }
                Table::InputRegister => {
                    (context.read_input_registers(start, count).await?).map(words)
                }
                Table::HoldingRegister => {
                    (context.read_holding_registers(start, count).await?).map(words)
                }
            };
            Ok::<_, tokio_modbus::Error>(raw)
        };
        let answer = timeout(self.timeout, request)
            .await
            .map_err(|_| no_answer(self.timeout))??;
        Ok(answer)
    }

    /// The values of a block's points, from the words or bits read.
    fn values(&self, block: &Block, words: &[u16]) -> Vec<(String, f64)> {
        block
            .points
            .iter()
            .map(|&i| {
                let point = &self.points[i];
                let from = usize::from(point.modbus.number - block.start);
                let to = from + usize::from(point.modbus.width());
                (point.address.clone(), point.modbus.decode(&words[from..to]))
            })
            .collect()
    }

    /// Writes a command: a coil, or the registers of a holding register
    /// point. Returns whether the device accepted it.
    async fn write(
        &self,
        context: &mut Context,
        address: &str,
        raw: Value,
    ) -> Result<bool, DriverError> {
        let Some(point) = self.points.iter().find(|p| p.address == address) else {
            return Ok(false);
        };
        let modbus = point.modbus;
        let request = async {
            match (modbus.table, raw) {
                (Table::Coil, raw) => {
                    context
                        .write_single_coil(modbus.number, raw.to_f64() != 0.0)
                        .await
                }
                (Table::HoldingRegister, raw) => {
                    let words = modbus.encode(raw.to_f64());
                    if words.len() == 1 {
                        context.write_single_register(modbus.number, words[0]).await
                    } else {
                        context
                            .write_multiple_registers(modbus.number, &words)
                            .await
                    }
                }
                _ => Ok(Err(ExceptionCode::IllegalFunction)),
            }
        };
        let answer = timeout(self.timeout, request)
            .await
            .map_err(|_| no_answer(self.timeout))??;
        Ok(answer.is_ok())
    }
}

fn no_answer(timeout: Duration) -> String {
    format!("no answer within {} ms", timeout.as_millis())
}

// ANCHOR: rtu_connect
/// Opens a serial port and puts Modbus RTU framing on it: from here on, the
/// `Context` is the same as over TCP.
#[cfg(feature = "rtu")]
fn rtu_context(
    path: &str,
    baud_rate: u32,
    slave: Slave,
) -> Result<Context, DriverError> {
    let builder = tokio_serial::new(path, baud_rate);
    let port = tokio_serial::SerialStream::open(&builder)?;
    Ok(tokio_modbus::client::rtu::attach_slave(port, slave))
}
// ANCHOR_END: rtu_connect

/// Bits as words of 0 and 1, so that one decoder handles both.
fn bits(values: Vec<bool>) -> Vec<u16> {
    values.into_iter().map(u16::from).collect()
}

fn words(values: Vec<u16>) -> Vec<u16> {
    values
}

// ANCHOR: source_driver
impl Driver for ModbusSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Context;

    async fn connect(&mut self) -> Result<Context, DriverError> {
        let slave = Slave(self.unit);
        let mut context = match &self.transport {
            Transport::Tcp(addr) => tcp::connect_slave(*addr, slave)
                .await
                .map_err(|error| format!("connect: {}", error.kind()))?,
            #[cfg(feature = "rtu")]
            Transport::Rtu { path, baud_rate } => rtu_context(path, *baud_rate, slave)?,
        };
        // An open connection proves nothing about the device behind it (a
        // gateway, a hung device): the link is up once the device answers.
        if let Some(block) = self.blocks.first() {
            // An exception is an answer too.
            let _answer = self.read(&mut context, block).await?;
        }
        Ok(context)
    }

    async fn run(
        &mut self,
        mut context: Context,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let mut ticks = interval(self.poll);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                _ = ticks.tick() => {
                    for block in &self.blocks {
                        // A timeout or a broken connection ends the session:
                        // a late answer would be taken for the next one.
                        let answer = self.read(&mut context, block).await?;
                        let (raw, quality) = match &answer {
                            Ok(raw) => (raw.clone(), Quality::Good),
                            Err(_) => (vec![0; usize::from(block.count)],
                                       Quality::Bad(Cause::Device)),
                        };
                        for (address, value) in self.values(block, &raw) {
                            let raw = if block.table.holds_bits() {
                                Value::Bool(value != 0.0)
                            } else {
                                Value::Number(value)
                            };
                            let update = DeviceUpdate::Value {
                                address,
                                raw,
                                device_time_s: None, // no clock: stamped on arrival
                                quality,
                            };
                            session.send(update).await?;
                        }
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { seq, address, raw }) => {
                        let ok = self.write(&mut context, &address, raw).await?;
                        session.send(DeviceUpdate::Ack { seq, ok }).await?;
                    }
                    Some(DeviceCommand::Heartbeat { seq }) => {
                        if let Some(register) = self.heartbeat {
                            let beat = context.write_single_register(register, seq as u16);
                            let answer = timeout(self.timeout, beat)
                                .await
                                .map_err(|_| no_answer(self.timeout))??;
                            // An exception: the device has no such register.
                            let _ = answer;
                        }
                    }
                    None => return Ok(()),
                },
                _ = &mut stopping => {
                    let _ = context.disconnect().await;
                    return Ok(());
                }
            }
        }
    }
}
// ANCHOR_END: source_driver

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_points_share_a_request() {
        let points: Vec<Point> =
            ["ir:0:u32", "ir:2:f32", "ir:10", "di:0", "di:1", "coil:3"]
                .iter()
                .map(|a| Point {
                    address: a.to_string(),
                    modbus: a.parse().unwrap(),
                })
                .collect();
        let requests: Vec<_> = plan(&points)
            .iter()
            .map(|b| (b.table, b.start, b.count))
            .collect();
        assert_eq!(
            requests,
            vec![
                (Table::Coil, 3, 1),
                (Table::DiscreteInput, 0, 2),
                (Table::InputRegister, 0, 4),
                (Table::InputRegister, 10, 1),
            ]
        );
    }

    #[test]
    fn a_request_carries_at_most_125_registers() {
        let points: Vec<Point> = (0..130)
            .map(|number| {
                let address = format!("hr:{number}");
                let modbus = address.parse().unwrap();
                Point { address, modbus }
            })
            .collect();
        let counts: Vec<u16> = plan(&points).iter().map(|b| b.count).collect();
        assert_eq!(counts, [125, 5]);
    }
}
