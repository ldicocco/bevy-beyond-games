//! The machine's tag map, the contract between it and its clients: Chapter
//! 6's cell with a stack light added, and a register map without overlaps.

use ch13_protocols::machine::STACK_LIGHT;
use ch13_protocols::monitor::cell_tag_map;
use twin2_protocols::prelude::ModbusAddress;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const CHAPTER_6_TAGS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ch06-signals/assets/cell.tags.csv"
));

fn address(signal: &Signal) -> ModbusAddress {
    signal
        .address
        .parse()
        .unwrap_or_else(|e| panic!("{}: {e:?}", signal.tag))
}

#[test]
fn the_tag_map_is_chapter_6s_with_a_stack_light() {
    let rows = parse_tag_rows(CHAPTER_6_TAGS).unwrap();
    let chapter_6 = TagMap::new(&rows).unwrap();
    let map = cell_tag_map();
    // Everything but the addresses and their scaling, which Chapter 6 left
    // to each source.
    let same = |a: &Signal, b: &Signal| {
        (a.tag == b.tag)
            && (a.kind, a.value, &a.unit) == (b.kind, b.value, &b.unit)
            && (a.period_s, a.timeout_s, a.deadband)
                == (b.period_s, b.timeout_s, b.deadband)
            && (a.low, a.high) == (b.low, b.high)
    };
    for signal in &chapter_6.signals {
        let ours = map.signals.iter().find(|s| s.tag == signal.tag);
        assert!(
            ours.is_some_and(|ours| same(ours, signal)),
            "{}",
            signal.tag
        );
    }
    let added: Vec<&Signal> = (map.signals.iter())
        .filter(|s| !chapter_6.signals.iter().any(|c| c.tag == s.tag))
        .collect();
    assert_eq!(added.len(), 1);
    let light = added[0];
    assert_eq!(light.tag, STACK_LIGHT);
    assert_eq!(
        (light.kind, light.value),
        (SignalKind::Actuator, ValueKind::Bool)
    );
}

#[test]
fn every_point_has_a_register_of_its_own_in_the_right_table() {
    let map = cell_tag_map();
    let points: Vec<(&Signal, ModbusAddress)> =
        map.signals.iter().map(|s| (s, address(s))).collect();
    for (signal, at) in &points {
        // Clients write actuators, never sensors.
        let writable = signal.kind == SignalKind::Actuator;
        assert_eq!(at.table.is_writable(), writable, "{}", signal.tag);
        assert_eq!(
            at.table.holds_bits(),
            signal.value == ValueKind::Bool,
            "{}",
            signal.tag
        );
    }
    for (i, (a, at_a)) in points.iter().enumerate() {
        for (b, at_b) in &points[i + 1..] {
            let apart = at_a.table != at_b.table
                || at_a.last() < at_b.number
                || at_b.last() < at_a.number;
            assert!(apart, "{} and {} overlap", a.tag, b.tag);
        }
    }
}
