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
    /// (table, first register) -> index into `points`.
    starts: BTreeMap<(Table, u16), usize>,
}

impl RegisterMap {
    /// Builds the map, or lists every problem: addresses that do not parse,
    /// points that overlap, numbers in bit tables, actuators in tables a
    /// client cannot write.
    pub fn new(layout: &Layout, writes: &Writes) -> Result<RegisterMap, Vec<String>> {
        let mut problems = Vec::new();
        let mut map = RegisterMap {
            version: layout.version,
            ..Default::default()
        };
        for (index, signal) in layout.signals.iter().enumerate() {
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
        let mut words = Vec::with_capacity(usize::from(count));
        for register in start..start + count {
            let word = match self.find(table, register) {
                Some(point) => {
                    let value = snapshot.points[point.index].value;
                    let encoded = point.address.encode(point.raw(value));
                    encoded[usize::from(register - point.address.number)]
                }
                None => 0,
            };
            words.push(word);
        }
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
        let bits = (start..start + count)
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
        for (bit, &on) in (start..).zip(bits) {
            match self.find(Table::Coil, bit) {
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
        let mut register = start;
        let end = u32::from(start) + words.len() as u32;
        while u32::from(register) < end {
            let point = match self.find(Table::HoldingRegister, register) {
                Some(point) if point.writable && point.address.number == register => {
                    point
                }
                _ => return Err(ExceptionCode::IllegalDataAddress),
            };
            let width = point.address.width();
            if u32::from(register) + u32::from(width) > end {
                return Err(ExceptionCode::IllegalDataAddress);
            }
            let from = usize::from(register - start);
            let raw = point
                .address
                .decode(&words[from..from + usize::from(width)]);
            writes.push((point.tag.clone(), point.engineering(raw)));
            register += width;
        }
        Ok(writes)
    }
    // ANCHOR_END: write_words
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
}
