//! The OPC UA server and source against each other, over localhost.

mod common;

use std::time::Duration;

use common::*;
use twin2_protocols::prelude::*;
use twin2_signals::prelude::*;

#[test]
fn opcua_carries_values_status_codes_and_writes() {
    let mut server = server_app();
    let mut url = None;
    spawn_server(&mut server, |image| {
        let any_port = "127.0.0.1:0".parse().unwrap();
        let opcua = OpcUaServer::bind(any_port, image).unwrap();
        url = Some(opcua.endpoint_url().unwrap());
        opcua.writes(Writes::tags(["cell.lamp"]))
    });
    let source = OpcUaSource::new(url.unwrap(), &tag_map().signals);
    let (mut client, _link) = client_app(source);

    set_truth(&mut server, "cell.temp", Value::Number(182.25));
    set_truth(&mut server, "cell.count", Value::Number(70_000.0));
    let arrived =
        run_until(&mut server, &mut client, Duration::from_secs(10), |_, c| {
            reading(c, "cell.temp").value == Value::Number(182.25)
                && reading(c, "cell.count").value == Value::Number(70_000.0)
        });
    assert!(arrived, "{:?}", reading(&client, "cell.temp"));
    // The source timestamp carries the server's time of the value: on the
    // client's timeline, no later than its arrival.
    let temp = reading(&client, "cell.temp");
    assert!(temp.at_s <= temp.arrived_s);

    // A quality travels as a status code.
    let entity = entity(&server, "cell.temp");
    server
        .world_mut()
        .get_mut::<Reading>(entity)
        .unwrap()
        .quality = Quality::Uncertain(Cause::Stale);
    let uncertain =
        run_until(&mut server, &mut client, Duration::from_secs(5), |_, c| {
            reading(c, "cell.temp").quality == Quality::Uncertain(Cause::Stale)
        });
    assert!(uncertain, "{:?}", reading(&client, "cell.temp"));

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
}

/// Connects to `url` with `Basic256Sha256`, sign and encrypt; returns the
/// session's state after at most three seconds.
fn connect_encrypted(url: &str, pki: &std::path::Path) -> Result<(), String> {
    use opcua::client::{ClientBuilder, IdentityToken};
    use opcua::types::{MessageSecurityMode, UserTokenPolicy};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut client = ClientBuilder::new()
            .application_name("encrypted test client")
            .application_uri("urn:twin2-protocols:test:client")
            .pki_dir(pki)
            .create_sample_keypair(true)
            .trust_server_certs(true)
            .session_retry_limit(0)
            .client()
            .map_err(|e| e.join("; "))?;
        let endpoint = (
            url,
            "Basic256Sha256",
            MessageSecurityMode::SignAndEncrypt,
            UserTokenPolicy::anonymous(),
        );
        let (session, event_loop) = client
            .connect_to_matching_endpoint(endpoint, IdentityToken::Anonymous)
            .await
            .map_err(|e| e.to_string())?;
        let mut event_loop = event_loop.spawn();
        let outcome = tokio::select! {
            true = session.wait_for_connection() => Ok(()),
            status = &mut event_loop => Err(format!("{status:?}")),
            _ = tokio::time::sleep(Duration::from_secs(3)) => Err("timed out".into()),
        };
        if outcome.is_ok() {
            let _ = session.disconnect().await;
        }
        event_loop.abort();
        outcome
    })
}

#[test]
fn an_encrypted_endpoint_trusts_a_client_once_its_certificate_is_moved() {
    let dir = std::env::temp_dir()
        .join(format!("twin2-protocols-pki-{}", std::process::id()));
    let (server_pki, client_pki) = (dir.join("server"), dir.join("client"));
    let mut server = server_app();
    let mut url = None;
    let link = spawn_server(&mut server, |image| {
        let any_port = "127.0.0.1:0".parse().unwrap();
        let opcua = OpcUaServer::bind(any_port, image).unwrap();
        url = Some(opcua.endpoint_url().unwrap());
        opcua.encrypted().pki_dir(&server_pki)
    });
    let started = std::time::Instant::now();
    while link_state(&server, link) != twin2_io::LinkState::Connected {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the server did not start"
        );
        server.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    let url = url.unwrap();

    // The server does not know the client's certificate: it rejects it,
    // and keeps a copy in `rejected/`.
    assert!(connect_encrypted(&url, &client_pki).is_err());
    let rejected: Vec<_> = std::fs::read_dir(server_pki.join("rejected"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(rejected.len(), 1, "{rejected:?}");
    // Someone decides to trust it.
    let trusted = server_pki
        .join("trusted")
        .join(rejected[0].file_name().unwrap());
    std::fs::rename(&rejected[0], trusted).unwrap();
    assert_eq!(connect_encrypted(&url, &client_pki), Ok(()));
    let _ = std::fs::remove_dir_all(dir);
}
