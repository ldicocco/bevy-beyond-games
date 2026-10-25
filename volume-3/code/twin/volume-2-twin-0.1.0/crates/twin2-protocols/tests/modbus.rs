//! The Modbus server and source against each other, over localhost.

mod common;

use std::time::Duration;

use common::*;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

const HEARTBEAT: u16 = 100;

#[test]
fn modbus_reads_the_image_writes_actuators_and_trips_the_watchdog() {
    let mut server = server_app();
    let mut addr = None;
    spawn_server(&mut server, |image| {
        let any_port = "127.0.0.1:0".parse().unwrap();
        let modbus = ModbusServer::bind(any_port, image).unwrap();
        addr = Some(modbus.local_addr().unwrap());
        modbus
            .writes(Writes::tags(["cell.lamp"]))
            .watchdog(0.5)
            .heartbeat_register(HEARTBEAT)
    });
    let source = ModbusSource::new(addr.unwrap(), &tag_map().signals)
        .unwrap()
        .poll_every(Duration::from_millis(20))
        .heartbeat_register(HEARTBEAT);
    let (mut client, link) = client_app(source);

    set_truth(&mut server, "cell.barrier", Value::Bool(true));
    set_truth(&mut server, "cell.count", Value::Number(70_000.0));
    set_truth(&mut server, "cell.temp", Value::Number(182.25));
    let arrived =
        run_until(&mut server, &mut client, Duration::from_secs(5), |_, c| {
            reading(c, "cell.barrier").value == Value::Bool(true)
                && reading(c, "cell.count").value == Value::Number(70_000.0)
                && reading(c, "cell.temp").value == Value::Number(182.25)
        });
    assert!(arrived, "values: {:?}", reading(&client, "cell.temp"));

    // The lamp is writable, the speed is not.
    set_command(&mut client, "cell.lamp", Value::Bool(true));
    set_command(&mut client, "cell.speed", Value::Number(0.5));
    let settled =
        run_until(&mut server, &mut client, Duration::from_secs(5), |_, c| {
            command(c, "cell.lamp").state == CommandState::Confirmed
                && command(c, "cell.speed").state
                    == CommandState::Failed(Failure::Rejected)
        });
    assert!(
        settled,
        "{:?} {:?}",
        command(&client, "cell.lamp"),
        command(&client, "cell.speed")
    );
    assert_eq!(command(&server, "cell.lamp").value, Some(Value::Bool(true)));

    // Heartbeats keep the watchdog quiet while the client runs...
    run_until(&mut server, &mut client, Duration::from_secs(1), |_, _| {
        false
    });
    assert_eq!(command(&server, "cell.lamp").value, Some(Value::Bool(true)));
    // ...and when the client stops, the lamp goes to its defined state.
    client.world_mut().despawn(link);
    let off = run_until(&mut server, &mut client, Duration::from_secs(3), |s, _| {
        command(s, "cell.lamp").value == Some(Value::Bool(false))
    });
    assert!(off);
}
