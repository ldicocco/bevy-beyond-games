//! Modbus addresses as the tag map writes them, and how values are stored in
//! 16-bit registers.
//!
//! Grammar: `<table>:<number>[:<type>[:<word order>]]`
//!
//! - table: `coil`, `di` (discrete input), `ir` (input register), `hr`
//!   (holding register);
//! - number: the protocol address, counted from 0 (the "40001" notation of
//!   many manuals counts from 1 and puts the table in the first digit);
//! - type, registers only: `u16` (the default), `i16`, `u32`, `i32`, `f32`;
//! - word order, 32-bit types only: `abcd` (the default: high word first)
//!   or `cdab` (low word first).
//!
//! Examples: `di:0`, `coil:7`, `ir:100`, `ir:0:u32`, `ir:2:f32`,
//! `hr:10:f32:cdab`.

use std::fmt;
use std::str::FromStr;

// ANCHOR: table
/// The four tables of a Modbus device: two of bits, two of 16-bit words;
/// in each pair, one the client may only read, one it may also write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Table {
    /// Bits a client reads and writes (outputs).
    Coil,
    /// Bits a client only reads (inputs).
    DiscreteInput,
    /// Words a client only reads (measurements).
    InputRegister,
    /// Words a client reads and writes (setpoints, parameters).
    HoldingRegister,
}
// ANCHOR_END: table

impl Table {
    pub fn holds_bits(self) -> bool {
        matches!(self, Table::Coil | Table::DiscreteInput)
    }

    /// Whether a client may write it.
    pub fn is_writable(self) -> bool {
        matches!(self, Table::Coil | Table::HoldingRegister)
    }

    /// The table's name in the tag map: `coil`, `di`, `ir`, `hr`.
    pub fn prefix(self) -> &'static str {
        match self {
            Table::Coil => "coil",
            Table::DiscreteInput => "di",
            Table::InputRegister => "ir",
            Table::HoldingRegister => "hr",
        }
    }
}

// ANCHOR: encoding
/// How a value is stored: one bit, or one or two 16-bit registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    Bit,
    U16,
    I16,
    U32(WordOrder),
    I32(WordOrder),
    F32(WordOrder),
}

/// Which half of a 32-bit value comes first. Each register is big-endian
/// (bytes A B in register 1, C D in register 2, A most significant); the
/// order of the two registers is the device's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WordOrder {
    /// `abcd`: the high word in the first register (Modbus' own byte order
    /// carried over to words; the default).
    #[default]
    HighFirst,
    /// `cdab`: the low word in the first register ("word swapped").
    LowFirst,
}
// ANCHOR_END: encoding

/// A point in a Modbus device: table, first register (or bit), encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModbusAddress {
    pub table: Table,
    pub number: u16,
    pub encoding: Encoding,
}

impl ModbusAddress {
    /// How many bits or registers the point occupies.
    pub fn width(&self) -> u16 {
        match self.encoding {
            Encoding::Bit | Encoding::U16 | Encoding::I16 => 1,
            Encoding::U32(_) | Encoding::I32(_) | Encoding::F32(_) => 2,
        }
    }

    /// The last bit or register the point occupies.
    pub fn last(&self) -> u16 {
        self.number + (self.width() - 1)
    }

    // ANCHOR: encode
    /// A raw value (the engineering value before scaling, see the tag
    /// map's `scale` and `offset`) as register contents. Integers are
    /// rounded and saturate at the limits of their type.
    pub fn encode(&self, raw: f64) -> Vec<u16> {
        let pair = |bits: u32, order: WordOrder| {
            let (high, low) = ((bits >> 16) as u16, bits as u16);
            match order {
                WordOrder::HighFirst => vec![high, low],
                WordOrder::LowFirst => vec![low, high],
            }
        };
        match self.encoding {
            Encoding::Bit => vec![u16::from(raw != 0.0)],
            Encoding::U16 => vec![raw.round() as u16],
            Encoding::I16 => vec![raw.round() as i16 as u16],
            Encoding::U32(order) => pair(raw.round() as u32, order),
            Encoding::I32(order) => pair(raw.round() as i32 as u32, order),
            Encoding::F32(order) => pair((raw as f32).to_bits(), order),
        }
    }

    /// Register contents as a raw value: the inverse of [`encode`].
    ///
    /// [`encode`]: Self::encode
    pub fn decode(&self, words: &[u16]) -> f64 {
        let pair = |order: WordOrder| -> u32 {
            let (high, low) = match order {
                WordOrder::HighFirst => (words[0], words[1]),
                WordOrder::LowFirst => (words[1], words[0]),
            };
            (u32::from(high) << 16) | u32::from(low)
        };
        match self.encoding {
            Encoding::Bit => f64::from(u8::from(words[0] != 0)),
            Encoding::U16 => f64::from(words[0]),
            Encoding::I16 => f64::from(words[0] as i16),
            Encoding::U32(order) => f64::from(pair(order)),
            Encoding::I32(order) => f64::from(pair(order) as i32),
            Encoding::F32(order) => f64::from(f32::from_bits(pair(order))),
        }
    }
    // ANCHOR_END: encode
}

/// Whether an address names a Modbus table (`coil:`, `di:`, `ir:`, `hr:`),
/// rather than a point of another protocol.
pub fn is_modbus(text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(table, _)| matches!(table, "coil" | "di" | "ir" | "hr"))
}

impl FromStr for ModbusAddress {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut parts = text.split(':');
        let table = match parts.next() {
            Some("coil") => Table::Coil,
            Some("di") => Table::DiscreteInput,
            Some("ir") => Table::InputRegister,
            Some("hr") => Table::HoldingRegister,
            _ => return Err(format!("`{text}`: no Modbus table (coil, di, ir, hr)")),
        };
        let number: u16 = parts
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| format!("`{text}`: no register number (0 to 65535)"))?;
        let kind = parts.next();
        let order = match parts.next() {
            None | Some("abcd") => WordOrder::HighFirst,
            Some("cdab") => WordOrder::LowFirst,
            Some(other) => {
                return Err(format!("`{text}`: unknown word order `{other}`"));
            }
        };
        if parts.next().is_some() {
            return Err(format!("`{text}`: too many parts"));
        }
        let encoding = match (table.holds_bits(), kind) {
            (true, None) => Encoding::Bit,
            (true, Some(_)) => return Err(format!("`{text}`: a bit has no type")),
            (false, None | Some("u16")) => Encoding::U16,
            (false, Some("i16")) => Encoding::I16,
            (false, Some("u32")) => Encoding::U32(order),
            (false, Some("i32")) => Encoding::I32(order),
            (false, Some("f32")) => Encoding::F32(order),
            (false, Some(other)) => {
                return Err(format!("`{text}`: unknown type `{other}`"));
            }
        };
        let address = ModbusAddress {
            table,
            number,
            encoding,
        };
        let is_16_bit =
            matches!(encoding, Encoding::Bit | Encoding::U16 | Encoding::I16);
        if is_16_bit && order != WordOrder::HighFirst {
            return Err(format!("`{text}`: a word order needs a 32-bit type"));
        }
        if address.number.checked_add(address.width() - 1).is_none() {
            return Err(format!("`{text}`: runs past register 65535"));
        }
        Ok(address)
    }
}

impl fmt::Display for ModbusAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.table.prefix(), self.number)?;
        let (kind, order) = match self.encoding {
            Encoding::Bit | Encoding::U16 => return Ok(()),
            Encoding::I16 => ("i16", None),
            Encoding::U32(order) => ("u32", Some(order)),
            Encoding::I32(order) => ("i32", Some(order)),
            Encoding::F32(order) => ("f32", Some(order)),
        };
        write!(f, ":{kind}")?;
        if order == Some(WordOrder::LowFirst) {
            write!(f, ":cdab")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_parse_and_print() {
        for text in [
            "di:0",
            "coil:7",
            "ir:100",
            "ir:0:u32",
            "hr:10:f32:cdab",
            "ir:3:i16",
        ] {
            let address: ModbusAddress = text.parse().unwrap();
            assert_eq!(address.to_string(), text);
        }
        assert!("ir:1:u16:cdab".parse::<ModbusAddress>().is_err());
        assert!("di:1:f32".parse::<ModbusAddress>().is_err());
        assert!("ir:65535:f32".parse::<ModbusAddress>().is_err());
    }

    #[test]
    fn values_round_trip_in_both_word_orders() {
        for order in [WordOrder::HighFirst, WordOrder::LowFirst] {
            let float = ModbusAddress {
                table: Table::InputRegister,
                number: 2,
                encoding: Encoding::F32(order),
            };
            let words = float.encode(182.25);
            assert_eq!(float.decode(&words), 182.25);
            let int = ModbusAddress {
                encoding: Encoding::I32(order),
                ..float
            };
            assert_eq!(int.decode(&int.encode(-70_000.0)), -70_000.0);
        }
        let float = "ir:2:f32".parse::<ModbusAddress>().unwrap();
        assert_eq!(float.encode(182.25), vec![0x4336, 0x4000]);
    }

    #[test]
    fn integers_round_and_saturate() {
        let at = |text: &str| text.parse::<ModbusAddress>().unwrap();
        assert_eq!(at("ir:0").encode(2.5), vec![3]);
        assert_eq!(at("ir:0").encode(-4.0), vec![0]);
        assert_eq!(at("ir:0").encode(1e6), vec![u16::MAX]);
        assert_eq!(at("ir:0:i16").encode(-40_000.0), vec![0x8000]);
        assert_eq!(at("ir:0:u32:cdab").encode(65_536.0), vec![0, 1]);
        assert_eq!(at("di:0").encode(0.2), vec![1]);
        assert_eq!(at("ir:0:i16").decode(&[0xffff]), -1.0);
    }

    #[test]
    fn other_protocols_addresses_are_not_modbus() {
        assert!(is_modbus("hr:10:f32"));
        assert!(!is_modbus("hr"));
        assert!(!is_modbus("line1-mill/parts"));
        assert!(!is_modbus("di/0"));
        let refused = "hr:x".parse::<ModbusAddress>().unwrap_err();
        assert_eq!(refused, "`hr:x`: no register number (0 to 65535)");
    }
}
