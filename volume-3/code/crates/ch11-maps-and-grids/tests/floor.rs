//! The floor plan read from text.

use std::collections::HashSet;

use ch11_maps_and_grids::floor::{FloorPlan, LAYOUT, Zone};

#[test]
fn the_plan_has_the_size_of_its_longest_row() {
    let plan = FloorPlan::parse(LAYOUT, 7);
    assert_eq!((plan.width, plan.height), (39, 18));
    // Rows count from the bottom: the top-left wall is in row 17.
    let at = |x, y| plan.cells.iter().find(|c| c.x == x && c.y == y);
    assert_eq!(at(0, 17).unwrap().zone, Zone::Wall);
    // The L shape: the top three rows end at x = 29; beyond is outside.
    assert!(at(35, 17).is_none());
    assert_eq!(plan.cells.len(), 3 * 30 + 15 * 39);
}

#[test]
fn rack_locations_have_unique_codes() {
    let plan = FloorPlan::parse(LAYOUT, 7);
    let locations: Vec<_> = plan
        .cells
        .iter()
        .filter_map(|c| c.location.as_ref())
        .collect();
    assert_eq!(locations.len(), 8 * 22);
    let codes: HashSet<_> = locations.iter().map(|l| l.code.as_str()).collect();
    assert_eq!(codes.len(), locations.len());
    let first = plan.cells.iter().find(|c| c.location.is_some()).unwrap();
    assert_eq!((first.x, first.y), (3, 14));
    assert_eq!(first.location.as_ref().unwrap().code, "A01");
    assert!(locations.iter().all(|l| l.pallets <= l.capacity));
}
