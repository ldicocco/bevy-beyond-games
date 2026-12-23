//! The tag map (Chapter 6's CSV file), as far as a gateway needs it: which
//! tag an address belongs to, and how to scale its raw values.
//!
//! The full model, with periods, limits and checks, is Chapter 6's
//! `twin2_signals::TagMap`; that crate brings the workspace's full Bevy, so
//! this one reads the five columns it uses with `csv` and `serde`. Columns it
//! does not name are ignored.

use std::collections::HashMap;

use serde::Deserialize;

/// One row of the tag map.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct TagRow {
    pub tag: String,
    pub unit: String,
    pub address: String,
    /// Raw values are multiplied by `scale`, then `offset` is added.
    pub scale: Option<f64>,
    pub offset: Option<f64>,
}

impl TagRow {
    /// A raw number in engineering units.
    pub fn engineering(&self, raw: f64) -> f64 {
        raw * self.scale.unwrap_or(1.0) + self.offset.unwrap_or(0.0)
    }
}

/// The rows of a tag map, found by address.
#[derive(Clone, Debug, Default)]
pub struct TagMap {
    rows: Vec<TagRow>,
    by_address: HashMap<String, usize>,
}

impl TagMap {
    /// Parses a tag map; addresses must be unique.
    pub fn parse(csv_text: &str) -> Result<Self, String> {
        let mut reader = csv::Reader::from_reader(csv_text.as_bytes());
        let mut map = Self::default();
        for row in reader.deserialize::<TagRow>() {
            let row = row.map_err(|e| e.to_string())?;
            let index = map.rows.len();
            if map.by_address.insert(row.address.clone(), index).is_some() {
                return Err(format!("address `{}` appears twice", row.address));
            }
            map.rows.push(row);
        }
        Ok(map)
    }

    /// The row of the signal at `address`, such as `bench-1/temp`.
    pub fn by_address(&self, address: &str) -> Option<&TagRow> {
        self.by_address.get(address).map(|&i| &self.rows[i])
    }

    /// Every row, in the file's order.
    pub fn rows(&self) -> &[TagRow] {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bench_map_scales_the_temperature() {
        let map = TagMap::parse(crate::BENCH_TAGS).unwrap();
        let temp = map.by_address("bench-1/temp").unwrap();
        assert_eq!(temp.tag, "bench.temp");
        assert_eq!(temp.unit, "degC");
        assert!((temp.engineering(21_500.0) - 21.5).abs() < 1e-9);
        assert_eq!(
            map.by_address("bench-1/relay").unwrap().engineering(1.0),
            1.0
        );
        assert_eq!(map.rows().len(), 6);
    }

    #[test]
    fn an_address_may_appear_only_once() {
        let text =
            "tag,station,kind,unit,address\na,S,sensor,bool,n/x\nb,S,sensor,bool,n/x\n";
        assert!(TagMap::parse(text).unwrap_err().contains("twice"));
    }

    #[test]
    fn scale_and_offset_are_optional() {
        let text = "tag,unit,address,scale,offset\n\
                    a,degC,n/a,0.1,-40\n\
                    b,bool,n/b,,\n";
        let map = TagMap::parse(text).unwrap();
        assert!(
            (map.by_address("n/a").unwrap().engineering(650.0) - 25.0).abs() < 1e-9
        );
        assert_eq!(map.by_address("n/b").unwrap().engineering(1.0), 1.0);
        assert_eq!(map.by_address("n/c"), None);
        // The two columns may be missing altogether; a file without the
        // tag, unit or address column, though, is an error, not a guess.
        let short = TagMap::parse("tag,unit,address\na,bool,n/a\n").unwrap();
        assert_eq!(short.by_address("n/a").unwrap().engineering(1.0), 1.0);
        assert!(TagMap::parse("tag,unit\na,bool\n").is_err());
    }
}
