//! CAN addresses in the tag map.
//!
//! A CAN frame carries an identifier and up to eight bytes; which bytes mean
//! what is the device's documentation, as with Modbus registers (Chapter 13).
//! The tag map's `address` column says it for each signal:
//!
//! ```text
//! can:<id>:<byte>:<type>[:be]
//!   id    the frame's identifier: 0x181, or 385
//!   byte  where the value starts, 0 to 7
//!   type  u8, i8, u16, i16, u32, i32 (little-endian, as CANopen sends
//!         them; `:be` for big-endian), or bit0 to bit7 of that byte
//! ```
//!
//! The scale and offset columns turn the raw number into engineering units,
//! as for every other address.

// ANCHOR: can_address
/// Where a value sits in a CAN frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanAddress {
    pub id: u32,
    pub byte: usize,
    pub kind: CanType,
    pub big_endian: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    Bit(u8),
}

impl CanType {
    fn len(self) -> usize {
        match self {
            Self::U8 | Self::I8 | Self::Bit(_) => 1,
            Self::U16 | Self::I16 => 2,
            Self::U32 | Self::I32 => 4,
        }
    }
}

impl CanAddress {
    pub fn parse(address: &str) -> Result<Self, String> {
        let bad = || format!("not a CAN address: `{address}`");
        let mut parts = address.split(':');
        if parts.next() != Some("can") {
            return Err(bad());
        }
        let id = parts.next().ok_or_else(bad)?;
        let id = match id.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => id.parse(),
        }
        .map_err(|_| bad())?;
        let byte: usize = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let kind = match parts.next().ok_or_else(bad)? {
            "u8" => CanType::U8,
            "i8" => CanType::I8,
            "u16" => CanType::U16,
            "i16" => CanType::I16,
            "u32" => CanType::U32,
            "i32" => CanType::I32,
            bit => match bit.strip_prefix("bit").map(str::parse::<u8>) {
                Some(Ok(n)) if n < 8 => CanType::Bit(n),
                _ => return Err(bad()),
            },
        };
        let big_endian = match (parts.next(), parts.next()) {
            (None, _) => false,
            (Some("be"), None) => true,
            _ => return Err(bad()),
        };
        // The value must end within the frame's eight bytes.
        if id > 0x1FFF_FFFF || byte > 8 - kind.len() {
            return Err(bad());
        }
        Ok(Self {
            id,
            byte,
            kind,
            big_endian,
        })
    }

    /// The raw value in a frame's data, if the frame is long enough.
    pub fn decode(&self, data: &[u8]) -> Option<f64> {
        let bytes = data.get(self.byte..self.byte + self.kind.len())?;
        let mut word = [0u8; 4];
        word[..bytes.len()].copy_from_slice(bytes);
        if self.big_endian {
            word[..bytes.len()].reverse();
        }
        let raw = u32::from_le_bytes(word);
        Some(match self.kind {
            CanType::U8 | CanType::U16 | CanType::U32 => f64::from(raw),
            CanType::I8 => f64::from(i8::from_le_bytes([word[0]])),
            CanType::I16 => f64::from(i16::from_le_bytes([word[0], word[1]])),
            CanType::I32 => f64::from(i32::from_le_bytes(word)),
            CanType::Bit(n) => f64::from((raw >> n) & 1),
        })
    }
}
// ANCHOR_END: can_address

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_parse_and_decode() {
        // A drive's status frame: status word, speed (rpm), current (10 mA).
        let data = [0x27, 0x00, 0x18, 0xfc, 0xe8, 0x03, 0, 0];
        let speed = CanAddress::parse("can:0x181:2:i16").unwrap();
        assert_eq!(speed.id, 0x181);
        assert_eq!(speed.decode(&data), Some(-1000.0));
        let current = CanAddress::parse("can:385:4:u16").unwrap();
        assert_eq!(current.decode(&data), Some(1000.0));
        let enabled = CanAddress::parse("can:0x181:0:bit2").unwrap();
        assert_eq!(enabled.decode(&data), Some(1.0));
        let be = CanAddress::parse("can:0x181:4:u16:be").unwrap();
        assert_eq!(be.decode(&data), Some(f64::from(0xe803u16)));
        assert_eq!(speed.decode(&data[..3]), None, "a frame too short");
        for wrong in [
            "can:0x181:7:u16",
            "can:0x181:0:f32",
            "co:1:0:u8",
            "can:x:0:u8",
        ] {
            assert!(CanAddress::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn every_type_decodes_with_its_sign_and_order() {
        let data = [0xff, 0xfe, 0x00, 0x00, 0x00, 0x80, 0x12, 0x34];
        let decode = |address: &str| CanAddress::parse(address).unwrap().decode(&data);
        assert_eq!(decode("can:1:0:u8"), Some(255.0));
        assert_eq!(decode("can:1:0:i8"), Some(-1.0));
        assert_eq!(decode("can:1:0:i16"), Some(-257.0));
        assert_eq!(decode("can:1:2:u32"), Some(f64::from(0x8000_0000u32)));
        assert_eq!(decode("can:1:2:i32"), Some(f64::from(i32::MIN)));
        assert_eq!(decode("can:1:6:u16:be"), Some(f64::from(0x1234u16)));
        assert_eq!(decode("can:1:4:i32:be"), Some(f64::from(0x0080_1234)));
        assert_eq!(decode("can:1:1:bit0"), Some(0.0));
        assert_eq!(decode("can:1:1:bit7"), Some(1.0));
    }

    #[test]
    fn identifiers_and_positions_must_fit() {
        // Extended (29-bit) identifiers are addresses too.
        assert_eq!(
            CanAddress::parse("can:0x1FFFFFFF:4:u32").unwrap().id,
            0x1FFF_FFFF
        );
        for wrong in [
            "can:0x20000000:0:u8",
            "can:1:8:u8",
            "can:1:4:u32:le",
            "can:1:0:bit8",
            "can:1:0",
            "can::0:u8",
            // Nothing may follow the byte order.
            "can:0x181:0:u8:be:junk",
            "can:1:0:u8:be:",
            // A start byte so large that adding the length would overflow.
            "can:1:18446744073709551615:u8",
        ] {
            assert!(CanAddress::parse(wrong).is_err(), "{wrong}");
        }
    }
}
