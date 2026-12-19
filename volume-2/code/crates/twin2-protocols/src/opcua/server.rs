//! The process image as an OPC UA server.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use opcua::server::address_space::{ObjectBuilder, VariableBuilder};
use opcua::server::diagnostics::NamespaceMetadata;
use opcua::server::node_manager::memory::{SimpleNodeManager, simple_node_manager};
use opcua::server::{
    ANONYMOUS_USER_TOKEN_ID, ServerBuilder, ServerEndpoint, ServerHandle,
};
use opcua::types::{
    DataTypeId, DataValue, NodeId, NumericRange, ObjectTypeId, StatusCode,
    VariableTypeId,
};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;

use super::{NAMESPACE_URI, date_time, status_code, value, variant};
use crate::ProtocolServer;
use crate::image::{ClientRequest, Layout, Point, Snapshot, Writes};

// ANCHOR: opcua_server
/// Serves the process image over OPC UA: a namespace generated from the
/// signals (see the module documentation), values with their source
/// timestamps and status codes, and writes to writable actuators as client
/// writes. Security mode `None` with anonymous users: for a lab bench, not
/// for a plant network (see [`encrypted`](Self::encrypted)).
pub struct OpcUaServer {
    listener: std::net::TcpListener,
    image: watch::Receiver<Arc<Snapshot>>,
    writes: Writes,
    namespace_uri: String,
    root: String,
    pki_dir: PathBuf,
    encrypted: bool,
}

impl OpcUaServer {
    /// Binds `addr` now (port 0 picks a free port). The server is
    /// read-only until [`writes`](Self::writes) says otherwise.
    pub fn bind(
        addr: SocketAddr,
        image: watch::Receiver<Arc<Snapshot>>,
    ) -> std::io::Result<Self> {
        let listener = std::net::TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            image,
            writes: Writes::None,
            namespace_uri: NAMESPACE_URI.into(),
            root: "Twin".into(),
            pki_dir: std::env::temp_dir()
                .join("twin2-protocols")
                .join("pki-server"),
            encrypted: false,
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// `opc.tcp://<address>/`, the URL a client connects to.
    pub fn endpoint_url(&self) -> std::io::Result<String> {
        Ok(format!("opc.tcp://{}/", self.local_addr()?))
    }

    pub fn writes(mut self, writes: Writes) -> Self {
        self.writes = writes;
        self
    }

    pub fn namespace_uri(mut self, uri: impl Into<String>) -> Self {
        self.namespace_uri = uri.into();
        self
    }

    /// The name of the folder under `Objects` that holds the equipment.
    pub fn root(mut self, name: impl Into<String>) -> Self {
        self.root = name.into();
        self
    }

    /// Where the server keeps its certificate and trust lists: `trusted/`,
    /// which the server creates, and `rejected/`, which the stack creates
    /// when it first rejects a certificate.
    pub fn pki_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.pki_dir = dir.into();
        self
    }

    /// Adds encrypted endpoints next to `None`: `Basic256Sha256` and
    /// `Aes256Sha256RsaPss`, sign and encrypt, with a self-signed
    /// certificate created in the PKI directory. A client's certificate is
    /// trusted only after someone moves it from `rejected/` to `trusted/`.
    pub fn encrypted(mut self) -> Self {
        self.encrypted = true;
        self
    }
}
// ANCHOR_END: opcua_server

impl ProtocolServer for OpcUaServer {
    fn writes(&self) -> Writes {
        self.writes.clone()
    }
}

/// A server's namespace and what the session needs to feed it.
pub struct Namespace {
    handle: ServerHandle,
    nodes: Arc<SimpleNodeManager>,
    /// The variable of each signal, in the layout's order.
    variables: Vec<NodeId>,
    layout: u64,
    written: mpsc::Receiver<(String, DataValue)>,
}

impl OpcUaServer {
    // ANCHOR: build_server
    /// Builds the server and its namespace from the snapshot's layout.
    fn build(
        &self,
        snapshot: &Snapshot,
    ) -> Result<(opcua::server::Server, Namespace), DriverError> {
        let addr = self.local_addr()?;
        let url = format!("opc.tcp://{addr}/");
        // Trusting a client means moving its certificate here from
        // `rejected/`; the stack reads the directory but does not create it.
        std::fs::create_dir_all(self.pki_dir.join("trusted"))?;
        let mut builder = ServerBuilder::new()
            .application_name("Bevy twin")
            .application_uri("urn:bevy-beyond-games:twin:server")
            .product_uri("urn:bevy-beyond-games:twin2-protocols")
            .host(addr.ip().to_string())
            .port(addr.port())
            .pki_dir(&self.pki_dir)
            // A self-signed certificate, made once in the PKI directory:
            // without one the stack logs errors even for security `None`.
            .create_sample_keypair(true)
            .discovery_urls(vec![url])
            .add_endpoint(
                "none",
                ServerEndpoint::new_none("/", &[ANONYMOUS_USER_TOKEN_ID.to_string()]),
            )
            .with_node_manager(simple_node_manager(
                NamespaceMetadata {
                    namespace_uri: self.namespace_uri.clone(),
                    ..Default::default()
                },
                "twin",
            ));
        // async-opcua holds back a change that comes sooner than a monitored
        // item's sampling interval after the previous one until the next
        // sampling instant, and a further change in that time replaces it.
        // The image already is the sampling: a client that asks for 0 gets
        // every change.
        builder.limits_mut().subscriptions.min_sampling_interval_ms = 0.0;
        if self.encrypted {
            let users = [ANONYMOUS_USER_TOKEN_ID.to_string()];
            builder = builder
                .add_endpoint(
                    "basic256sha256",
                    ServerEndpoint::new_basic256sha256_sign_encrypt("/", &users),
                )
                .add_endpoint(
                    "aes256sha256rsapss",
                    ServerEndpoint::new_aes256_sha256_rsapss_sign_encrypt("/", &users),
                );
        }
        let (server, handle) = builder.build()?;
        let nodes = handle
            .node_managers()
            .get_of_type::<SimpleNodeManager>()
            .ok_or("no node manager for the twin's namespace")?;
        let ns = handle
            .get_namespace_index(&self.namespace_uri)
            .ok_or("the twin's namespace is not registered")?;
        let variables = self.add_nodes(&nodes, ns, &snapshot.layout);

        // Writes arrive in a callback that runs under the address space's
        // lock: hand them over, never touch the node manager from there.
        let (sender, written) = mpsc::channel(256);
        for (signal, id) in snapshot.layout.signals.iter().zip(&variables) {
            if !self.writes.allows(&signal.tag, signal.kind) {
                continue;
            }
            let (sender, tag) = (sender.clone(), signal.tag.clone());
            let accept = move |value: DataValue, _: &NumericRange| match sender
                .try_send((tag.clone(), value))
            {
                Ok(()) => StatusCode::Good,
                Err(_) => StatusCode::BadResourceUnavailable,
            };
            nodes.inner().add_write_callback(id.clone(), accept);
        }
        let namespace = Namespace {
            handle,
            nodes,
            variables,
            layout: snapshot.layout.version,
            written,
        };
        Ok((server, namespace))
    }
    // ANCHOR_END: build_server

    // ANCHOR: add_nodes
    /// The namespace: a root folder, an object per piece of equipment, a
    /// variable per signal. Returns the variables in the layout's order.
    fn add_nodes(
        &self,
        nodes: &SimpleNodeManager,
        ns: u16,
        layout: &Layout,
    ) -> Vec<NodeId> {
        let mut space = nodes.address_space().write();
        let root = NodeId::new(ns, self.root.clone());
        space.add_folder(&root, &self.root, &self.root, &NodeId::objects_folder_id());
        let equipment: BTreeSet<&str> = layout
            .signals
            .iter()
            .map(|s| s.equipment.as_str())
            .collect();
        for &name in equipment.iter().filter(|name| !name.is_empty()) {
            ObjectBuilder::new(&NodeId::new(ns, name), name, name)
                .has_type_definition(ObjectTypeId::BaseObjectType)
                .organized_by(root.clone())
                .insert(&mut *space);
        }
        let mut variables = Vec::new();
        for signal in &layout.signals {
            let id = NodeId::new(ns, signal.tag.clone());
            let name = signal.tag.rsplit('.').next().unwrap_or(&signal.tag);
            let (data_type, initial) = match signal.value {
                ValueKind::Bool => (DataTypeId::Boolean, variant(Value::Bool(false))),
                ValueKind::Number => (DataTypeId::Double, variant(Value::Number(0.0))),
            };
            let mut variable = VariableBuilder::new(&id, name, name)
                .data_type(data_type)
                .value(initial)
                .description(format!("{} ({})", signal.tag, signal.unit))
                .has_type_definition(VariableTypeId::BaseDataVariableType);
            variable = if signal.equipment.is_empty() {
                variable.organized_by(root.clone())
            } else {
                variable.component_of(NodeId::new(ns, signal.equipment.clone()))
            };
            if self.writes.allows(&signal.tag, signal.kind) {
                variable = variable.writable();
            }
            variable.insert(&mut *space);
            variables.push(id);
        }
        variables
    }
    // ANCHOR_END: add_nodes
}

// ANCHOR: push_values
/// Copies the points that changed into their variables: the value, the
/// quality as a status code, the time the value was true as the source
/// timestamp, and the time of the snapshot as the server timestamp, both on
/// the twin's clock. Subscribed clients are notified by the node manager.
fn push_values(
    running: &Namespace,
    snapshot: &Snapshot,
    pushed: &mut [Option<Point>],
) -> Result<(), StatusCode> {
    let server_time = date_time(snapshot.wall_clock(snapshot.now_s));
    let mut values = Vec::new();
    for (i, point) in snapshot.points.iter().enumerate() {
        if pushed[i] == Some(*point) {
            continue;
        }
        pushed[i] = Some(*point);
        // A value must come with its status: a variable without a value
        // reports Good, whatever status it carries.
        let value = DataValue {
            value: Some(variant(point.value)),
            status: Some(status_code(point.quality)),
            source_timestamp: Some(date_time(snapshot.wall_clock(point.at_s))),
            source_picoseconds: None,
            server_timestamp: Some(server_time),
            server_picoseconds: None,
        };
        values.push((&running.variables[i], None, value));
    }
    let subscriptions = running.handle.subscriptions();
    running.nodes.set_values(subscriptions, values.into_iter())
}
// ANCHOR_END: push_values

// ANCHOR: server_driver
impl Driver for OpcUaServer {
    type In = ClientRequest;
    type Out = ();
    type Connection = (Namespace, JoinHandle<Result<(), String>>);

    /// Waits for the first snapshot, builds the server and its namespace
    /// from its layout, and starts serving.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        let snapshot = self.image.wait_for(|s| s.step > 0).await?.clone();
        let (server, namespace) = self.build(&snapshot)?;
        let listener = TcpListener::from_std(self.listener.try_clone()?)?;
        Ok((namespace, tokio::spawn(server.run_with(listener))))
    }

    async fn run(
        &mut self,
        (mut running, mut task): Self::Connection,
        session: &mut Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        let mut pushed = vec![None; running.variables.len()];
        let mut snapshot = self.image.borrow().clone();
        let stopping = session.stopping();
        tokio::pin!(stopping);
        let ended = loop {
            // The namespace was built from one layout: a snapshot of another
            // (signals added or removed, perhaps while the server was being
            // built) needs a new namespace.
            if snapshot.layout.version != running.layout {
                break Err("the signals changed: rebuilding the namespace".into());
            }
            push_values(&running, &snapshot, &mut pushed)?;
            tokio::select! {
                changed = self.image.changed() => {
                    changed?;
                    snapshot = self.image.borrow().clone();
                }
                Some((tag, written)) = running.written.recv() => {
                    let Some(value) = written.value.as_ref().and_then(value) else {
                        continue;
                    };
                    let client = "opc.tcp".to_string();
                    session.send(ClientRequest::Write { tag, value, client }).await?;
                }
                result = &mut task => {
                    return Err(format!("server stopped: {:?}", result?).into());
                }
                _ = &mut stopping => break Ok(()),
            }
        };
        // Tell the clients, and wait a moment for the connections to close.
        running.handle.cancel();
        let _ = tokio::time::timeout(Duration::from_millis(200), task).await;
        ended
    }
}
// ANCHOR_END: server_driver
