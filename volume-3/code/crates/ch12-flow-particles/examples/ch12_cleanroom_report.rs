// harness: headless
//! The clean room's model without a picture: flows, balance, air changes and
//! where the air from each fan filter unit goes, from the same model that
//! drives the particles of `ch12_cleanroom`.
//!
//! Run with: `cargo run -p ch12-flow-particles --example ch12_cleanroom_report`

use ch12_flow_particles::room::{RoomLayout, RoomModel};

/// The seeding density of `ch12_cleanroom`, particles per m^2 of the section.
const PARTICLES_PER_M2: f32 = 1200.0;

// ANCHOR: report
fn report(title: &str, model: &RoomModel) {
    let flows = model.flows();
    let stats = model.stats();
    println!("{title}");
    println!(
        "  solved in {} iterations ({:.0} ms), last change {:.1e} m^2/s",
        stats.iterations, stats.millis, stats.last_change
    );
    let supply = flows.supply();
    println!(
        "  supply {supply:.0} m3/h, {:.0} air changes per hour",
        model.air_changes_per_hour()
    );
    println!(
        "  returns: left {:.0} m3/h ({:.0} %), right {:.0} m3/h ({:.0} %), \
         balance {:+.3} %",
        flows.left_return,
        100.0 * flows.left_return / supply,
        flows.right_return,
        100.0 * flows.right_return / supply,
        100.0 * (flows.exhaust() - supply) / supply
    );
    println!("  time from an FFU's face to a return, 40 pathlines per FFU:");
    println!("  FFU  m3/h     mean   median      max   left  on machine");
    let ffus = &model.layout().ffus;
    let transits: Vec<_> = ffus
        .iter()
        .enumerate()
        .map(|(i, ffu)| ffu.on.then(|| model.transit(i, 40, 60.0)))
        .collect();
    for (i, transit) in transits.iter().enumerate() {
        let Some(t) = transit else {
            println!("  {:<4} off", i + 1);
            continue;
        };
        println!(
            "  {:<4} {:>4.0} {:>6.1} s {:>6.1} s {:>6.1} s  {:>3.0} %  {:>3} of {}",
            i + 1,
            flows.ffus[i],
            t.mean_s,
            t.median_s,
            t.max_s,
            100.0 * t.left_share,
            t.on_machine,
            t.seeds
        );
    }
    let lifetime = 1.1
        * transits
            .iter()
            .flatten()
            .map(|t| t.max_s)
            .fold(0.0, f32::max);
    let alive: f32 = transits
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let rate = PARTICLES_PER_M2 * model.ffu_section_flow(i);
            Some(rate * t.as_ref()?.mean_residence(lifetime))
        })
        .sum();
    println!("  view: lifetime {lifetime:.1} s, about {alive:.0} particles alive");
}
// ANCHOR_END: report

fn main() {
    let layout = RoomLayout::default();
    println!(
        "Clean room section {:.1} m x {:.1} m, {:.1} m deep, {:.0} cm grid",
        layout.size.x,
        layout.size.y,
        layout.depth,
        layout.cell * 100.0
    );
    let mut model = RoomModel::new(layout);
    report("All four FFUs on:", &model);
    model.set_ffu(3, false);
    report("FFU 4 off:", &model);
}
