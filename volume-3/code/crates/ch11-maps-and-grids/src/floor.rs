//! A warehouse floor plan, written as text: one character per square meter,
//! with zones, rack locations and their stock. Plain data, testable without
//! Bevy; `tiles` turns it into a tilemap whose tiles are the floor's cells.

use bevy::prelude::Component;
use chacha20::ChaCha8Rng;
use rand::{RngExt, SeedableRng};

// ANCHOR: layout
/// The floor, top row first, one meter per character. A space, or a row that
/// ends early, is outside the building: no floor, and no tile.
pub const LAYOUT: &[&str] = &[
    "##############################",
    "#DDDD..DDDD..DDDD............#",
    "#............................#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR..##########",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....SSSSSSS#",
    "#..................................SSS#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..............................PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR....PPPP...#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR...........#",
    "#.....................................#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR.....OOOOOO#",
    "#..RRRRRRRRRRRRRR..RRRRRRRR.....OOOOOO#",
    "#...............................OOOOOO#",
    "#..XXXXX....CCCC................OOOOOO#",
    "#..XXXXX..............................#",
    "#######################################",
];
// ANCHOR_END: layout

// ANCHOR: zone
/// What a square meter of the floor is for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    Wall,
    Aisle,
    Receiving,
    Rack,
    Picking,
    Shipping,
    Charging,
    Restricted,
    Office,
}
// ANCHOR_END: zone

impl Zone {
    fn from_char(c: char) -> Option<Self> {
        Some(match c {
            '#' => Self::Wall,
            '.' => Self::Aisle,
            'D' => Self::Receiving,
            'R' => Self::Rack,
            'P' => Self::Picking,
            'S' => Self::Shipping,
            'C' => Self::Charging,
            'X' => Self::Restricted,
            'O' => Self::Office,
            _ => return None,
        })
    }

    /// The zone's name, for labels and the panel.
    pub fn name(self) -> &'static str {
        match self {
            Self::Wall => "wall",
            Self::Aisle => "aisle",
            Self::Receiving => "receiving dock",
            Self::Rack => "rack location",
            Self::Picking => "picking",
            Self::Shipping => "shipping",
            Self::Charging => "AGV charging",
            Self::Restricted => "hazardous goods",
            Self::Office => "office",
        }
    }

    /// Who may enter.
    pub fn access(self) -> &'static str {
        match self {
            Self::Wall => "-",
            Self::Aisle => "forklifts, AGVs, pedestrians",
            Self::Receiving | Self::Shipping => "forklifts, pedestrians",
            Self::Rack => "forklifts (storage only)",
            Self::Picking => "pedestrians; AGVs deliver",
            Self::Charging => "AGVs only",
            Self::Restricted => "trained staff only",
            Self::Office => "pedestrians",
        }
    }
}

// ANCHOR: location
/// A rack location: its code and how many of its pallet places are full.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub code: String,
    pub pallets: u8,
    pub capacity: u8,
}
// ANCHOR_END: location

/// One square meter of floor.
#[derive(Clone, Debug, PartialEq)]
pub struct FloorCell {
    pub x: u32,
    pub y: u32,
    pub zone: Zone,
    pub location: Option<Location>,
}

/// The parsed floor plan.
pub struct FloorPlan {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<FloorCell>,
}

impl FloorPlan {
    /// Parse `LAYOUT`. Rows of rack locations get letters from the top (A, B,
    /// ...), and their locations numbers from the left (A01, A02, ...). The
    /// stock is random, from `seed`.
    pub fn parse(layout: &[&str], seed: u64) -> Self {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let height = layout.len() as u32;
        let width = layout
            .iter()
            .map(|row| row.chars().count())
            .max()
            .unwrap_or(0) as u32;
        let mut cells = Vec::new();
        let mut rack_rows = 0u8;
        for (line, row) in layout.iter().enumerate() {
            // Text runs top to bottom; tile rows count from the bottom.
            let y = height - 1 - line as u32;
            let mut bay = 0;
            let letter = char::from(b'A' + rack_rows);
            for (x, c) in row.chars().enumerate() {
                let Some(zone) = Zone::from_char(c) else {
                    continue;
                };
                let location = (zone == Zone::Rack).then(|| {
                    bay += 1;
                    Location {
                        code: format!("{letter}{bay:02}"),
                        pallets: rng.random_range(0..=4),
                        capacity: 4,
                    }
                });
                cells.push(FloorCell {
                    x: x as u32,
                    y,
                    zone,
                    location,
                });
            }
            if bay > 0 {
                rack_rows += 1;
            }
        }
        Self {
            width,
            height,
            cells,
        }
    }
}
