// harness: headless timeout=60
//! OPC UA: the cell as a server, and a plain `async-opcua` client that
//! subscribes to three of its variables and prints what every data value
//! carries: the value, its status code, and how much older the source
//! timestamp is than the server timestamp.
//!
//! The client also writes: the stack light, which the server accepts, and
//! the heater, which belongs to the cell's own controller. Then the oven's
//! temperature transmitter goes silent, and its status code follows the
//! reading's quality.
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_opcua`

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ch13_protocols::machine::{Machine, MachineConfig};
use opcua::client::{
    ClientBuilder, DataChangeCallback, IdentityToken, MonitoredItem, Session,
};
use opcua::types::{
    AttributeId, DataChangeFilter, DataChangeTrigger, DataTypeId, DataValue,
    DeadbandType, ExtensionObject, MessageSecurityMode, MonitoredItemCreateRequest,
    MonitoringMode, MonitoringParameters, NodeId, ReadValueId, TimestampsToReturn,
    UserTokenPolicy, Variant, WriteValue,
};
use twin2_protocols::opcua::NAMESPACE_URI;

const WATCHED: [&str; 2] = ["cell.oven_temp", "cell.stack_light"];
/// When the machine's oven transmitter goes silent, in its simulated time.
const SILENT_AT_S: f64 = 4.2;

// ANCHOR: connect
async fn connect(url: &str) -> Result<Arc<Session>, Box<dyn std::error::Error>> {
    let mut client = ClientBuilder::new()
        .application_name("ch13_opcua client")
        .application_uri("urn:bevy-beyond-games:ch13:client")
        .pki_dir(std::env::temp_dir().join("ch13-opcua-client-pki"))
        .session_retry_limit(3)
        .client()
        .map_err(|errors| errors.join("; "))?;
    let endpoint = (
        url,
        "None",
        MessageSecurityMode::None,
        UserTokenPolicy::anonymous(),
    );
    let (session, event_loop) =
        client.connect_to_endpoint_directly(endpoint, IdentityToken::Anonymous)?;
    event_loop.spawn();
    session.wait_for_connection().await;
    Ok(session)
}
// ANCHOR_END: connect

// ANCHOR: describe
/// Reads three attributes of each variable: its data type, whether this
/// user may write it, and its value.
async fn describe(
    session: &Session,
    nodes: &[NodeId],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut reads = Vec::new();
    for node in nodes {
        reads.push(ReadValueId::new(node.clone(), AttributeId::DataType));
        reads.push(ReadValueId::new(node.clone(), AttributeId::UserAccessLevel));
        reads.push(ReadValueId::new(node.clone(), AttributeId::Value));
    }
    let values = session.read(&reads, TimestampsToReturn::Both, 0.0).await?;
    let double: NodeId = DataTypeId::Double.into();
    let boolean: NodeId = DataTypeId::Boolean.into();
    for (node, attributes) in nodes.iter().zip(values.chunks(3)) {
        let data_type = match &attributes[0].value {
            Some(Variant::NodeId(id)) if **id == double => "Double",
            Some(Variant::NodeId(id)) if **id == boolean => "Boolean",
            _ => "?",
        };
        let writable =
            matches!(attributes[1].value, Some(Variant::Byte(l)) if l & 2 != 0);
        let access = if writable { "read/write" } else { "read only" };
        println!(
            "client: {node}  {data_type}, {access}, {}",
            attributes[2].status()
        );
    }
    Ok(())
}
// ANCHOR_END: describe

// ANCHOR: subscribe
/// One subscription, one monitored item per variable, reporting changes of
/// value or status (not of the timestamp alone). The first notification of
/// each item, its value at the time of subscribing, is not printed.
async fn subscribe(
    session: &Session,
    nodes: &[NodeId],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut seen = HashSet::new();
    let print = move |value: DataValue, item: &MonitoredItem| {
        let node = &item.item_to_monitor().node_id;
        if seen.insert(node.clone()) {
            return;
        }
        let shown = match &value.value {
            Some(Variant::Double(x)) => format!("{x:.1}"),
            Some(other) => format!("{other}"),
            None => "-".into(),
        };
        let delay = match (value.source_timestamp, value.server_timestamp) {
            (Some(source), Some(server)) => {
                let ms = (server.as_chrono() - source.as_chrono()).num_milliseconds();
                // Tenths of a second, without a "-0.0".
                let tenths = (ms as f64 / 100.0).round() + 0.0;
                format!("{:.1} s", tenths / 10.0)
            }
            _ => "-".into(),
        };
        println!(
            "  {node} = {shown}  {}  source {delay} before server",
            value.status()
        );
    };
    let subscription = session
        .create_subscription(
            Duration::from_millis(100),
            60,
            10,
            0,
            0,
            true,
            DataChangeCallback::new(print),
        )
        .await?;
    let filter = DataChangeFilter {
        trigger: DataChangeTrigger::StatusValue,
        deadband_type: DeadbandType::None as u32,
        deadband_value: 0.0,
    };
    let items = nodes
        .iter()
        .map(|node| {
            let parameters = MonitoringParameters {
                filter: ExtensionObject::from_message(filter.clone()),
                queue_size: 10,
                discard_oldest: true,
                ..Default::default()
            };
            let item = ReadValueId::from(node.clone());
            MonitoredItemCreateRequest::new(item, MonitoringMode::Reporting, parameters)
        })
        .collect();
    session
        .create_monitored_items(subscription, TimestampsToReturn::Both, items)
        .await?;
    Ok(())
}
// ANCHOR_END: subscribe

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let machine = Machine::start(MachineConfig {
        opcua: Some("127.0.0.1:0".parse()?),
        transmitter_silent_at_s: Some(SILENT_AT_S),
        ..Default::default()
    });
    let url = machine.opcua_url.clone().ok_or("no OPC UA server")?;
    println!("machine: OPC UA server on 127.0.0.1 (OS-assigned port)");
    let start = Instant::now();
    let at = |seconds: f64| {
        tokio::time::sleep_until((start + Duration::from_secs_f64(seconds)).into())
    };

    let session = connect(&url).await?;
    // ANCHOR: namespace
    let ns = session.get_namespace_index(NAMESPACE_URI).await?;
    println!("client: {NAMESPACE_URI} is namespace {ns}");
    let nodes: Vec<NodeId> = WATCHED.iter().map(|tag| NodeId::new(ns, *tag)).collect();
    // ANCHOR_END: namespace
    describe(&session, &nodes).await?;
    subscribe(&session, &nodes).await?;

    at(2.8).await;
    // ANCHOR: write
    for tag in ["cell.stack_light", "cell.heater"] {
        let write =
            WriteValue::value_attr(NodeId::new(ns, tag), Variant::Boolean(true));
        let status = session.write(&[write]).await?;
        println!("client: write {tag} := true -> {}", status[0]);
    }
    // ANCHOR_END: write

    at(10.5).await;
    let _ = session.disconnect().await;
    machine.stop();
    Ok(())
}
