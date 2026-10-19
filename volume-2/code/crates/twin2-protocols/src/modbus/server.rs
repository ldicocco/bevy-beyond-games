//! The process image as a Modbus TCP server.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_modbus::server::tcp::{Server, accept_tcp_connection};
use tokio_modbus::{ExceptionCode, Request, Response};
use twin2_io::{Driver, DriverError, Session};

use super::{RegisterMap, Table};
use crate::ProtocolServer;
use crate::image::{ClientRequest, Snapshot, Writes};

// ANCHOR: modbus_server
/// Serves the process image over Modbus TCP: the tag map's addresses are
/// the register map, sensors and actuators read their latest values, and
/// writes to writable coils and holding registers become client writes.
pub struct ModbusServer {
    listener: std::net::TcpListener,
    image: watch::Receiver<Arc<Snapshot>>,
    writes: Writes,
    watchdog_s: Option<f64>,
    holding: HashSet<String>,
    heartbeat: Option<u16>,
}

impl ModbusServer {
    /// Binds `addr` now (port 0 picks a free port; see
    /// [`local_addr`](Self::local_addr)). The server is read-only until
    /// [`writes`](Self::writes) says otherwise.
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
            watchdog_s: None,
            holding: HashSet::new(),
            heartbeat: None,
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Which actuators clients may write.
    pub fn writes(mut self, writes: Writes) -> Self {
        self.writes = writes;
        self
    }

    /// Puts every actuator written through this server into its defined
    /// state (off, zero) when no client has written for `seconds`.
    pub fn watchdog(mut self, seconds: f64) -> Self {
        self.watchdog_s = Some(seconds);
        self
    }

    /// Actuators that keep their last command when the watchdog trips,
    /// instead of going off (Chapter 19).
    pub fn holding_on_watchdog(mut self, tags: HashSet<String>) -> Self {
        self.holding = tags;
        self
    }

    /// A holding register that a client writes to show it is alive (any
    /// value), without changing an actuator.
    pub fn heartbeat_register(mut self, register: u16) -> Self {
        self.heartbeat = Some(register);
        self
    }
}
// ANCHOR_END: modbus_server

impl ProtocolServer for ModbusServer {
    fn writes(&self) -> Writes {
        self.writes.clone()
    }

    fn watchdog_s(&self) -> Option<f64> {
        self.watchdog_s
    }

    fn watchdog_holds(&self) -> HashSet<String> {
        self.holding.clone()
    }
}

// ANCHOR: service
/// Answers one client's requests from the latest snapshot. Never waits:
/// a read is a lookup, and a write is handed to the world through a
/// channel and acknowledged at once.
#[derive(Clone)]
struct ModbusService {
    image: watch::Receiver<Arc<Snapshot>>,
    map: Arc<RegisterMap>,
    requests: mpsc::Sender<ClientRequest>,
    heartbeat: Option<u16>,
    peer: String,
}

impl tokio_modbus::server::Service for ModbusService {
    type Request = Request<'static>;
    type Response = Response;
    type Exception = ExceptionCode;
    type Future = std::future::Ready<Result<Response, ExceptionCode>>;

    fn call(&self, request: Request<'static>) -> Self::Future {
        std::future::ready(self.answer(request))
    }
}

impl ModbusService {
    fn answer(&self, request: Request<'static>) -> Result<Response, ExceptionCode> {
        let snapshot = self.image.borrow().clone();
        let map = &self.map;
        // Signals were added or removed: until the session has built the
        // new map, an address may name another signal. Ask to come back.
        if snapshot.layout.version != map.version {
            return Err(ExceptionCode::ServerDeviceBusy);
        }
        match request {
            Request::ReadCoils(start, count) => map
                .read_bits(Table::Coil, start, count, &snapshot)
                .map(Response::ReadCoils),
            Request::ReadDiscreteInputs(start, count) => map
                .read_bits(Table::DiscreteInput, start, count, &snapshot)
                .map(Response::ReadDiscreteInputs),
            Request::ReadInputRegisters(start, count) => map
                .read_words(Table::InputRegister, start, count, &snapshot)
                .map(Response::ReadInputRegisters),
            Request::ReadHoldingRegisters(start, count) => map
                .read_words(Table::HoldingRegister, start, count, &snapshot)
                .map(Response::ReadHoldingRegisters),
            Request::WriteSingleCoil(coil, on) => {
                self.send(map.write_bits(coil, &[on])?)?;
                Ok(Response::WriteSingleCoil(coil, on))
            }
            Request::WriteMultipleCoils(start, bits) => {
                self.send(map.write_bits(start, &bits)?)?;
                Ok(Response::WriteMultipleCoils(start, bits.len() as u16))
            }
            Request::WriteSingleRegister(register, word) => {
                if self.heartbeat == Some(register) {
                    self.alive()?;
                } else {
                    self.send(map.write_words(register, &[word])?)?;
                }
                Ok(Response::WriteSingleRegister(register, word))
            }
            Request::WriteMultipleRegisters(start, words) => {
                self.send(map.write_words(start, &words)?)?;
                Ok(Response::WriteMultipleRegisters(start, words.len() as u16))
            }
            _ => Err(ExceptionCode::IllegalFunction),
        }
    }
    // ANCHOR_END: service

    /// Hands writes to the world. A full channel means the application is
    /// not keeping up: the client is told the device is busy.
    fn send(
        &self,
        writes: Vec<(String, twin2_signals::Value)>,
    ) -> Result<(), ExceptionCode> {
        for (tag, value) in writes {
            let request = ClientRequest::Write {
                tag,
                value,
                client: self.peer.clone(),
            };
            self.requests
                .try_send(request)
                .map_err(|_| ExceptionCode::ServerDeviceBusy)?;
        }
        Ok(())
    }

    fn alive(&self) -> Result<(), ExceptionCode> {
        self.requests
            .try_send(ClientRequest::Alive)
            .map_err(|_| ExceptionCode::ServerDeviceBusy)
    }
}

// ANCHOR: server_driver
impl Driver for ModbusServer {
    type In = ClientRequest;
    type Out = ();
    type Connection = (TcpListener, Arc<RegisterMap>);

    /// Waits for the first snapshot, builds the register map from its
    /// layout, and starts listening.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        let snapshot = self.image.wait_for(|s| s.step > 0).await?.clone();
        let map = RegisterMap::new(&snapshot.layout, &self.writes)
            .map_err(|problems| format!("register map: {}", problems.join("; ")))?;
        let listener = TcpListener::from_std(self.listener.try_clone()?)?;
        Ok((listener, Arc::new(map)))
    }

    /// Serves until the layout of the image changes (the next session
    /// builds a new register map) or the link stops.
    async fn run(
        &mut self,
        (listener, map): Self::Connection,
        session: &mut Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        let (requests, mut received) = mpsc::channel(256);
        let service = ModbusService {
            image: self.image.clone(),
            map: map.clone(),
            requests,
            heartbeat: self.heartbeat,
            peer: String::new(),
        };
        let server = Server::new(listener);
        let on_connected = |stream, peer: SocketAddr| {
            let service = ModbusService {
                peer: peer.to_string(),
                ..service.clone()
            };
            async move { accept_tcp_connection(stream, peer, |_| Ok(Some(service.clone()))) }
        };
        let serve = server.serve(&on_connected, |_error| {});
        tokio::pin!(serve);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                result = &mut serve => return Ok(result?),
                Some(request) = received.recv() => session.send(request).await?,
                changed = self.image.changed() => {
                    changed?;
                    if self.image.borrow().layout.version != map.version {
                        return Err("the signals changed: rebuilding the register map".into());
                    }
                }
                _ = &mut stopping => return Ok(()),
            }
        }
    }
}
// ANCHOR_END: server_driver
