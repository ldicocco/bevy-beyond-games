//! Modbus: four tables of numbered bits and registers, and nothing more.
//!
//! The tag map's `address` column is the register map ([`address`]). The
//! [`ModbusServer`] serves the process image from it, and turns writes to
//! coils and holding registers into client writes; the [`ModbusSource`]
//! polls a device and feeds signals.

use std::collections::BTreeMap;

use tokio_modbus::ExceptionCode;
use twin2_signals::prelude::*;

pub mod address;
mod server;
mod source;

pub use address::{Encoding, ModbusAddress, Table, WordOrder};
pub use server::ModbusServer;
pub use source::ModbusSource;

use crate::image::{Layout, Snapshot, Writes};

/// The most bits one request may read, and the most registers.
const MAX_BITS: u16 = 2000;
const MAX_WORDS: u16 = 125;

/// One signal in the register map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPoint {
    pub address: ModbusAddress,
    /// The signal's index in the layout (and in the snapshot's points).
    pub index: usize,
    pub tag: String,
    pub value: ValueKind,
    pub unit: String,
    pub scale: f64,
    pub offset: f64,
    pub writable: bool,
}

impl MapPoint {
    /// Engineering value to raw value (the inverse of the tag map's scaling).
    pub fn raw(&self, value: Value) -> f64 {
        match value {
            Value::Bool(b) => f64::from(u8::from(b)),
            Value::Number(x) => (x - self.offset) / self.scale,
        }
    }

    /// Raw value to engineering value, of the signal's kind.
    pub fn engineering(&self, raw: f64) -> Value {
        match self.value {
            ValueKind::Bool => Value::Bool(raw != 0.0),
            ValueKind::Number => Value::Number(raw * self.scale + self.offset),
        }
    }
}

// ANCHOR: register_map
/// The register map of a process image, generated from the tag map's
/// addresses: which signal answers for each bit and register.
#[derive(Clone, Debug, Default)]
pub struct RegisterMap {
    pub version: u64,
    pub points: Vec<MapPoint>,
    /// Signals whose address is another protocol's: not served over Modbus.
    pub unmapped: Vec<String>,
    /// (table, first register) -> index into `points`.
    starts: BTreeMap<(Table, u16), usize>,
}

impl RegisterMap {
    /// Builds the map, or lists every problem: Modbus addresses that do not
    /// parse, points that overlap, numbers in bit tables, actuators in
    /// tables a client cannot write. A signal whose address names no Modbus
    /// table belongs to another protocol and is left out.
    pub fn new(layout: &Layout, writes: &Writes) -> Result<RegisterMap, Vec<String>> {
        let mut problems = Vec::new();
        let mut map = RegisterMap {
            version: layout.version,
            ..Default::default()
        };
        for (index, signal) in layout.signals.iter().enumerate() {
            if !address::is_modbus(&signal.address) {
                map.unmapped.push(signal.tag.clone());
                continue;
            }
            let address: ModbusAddress = match signal.address.parse() {
                Ok(address) => address,
                Err(problem) => {
                    problems.push(format!("{}: {problem}", signal.tag));
                    continue;
                }
            };
            if address.table.holds_bits() && signal.value == ValueKind::Number {
                problems.push(format!("{}: a number in a bit table", signal.tag));
            }
            let actuator = signal.kind == SignalKind::Actuator;
            if actuator && !address.table.is_writable() {
                problems
                    .push(format!("{}: an actuator in a read-only table", signal.tag));
            }
            map.points.push(MapPoint {
                address,
                index,
                tag: signal.tag.clone(),
                value: signal.value,
                unit: signal.unit.clone(),
                scale: signal.scale,
                offset: signal.offset,
                writable: writes.allows(&signal.tag, signal.kind),
            });
        }
        map.points
            .sort_by_key(|p| (p.address.table, p.address.number));
        for pair in map.points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.address.table == b.address.table
                && a.address.last() >= b.address.number
            {
                problems.push(format!("{} overlaps {}", b.tag, a.tag));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        for (i, point) in map.points.iter().enumerate() {
            map.starts
                .insert((point.address.table, point.address.number), i);
        }
        Ok(map)
    }
    // ANCHOR_END: register_map

    // ANCHOR: describe
    /// The map as a table for the people who program the clients: one line
    /// per point, in protocol addresses (counted from 0).
    pub fn describe(&self) -> String {
        let mut out = format!(
            "{:<5} {:<8} {:<8} {:<10} {:<22} {:<6} {}\n",
            "table", "address", "type", "access", "tag", "unit", "scale"
        );
        for point in &self.points {
            let address = point.address;
            let numbers = match address.width() {
                1 => address.number.to_string(),
                _ => format!("{}-{}", address.number, address.last()),
            };
            let (kind, order) = match address.encoding {
                Encoding::Bit => ("bit", None),
                Encoding::U16 => ("u16", None),
                Encoding::I16 => ("i16", None),
                Encoding::U32(order) => ("u32", Some(order)),
                Encoding::I32(order) => ("i32", Some(order)),
                Encoding::F32(order) => ("f32", Some(order)),
            };
            let kind = match order {
                Some(WordOrder::LowFirst) => format!("{kind}:cdab"),
                _ => kind.to_string(),
            };
            let access = if point.writable { "read/write" } else { "read" };
            let scale = match (point.scale, point.offset) {
                (1.0, 0.0) => String::new(),
                (scale, 0.0) => format!("x {scale}"),
                (scale, offset) => format!("x {scale} + {offset}"),
            };
            let line = format!(
                "{:<5} {numbers:<8} {kind:<8} {access:<10} {:<22} {:<6} {scale}",
                address.table.prefix(),
                point.tag,
                point.unit,
            );
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
    // ANCHOR_END: describe

    /// The point that covers `register` of `table`.
    pub fn find(&self, table: Table, register: u16) -> Option<&MapPoint> {
        let (_, &i) = self
            .starts
            .range((table, 0)..=(table, register))
            .next_back()?;
        let point = &self.points[i];
        (point.address.last() >= register).then_some(point)
    }

    /// One past the last bit or register used in `table`.
    pub fn extent(&self, table: Table) -> u32 {
        self.points
            .iter()
            .filter(|p| p.address.table == table)
            .map(|p| u32::from(p.address.last()) + 1)
            .max()
            .unwrap_or(0)
    }

    /// Checks a read of `count` items from `start`: within the table's
    /// extent, and not more than one request may carry.
    fn check_read(
        &self,
        table: Table,
        start: u16,
        count: u16,
    ) -> Result<(), ExceptionCode> {
        let max = if table.holds_bits() {
            MAX_BITS
        } else {
            MAX_WORDS
        };
        if count == 0 || count > max {
            return Err(ExceptionCode::IllegalDataValue);
        }
        if u32::from(start) + u32::from(count) > self.extent(table) {
            return Err(ExceptionCode::IllegalDataAddress);
        }
        Ok(())
    }

    // ANCHOR: read_words
    /// Answers a read of registers from the snapshot. Gaps between signals
    /// read as 0; a read past the last register is refused.
    pub fn read_words(
        &self,
        table: Table,
        start: u16,
        count: u16,
        snapshot: &Snapshot,
    ) -> Result<Vec<u16>, ExceptionCode> {
        self.check_read(table, start, count)?;
        let words = registers(start, count)
            .map(|register| match self.find(table, register) {
                Some(point) => {
                    let value = snapshot.points[point.index].value;
                    let encoded = point.address.encode(point.raw(value));
                    encoded[usize::from(register - point.address.number)]
                }
                None => 0,
            })
            .collect();
        Ok(words)
    }
    // ANCHOR_END: read_words

    /// Answers a read of bits from the snapshot.
    pub fn read_bits(
        &self,
        table: Table,
        start: u16,
        count: u16,
        snapshot: &Snapshot,
    ) -> Result<Vec<bool>, ExceptionCode> {
        self.check_read(table, start, count)?;
        let bits = registers(start, count)
            .map(|bit| {
                self.find(table, bit).is_some_and(|point| {
                    snapshot.points[point.index].value.to_f64() != 0.0
                })
            })
            .collect();
        Ok(bits)
    }

    /// The writes that a write of coils from `start` stands for, or the
    /// exception for the whole request: every coil must be writable.
    pub fn write_bits(
        &self,
        start: u16,
        bits: &[bool],
    ) -> Result<Vec<(String, Value)>, ExceptionCode> {
        let mut writes = Vec::with_capacity(bits.len());
        // A write past coil 65535 runs out of coils: refused, as a coil that
        // is not there.
        let mut coils = start..=u16::MAX;
        for &on in bits {
            match coils.next().and_then(|bit| self.find(Table::Coil, bit)) {
                Some(point) if point.writable => {
                    writes.push((point.tag.clone(), Value::Bool(on)));
                }
                _ => return Err(ExceptionCode::IllegalDataAddress),
            }
        }
        Ok(writes)
    }

    // ANCHOR: write_words
    /// The writes that a write of holding registers from `start` stands
    /// for. Every point it touches must be writable and written whole: half
    /// of a 32-bit value is refused, not merged.
    pub fn write_words(
        &self,
        start: u16,
        words: &[u16],
    ) -> Result<Vec<(String, Value)>, ExceptionCode> {
        let mut writes = Vec::new();
        let mut from = 0;
        while from < words.len() {
            // Past register 65535 there is nothing to write.
            let register = u16::try_from(usize::from(start) + from)
                .map_err(|_| ExceptionCode::IllegalDataAddress)?;
            let point = match self.find(Table::HoldingRegister, register) {
                Some(point) if point.writable && point.address.number == register => {
                    point
                }
                _ => return Err(ExceptionCode::IllegalDataAddress),
            };
            let to = from + usize::from(point.address.width());
            let Some(whole) = words.get(from..to) else {
                return Err(ExceptionCode::IllegalDataAddress);
            };
            let raw = point.address.decode(whole);
            writes.push((point.tag.clone(), point.engineering(raw)));
            from = to;
        }
        Ok(writes)
    }
    // ANCHOR_END: write_words
}

/// The `count` registers (or bits) from `start`. `check_read` has made sure
/// they exist, up to register 65535 at most, which `start..start + count`
/// would overflow on.
fn registers(start: u16, count: u16) -> impl Iterator<Item = u16> {
    (start..=u16::MAX).take(usize::from(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::ServedSignal;

    fn layout(rows: &[(&str, SignalKind, ValueKind, &str, f64)]) -> Layout {
        let signals = rows
            .iter()
            .map(|&(tag, kind, value, address, scale)| ServedSignal {
                tag: tag.into(),
                equipment: "Cell".into(),
                kind,
                value,
                unit: String::new(),
                address: address.into(),
                scale,
                offset: 0.0,
            })
            .collect();
        Layout {
            version: 1,
            signals,
        }
    }

    #[test]
    fn the_map_finds_points_and_refuses_overlaps() {
        use SignalKind::*;
        use ValueKind::*;
        let good = layout(&[
            ("a", Sensor, Number, "ir:0:u32", 1.0),
            ("b", Sensor, Number, "ir:2:f32", 1.0),
            ("c", Actuator, Number, "hr:0", 0.001),
        ]);
        let map = RegisterMap::new(&good, &Writes::AllActuators).unwrap();
        assert_eq!(map.find(Table::InputRegister, 1).unwrap().tag, "a");
        assert_eq!(map.find(Table::InputRegister, 3).unwrap().tag, "b");
        assert!(map.find(Table::InputRegister, 4).is_none());
        let writes = map.write_words(0, &[500]).unwrap();
        assert_eq!(writes, vec![("c".to_string(), Value::Number(0.5))]);

        let bad = layout(&[
            ("a", Sensor, Number, "ir:0:u32", 1.0),
            ("b", Sensor, Number, "ir:1", 1.0),
            ("c", Actuator, Bool, "di:0", 1.0),
        ]);
        let problems = RegisterMap::new(&bad, &Writes::None).unwrap_err();
        assert_eq!(problems.len(), 2, "{problems:?}");
    }

    fn snapshot(layout: Layout, values: &[Value]) -> Snapshot {
        let points = values
            .iter()
            .map(|&value| crate::image::Point {
                value,
                at_s: 0.0,
                quality: Quality::Good,
                command: None,
            })
            .collect();
        Snapshot {
            layout: std::sync::Arc::new(layout),
            points,
            now_s: 0.0,
            step: 1,
            epoch: std::time::SystemTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn reads_are_checked_and_gaps_read_as_zero() {
        use SignalKind::*;
        use ValueKind::*;
        let rows = [
            ("count", Sensor, Number, "ir:0:u32", 1.0),
            ("temp", Sensor, Number, "ir:4:i16", 0.1),
            ("barrier", Sensor, Bool, "di:1", 1.0),
        ];
        let map = RegisterMap::new(&layout(&rows), &Writes::None).unwrap();
        let values = [
            Value::Number(70_000.0),
            Value::Number(-1.5),
            Value::Bool(true),
        ];
        let snapshot = snapshot(layout(&rows), &values);
        // 70 000 is 0x0001_1170; register 2 and 3 are a gap; -15 is 0xfff1.
        let words = map.read_words(Table::InputRegister, 0, 5, &snapshot);
        assert_eq!(words, Ok(vec![0x0001, 0x1170, 0, 0, 0xfff1]));
        let bits = map.read_bits(Table::DiscreteInput, 0, 2, &snapshot);
        assert_eq!(bits, Ok(vec![false, true]));
        // Past the last register, nothing at all, or more than a request carries.
        let past = map.read_words(Table::InputRegister, 3, 3, &snapshot);
        assert_eq!(past, Err(ExceptionCode::IllegalDataAddress));
        let none = map.read_words(Table::InputRegister, 0, 0, &snapshot);
        assert_eq!(none, Err(ExceptionCode::IllegalDataValue));
        let many = map.read_bits(Table::DiscreteInput, 0, MAX_BITS + 1, &snapshot);
        assert_eq!(many, Err(ExceptionCode::IllegalDataValue));
        assert_eq!(map.extent(Table::Coil), 0);
    }

    #[test]
    fn a_write_covers_whole_writable_points_or_nothing() {
        use SignalKind::*;
        use ValueKind::*;
        let rows = [
            ("setpoint", Actuator, Number, "hr:0:f32", 1.0),
            ("speed", Actuator, Number, "hr:2", 1.0),
            ("limit", Actuator, Number, "hr:3", 1.0),
            ("heater", Actuator, Bool, "coil:0", 1.0),
            ("fan", Actuator, Bool, "coil:1", 1.0),
        ];
        let writes = Writes::tags(["setpoint", "speed", "heater"]);
        let map = RegisterMap::new(&layout(&rows), &writes).unwrap();
        let both = map.write_words(0, &[0x4336, 0x4000, 12]).unwrap();
        let expected = [("setpoint", 182.25), ("speed", 12.0)]
            .map(|(tag, x)| (tag.to_string(), Value::Number(x)));
        assert_eq!(both, expected);
        // Half of the float, a register no one may write, a coil likewise.
        let refused = Err(ExceptionCode::IllegalDataAddress);
        assert_eq!(map.write_words(1, &[0x4000]), refused);
        assert_eq!(map.write_words(0, &[0x4336]), refused);
        assert_eq!(map.write_words(2, &[12, 13]), refused);
        assert_eq!(map.write_bits(0, &[true, true]), refused);
        let heater = map.write_bits(0, &[true]).unwrap();
        assert_eq!(heater, [("heater".to_string(), Value::Bool(true))]);
    }

    #[test]
    fn the_last_register_can_be_read_and_written_and_nothing_past_it() {
        use SignalKind::*;
        use ValueKind::*;
        let rows = [
            ("count", Sensor, Number, "ir:65534:u32", 1.0),
            ("lamp", Actuator, Bool, "coil:65535", 1.0),
            ("speed", Actuator, Number, "hr:65535", 1.0),
        ];
        let map = RegisterMap::new(&layout(&rows), &Writes::AllActuators).unwrap();
        let values = [
            Value::Number(70_000.0),
            Value::Bool(true),
            Value::Number(7.0),
        ];
        let snapshot = snapshot(layout(&rows), &values);
        let words = map.read_words(Table::InputRegister, 65534, 2, &snapshot);
        assert_eq!(words, Ok(vec![0x0001, 0x1170]));
        let bits = map.read_bits(Table::Coil, 65535, 1, &snapshot);
        assert_eq!(bits, Ok(vec![true]));
        let lamp = map.write_bits(65535, &[false]).unwrap();
        assert_eq!(lamp, [("lamp".to_string(), Value::Bool(false))]);
        let speed = map.write_words(65535, &[9]).unwrap();
        assert_eq!(speed, [("speed".to_string(), Value::Number(9.0))]);
        // A request that runs past the last register is refused whole.
        let refused = Err(ExceptionCode::IllegalDataAddress);
        assert_eq!(map.write_bits(65535, &[false, false]), refused);
        assert_eq!(map.write_words(65535, &[9, 9]), refused);
        assert_eq!(map.write_bits(65534, &[false]), refused);
    }

    #[test]
    fn other_protocols_are_left_out_and_the_map_describes_itself() {
        use SignalKind::*;
        use ValueKind::*;
        let mixed = layout(&[
            ("bench.temp", Sensor, Number, "bench-1/temp", 1.0),
            ("cell.speed", Actuator, Number, "hr:0", 0.001),
            ("cell.temp", Sensor, Number, "ir:2:f32:cdab", 1.0),
        ]);
        let map = RegisterMap::new(&mixed, &Writes::AllActuators).unwrap();
        assert_eq!(map.unmapped, vec!["bench.temp".to_string()]);
        let table = map.describe();
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(lines.len(), 3, "{table}");
        assert!(
            lines[1].starts_with("ir    2-3      f32:cdab read "),
            "{table}"
        );
        assert!(lines[2].contains("read/write") && lines[2].ends_with("x 0.001"));
    }
}
