//! Signals fed from an OPC UA server's variables, through a subscription.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use opcua::client::{
    ClientBuilder, DataChangeCallback, IdentityToken, MonitoredItem, Session,
};
use opcua::types::{
    DataChangeFilter, DataChangeTrigger, DataValue, DeadbandType, ExtensionObject,
    MessageSecurityMode, MonitoredItemCreateRequest, MonitoringMode,
    MonitoringParameters, NodeId, ReadValueId, StatusCode, TimestampsToReturn,
    UserTokenPolicy, Variant, WriteValue,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use twin2_io::{Driver, DriverError};
use twin2_signals::prelude::*;

use super::{NAMESPACE_URI, quality, unix_seconds, value, variant_like};

/// One subscribed signal: where it is in the server, and its scaling.
#[derive(Clone, Debug)]
struct Point {
    identifier: String,
    address: String,
    scale: f64,
    offset: f64,
}

impl Point {
    /// The server holds engineering values; the device source scales raw
    /// ones with the tag map.
    fn raw(&self, engineering: Value) -> Value {
        match engineering {
            Value::Number(x) => Value::Number((x - self.offset) / self.scale),
            other => other,
        }
    }

    fn engineering(&self, raw: Value) -> Value {
        match raw {
            Value::Number(x) => Value::Number(x * self.scale + self.offset),
            other => other,
        }
    }
}

// ANCHOR: opcua_source
/// Feeds signals from the variables of an OPC UA server: one subscription,
/// one monitored item per signal, reporting changes of value or status,
/// with the server's source timestamps as device times. Commands are
/// writes to the same variables.
///
/// Node ids follow the twin's convention, `s=<tag>` in the namespace
/// [`NAMESPACE_URI`]; the namespace's index is looked up on every connect,
/// since a server may number its namespaces differently after a restart.
pub struct OpcUaSource {
    endpoint: String,
    namespace_uri: String,
    points: Vec<Point>,
    publishing_interval: Duration,
    pki_dir: PathBuf,
}

impl OpcUaSource {
    /// A source for the given signals of the server at `endpoint`
    /// (`opc.tcp://host:port/`), with security mode `None`.
    pub fn new<'a>(
        endpoint: impl Into<String>,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Self {
        let points = signals
            .into_iter()
            .map(|signal| Point {
                identifier: signal.tag.clone(),
                address: signal.address.clone(),
                scale: signal.scale,
                offset: signal.offset,
            })
            .collect();
        Self {
            endpoint: endpoint.into(),
            namespace_uri: NAMESPACE_URI.into(),
            points,
            publishing_interval: Duration::from_millis(100),
            pki_dir: std::env::temp_dir()
                .join("twin2-protocols")
                .join("pki-client"),
        }
    }

    pub fn namespace_uri(mut self, uri: impl Into<String>) -> Self {
        self.namespace_uri = uri.into();
        self
    }

    /// How often the server sends the changes it collected.
    pub fn publishing_interval(mut self, interval: Duration) -> Self {
        self.publishing_interval = interval;
        self
    }

    pub fn pki_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.pki_dir = dir.into();
        self
    }
}
// ANCHOR_END: opcua_source

/// An open session: the session, its event loop, the updates its
/// subscription delivers, and each variable's last value (for the data
/// type of writes).
pub struct Connected {
    session: Arc<Session>,
    event_loop: JoinHandle<StatusCode>,
    updates: mpsc::Receiver<(usize, DataValue)>,
    nodes: Vec<NodeId>,
    last: HashMap<usize, Variant>,
}

impl Drop for Connected {
    fn drop(&mut self) {
        self.event_loop.abort();
    }
}

// ANCHOR: monitored_item
/// A monitored item that reports changes of status as well as of value,
/// and queues up to ten changes between two publishes (a light barrier can
/// switch twice within one publishing interval).
fn monitor(node: NodeId, handle: u32) -> MonitoredItemCreateRequest {
    let filter = DataChangeFilter {
        trigger: DataChangeTrigger::StatusValueTimestamp,
        deadband_type: DeadbandType::None as u32,
        deadband_value: 0.0,
    };
    MonitoredItemCreateRequest::new(
        ReadValueId::from(node),
        MonitoringMode::Reporting,
        MonitoringParameters {
            client_handle: handle,
            sampling_interval: 0.0,
            filter: ExtensionObject::from_message(filter),
            queue_size: 10,
            discard_oldest: true,
        },
    )
}
// ANCHOR_END: monitored_item

// ANCHOR: source_connect
impl Driver for OpcUaSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Connected;

    async fn connect(&mut self) -> Result<Connected, DriverError> {
        // No retries of its own: the link's supervisor reconnects, and the
        // link's state tells the signal layer.
        let mut client = ClientBuilder::new()
            .application_name("Bevy twin client")
            .application_uri("urn:bevy-beyond-games:twin:client")
            .product_uri("urn:bevy-beyond-games:twin2-protocols")
            .pki_dir(&self.pki_dir)
            // A self-signed certificate, made once in the PKI directory:
            // without one the stack logs errors even for security `None`.
            .create_sample_keypair(true)
            .session_retry_limit(0)
            .client()
            .map_err(|errors| errors.join("; "))?;
        let endpoint = (
            self.endpoint.as_str(),
            "None",
            MessageSecurityMode::None,
            UserTokenPolicy::anonymous(),
        );
        let (session, event_loop) =
            client.connect_to_endpoint_directly(endpoint, IdentityToken::Anonymous)?;
        let mut event_loop = event_loop.spawn();
        tokio::select! {
            true = session.wait_for_connection() => {}
            status = &mut event_loop => return Err(format!("connect: {}", status?).into()),
        }
        let ns = session.get_namespace_index(&self.namespace_uri).await?;
        let nodes: Vec<NodeId> = (self.points.iter())
            .map(|p| NodeId::new(ns, p.identifier.clone()))
            .collect();

        let (sender, updates) = mpsc::channel(1024);
        let on_change = move |value: DataValue, item: &MonitoredItem| {
            // The client handle is the point's index plus one (see the
            // monitored items below).
            let point = item.client_handle() as usize - 1;
            let _ = sender.try_send((point, value));
        };
        let interval = self.publishing_interval;
        let subscription = session
            .create_subscription(
                interval,
                60,
                10,
                0,
                0,
                true,
                DataChangeCallback::new(on_change),
            )
            .await?;
        let items = (1..)
            .zip(nodes.iter().cloned())
            .map(|(handle, node)| monitor(node, handle))
            .collect();
        let created = session
            .create_monitored_items(subscription, TimestampsToReturn::Both, items)
            .await?;
        let failed = created
            .iter()
            .zip(&nodes)
            .find(|(c, _)| c.result.status_code.is_bad());
        if let Some((item, node)) = failed {
            return Err(format!("{node}: {}", item.result.status_code).into());
        }
        Ok(Connected {
            session,
            event_loop,
            updates,
            nodes,
            last: HashMap::new(),
        })
    }
    // ANCHOR_END: source_connect

    // ANCHOR: source_run
    async fn run(
        &mut self,
        mut connected: Connected,
        session: &mut twin2_io::Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                Some((i, data)) = connected.updates.recv() => {
                    let point = &self.points[i];
                    let Some(variant) = data.value.clone() else { continue };
                    let Some(engineering) = value(&variant) else { continue };
                    connected.last.insert(i, variant);
                    let update = DeviceUpdate::Value {
                        address: point.address.clone(),
                        raw: point.raw(engineering),
                        device_time_s: data.source_timestamp.as_ref().map(unix_seconds),
                        quality: quality(data.status()),
                    };
                    session.send(update).await?;
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { seq, address, raw }) => {
                        let Some(i) = self.points.iter().position(|p| p.address == address)
                        else {
                            continue;
                        };
                        let engineering = self.points[i].engineering(raw);
                        let variant = variant_like(engineering, connected.last.get(&i));
                        let write = WriteValue::value_attr(connected.nodes[i].clone(), variant);
                        let results = connected.session.write(&[write]).await?;
                        let ok = results.first().is_some_and(StatusCode::is_good);
                        session.send(DeviceUpdate::Ack { seq, ok }).await?;
                    }
                    // OPC UA has no heartbeat of its own beyond the session's
                    // keep-alive; a device with a watchdog variable would be
                    // written here.
                    Some(DeviceCommand::Heartbeat { .. }) => {}
                    None => return Ok(()),
                },
                status = &mut connected.event_loop => {
                    return Err(format!("session ended: {}", status?).into());
                }
                _ = &mut stopping => {
                    let _ = connected.session.disconnect().await;
                    return Ok(());
                }
            }
        }
    }
    // ANCHOR_END: source_run
}
