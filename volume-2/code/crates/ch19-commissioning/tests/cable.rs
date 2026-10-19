//! The cable can be dropped while a switch it handed out still lives.

use std::time::{Duration, Instant};

use ch19_commissioning::cable::Cable;

#[test]
fn a_cable_drops_although_its_switch_lives_on() {
    let target = "127.0.0.1:9".parse().unwrap();
    let cable = Cable::start("127.0.0.1:0".parse().unwrap(), target).unwrap();
    let switch = cable.switch();
    switch(true);
    let started = Instant::now();
    drop(cable);
    assert!(started.elapsed() < Duration::from_secs(2));
    switch(false);
}
