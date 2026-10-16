//! ESP32 nodes feeding the twin (Volume 2, Chapter 14): the simulated
//! station node, running the firmware's logic on a pseudo-terminal, feeds
//! the Mill's counter and busy signal of `line1-node`, and shadow mode
//! compares the Mill with the model.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use twin2_app::load_plant;
use twin2_app::nodes::{NodeOption, TwinNodes, add_nodes, nodes_report};
use twin2_app::shadow::{CycleShadow, ShadowPlugin};
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_io::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::*;

#[test]
fn a_node_feeds_the_mill_and_shadow_mode_compares_it() {
    let speed = 60.0;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: "line1-node".to_string(),
            seed: Some(42),
        },
        TwinControlPlugin,
        ShadowPlugin,
    ))
    .insert_resource(SimSpeed(speed));
    let node: NodeOption = "line1-mill@sim".parse().unwrap();
    add_nodes(&mut app, &[node], speed, "line1-node").unwrap();
    app.finish();
    app.cleanup();
    load_plant(&mut app).expect("the plant loads");

    // Six simulated minutes: a handful of the Mill's cycles.
    let started = Instant::now();
    let cycles = loop {
        app.update();
        let mut mills = app.world_mut().query::<(&Name, &CycleShadow)>();
        let cycles = mills
            .iter(app.world())
            .find(|(name, _)| name.as_str() == "Mill")
            .map_or(0, |(_, shadow)| shadow.cycles);
        if cycles >= 3 || started.elapsed() > Duration::from_secs(30) {
            break cycles;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(cycles >= 3, "only {cycles} cycles compared");

    let link = app.world().resource::<TwinNodes>().nodes[0].link;
    let status = app.world().get::<LinkStatus>(link).unwrap();
    assert_eq!(status.state, LinkState::Connected);
    let mut shadows = app.world_mut().query::<&CycleShadow>();
    let shadow = shadows.single(app.world()).unwrap();
    assert!(shadow.busy_measured, "the node measures busy too");
    assert!((shadow.model_s - 55.0 / 0.99).abs() < 1e-3);
    let report = nodes_report(app.world_mut());
    assert!(
        report[0].contains("3 sensors fed, 0 unknown addresses"),
        "{report:?}"
    );
    // The node's sensors are fed by the node, the others by the simulation.
    let index = app.world().resource::<SignalIndex>();
    let fed_by =
        |tag: &str| app.world().get::<FedBy>(index.tag(tag).unwrap()).unwrap().0;
    assert_eq!(fed_by("mill.good_count"), link);
    assert_ne!(fed_by("drill.good_count"), link);
}
